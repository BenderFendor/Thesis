//! Article head metadata job (plan 02 section 6): fetch each new article's page head once, record
//! structured authors, paywall markup, publisher and image, and refetch weekly.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};
use thesis_db::{BylineObservationWrite, Database, HeadFetchCandidate, HeadMetadataWrite};
use thesis_ingest::gdelt::extract_domain;
use thesis_ingest::head_metadata::{parse_head_metadata, AuthorSource, SourcedAuthor};
use thesis_reporters::byline::{
    clean_name, is_placeholder_name, is_wire_name, normalize_name, parse_byline,
};
use thesis_reporters::observation::outlet_scope;
use tokio::sync::Semaphore;

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::providers::safe_http::{SafeHttpError, SafeHttpFetcher, SafeHttpResponse};

pub(crate) const HEAD_METADATA_JOB: JobSpec = JobSpec {
    name: "article_head_metadata",
    start_delay: Duration::from_secs(30),
    every: Duration::from_secs(120),
    timeout: Duration::from_secs(900),
    backoff_initial: Duration::from_secs(30),
    backoff_max: Duration::from_secs(600),
};

const BATCH_SIZE: i64 = 300;
const PER_DOMAIN_CONCURRENCY: usize = 5;
const FETCH_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_REDIRECTS: u8 = 3;
const HEAD_BYTES: usize = 100_000;
const HTML_TYPES: [&str; 2] = ["text/html", "application/xhtml+xml"];

/// Fetch the heads of waiting articles, `concurrency` pages at once (the profile's head fetches)
/// and at most `PER_DOMAIN_CONCURRENCY` from one domain.
pub(crate) async fn head_metadata_run(
    database: Database,
    fetcher: SafeHttpFetcher,
    concurrency: usize,
) -> Result<JobReport, JobError> {
    let candidates = database
        .head_fetch_candidates(BATCH_SIZE)
        .await
        .map_err(retryable)?;
    if candidates.is_empty() {
        return Ok(JobReport::skipped(
            "no articles are waiting for a head fetch",
        ));
    }

    let mut domains: HashMap<String, Arc<Semaphore>> = HashMap::new();
    for candidate in &candidates {
        domains
            .entry(domain_of(&candidate.url))
            .or_insert_with(|| Arc::new(Semaphore::new(PER_DOMAIN_CONCURRENCY)));
    }
    let writes: Vec<(HeadMetadataWrite, String)> = stream::iter(candidates)
        .map(|candidate| {
            let permits = Arc::clone(&domains[&domain_of(&candidate.url)]);
            async move {
                let _permit = permits.acquire().await;
                fetch_one(fetcher, candidate).await
            }
        })
        .buffer_unordered(concurrency.max(1))
        .collect()
        .await;

    let mut failed = 0_u64;
    let mut observations = 0_usize;
    for (write, scope) in &writes {
        failed += u64::from(write.error.is_some());
        database
            .store_head_metadata(write)
            .await
            .map_err(retryable)?;
        let rows = structured_observations(write, scope);
        observations += database
            .replace_byline_observations("structured", &[write.article_id], &rows)
            .await
            .map_err(retryable)?;
    }
    let total = writes.len() as u64;
    let with_authors = writes
        .iter()
        .filter(|(write, _)| write.authors.as_array().is_some_and(|a| !a.is_empty()))
        .count();
    let with_paywall = writes
        .iter()
        .filter(|(write, _)| write.accessible_for_free.is_some())
        .count();
    Ok(JobReport::success(json!({
        "fetched": total,
        "failed": failed,
        "with_authors": with_authors,
        "with_paywall_markup": with_paywall,
        "structured_observations": observations,
    })))
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

fn domain_of(url: &str) -> String {
    extract_domain(url).to_ascii_lowercase()
}

async fn fetch_one(
    fetcher: SafeHttpFetcher,
    candidate: HeadFetchCandidate,
) -> (HeadMetadataWrite, String) {
    let response = fetcher
        .fetch_prefix(
            &candidate.url,
            FETCH_TIMEOUT,
            MAX_REDIRECTS,
            HEAD_BYTES,
            Some(&HTML_TYPES),
        )
        .await;
    (
        outcome(candidate.id, response),
        outlet_scope(&candidate.source),
    )
}

/// What to store for one fetch. Failures keep a short reason and no metadata.
fn outcome(
    article_id: i32,
    response: Result<SafeHttpResponse, SafeHttpError>,
) -> HeadMetadataWrite {
    let failure = |reason: String| HeadMetadataWrite {
        article_id,
        error: Some(reason),
        authors: json!([]),
        ..HeadMetadataWrite::default()
    };
    let response = match response {
        Ok(response) if response.status.is_success() => response,
        Ok(response) => return failure(format!("HTTP {}", response.status.as_u16())),
        Err(error) => return failure(error.to_string()),
    };
    let metadata = parse_head_metadata(&String::from_utf8_lossy(&response.body));
    HeadMetadataWrite {
        article_id,
        error: None,
        og_image: metadata
            .og_image
            .map(|image| thesis_ingest::refresh::secure_image_url(&image)),
        authors: to_json(&metadata.authors),
        accessible_for_free: metadata.accessible_for_free,
        publisher: metadata.publisher.as_ref().map(to_json),
    }
}

/// Structured byline observations for one fetched page. JSON-LD names are one person each; meta
/// tags may hold a composite and go through the byline parser. A person named twice (JSON-LD and
/// meta) is one observation, keeping the first with its profile URL.
fn structured_observations(write: &HeadMetadataWrite, scope: &str) -> Vec<BylineObservationWrite> {
    let authors: Vec<SourcedAuthor> =
        serde_json::from_value(write.authors.clone()).unwrap_or_default();
    let mut rows: Vec<BylineObservationWrite> = Vec::new();
    for entry in &authors {
        let Some(raw) = entry.author.name.as_deref() else {
            continue;
        };
        let names = if entry.source == AuthorSource::JsonLd {
            vec![clean_name(raw)]
        } else {
            parse_byline(raw).authors
        };
        for name in names {
            let normalized_name = normalize_name(&name);
            if normalized_name.is_empty()
                || rows.iter().any(|r| r.normalized_name == normalized_name)
            {
                continue;
            }
            rows.push(BylineObservationWrite {
                article_id: write.article_id,
                outlet_scope: scope.to_owned(),
                ordinal: i32::try_from(rows.len()).unwrap_or(i32::MAX),
                raw_text: raw.to_owned(),
                is_collective: is_wire_name(&name) || is_placeholder_name(&name),
                name,
                normalized_name,
                agency_context: None,
                author_url: entry.author.url.clone(),
                same_as: entry.author.same_as.clone(),
            });
        }
    }
    rows
}

fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderMap;
    use reqwest::StatusCode;

    use super::{outcome, structured_observations, SafeHttpError, SafeHttpResponse};

    fn response(status: StatusCode, body: &str) -> SafeHttpResponse {
        SafeHttpResponse {
            status,
            headers: HeaderMap::new(),
            body: body.as_bytes().to_vec(),
            final_url: "https://e.org/a".to_owned(),
        }
    }

    #[test]
    fn successful_pages_record_authors_paywall_and_publisher() {
        let html = r#"<html><head>
            <script type="application/ld+json">{"@type":"NewsArticle","author":{"name":"Ana Ruiz"},
              "isAccessibleForFree":false,"publisher":{"name":"Example Wire"}}</script>
            <meta property="og:image" content="https://e.org/i.jpg"></head></html>"#;
        let write = outcome(7, Ok(response(StatusCode::OK, html)));
        assert_eq!(write.article_id, 7);
        assert!(write.error.is_none());
        assert_eq!(write.accessible_for_free, Some(false));
        assert_eq!(write.og_image.as_deref(), Some("https://e.org/i.jpg"));
        assert_eq!(write.authors[0]["name"], "Ana Ruiz");
        assert_eq!(write.authors[0]["source"], "json_ld");
        assert_eq!(write.publisher.expect("publisher")["name"], "Example Wire");
    }

    #[test]
    fn structured_authors_become_deduplicated_scoped_observations() {
        let html = r#"<html><head>
            <script type="application/ld+json">{"@type":"NewsArticle","author":[
              {"name":"Ana Ruiz","url":"https://e.org/by/ana","sameAs":["https://x.com/ana"]},
              {"name":"Reuters"}]}</script>
            <meta name="author" content="Ana Ruiz and Ben Cole"></head></html>"#;
        let write = outcome(7, Ok(response(StatusCode::OK, html)));
        let rows = structured_observations(&write, "The Guardian");
        let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Ana Ruiz", "Reuters", "Ben Cole"]);
        assert_eq!(rows[0].author_url.as_deref(), Some("https://e.org/by/ana"));
        assert_eq!(rows[0].same_as, ["https://x.com/ana"]);
        assert!(rows[1].is_collective && !rows[0].is_collective);
        assert!(rows
            .iter()
            .all(|row| row.outlet_scope == "The Guardian" && row.article_id == 7));
        let ordinals: Vec<_> = rows.iter().map(|row| row.ordinal).collect();
        assert_eq!(ordinals, [0, 1, 2]);
    }

    #[test]
    fn blocked_and_failed_fetches_store_a_reason_and_no_metadata() {
        let blocked = outcome(
            1,
            Ok(response(StatusCode::FORBIDDEN, "<html>challenge</html>")),
        );
        assert_eq!(blocked.error.as_deref(), Some("HTTP 403"));
        assert!(blocked.authors.as_array().expect("array").is_empty());
        let timed_out = outcome(2, Err(SafeHttpError::Timeout));
        assert_eq!(
            timed_out.error.as_deref(),
            Some("safe HTTP request timed out")
        );
        assert!(timed_out.accessible_for_free.is_none() && timed_out.publisher.is_none());
    }
}
