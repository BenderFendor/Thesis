use std::collections::HashSet;
use std::net::IpAddr;

use reqwest::Url;
use serde_json::{json, Value};
use thesis_db::Database;
use thesis_ingest::reporter_wayback::{claims_from_snapshots, parse_snapshots, Claim};
use tokio::task::JoinSet;

use crate::providers::SafeHttpFetcher;

use super::wayback_cache;

const CDX_ENDPOINT: &str = "https://web.archive.org/cdx/search/cdx";
const CDX_LIMIT: usize = 5;
const MAX_AUTHOR_PAGES: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Status {
    Available,
    Missing,
    Unavailable,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Missing => "missing",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, PartialEq)]
struct Discovery {
    status: Status,
    claims: Vec<Claim>,
}

pub(super) async fn apply_candidates(
    database: &Database,
    fetcher: SafeHttpFetcher,
    summary: &mut Value,
) {
    let discovery = discover(database, fetcher, summary).await;
    summary["wayback_status"] = json!(discovery.status.as_str());
    summary["wayback_claims"] = json!(discovery.claims);
}

async fn discover(database: &Database, fetcher: SafeHttpFetcher, summary: &Value) -> Discovery {
    let pages = author_page_candidates(summary);
    if pages.is_empty() {
        return Discovery {
            status: Status::Unavailable,
            claims: Vec::new(),
        };
    }

    let mut tasks = JoinSet::new();
    for (index, target) in pages.iter().enumerate() {
        let database = database.clone();
        let target = target.clone();
        tasks.spawn(async move {
            let url = cdx_search_url(&target)?;
            let payload = wayback_cache::fetch_json(&database, fetcher, &url).await?;
            Some((index, claims_for_target(&payload, &target)))
        });
    }

    let mut results = vec![None; pages.len()];
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Some((index, claims))) => results[index] = Some(claims),
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "Wayback lookup task failed"),
        }
    }

    let successful = results.iter().filter(|result| result.is_some()).count();
    let claims = results.into_iter().flatten().flatten().collect::<Vec<_>>();
    Discovery {
        status: status_for(successful, claims.len()),
        claims,
    }
}

fn status_for(successful_queries: usize, claim_count: usize) -> Status {
    if successful_queries == 0 {
        Status::Unavailable
    } else if claim_count == 0 {
        Status::Missing
    } else {
        Status::Available
    }
}

fn author_page_candidates(summary: &Value) -> Vec<Url> {
    let mut seen = HashSet::new();
    summary
        .get("author_pages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|page| {
            let source = page.get("source").and_then(Value::as_str)?;
            if !matches!(source, "article-page" | "cms_wordpress" | "cms_drupal") {
                return None;
            }
            let value = page.get("url").and_then(Value::as_str)?;
            safe_page_url(value)
        })
        .filter(|url| seen.insert(url.as_str().to_owned()))
        .take(MAX_AUTHOR_PAGES)
        .collect()
}

fn safe_page_url(value: &str) -> Option<Url> {
    let mut url = parse_safe_http_url(value)?;
    if is_local_or_ip_host(url.host_str()?) {
        return None;
    }
    url.set_fragment(None);
    Some(url)
}

fn parse_safe_http_url(value: &str) -> Option<Url> {
    let authority = value.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

fn is_local_or_ip_host(host: &str) -> bool {
    let normalized_host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    host.parse::<IpAddr>().is_ok()
        || normalized_host.parse::<IpAddr>().is_ok()
        || normalized_host == "localhost"
        || normalized_host.ends_with(".localhost")
        || normalized_host.ends_with(".local")
}

fn cdx_search_url(target: &Url) -> Option<Url> {
    let target = safe_page_url(target.as_str())?;
    let mut url = Url::parse(CDX_ENDPOINT).ok()?;
    url.query_pairs_mut()
        .append_pair("url", target.as_str())
        .append_pair("output", "json")
        .append_pair("limit", &CDX_LIMIT.to_string())
        .append_pair("fl", "timestamp,original,statuscode,digest")
        .append_pair("filter", "statuscode:200");
    Some(url)
}

fn claims_for_target(payload: &Value, target: &Url) -> Vec<Claim> {
    let snapshots = parse_snapshots(payload)
        .into_iter()
        .filter(|snapshot| {
            safe_page_url(&snapshot.original_url)
                .is_some_and(|original| original.as_str() == target.as_str())
        })
        .collect::<Vec<_>>();
    claims_from_snapshots(&snapshots, target.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdx_query_matches_reporter_transport_contract_and_encodes_target() {
        let target = Url::parse("https://publisher.test/author?next=a%2Fb%26c").unwrap();
        let url = cdx_search_url(&target).expect("CDX request URL");
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://web.archive.org"
        );
        let query = url
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();
        assert_eq!(
            query,
            [
                ("url".into(), target.as_str().into()),
                ("output".into(), "json".into()),
                ("limit".into(), "5".into()),
                ("fl".into(), "timestamp,original,statuscode,digest".into()),
                ("filter".into(), "statuscode:200".into()),
            ]
        );
    }

    #[test]
    fn archive_search_is_limited_to_safe_article_and_cms_author_pages() {
        let summary = json!({
            "author_pages": [
                {"url":"https://publisher.test/author/alice#bio", "source":"article-page"},
                {"url":"https://publisher.test/author/alice", "source":"cms_wordpress"},
                {"url":"https://publisher.test/author/bob", "source":"untrusted-search"},
                {"url":"https://user:pass@publisher.test/author", "source":"article-page"},
                {"url":"https://@publisher.test/author", "source":"article-page"},
                {"url":"http://127.0.0.1/author", "source":"article-page"},
                {"url":"http://localhost/author", "source":"cms_drupal"},
                {"url":"javascript:alert(1)", "source":"article-page"},
                {"url":"https://publisher.test/other", "source":"cms_drupal"}
            ]
        });
        let pages = author_page_candidates(&summary);
        assert_eq!(
            pages.iter().map(Url::as_str).collect::<Vec<_>>(),
            [
                "https://publisher.test/author/alice",
                "https://publisher.test/other"
            ]
        );
        let many_pages = json!({
            "author_pages": (0..MAX_AUTHOR_PAGES + 2)
                .map(|index| json!({
                    "url": format!("https://publisher.test/authors/{index}"),
                    "source": "article-page"
                }))
                .collect::<Vec<_>>()
        });
        assert_eq!(author_page_candidates(&many_pages).len(), MAX_AUTHOR_PAGES);
    }

    #[test]
    fn snapshots_are_cited_only_for_the_requested_safe_page_and_unique_timestamp() {
        let target = Url::parse("https://publisher.test/author/alice?edition=1").unwrap();
        let payload = json!([
            ["timestamp", "original", "statuscode", "digest"],
            [
                "20240229010203",
                "https://publisher.test/author/alice?edition=1",
                "200",
                "first"
            ],
            [
                "20240229010203",
                "https://publisher.test/author/alice?edition=1",
                "200",
                "duplicate"
            ],
            [
                "20240102030405",
                "https://other.test/author/alice",
                "200",
                "wrong-target"
            ],
            [
                "20240102030405",
                "https://user:pass@publisher.test/author/alice?edition=1",
                "200",
                "credentials"
            ],
            [
                "20240102030405",
                "https://publisher.test/author/alice?edition=1",
                "404",
                "not-success"
            ]
        ]);
        let claims = claims_for_target(&payload, &target);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].claim_type, "wayback_snapshot");
        assert_eq!(
            claims[0].claim_value,
            format!("Author page archived at {target} (2024)")
        );
        assert_eq!(
            claims[0].source_url,
            "https://web.archive.org/web/20240229010203/https://publisher.test/author/alice?edition=1"
        );
        assert!(!claims[0].claim_value.to_lowercase().contains("employ"));
        assert!(!claims[0].claim_value.to_lowercase().contains("identity"));
    }

    #[test]
    fn unavailable_missing_and_available_statuses_are_distinct() {
        assert_eq!(status_for(0, 0), Status::Unavailable);
        assert_eq!(status_for(1, 0), Status::Missing);
        assert_eq!(status_for(1, 1), Status::Available);
    }
}
