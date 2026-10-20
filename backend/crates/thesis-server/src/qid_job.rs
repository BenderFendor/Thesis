//! QID discovery (plan 05 section 4.2): find the Wikidata item for each catalog outlet by its
//! official website (P856), so the ownership walk has somewhere to start. One match is attached,
//! several go to the review queue, none is recorded. The share of outlets with an item caps every
//! later ownership number, so each run reports it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use reqwest::{Client, Url};
use serde_json::{json, Value};
use thesis_db::{Database, OutletQidWrite, ReviewItemWrite, QID_MATCH_REVIEW};

use crate::catalog::flattened_sources;
use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const QID_DISCOVERY_JOB: JobSpec = JobSpec {
    name: "qid_discovery",
    start_delay: Duration::from_secs(60),
    every: Duration::from_secs(86_400),
    timeout: Duration::from_secs(1_800),
    backoff_initial: Duration::from_secs(300),
    backoff_max: Duration::from_secs(7_200),
};

const SPARQL_ENDPOINT: &str = "https://query.wikidata.org/sparql";
const USER_AGENT: &str = "ScoopResearch/0.1 (local news research workstation)";
/// Outlets looked up per SPARQL request (about 8 URL variants each).
const BATCH: usize = 20;
const REQUEST_DELAY: Duration = Duration::from_secs(2);
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
/// Outlets without an item, or with several, are looked at again after this long.
const RECHECK_DAYS: i64 = 30;
const FEED_HOST_PREFIXES: [&str; 4] = ["feeds.", "feed.", "rss.", "www."];

/// The outlet's site host, without a feed or `www.` prefix. The catalog's `site_url` wins over the
/// feed URL because a feed often lives on a different host from the site.
pub(crate) fn site_host(entry: &Value) -> Option<String> {
    let url = ["site_url", "url"].iter().find_map(|key| {
        entry
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
    })?;
    let host = Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    let mut host = host.as_str();
    while let Some(rest) = FEED_HOST_PREFIXES
        .iter()
        .find_map(|prefix| host.strip_prefix(prefix))
    {
        if !rest.contains('.') {
            break;
        }
        host = rest;
    }
    Some(host.to_owned())
}

/// The URL spellings under which a site's official website may be stored on Wikidata.
fn url_variants(host: &str) -> Vec<String> {
    let mut variants = Vec::with_capacity(8);
    for scheme in ["https", "http"] {
        for prefix in ["", "www."] {
            for suffix in ["", "/"] {
                variants.push(format!("{scheme}://{prefix}{host}{suffix}"));
            }
        }
    }
    variants
}

fn sparql_query(variants: &[String]) -> String {
    let values: String = variants.iter().map(|url| format!("<{url}> ")).collect();
    format!(
        "SELECT ?url ?item ?itemLabel ?itemDescription WHERE {{ VALUES ?url {{ {values}}} \
         ?item wdt:P856 ?url . SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en\". }} }}"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    url: String,
    qid: String,
    label: String,
    description: String,
}

fn parse_results(response: &Value) -> Vec<Found> {
    let text = |binding: &Value, key: &str| {
        binding[key]["value"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    response["results"]["bindings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|binding| {
            let qid = text(binding, "item").rsplit('/').next()?.to_owned();
            qid.starts_with('Q').then(|| Found {
                url: text(binding, "url"),
                qid,
                label: text(binding, "itemLabel"),
                description: text(binding, "itemDescription"),
            })
        })
        .collect()
}

/// The decision for one outlet from the items found under any of its URL variants.
fn decide(source_name: &str, host: &str, variants: &[String], found: &[Found]) -> OutletQidWrite {
    let mut items: BTreeMap<&str, &Found> = BTreeMap::new();
    for item in found.iter().filter(|item| variants.contains(&item.url)) {
        items.entry(item.qid.as_str()).or_insert(item);
    }
    let candidates: Vec<Value> = items
        .values()
        .map(
            |item| json!({ "qid": item.qid, "label": item.label, "description": item.description }),
        )
        .collect();
    let (state, qid) = match items.len() {
        0 => ("none", None),
        1 => ("matched", items.keys().next().map(|qid| (*qid).to_owned())),
        _ => ("ambiguous", None),
    };
    OutletQidWrite {
        source_name: source_name.to_owned(),
        domain: Some(host.to_owned()),
        state: state.to_owned(),
        qid,
        candidates: Value::Array(candidates),
    }
}

enum Failure {
    RateLimited(Duration),
    Other(String),
}

async fn sparql(http: &Client, query: &str) -> Result<Value, Failure> {
    let response = http
        .post(SPARQL_ENDPOINT)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/sparql-results+json")
        .form(&[("query", query)])
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|error| Failure::Other(format!("Wikidata query failed: {error}")))?;
    let status = response.status();
    if status.as_u16() == 429 {
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .map_or(MAX_RETRY_WAIT, Duration::from_secs);
        return Err(Failure::RateLimited(wait));
    }
    if !status.is_success() {
        return Err(Failure::Other(format!(
            "Wikidata answered HTTP {}",
            status.as_u16()
        )));
    }
    response
        .json()
        .await
        .map_err(|error| Failure::Other(format!("Wikidata sent unreadable JSON: {error}")))
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

pub(crate) async fn qid_discovery_run(
    database: Database,
    http: Client,
) -> Result<JobReport, JobError> {
    let catalog = flattened_sources();
    // QIDs the reviewed catalog already states are recorded first and never looked up.
    let stated: Vec<OutletQidWrite> = catalog
        .iter()
        .filter_map(|(name, entry)| {
            let qid = entry.get("wikidata_qid").and_then(Value::as_str)?.trim();
            (!qid.is_empty()).then(|| OutletQidWrite {
                source_name: name.clone(),
                domain: site_host(entry),
                state: "catalog".to_owned(),
                qid: Some(qid.to_owned()),
                candidates: json!([]),
            })
        })
        .collect();
    database
        .store_outlet_qids(&stated)
        .await
        .map_err(retryable)?;

    let known: HashMap<String, (String, chrono::DateTime<chrono::Utc>)> = database
        .outlet_qid_rows()
        .await
        .map_err(retryable)?
        .into_iter()
        .map(|row| (row.source_name, (row.state, row.checked_at)))
        .collect();
    let cutoff = chrono::Utc::now() - chrono::Duration::days(RECHECK_DAYS);
    let todo: Vec<(&String, String)> = catalog
        .iter()
        .filter(|(name, _)| match known.get(*name) {
            None => true,
            Some((state, checked)) => {
                matches!(state.as_str(), "none" | "ambiguous" | "matched") && *checked < cutoff
            }
        })
        .filter_map(|(name, entry)| Some((name, site_host(entry)?)))
        .collect();

    let (mut matched, mut ambiguous, mut none) = (0_u64, 0_u64, 0_u64);
    let mut limited = false;
    'batches: for batch in todo.chunks(BATCH) {
        let by_outlet: Vec<(&String, &String, Vec<String>)> = batch
            .iter()
            .map(|(name, host)| (*name, host, url_variants(host)))
            .collect();
        let all: BTreeSet<String> = by_outlet
            .iter()
            .flat_map(|(_, _, v)| v.iter().cloned())
            .collect();
        let query = sparql_query(&all.into_iter().collect::<Vec<_>>());
        let response = match sparql(&http, &query).await {
            Ok(response) => response,
            Err(Failure::RateLimited(wait)) => {
                tokio::time::sleep(wait.min(MAX_RETRY_WAIT)).await;
                match sparql(&http, &query).await {
                    Ok(response) => response,
                    Err(_) => {
                        limited = true;
                        break 'batches;
                    }
                }
            }
            Err(Failure::Other(message)) => {
                return Err(JobError {
                    message,
                    retryable: true,
                })
            }
        };
        let found = parse_results(&response);
        let decisions: Vec<OutletQidWrite> = by_outlet
            .iter()
            .map(|(name, host, variants)| decide(name, host, variants, &found))
            .collect();
        let mut review = Vec::new();
        for decision in &decisions {
            match decision.state.as_str() {
                "matched" => matched += 1,
                "ambiguous" => {
                    ambiguous += 1;
                    review.push(ReviewItemWrite {
                        subject_key: decision.source_name.clone(),
                        payload: json!({
                            "source_name": decision.source_name,
                            "domain": decision.domain,
                            "candidates": decision.candidates,
                        }),
                        impact: 0.0,
                    });
                }
                _ => none += 1,
            }
        }
        database
            .store_outlet_qids(&decisions)
            .await
            .map_err(retryable)?;
        database
            .queue_review_items(QID_MATCH_REVIEW, &review)
            .await
            .map_err(retryable)?;
        tokio::time::sleep(REQUEST_DELAY).await;
    }

    let counts = database.outlet_qid_counts().await.map_err(retryable)?;
    if todo.is_empty() && stated.is_empty() {
        return Ok(JobReport::skipped(
            "every catalog outlet was looked up recently",
        ));
    }
    let mut report = JobReport::success(json!({
        "catalog_outlets": catalog.len(),
        "looked_up": matched + ambiguous + none,
        "matched": matched,
        "ambiguous": ambiguous,
        "none": none,
        "outlets_with_qid": counts.with_qid,
        "outlets_recorded": counts.total,
    }));
    if limited {
        report.status = thesis_db::JobRunStatus::Partial;
        report.detail =
            Some("Wikidata rate-limited the queries; the rest waits for the next run".to_owned());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{decide, parse_results, site_host, sparql_query, url_variants};

    #[test]
    fn the_site_host_prefers_site_url_and_drops_feed_prefixes() {
        let host = |entry: serde_json::Value| site_host(&entry);
        assert_eq!(
            host(json!({ "url": "https://www.theguardian.com/world/rss" })).as_deref(),
            Some("theguardian.com")
        );
        assert_eq!(
            host(json!({ "url": "http://feeds.bbci.co.uk/news/rss.xml" })).as_deref(),
            Some("bbci.co.uk")
        );
        assert_eq!(
            host(json!({ "url": "http://feeds.bbci.co.uk/news/rss.xml", "site_url": "https://www.bbc.com" })).as_deref(),
            Some("bbc.com")
        );
        assert_eq!(
            host(json!({ "url": "https://feeds.example/x" })).as_deref(),
            Some("feeds.example")
        );
        assert_eq!(host(json!({ "url": "" })), None);
    }

    #[test]
    fn eight_url_spellings_are_tried_and_the_query_lists_them_as_iris() {
        let variants = url_variants("paper.org");
        assert_eq!(variants.len(), 8);
        assert!(variants.contains(&"https://www.paper.org/".to_owned()));
        assert!(variants.contains(&"http://paper.org".to_owned()));
        let query = sparql_query(&variants);
        assert!(query.contains("<https://paper.org/>") && query.contains("wdt:P856"));
    }

    fn response() -> serde_json::Value {
        json!({ "results": { "bindings": [
            { "url": { "value": "https://www.paper.org/" },
              "item": { "value": "http://www.wikidata.org/entity/Q1" },
              "itemLabel": { "value": "The Paper" }, "itemDescription": { "value": "newspaper" } },
            { "url": { "value": "https://paper.org" },
              "item": { "value": "http://www.wikidata.org/entity/Q1" }, "itemLabel": { "value": "The Paper" } },
            { "url": { "value": "https://other.org/" },
              "item": { "value": "http://www.wikidata.org/entity/Q2" }, "itemLabel": { "value": "Other" } },
            { "url": { "value": "https://paper.org/" },
              "item": { "value": "http://www.wikidata.org/entity/Q3" }, "itemLabel": { "value": "Paper Ltd" } },
        ] } })
    }

    #[test]
    fn one_item_is_matched_several_are_ambiguous_and_none_is_recorded() {
        let found = parse_results(&response());
        assert_eq!(found.len(), 4);
        let other = decide("Other", "other.org", &url_variants("other.org"), &found);
        assert_eq!(
            (other.state.as_str(), other.qid.as_deref()),
            ("matched", Some("Q2"))
        );
        let paper = decide("Paper", "paper.org", &url_variants("paper.org"), &found);
        assert_eq!(paper.state, "ambiguous");
        assert_eq!(paper.qid, None);
        assert_eq!(paper.candidates.as_array().expect("candidates").len(), 2);
        let nothing = decide("Nope", "nope.org", &url_variants("nope.org"), &found);
        assert_eq!((nothing.state.as_str(), nothing.qid), ("none", None));
        assert!(parse_results(&json!({})).is_empty());
    }
}
