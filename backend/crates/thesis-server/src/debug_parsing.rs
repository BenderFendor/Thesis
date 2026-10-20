//! Safe debug feed inspection and image backfill over the production Rust parsers.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{stream, StreamExt, TryStreamExt};
use serde_json::{json, Value};
use thesis_api::cache_stream::CacheStreamState;
use thesis_api::debug::{
    ArticleImageParseResult, DebugFuture, DebugImageBackfillProvider, DebugParsingProvider,
    DebugProviderError, ImageBackfillResult, InspectedSourceFeed, MissingImageArticle, ParsedFeed,
};
use thesis_api::jobs_image::{OgImageFetchRequest, OgImageProvider, ReqwestOgImageProvider};
use thesis_ingest::feed::parser::parse_captured_feed;
use thesis_ingest::html_extract::extract_og_image_from_html;
use tokio::sync::Semaphore;

use crate::providers::SafeHttpFetcher;

const FETCH_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_REDIRECTS: u8 = 5;
const IMAGE_CONCURRENCY: usize = 20;
const IMAGE_DOMAIN_CONCURRENCY: usize = 4;
const USER_AGENT: &str = "ScoopNewsSourceInspector/1.0";

pub(crate) struct DebugParser {
    pub(crate) fetcher: SafeHttpFetcher,
    pub(crate) cache: CacheStreamState,
}

fn failed(error: impl std::fmt::Display) -> DebugProviderError {
    DebugProviderError::Failed(error.to_string())
}

impl DebugParsingProvider for DebugParser {
    fn inspect_source(
        &self,
        source_name: String,
        rss_url: String,
    ) -> DebugFuture<InspectedSourceFeed> {
        let fetcher = self.fetcher;
        Box::pin(async move {
            let started = Instant::now();
            let response = fetcher
                .fetch(&rss_url, FETCH_TIMEOUT, MAX_REDIRECTS, MAX_BYTES, None)
                .await
                .map_err(failed)?;
            if !response.status.is_success() {
                return Err(failed(format_args!(
                    "Feed returned HTTP {}",
                    response.status
                )));
            }
            let raw_feed = String::from_utf8_lossy(&response.body).into_owned();
            parse_capture(raw_feed, source_name, started).await
        })
    }

    fn parse_feed(&self, url: String, _workers: usize) -> DebugFuture<ParsedFeed> {
        let inspected = self.inspect_source(url.clone(), url);
        Box::pin(async move { Ok(inspected.await?.parsed) })
    }

    fn parse_article(&self, url: String) -> DebugFuture<ArticleImageParseResult> {
        let fetcher = self.fetcher;
        Box::pin(async move {
            let response = fetcher
                .fetch(
                    &url,
                    FETCH_TIMEOUT,
                    MAX_REDIRECTS,
                    MAX_BYTES,
                    Some(&["text/html", "application/xhtml+xml"]),
                )
                .await
                .map_err(failed)?;
            if !response.status.is_success() {
                return Err(failed(format_args!(
                    "Article returned HTTP {}",
                    response.status
                )));
            }
            let extracted = extract_og_image_from_html(&String::from_utf8_lossy(&response.body));
            Ok(ArticleImageParseResult {
                image_url: extracted.image_url,
                candidates: extracted.candidates.into_iter().map(|candidate| json!({
                    "url": candidate.url, "source": candidate.source, "priority": candidate.priority
                })).collect(),
                error: None,
                error_details: None,
            })
        })
    }
}

async fn parse_capture(
    xml: String,
    source: String,
    started: Instant,
) -> Result<InspectedSourceFeed, DebugProviderError> {
    tokio::task::spawn_blocking(move || {
        let articles = parse_captured_feed(&xml, &source).map_err(failed)?;
        let stats = json!({"name": source, "status": "success", "article_count": articles.len(),
            "error_message": null, "fetch_duration_ms": started.elapsed().as_millis()});
        let articles = articles
            .into_iter()
            .map(|article| {
                let Value::Object(value) = serde_json::to_value(article).map_err(failed)? else {
                    return Err(failed("Article parser produced a non-object"));
                };
                Ok(value.into_iter().collect())
            })
            .collect::<Result<_, DebugProviderError>>()?;
        Ok(InspectedSourceFeed {
            raw_feed: xml,
            parsed: ParsedFeed {
                source_stats: BTreeMap::from([(source, stats)]),
                articles,
            },
        })
    })
    .await
    .map_err(failed)?
}

fn domain(url: Option<&str>) -> String {
    url.and_then(|url| reqwest::Url::parse(url).ok())
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default()
}

impl DebugImageBackfillProvider for DebugParser {
    fn fetch_batch(&self, articles: Vec<MissingImageArticle>) -> DebugFuture<ImageBackfillResult> {
        Box::pin(async move {
            let mut domains = HashMap::new();
            let image_by_article_id = stream::iter(articles)
                .map(|article| {
                    let permit = Arc::clone(
                        domains
                            .entry(domain(article.url.as_deref()))
                            .or_insert_with(|| Arc::new(Semaphore::new(IMAGE_DOMAIN_CONCURRENCY))),
                    );
                    async move {
                        let _permit = permit.acquire().await.map_err(failed)?;
                        let image = match article.url {
                            Some(url) => ReqwestOgImageProvider
                                .fetch(OgImageFetchRequest {
                                    article_url: url,
                                    timeout: FETCH_TIMEOUT,
                                    max_redirects: MAX_REDIRECTS,
                                    max_bytes: MAX_BYTES,
                                    user_agent: USER_AGENT,
                                })
                                .await
                                .ok()
                                .flatten()
                                .map(|payload| payload.image_url),
                            None => None,
                        };
                        Ok((article.id, image))
                    }
                })
                .buffer_unordered(IMAGE_CONCURRENCY)
                .try_collect()
                .await?;
            Ok(ImageBackfillResult {
                image_by_article_id,
            })
        })
    }

    fn update_cached_images(
        &self,
        images: &BTreeMap<i64, String>,
    ) -> Result<(), DebugProviderError> {
        self.cache.update_article_images(images);
        Ok(())
    }
}
