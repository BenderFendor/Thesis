use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Describes a named news source and the list of RSS/Atom feed URLs to fetch
/// from it.
#[derive(Clone, Debug, Deserialize)]
pub struct SourceRequest {
    /// Human-readable name of the source (e.g. "BBC News"). clean-room-allow
    pub name: String,
    /// One or more feed URLs belonging to this source.
    pub urls: Vec<String>,
}

/// Raw response body for a single feed URL that was successfully fetched.
#[derive(Clone, Debug)]
pub struct RawFeed {
    /// Name of the source this feed belongs to.
    pub source_name: String,
    /// Exact URL that was fetched.
    pub url: String,
    /// Raw XML body of the feed response.
    pub xml: String,
    /// Wall-clock time spent fetching this URL.
    pub duration_ms: u128,
}

/// Describes a fetch failure for a single feed URL.
#[derive(Clone, Debug)]
pub struct FetchError {
    /// Name of the source this fetch attempt belonged to.
    pub source_name: String,
    /// URL that failed to fetch.
    pub url: String,
    /// Human-readable error description.
    pub message: String,
    /// Wall-clock time spent before the request failed.
    pub duration_ms: u128,
    /// Whether the HTTP client classified this failure as a timeout.
    pub timed_out: bool,
}

/// Outcome of a single feed fetch operation.
#[derive(Clone, Debug)]
pub enum FetchResult {
    /// The feed was fetched and its raw XML is available.
    Success(RawFeed),
    /// The fetch attempt failed with the enclosed error details.
    Error(FetchError),
}

/// Represents a single article parsed from an RSS or Atom feed entry.
#[derive(Clone, Debug, Serialize)]
pub struct ParsedArticle {
    /// Article headline extracted from the feed item.
    pub title: String,
    /// URL linking to the full article on the web.
    pub link: String,
    /// Cleaned article summary or description text.
    pub description: String,
    /// Publication date in RFC 3339 format, or the current time if
    /// unavailable.
    pub published: String,
    /// Name of the news source that published this article.
    pub source: String,
    /// List of author names extracted from the feed entry.
    pub authors: Vec<String>,
    /// List of author profile/page URLs extracted from the feed entry
    /// (Atom `<uri>`, RSS `<link rel="author">`, etc.).
    pub author_urls: Vec<String>,
    /// URL of the lead image, if one was found in the entry metadata.
    pub image: Option<String>,
    /// Category or section label assigned to the article by the publisher.
    pub category: Option<String>,
}

/// Per-URL statistics for a single sub-feed within a source.
#[derive(Clone, Debug, Serialize, Default)]
pub struct SubFeedStat {
    /// The feed URL these statistics describe.
    pub url: String,
    /// Status string: "success" or "error".
    pub status: String,
    /// Number of articles successfully parsed from this sub-feed.
    pub article_count: usize,
    /// Error message if the sub-feed fetch or parse failed.
    pub error_message: Option<String>,
    /// Wall-clock time spent fetching this sub-feed.
    pub fetch_duration_ms: u128,
    /// Whether this sub-feed failed because its request timed out.
    pub timed_out: bool,
}

/// Aggregate statistics for one news source across all of its sub-feeds.
#[derive(Clone, Debug, Serialize, Default)]
pub struct SourceStats {
    /// Name of the source.
    pub name: String,
    /// Overall status: "success", "warning", or "error".
    pub status: String,
    /// Total number of articles parsed from all sub-feeds of this source.
    pub article_count: usize,
    /// Joined error messages from any failed sub-feeds.
    pub error_message: Option<String>,
    /// Per-sub-feed breakdown, present when the source has multiple feed
    /// URLs.
    pub sub_feeds: Option<Vec<SubFeedStat>>,
}

/// Timing and count metrics for a complete parse run.
#[derive(Clone, Debug, Serialize, Default)]
pub struct RustMetrics {
    /// Total wall-clock duration of the entire fetch-and-parse pipeline in
    /// milliseconds.
    pub total_duration_ms: u128,
    /// Wall-clock duration of the fetch phase in milliseconds.
    pub fetch_duration_ms: u128,
    /// Wall-clock duration of the parse phase in milliseconds.
    pub parse_duration_ms: u128,
    /// Total number of articles successfully parsed.
    pub articles_parsed: usize,
    /// Total number of feed URL requests attempted.
    pub fetch_attempts: usize,
    /// Feed URL requests that completed within two seconds.
    pub fetch_completed_within_2s: usize,
    /// Feed URL requests that completed within five seconds.
    pub fetch_completed_within_5s: usize,
    /// Feed URL requests that reached the configured timeout.
    pub fetch_timed_out: usize,
    /// Slowest individual feed URL request in milliseconds.
    pub fetch_max_request_ms: u128,
}

/// Top-level result of a full fetch-and-parse pipeline run.
#[derive(Clone, Debug, Default)]
pub struct ParseResult {
    /// All articles extracted from every feed.
    pub articles: Vec<ParsedArticle>,
    /// Per-source statistics keyed by source name.
    pub source_stats: HashMap<String, SourceStats>,
    /// Timing and count metrics for the run.
    pub metrics: RustMetrics,
}

/// Converts a list of Python `(name, [url, ...])` tuples into validated
/// [`SourceRequest`] values, filtering out empty URLs and sources with no
/// valid URLs.
pub fn ensure_source_requests(raw: Vec<(String, Vec<String>)>) -> Vec<SourceRequest> {
    raw.into_iter()
        .map(|(name, urls)| SourceRequest {
            name,
            urls: urls
                .into_iter()
                .filter(|url| !url.trim().is_empty())
                .collect(),
        })
        .filter(|req| !req.urls.is_empty())
        .collect()
}
