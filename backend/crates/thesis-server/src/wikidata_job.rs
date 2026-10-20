//! Wikidata resolution job (plan 06 section 5.5): look up person aliases, score the journalist
//! candidates, and link a clear match to a reporter. Everything else is recorded, not guessed.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, ResolutionWrite, ResolveCandidate};
use thesis_reporters::byline::looks_like_person;
use thesis_reporters::wikidata::{resolve, Candidate, Resolution, Scored, Subject};

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::wikidata_api::{self, Failure, MAX_RETRY_WAIT};

pub(crate) const WIKIDATA_RESOLVE_JOB: JobSpec = JobSpec {
    name: "wikidata_resolution",
    start_delay: Duration::from_secs(120),
    every: Duration::from_secs(300),
    timeout: Duration::from_secs(600),
    backoff_initial: Duration::from_secs(120),
    backoff_max: Duration::from_secs(3600),
};

const BATCH_SIZE: i64 = 25;
const MIN_OBSERVATIONS: i64 = 2;
const STALE_DAYS: i32 = 7;
const FAILED_RETRY_HOURS: i32 = 6;
/// The plan says 8; common names have dozens of namesakes on Wikidata, and 50 is the most one
/// search and one entity request can carry, so recall costs no extra requests.
const SEARCH_LIMIT: &str = "50";

pub(crate) async fn wikidata_resolve_run(
    database: Database,
    http: Client,
) -> Result<JobReport, JobError> {
    let batch = database
        .aliases_to_resolve(BATCH_SIZE, MIN_OBSERVATIONS, STALE_DAYS, FAILED_RETRY_HOURS)
        .await
        .map_err(|error| JobError {
            message: error.to_string(),
            retryable: true,
        })?;
    if batch.is_empty() {
        return Ok(JobReport::skipped(
            "no aliases are waiting for a Wikidata lookup",
        ));
    }
    let mut tally: HashMap<&'static str, u64> = HashMap::new();
    let mut limited = false;
    for alias in &batch {
        let write = match lookup(&http, alias).await {
            Ok(write) => write,
            Err(wait) => {
                tokio::time::sleep(wait.min(MAX_RETRY_WAIT)).await;
                match lookup(&http, alias).await {
                    Ok(write) => write,
                    Err(_) => {
                        limited = true;
                        break;
                    }
                }
            }
        };
        *tally.entry(write.state).or_default() += 1;
        database
            .store_resolution(&write)
            .await
            .map_err(|error| JobError {
                message: error.to_string(),
                retryable: true,
            })?;
    }
    let mut report = JobReport::success(json!({
        "looked_up": batch.len(),
        "matched": tally.get("matched").copied().unwrap_or(0),
        "ambiguous": tally.get("ambiguous").copied().unwrap_or(0),
        "no_journalist": tally.get("no_journalist").copied().unwrap_or(0),
        "failed": tally.get("failed").copied().unwrap_or(0),
    }));
    if limited {
        report.status = thesis_db::JobRunStatus::Partial;
        report.detail =
            Some("Wikidata rate-limited the batch; the rest waits for the next run".to_owned());
    }
    Ok(report)
}

/// One lookup. `Err` carries how long Wikidata asked us to wait; nothing is recorded then.
async fn lookup(http: &Client, alias: &ResolveCandidate) -> Result<ResolutionWrite, Duration> {
    let base = ResolutionWrite {
        alias_id: alias.alias_id,
        state: "failed",
        qid: None,
        score: None,
        explanation: None,
        candidates: json!([]),
    };
    if !looks_like_person(&alias.display_name) {
        return Ok(ResolutionWrite {
            state: "no_journalist",
            explanation: Some("the name does not look like a person".to_owned()),
            ..base
        });
    }
    let candidates = match fetch_candidates(http, &alias.display_name).await {
        Ok(candidates) => candidates,
        Err(Failure::RateLimited(wait)) => return Err(wait),
        Err(Failure::Other(error)) => {
            return Ok(ResolutionWrite {
                explanation: Some(error),
                ..base
            })
        }
    };
    let context = alias.headlines.join(" ");
    let subject = Subject {
        name: &alias.display_name,
        outlet: &alias.outlet_scope,
        context: &context,
    };
    Ok(match resolve(&candidates, &subject) {
        Resolution::Matched(best) => ResolutionWrite {
            state: "matched",
            qid: Some(best.candidate.qid.clone()),
            score: Some(best.score),
            candidates: summarize(std::slice::from_ref(&best)),
            ..base
        },
        Resolution::Ambiguous {
            candidates,
            explanation,
        } => ResolutionWrite {
            state: "ambiguous",
            score: candidates.first().map(|best| best.score),
            explanation: Some(explanation),
            candidates: summarize(&candidates),
            ..base
        },
        Resolution::NoJournalist => ResolutionWrite {
            state: "no_journalist",
            explanation: Some(
                "no journalist on Wikidata matches this name; the byline is not a known public figure"
                    .to_owned(),
            ),
            ..base
        },
    })
}

fn summarize(scored: &[Scored]) -> Value {
    Value::Array(
        scored
            .iter()
            .map(|entry| {
                json!({
                    "qid": entry.candidate.qid,
                    "label": entry.candidate.label,
                    "description": entry.candidate.description,
                    "score": entry.score,
                })
            })
            .collect(),
    )
}

async fn fetch_candidates(http: &Client, name: &str) -> Result<Vec<Candidate>, Failure> {
    let found = wikidata_api::get(
        http,
        &[
            ("action", "wbsearchentities"),
            ("search", name),
            ("type", "item"),
            ("limit", SEARCH_LIMIT),
        ],
    )
    .await?;
    let ids: Vec<&str> = found["search"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let entities = wikidata_api::get(
        http,
        &[
            ("action", "wbgetentities"),
            ("ids", &ids.join("|")),
            ("props", "claims|labels|descriptions"),
            ("languages", "en"),
        ],
    )
    .await?;
    let related: Vec<String> = related_ids(&entities).into_iter().collect();
    let mut labels = HashMap::new();
    for chunk in related.chunks(50) {
        let names = wikidata_api::get(
            http,
            &[
                ("action", "wbgetentities"),
                ("ids", &chunk.join("|")),
                ("props", "labels"),
                ("languages", "en"),
            ],
        )
        .await?;
        labels.extend(label_map(&names));
    }
    Ok(parse_candidates(&entities, &labels))
}

fn claim_ids(entity: &Value, property: &str) -> Vec<String> {
    entity["claims"][property]
        .as_array()
        .map(|claims| {
            claims
                .iter()
                .filter_map(|claim| claim["mainsnak"]["datavalue"]["value"]["id"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Occupation and employer item ids, whose labels need a second lookup.
fn related_ids(entities: &Value) -> BTreeSet<String> {
    entities["entities"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.values())
        .flat_map(|entity| {
            let mut ids = claim_ids(entity, "P106");
            ids.extend(claim_ids(entity, "P108"));
            ids
        })
        .collect()
}

fn label_map(response: &Value) -> HashMap<String, String> {
    response["entities"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.iter())
        .filter_map(|(id, entity)| {
            let label = entity["labels"]["en"]["value"].as_str()?;
            Some((id.clone(), label.to_owned()))
        })
        .collect()
}

/// Candidates from a `wbgetentities` response and the labels of the items they point at.
fn parse_candidates(entities: &Value, labels: &HashMap<String, String>) -> Vec<Candidate> {
    let named = |ids: Vec<String>| -> Vec<String> {
        ids.iter()
            .filter_map(|id| labels.get(id).cloned())
            .collect()
    };
    entities["entities"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.iter())
        .filter_map(|(qid, entity)| {
            let label = entity["labels"]["en"]["value"].as_str()?;
            Some(Candidate {
                qid: qid.clone(),
                label: label.to_owned(),
                description: entity["descriptions"]["en"]["value"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                is_human: claim_ids(entity, "P31").iter().any(|id| id == "Q5"),
                occupations: named(claim_ids(entity, "P106")),
                employers: named(claim_ids(entity, "P108")),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use thesis_reporters::wikidata::{resolve, Resolution, Subject};

    use super::{fetch_candidates, label_map, parse_candidates, related_ids, Failure};

    fn entities() -> serde_json::Value {
        json!({ "entities": {
            "Q1": {
                "labels": { "en": { "value": "Ana Ruiz" } },
                "descriptions": { "en": { "value": "Spanish journalist" } },
                "claims": {
                    "P31": [{ "mainsnak": { "datavalue": { "value": { "id": "Q5" } } } }],
                    "P106": [{ "mainsnak": { "datavalue": { "value": { "id": "Q1930187" } } } }],
                    "P108": [{ "mainsnak": { "datavalue": { "value": { "id": "Q11148" } } } }]
                }
            },
            "Q2": {
                "labels": { "en": { "value": "Ana Ruiz" } },
                "claims": { "P31": [{ "mainsnak": { "datavalue": { "value": { "id": "Q146" } } } }] }
            },
            "Q3": { "claims": {} }
        }})
    }

    #[test]
    fn related_ids_collect_occupations_and_employers_only() {
        let ids = related_ids(&entities());
        assert_eq!(ids.into_iter().collect::<Vec<_>>(), ["Q11148", "Q1930187"]);
    }

    #[test]
    fn candidates_carry_humanity_occupations_and_employer_labels() {
        let labels = label_map(&json!({ "entities": {
            "Q1930187": { "labels": { "en": { "value": "journalist" } } },
            "Q11148": { "labels": { "en": { "value": "El País" } } },
        }}));
        let candidates = parse_candidates(&entities(), &labels);
        assert_eq!(
            candidates.len(),
            2,
            "an item without an English label is skipped"
        );
        let ana = candidates.iter().find(|c| c.qid == "Q1").expect("Q1");
        assert!(ana.is_human);
        assert_eq!(ana.occupations, ["journalist"]);
        assert_eq!(ana.employers, ["El País"]);
        assert_eq!(ana.description, "Spanish journalist");
        let cat = candidates.iter().find(|c| c.qid == "Q2").expect("Q2");
        assert!(!cat.is_human && cat.occupations.is_empty());
    }

    /// Hits the real Wikidata API; run with `cargo test -p thesis-server -- --ignored`.
    #[tokio::test]
    #[ignore = "needs network access to wikidata.org"]
    async fn live_lookup_finds_a_known_journalist_among_many_namesakes() {
        let http = reqwest::Client::new();
        let known = match fetch_candidates(&http, "Peter Baker").await {
            Ok(candidates) => candidates,
            Err(Failure::RateLimited(_)) => panic!("rate limited; retry later"),
            Err(Failure::Other(error)) => panic!("{error}"),
        };
        let subject = Subject {
            name: "Peter Baker",
            outlet: "The New York Times",
            context: "White House Trump Biden president politics",
        };
        let resolution = resolve(&known, &subject);
        match &resolution {
            Resolution::Matched(best) => {
                assert!(best.journalist, "{:?}", best.candidate);
                println!(
                    "matched {} {}",
                    best.candidate.qid, best.candidate.description
                );
            }
            Resolution::Ambiguous { explanation, .. } => println!("ambiguous: {explanation}"),
            Resolution::NoJournalist => panic!("Wikidata has journalists named Peter Baker"),
        }
    }
}
