//! RSS refresh runtime: fetches the catalog, builds cache articles and source stats, and
//! publishes the result through the cache stream (port of `app/services/rss_ingestion.py`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use thesis_api::cache_stream::{
    CacheRefreshObserver, CacheRefreshProvider, CacheSnapshot, CacheStreamError, CacheStreamState,
    RefreshAdmission, RefreshResult,
};
use thesis_api::source_catalog::{configured_catalog, SourceCatalogEntry, SourceUrlValue};
use thesis_db::{Database, JobRunStatus};
use thesis_ingest::feed::parser::parse_sources;
use thesis_ingest::feed::types::{ParseResult, ParsedArticle, SourceRequest, SourceStats};
use thesis_ingest::refresh::{
    adaptive_fetch_timeout_ms, coerce_int, normalize_article_image, poll_schedule,
    preserve_incomplete_source_articles, Activity, DEFAULT_POLL_INTERVAL_SECONDS,
    MIN_POLL_INTERVAL_SECONDS,
};
use thesis_search::country_mentions::CountryAliases;

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::persist::persist_cache;

/// Articles a refresh found that are older than the newest `cache_articles`: the cache does not
/// hold them, but the RSS job stores them with the cache, so the limit costs the archive nothing.
/// Each refresh replaces the previous remainder.
#[derive(Clone, Default)]
pub(crate) struct Overflow(Arc<std::sync::Mutex<Vec<Value>>>);

impl Overflow {
    fn set(&self, articles: Vec<Value>) {
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = articles;
    }

    pub(crate) fn take(&self) -> Vec<Value> {
        std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }
}

/// How much one refresh fetches at once and how much of its result the cache keeps.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RefreshLimits {
    /// Feed URLs fetched at once; `None` fetches every feed at once.
    pub(crate) feed_fetches: Option<usize>,
    /// Newest articles the cache keeps.
    pub(crate) cache_articles: usize,
}

/// Launches detached RSS refresh workers for the cache stream.
pub(crate) struct RssRefreshProvider {
    state: CacheStreamState,
    aliases: Arc<CountryAliases>,
    limits: RefreshLimits,
    overflow: Overflow,
}

impl RssRefreshProvider {
    pub(crate) fn new(
        state: CacheStreamState,
        aliases: Arc<CountryAliases>,
        limits: RefreshLimits,
        overflow: Overflow,
    ) -> Self {
        Self {
            state,
            aliases,
            limits,
            overflow,
        }
    }
}

impl CacheRefreshProvider for RssRefreshProvider {
    fn launch(&self, observer: CacheRefreshObserver) -> Result<(), CacheStreamError> {
        let state = self.state.clone();
        let aliases = Arc::clone(&self.aliases);
        let limits = self.limits;
        let overflow = self.overflow.clone();
        tokio::spawn(async move {
            let catalog = configured_catalog();
            let mut snapshot =
                refresh_once(&state, catalog, &aliases, &observer, limits.feed_fetches).await;
            overflow.set(keep_newest(&mut snapshot.articles, limits.cache_articles));
            let _ = observer.finish(Ok(RefreshResult { snapshot }));
        });
        Ok(())
    }
}

/// Keep the first `limit` of `articles` (sorted newest first) and return the rest.
fn keep_newest(articles: &mut Vec<Value>, limit: usize) -> Vec<Value> {
    if articles.len() <= limit {
        return Vec::new();
    }
    let rest = articles.split_off(limit);
    articles.shrink_to_fit();
    rest
}

fn source_urls(url: &SourceUrlValue) -> Vec<String> {
    match url {
        SourceUrlValue::String(url) => vec![url.clone()],
        SourceUrlValue::List(urls) => urls.clone(),
    }
}

/// Seconds until the next scheduled refresh: the soonest per-source interval, never below
/// the five-minute floor.
pub(crate) fn next_refresh_delay(stats: &[Value]) -> Duration {
    let seconds = stats
        .iter()
        .filter_map(|stat| stat.get("poll_interval_seconds").and_then(Value::as_i64))
        .min()
        .unwrap_or(DEFAULT_POLL_INTERVAL_SECONDS)
        .max(MIN_POLL_INTERVAL_SECONDS);
    Duration::from_secs(seconds.unsigned_abs())
}

/// Start a refresh, or join one a client already started, and wait until it finishes. Only this
/// job stores refreshed articles, so a client refresh it joins is stored by this run.
async fn refresh_to_completion(state: &CacheStreamState) -> Result<RefreshAdmission, JobError> {
    let admission = state.trigger_refresh().map_err(|error| JobError {
        message: error.to_string(),
        retryable: true,
    })?;
    while state.status().update_in_progress {
        tokio::time::sleep(REFRESH_POLL).await;
    }
    Ok(admission)
}

/// One supervised RSS refresh: admit or join it, wait for the provider to finish, store the
/// cache and report what it holds. The next run is due when the soonest source is.
pub(crate) async fn rss_refresh_run(
    state: CacheStreamState,
    database: Database,
    overflow: Overflow,
) -> Result<JobReport, JobError> {
    let admission = refresh_to_completion(&state).await?;
    let stored = persist_cache(&state, &database, &overflow.take())
        .await
        .map_err(|error| JobError {
            message: format!("could not store refreshed articles: {error}"),
            retryable: true,
        })?;
    let status = state.status();
    let counts = json!({
        "persisted": stored.persisted,
        "byline_observations": stored.observations,
        "skipped_undated": stored.skipped_undated,
        "articles": status.total_articles,
        "sources": status.total_sources,
        "sources_working": status.sources_working,
        "sources_with_errors": status.sources_with_errors,
        "joined_running_refresh": admission == RefreshAdmission::AlreadyRunning,
    });
    let delay = next_refresh_delay(&state.snapshot().source_stats);
    let mut report = JobReport::success(counts).next_run_in(delay);
    if status.sources_with_errors > 0 {
        report.status = JobRunStatus::Partial;
        report.detail = Some(format!(
            "{} sources reported errors",
            status.sources_with_errors
        ));
    }
    Ok(report)
}

const REFRESH_POLL: Duration = Duration::from_millis(250);

pub(crate) const RSS_REFRESH_JOB: JobSpec = JobSpec {
    name: "rss_refresh",
    start_delay: Duration::ZERO,
    every: Duration::from_secs(600),
    timeout: Duration::from_secs(900),
    backoff_initial: Duration::from_secs(30),
    backoff_max: Duration::from_secs(600),
};

async fn refresh_once(
    state: &CacheStreamState,
    sources: &[SourceCatalogEntry],
    aliases: &CountryAliases,
    observer: &CacheRefreshObserver,
    feed_fetches: Option<usize>,
) -> CacheSnapshot {
    let previous = state.snapshot();
    let timeout_ms = adaptive_fetch_timeout_ms(&previous.source_stats);
    let requests: Vec<SourceRequest> = sources
        .iter()
        .map(|entry| SourceRequest {
            name: entry.name.clone(),
            urls: source_urls(&entry.url),
        })
        .filter(|request| !request.urls.is_empty())
        .collect();
    let every_feed = requests.iter().map(|r| r.urls.len()).sum::<usize>();
    let concurrency = feed_fetches
        .map_or(every_feed, |limit| limit.min(every_feed))
        .max(1);
    let result = parse_sources(
        requests,
        concurrency,
        Duration::from_millis(timeout_ms.unsigned_abs()),
    )
    .await;

    let now = Utc::now();
    let by_source = articles_by_source(&result, sources, aliases, now);
    let mut stats = Vec::with_capacity(sources.len());
    for entry in sources {
        let name = &entry.name;
        let articles = by_source.get(name).map_or(&[][..], Vec::as_slice);
        let stat = source_stat(
            entry,
            result.source_stats.get(name),
            articles,
            &previous.source_stats,
            now,
        );
        observer.source_complete(Some(entry.name.clone()), articles.len(), stat.clone());
        stats.push(stat);
    }
    let fresh: Vec<Value> = by_source.into_values().flatten().collect();
    let mut published = preserve_incomplete_source_articles(fresh, &stats, &previous.articles);
    published.sort_by(|a, b| published_of(b).cmp(published_of(a)));
    CacheSnapshot::new(published, stats, 0.0, now.to_rfc3339())
}

fn published_of(article: &Value) -> &str {
    article
        .get("published")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn clean_strings(values: &[String]) -> Vec<String> {
    values
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `_build_article_from_rust_payload`.
fn build_article(
    item: &ParsedArticle,
    source_info: Option<&SourceCatalogEntry>,
    aliases: &CountryAliases,
    now: DateTime<Utc>,
) -> Value {
    let authors = clean_strings(&item.authors);
    // The article category is the catalog's controlled vocabulary. A feed's own `<category>` is
    // free-form (ids, issue names, topics), so it is kept as a tag instead.
    let category = source_info.map_or_else(|| "general".to_owned(), |entry| entry.category.clone());
    let tags = item
        .category
        .as_deref()
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .into_iter()
        .collect::<Vec<_>>();
    json!({
        "id": null,
        "title": item.title,
        "link": item.link,
        "description": item.description,
        "published": published_by(&item.published, now),
        "source": item.source,
        "author": authors.first(),
        "authors": authors,
        "author_urls": clean_strings(&item.author_urls),
        "category": category,
        "tags": tags,
        "country": source_info.map(|entry| entry.country.as_str()),
        "image": normalize_article_image(item.image.as_deref(), &item.link),
        "mentioned_countries": aliases.extract_article(
            Some(&item.title),
            Some(&item.description),
            Some(&item.description),
        ),
    })
}

/// Articles grouped per source, newest first (`_articles_from_rust_result`).
fn articles_by_source(
    result: &ParseResult,
    sources: &[SourceCatalogEntry],
    aliases: &CountryAliases,
    now: DateTime<Utc>,
) -> BTreeMap<String, Vec<Value>> {
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for item in &result.articles {
        let info = sources.iter().find(|entry| entry.name == item.source);
        grouped
            .entry(item.source.clone())
            .or_default()
            .push(build_article(item, info, aliases, now));
    }
    for articles in grouped.values_mut() {
        articles.sort_by(|a, b| published_of(b).cmp(published_of(a)));
    }
    grouped
}

/// Leeway for clocks that run a little ahead.
const FUTURE_LEEWAY: chrono::TimeDelta = chrono::TimeDelta::minutes(5);

/// The feed's date, or `now` when the feed dates the item ahead (a wrong time zone, a scheduled
/// post): a future date would keep the item above every newer story.
fn published_by(published: &str, now: DateTime<Utc>) -> String {
    match parse_published(published) {
        Some(at) if at > now + FUTURE_LEEWAY => now.to_rfc3339(),
        _ => published.to_owned(),
    }
}

pub(crate) fn parse_published(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .or_else(|_| DateTime::parse_from_rfc2822(value))
        .ok()
        .map(|parsed| parsed.with_timezone(&Utc))
}

/// `_get_source_activity_snapshot` over this refresh's articles.
fn activity(articles: &[Value], now: DateTime<Utc>) -> (Activity, Option<String>) {
    let times: Vec<DateTime<Utc>> = articles
        .iter()
        .filter_map(|article| parse_published(published_of(article)))
        .collect();
    let Some(freshest) = times.iter().max().copied() else {
        return (
            Activity {
                recent_count: 0,
                freshest_age_hours: None,
            },
            None,
        );
    };
    let cutoff = now - chrono::Duration::hours(24);
    let recent = times.iter().filter(|time| **time >= cutoff).count();
    let age = ((now - freshest).num_milliseconds() as f64 / 3_600_000.0).max(0.0);
    (
        Activity {
            recent_count: recent as i64,
            freshest_age_hours: Some(age),
        },
        Some(freshest.to_rfc3339()),
    )
}

/// `_rust_source_stat` including `_next_poll_metadata`.
fn source_stat(
    entry: &SourceCatalogEntry,
    parsed: Option<&SourceStats>,
    articles: &[Value],
    previous_stats: &[Value],
    now: DateTime<Utc>,
) -> Value {
    let name = entry.name.as_str();
    let previous = previous_stats
        .iter()
        .find(|stat| stat.get("name").and_then(Value::as_str) == Some(name));
    let field = |key: &str| previous.and_then(|stat| stat.get(key));
    let status = parsed.map_or("success", |stats| stats.status.as_str());
    let article_count = parsed.map_or(articles.len(), |stats| stats.article_count);
    let (recent, freshest_at) = activity(articles, now);
    let schedule = poll_schedule(
        status,
        article_count as i64,
        recent,
        coerce_int(field("consecutive_failures")),
        coerce_int(field("consecutive_idle_checks")),
        DEFAULT_POLL_INTERVAL_SECONDS,
    );
    json!({
        "name": name,
        "url": entry.url,
        "category": entry.category,
        "country": entry.country,
        "funding_type": entry.funding_type,
        "bias_rating": entry.bias_rating,
        "ownership_label": entry.ownership_label,
        "article_count": article_count,
        "status": status,
        "error_message": parsed.and_then(|stats| stats.error_message.clone()),
        "last_checked": now.to_rfc3339(),
        "is_consolidated": matches!(entry.url, SourceUrlValue::List(_)),
        "sub_feeds": parsed.and_then(|stats| stats.sub_feeds.as_ref()).map(|subs| {
            subs.iter().map(|sub| json!({
                "url": sub.url,
                "status": sub.status,
                "article_count": sub.article_count,
                "error_message": sub.error_message,
                "fetch_duration_ms": sub.fetch_duration_ms,
                "timed_out": sub.timed_out,
            })).collect::<Vec<_>>()
        }),
        "poll_interval_seconds": schedule.interval_seconds,
        "next_check_at": (now + chrono::Duration::seconds(schedule.interval_seconds)).to_rfc3339(),
        "adaptive_reason": schedule.reason,
        "consecutive_failures": schedule.failures,
        "consecutive_idle_checks": schedule.idle_checks,
        "recent_publication_count_24h": recent.recent_count,
        "freshest_article_age_hours": recent.freshest_age_hours,
        "latest_article_published_at": freshest_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use thesis_ingest::feed::types::SubFeedStat;

    fn catalog_entry(name: &str) -> SourceCatalogEntry {
        let url = SourceUrlValue::String("https://f".to_owned());
        SourceCatalogEntry {
            id: name.to_owned(),
            slug: name.to_owned(),
            name: name.to_owned(),
            rss_url: url.clone(),
            url,
            category: "world".to_owned(),
            country: "GB".to_owned(),
            source_type: String::new(),
            is_paywalled: false,
            funding_type: String::new(),
            bias_rating: String::new(),
            ownership_label: String::new(),
            site_url: String::new(),
        }
    }

    fn aliases() -> CountryAliases {
        let raw = [("US".to_owned(), vec!["United States".to_owned()])].into();
        CountryAliases::new(&raw)
    }

    fn parsed(source: &str, published: &str, image: Option<&str>) -> ParsedArticle {
        ParsedArticle {
            title: "Storm hits United States".into(),
            link: "https://news.example/a/1".into(),
            description: "desc".into(),
            published: published.into(),
            source: source.into(),
            authors: vec![" Ann ".into(), "  ".into()],
            author_urls: vec![],
            image: image.map(str::to_owned),
            category: None,
        }
    }

    #[test]
    fn article_matches_python_builder_fields() {
        let info = catalog_entry("BBC");
        let article = build_article(
            &parsed("BBC", "2026-01-01T00:00:00+00:00", Some("/i.jpg")),
            Some(&info),
            &aliases(),
            Utc::now(),
        );
        assert_eq!(article["author"], "Ann");
        assert_eq!(article["authors"], json!(["Ann"]));
        assert_eq!(article["category"], "world");
        assert_eq!(article["country"], "GB");
        assert_eq!(article["image"], "https://news.example/i.jpg");
        assert_eq!(article["mentioned_countries"], json!(["US"]));
        assert!(article["id"].is_null());
    }

    #[test]
    fn source_stat_carries_poll_metadata_and_counters() {
        let now = Utc::now();
        let recent = (now - chrono::Duration::hours(1)).to_rfc3339();
        let articles = vec![json!({"published": recent})];
        let stats = SourceStats {
            name: "BBC".into(),
            status: "success".into(),
            article_count: 1,
            error_message: None,
            sub_feeds: Some(vec![SubFeedStat {
                url: "https://f".into(),
                status: "success".into(),
                article_count: 1,
                error_message: None,
                fetch_duration_ms: 120,
                timed_out: false,
            }]),
        };
        let entry = catalog_entry("BBC");
        let stat = source_stat(&entry, Some(&stats), &articles, &[], now);
        assert_eq!(stat["adaptive_reason"], "high_activity");
        assert_eq!(stat["poll_interval_seconds"], 300);
        assert_eq!(stat["country"], "GB");
        assert_eq!(stat["sub_feeds"][0]["fetch_duration_ms"], 120);
        assert_eq!(stat["recent_publication_count_24h"], 1);

        let failing = SourceStats {
            status: "error".into(),
            article_count: 0,
            ..stats
        };
        let previous = vec![json!({"name": "BBC", "consecutive_failures": 1})];
        let stat = source_stat(&entry, Some(&failing), &[], &previous, now);
        assert_eq!(stat["adaptive_reason"], "error_backoff");
        assert_eq!(stat["consecutive_failures"], 2);
    }

    #[test]
    fn a_feed_date_ahead_of_the_fetch_becomes_the_fetch_time() {
        let now = DateTime::parse_from_rfc3339("2026-12-05T12:00:00+00:00")
            .expect("time")
            .with_timezone(&Utc);
        assert_eq!(
            published_by("2026-12-07T08:00:00+00:00", now),
            now.to_rfc3339()
        );
        assert_eq!(
            published_by("2026-12-05T12:03:00+00:00", now),
            "2026-12-05T12:03:00+00:00",
            "a clock a few minutes ahead is left alone"
        );
        assert_eq!(
            published_by("Sat, 05 Dec 2026 11:00:00 +0000", now),
            "Sat, 05 Dec 2026 11:00:00 +0000"
        );
        assert_eq!(published_by("not a date", now), "not a date");
    }

    #[test]
    fn the_cache_keeps_the_newest_articles_and_hands_back_the_rest() {
        let mut articles: Vec<Value> = (0..5).map(|day| json!({"published": day})).collect();
        assert!(keep_newest(&mut articles, 5).is_empty());
        let rest = keep_newest(&mut articles, 2);
        assert_eq!(articles, [json!({"published": 0}), json!({"published": 1})]);
        assert_eq!(rest.len(), 3);
        assert_eq!(rest[0], json!({"published": 2}));
    }

    #[tokio::test]
    async fn a_running_client_refresh_is_joined_until_it_completes() {
        let state = CacheStreamState::new();
        assert_eq!(
            state.begin_refresh(true).expect("client refresh admitted"),
            RefreshAdmission::Started
        );
        let job = tokio::spawn({
            let state = state.clone();
            async move { refresh_to_completion(&state).await }
        });
        tokio::time::sleep(REFRESH_POLL * 2).await;
        assert!(
            !job.is_finished(),
            "the job must wait for the client refresh"
        );
        let snapshot = CacheSnapshot::new(
            vec![json!({"link": "https://e.org/a"})],
            Vec::new(),
            0.0,
            "2026-10-21T00:00:00+00:00",
        );
        state
            .complete_refresh(Ok(RefreshResult { snapshot }))
            .expect("client refresh completes");
        let Ok(admission) = job.await.expect("job task") else {
            panic!("joining a running refresh must succeed");
        };
        assert_eq!(admission, RefreshAdmission::AlreadyRunning);
        assert_eq!(state.snapshot().articles.len(), 1);
    }

    #[test]
    fn scheduler_waits_for_the_soonest_source_with_a_floor() {
        assert_eq!(next_refresh_delay(&[]), Duration::from_secs(600));
        let stats = [
            json!({"poll_interval_seconds": 1800}),
            json!({"poll_interval_seconds": 900}),
        ];
        assert_eq!(next_refresh_delay(&stats), Duration::from_secs(900));
        assert_eq!(
            next_refresh_delay(&[json!({"poll_interval_seconds": 5})]),
            Duration::from_secs(300)
        );
    }

    #[test]
    fn articles_group_per_source_newest_first() {
        let result = ParseResult {
            articles: vec![
                parsed("A", "2026-01-01T00:00:00+00:00", None),
                parsed("A", "2026-02-01T00:00:00+00:00", None),
            ],
            ..ParseResult::default()
        };
        let grouped = articles_by_source(&result, &[], &aliases(), Utc::now());
        assert_eq!(grouped["A"][0]["published"], "2026-02-01T00:00:00+00:00");
    }
}
