use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Url;
use serde_json::{json, Value};
use thesis_api::entity_research::JsonObject;
use thesis_db::{sha256_hex, Database, FundingSourceCacheRecord, FundingSourceCacheWrite};
use thesis_ingest::reporter_openalex::{claims_from_author, parse_authors, Author};

use crate::providers::SafeHttpFetcher;

const OPENALEX_AUTHORS_URL: &str = "https://api.openalex.org/authors";
const SOURCE: &str = "reporter_openalex";
const MAX_BYTES: usize = 1024 * 1024;
const ACADEMIC_OCCUPATION_TOKENS: &[&str] = &[
    "academic",
    "professor",
    "researcher",
    "scientist",
    "scholar",
    "lecturer",
];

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
    authors: Vec<Author>,
}

/// Discover public OpenAlex author candidates for a name search.
async fn discover(database: &Database, fetcher: SafeHttpFetcher, name: &str) -> Discovery {
    let url = author_search_url(name);
    let Some(payload) = fetch_json(database, &fetcher, &url).await else {
        return unavailable_discovery();
    };
    discovery_from_payload(&payload)
}

fn unavailable_discovery() -> Discovery {
    Discovery {
        status: Status::Unavailable,
        authors: Vec::new(),
    }
}

fn discovery_from_payload(payload: &Value) -> Discovery {
    let Some(results) = payload.get("results").and_then(Value::as_array) else {
        return unavailable_discovery();
    };
    let authors = parse_authors(payload);
    let status = match (results.is_empty(), authors.is_empty()) {
        (true, _) => Status::Missing,
        (false, true) => Status::Unavailable,
        (false, false) => Status::Available,
    };
    Discovery { status, authors }
}

/// Include OpenAlex evidence only for an already matched person with an explicit academic role.
pub(super) fn eligible(matched: bool, occupations: &[String]) -> bool {
    matched
        && occupations.iter().any(|occupation| {
            occupation
                .split(|character: char| !character.is_alphanumeric())
                .any(|word| {
                    ACADEMIC_OCCUPATION_TOKENS
                        .iter()
                        .any(|token| word.eq_ignore_ascii_case(token))
                })
        })
}

/// Return an academic-candidate dossier section only after the conservative identity/occupation gate.
pub(super) async fn section(
    database: &Database,
    fetcher: SafeHttpFetcher,
    name: &str,
    matched: bool,
    occupations: &[String],
) -> Option<JsonObject> {
    if !eligible(matched, occupations) {
        return None;
    }

    Some(dossier_section(discover(database, fetcher, name).await))
}

fn dossier_section(discovery: Discovery) -> JsonObject {
    let Discovery { status, authors } = discovery;
    let items = candidate_items(&authors);
    serde_json::from_value(json!({
        "id": "academic_records",
        "title": "Academic record candidates",
        "status": status.as_str(),
        "items": items,
        "candidate_records": authors,
    }))
    .expect("fixed OpenAlex dossier section")
}

fn candidate_items(authors: &[Author]) -> Vec<JsonObject> {
    authors
        .iter()
        .flat_map(|author| {
            let display_name = author
                .display_name
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or("display name unavailable");
            claims_from_author(author).into_iter().map(move |claim| {
                serde_json::from_value(json!({
                    "label": format!(
                        "OpenAlex candidate — {display_name} — {}",
                        claim.claim_type
                    ),
                    "value": claim.claim_value,
                    "sources": [claim.source_url],
                }))
                .expect("fixed OpenAlex dossier item")
            })
        })
        .collect()
}

fn author_search_url(name: &str) -> Url {
    let mut url = Url::parse(OPENALEX_AUTHORS_URL).expect("fixed OpenAlex authors endpoint");
    url.query_pairs_mut()
        .append_pair("search", name)
        .append_pair("per_page", "5");
    url
}

async fn fetch_json(database: &Database, fetcher: &SafeHttpFetcher, url: &Url) -> Option<Value> {
    if let Some(payload) = load_cached(database, url).await {
        return Some(payload);
    }
    let response = match fetcher
        .fetch(
            url.as_str(),
            Duration::from_secs(15),
            5,
            MAX_BYTES,
            Some(&["application/json"]),
        )
        .await
    {
        Ok(response) => response,
        Err(error) => {
            tracing::debug!(%error, %url, "OpenAlex author discovery unavailable");
            return None;
        }
    };
    if response.status != reqwest::StatusCode::OK {
        tracing::debug!(status = %response.status, %url, "OpenAlex author endpoint unavailable");
        return None;
    }
    if !is_openalex_endpoint(&response.final_url) {
        tracing::debug!(final_url = %response.final_url, %url, "OpenAlex response left its API origin");
        return None;
    }
    let payload = match serde_json::from_slice(&response.body) {
        Ok(payload) => payload,
        Err(error) => {
            tracing::debug!(%error, %url, "OpenAlex response is not JSON");
            return None;
        }
    };
    let final_url = response.final_url;
    let provenance = json!({
        "retrieved_by": "thesis-server/reporter_openalex",
        "final_url": final_url,
    });
    let hash = sha256_hex(&response.body);
    let header = |key| {
        response
            .headers
            .get(key)
            .and_then(|value| value.to_str().ok())
    };
    if let Err(error) = database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source: SOURCE,
            cache_key: url.as_str(),
            request_url: url.as_str(),
            response_status: 200,
            content_type: header(reqwest::header::CONTENT_TYPE),
            etag: header(reqwest::header::ETAG),
            last_modified: header(reqwest::header::LAST_MODIFIED),
            sha256_raw: &hash,
            body: &response.body,
            provenance: &provenance,
        })
        .await
    {
        tracing::warn!(%error, %url, "OpenAlex author cache write failed");
    }
    Some(payload)
}

async fn load_cached(database: &Database, url: &Url) -> Option<Value> {
    match database.funding_source_cache(SOURCE, url.as_str()).await {
        Ok(Some(record)) => {
            let payload = cached_payload(&record, Utc::now());
            if payload.is_none() {
                tracing::debug!(%url, "OpenAlex cached response is expired or invalid");
            }
            payload
        }
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%error, %url, "OpenAlex author cache read failed");
            None
        }
    }
}

fn cached_payload(record: &FundingSourceCacheRecord, now: DateTime<Utc>) -> Option<Value> {
    if record.response_status != 200
        || record.body.len() > MAX_BYTES
        || now >= record.retrieved_at + chrono::Duration::days(7)
    {
        return None;
    }
    let final_url = record.provenance.0.get("final_url")?.as_str()?;
    if !is_openalex_endpoint(final_url) {
        return None;
    }
    serde_json::from_slice(&record.body).ok()
}

fn is_openalex_endpoint(value: &str) -> bool {
    let Some(authority) = value
        .split_once("://")
        .and_then(|(_, remainder)| remainder.split(['/', '?', '#']).next())
    else {
        return false;
    };
    if authority.contains('@') {
        return false;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| host.eq_ignore_ascii_case("api.openalex.org"))
        && url.path() == "/authors"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use thesis_db::sqlx::types::Json;

    #[test]
    fn eligibility_requires_a_matched_academic_occupation_token() {
        assert!(eligible(
            true,
            &["journalist".into(), "Academic journalist".into()]
        ));
        assert!(!eligible(false, &["professor".into()]));
        assert!(!eligible(
            true,
            &["reporter".into(), "writer".into(), "education".into()]
        ));
        assert!(!eligible(
            true,
            &["professorship".into(), "science writer".into()]
        ));
        assert!(eligible(true, &["Senior RESEARCHER".into()]));
    }

    #[test]
    fn dossier_items_are_cited_candidates_and_raw_normalized_records_are_retained() {
        let section = dossier_section(Discovery {
            status: Status::Available,
            authors: vec![
                Author {
                    id: Some("https://openalex.org/A123".into()),
                    display_name: Some("Ada Lovelace".into()),
                    works_count: None,
                    cited_by_count: None,
                    last_known_institution: None,
                    topics: vec!["Mathematics".into()],
                    counts_by_year: vec![json!({
                        "year": 2025,
                        "works_count": 1,
                        "cited_by_count": 0
                    })],
                },
                Author {
                    id: None,
                    display_name: Some("Uncited candidate".into()),
                    works_count: Some(7),
                    cited_by_count: None,
                    last_known_institution: None,
                    topics: vec!["Not a cited claim".into()],
                    counts_by_year: Vec::new(),
                },
            ],
        });
        assert_eq!(section["id"], json!("academic_records"));
        assert_eq!(section["title"], json!("Academic record candidates"));
        assert_eq!(section["status"], json!("available"));
        assert_eq!(
            section["candidate_records"][0]["counts_by_year"],
            json!([{
                "year": 2025,
                "works_count": 1,
                "cited_by_count": 0
            }])
        );
        assert_eq!(section["candidate_records"][1]["id"], Value::Null);
        assert_eq!(
            section["items"],
            json!([{
                "label": "OpenAlex candidate — Ada Lovelace — topic",
                "value": "Mathematics",
                "sources": ["https://openalex.org/A123"]
            }])
        );
    }

    #[test]
    fn dossier_section_distinguishes_empty_results_from_unavailable_responses() {
        let missing = dossier_section(discovery_from_payload(&json!({"results": []})));
        assert_eq!(missing["status"], json!("missing"));
        assert_eq!(missing["items"], json!([]));
        assert_eq!(missing["candidate_records"], json!([]));

        let malformed = dossier_section(discovery_from_payload(&json!({"other": []})));
        assert_eq!(malformed["status"], json!("unavailable"));
        assert_eq!(malformed["items"], json!([]));

        let failed = dossier_section(unavailable_discovery());
        assert_eq!(failed["status"], json!("unavailable"));
        assert_eq!(failed["candidate_records"], json!([]));
    }

    #[test]
    fn search_url_encodes_the_name_and_requests_five_results() {
        let url = author_search_url("Ada Lovelace & Research");
        let query: Vec<_> = url.query_pairs().collect();
        assert_eq!(url.as_str().split('?').next(), Some(OPENALEX_AUTHORS_URL));
        assert_eq!(query.len(), 2);
        assert_eq!(query[0].0.as_ref(), "search");
        assert_eq!(query[0].1.as_ref(), "Ada Lovelace & Research");
        assert_eq!(query[1].0.as_ref(), "per_page");
        assert_eq!(query[1].1.as_ref(), "5");
    }

    #[test]
    fn accepted_response_urls_stay_on_the_https_openalex_author_endpoint() {
        assert!(is_openalex_endpoint(
            "https://api.openalex.org/authors?search=Ada&per_page=5"
        ));
        for url in [
            "http://api.openalex.org/authors",
            "https://api.openalex.org.evil.test/authors",
            "https://api.openalex.org:8443/authors",
            "https://user@api.openalex.org/authors",
            "https://@api.openalex.org/authors",
            "https://api.openalex.org/works",
        ] {
            assert!(!is_openalex_endpoint(url), "accepted {url}");
        }
    }

    #[test]
    fn cached_empty_results_are_valid_but_stale_failed_and_corrupt_captures_are_not() {
        let now = Utc::now();
        let mut record = FundingSourceCacheRecord {
            source: SOURCE.into(),
            cache_key: "query".into(),
            request_url: "https://api.openalex.org/authors?search=Name&per_page=5".into(),
            response_status: 200,
            content_type: Some("application/json".into()),
            etag: None,
            last_modified: None,
            sha256_raw: sha256_hex(br#"{"results":[]}"#),
            body: br#"{"results":[]}"#.to_vec(),
            provenance: Json(
                json!({"final_url":"https://api.openalex.org/authors?search=Name&per_page=5"}),
            ),
            retrieved_at: now,
        };
        assert_eq!(
            cached_payload(
                &record,
                now + chrono::Duration::days(7) - chrono::Duration::seconds(1)
            ),
            Some(json!({"results": []}))
        );
        assert!(cached_payload(&record, now + chrono::Duration::days(7)).is_none());
        record.response_status = 503;
        assert!(cached_payload(&record, now).is_none());
        record.response_status = 200;
        record.body = b"not JSON".to_vec();
        assert!(cached_payload(&record, now).is_none());
        record.body = br#"{"results":[]}"#.to_vec();
        record.provenance.0 = json!({});
        assert!(cached_payload(&record, now).is_none());
        record.provenance.0 = json!({"final_url":"https://attacker.test/authors"});
        assert!(cached_payload(&record, now).is_none());
        record.provenance.0 = json!({"final_url":"https://api.openalex.org/authors"});
        record.body = vec![b' '; MAX_BYTES + 1];
        assert!(cached_payload(&record, now).is_none());
    }
}
