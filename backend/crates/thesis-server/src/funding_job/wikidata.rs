//! Wikidata funder (P8324) and income-source statements for known outlet items.

use std::collections::{BTreeMap, BTreeSet};

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{stable_hash, Database, SpineDocument, SpineStatement, StatementObject};

use crate::jobs::JobError;
use crate::wikidata_api::{self, Failure};

use super::http_cache::{cache_is_fresh, cache_json_value};
use super::{
    adapter_error, materialize, retryable, Tally, ASSERTED_BY, EXTRACTOR, MAX_RESPONSE_BYTES,
    METHOD_VERSION,
};

const MAX_WIKIDATA_ITEMS: i64 = 24;
const WIKIDATA_SOURCE: &str = "wikidata_funding";
const WIKIDATA_API: &str = "https://www.wikidata.org/w/api.php";

#[derive(Clone, Debug, PartialEq)]
struct WikidataFundingStatement {
    property: &'static str,
    predicate: &'static str,
    statement_id: String,
    object_qid: String,
    referenced: bool,
    raw: Value,
}

async fn cached_wikidata_value(
    database: &Database,
    http: &Client,
    source: &str,
    key: &str,
    request_url: &str,
    params: &[(&str, &str)],
) -> Result<(Value, bool), JobError> {
    let cached = database
        .funding_source_cache(source, key)
        .await
        .map_err(retryable)?;
    if cached
        .as_ref()
        .is_some_and(|record| record.body.len() > MAX_RESPONSE_BYTES)
    {
        return Err(adapter_error(
            format!("cached Wikidata response exceeded {MAX_RESPONSE_BYTES} bytes"),
            false,
        ));
    }
    if let Some(record) = cached.as_ref().filter(|record| cache_is_fresh(record)) {
        let value = serde_json::from_slice(&record.body).map_err(|error| {
            adapter_error(format!("cached Wikidata JSON is invalid: {error}"), false)
        })?;
        return Ok((value, false));
    }
    let fetched = match wikidata_api::get(http, params).await {
        Ok(value) => value,
        Err(Failure::RateLimited(wait)) => {
            if let Some(record) = cached.as_ref() {
                return serde_json::from_slice(&record.body)
                    .map(|value| (value, true))
                    .map_err(|error| {
                        adapter_error(format!("cached Wikidata JSON is invalid: {error}"), false)
                    });
            }
            return Err(adapter_error(
                format!(
                    "Wikidata rate limited funding ingestion for {} seconds",
                    wait.as_secs()
                ),
                true,
            ));
        }
        Err(Failure::Other(message)) => {
            if let Some(record) = cached.as_ref() {
                return serde_json::from_slice(&record.body)
                    .map(|value| (value, true))
                    .map_err(|error| {
                        adapter_error(format!("cached Wikidata JSON is invalid: {error}"), false)
                    });
            }
            return Err(adapter_error(message, true));
        }
    };
    cache_json_value(database, source, key, request_url, &fetched, "CC0-1.0").await?;
    Ok((fetched, false))
}

fn valid_qid(qid: &str) -> bool {
    qid.strip_prefix('Q').is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn parse_wikidata_funding(claims: &Value) -> Vec<WikidataFundingStatement> {
    [("P8324", "funded_by"), ("P2770", "source_of_income")]
        .into_iter()
        .flat_map(|(property, predicate)| {
            claims[property]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |statement| {
                    let object_qid = statement["mainsnak"]["datavalue"]["value"]["id"].as_str()?;
                    if !valid_qid(object_qid) {
                        return None;
                    }
                    let statement_id = statement["id"].as_str().map_or_else(
                        || stable_hash(&[json!(property), statement.clone()])[..24].to_owned(),
                        str::to_owned,
                    );
                    Some(WikidataFundingStatement {
                        property,
                        predicate,
                        statement_id,
                        object_qid: object_qid.to_owned(),
                        referenced: statement["references"]
                            .as_array()
                            .is_some_and(|references| !references.is_empty()),
                        raw: statement.clone(),
                    })
                })
        })
        .collect()
}

fn response_url_for_qid(qid: &str) -> String {
    format!("{WIKIDATA_API}?action=wbgetentities&ids={qid}&props=claims&format=json")
}

async fn wikidata_labels(
    database: &Database,
    http: &Client,
    qids: &[String],
    tally: &mut Tally,
) -> Result<BTreeMap<String, String>, JobError> {
    if qids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids = qids.join("|");
    let key = stable_hash(&[json!(ids)])[..32].to_owned();
    let url = format!(
        "{WIKIDATA_API}?action=wbgetentities&ids={ids}&props=labels&languages=en&format=json"
    );
    let (value, stale) = cached_wikidata_value(
        database,
        http,
        "wikidata_funding_labels",
        &key,
        &url,
        &[
            ("action", "wbgetentities"),
            ("ids", &ids),
            ("props", "labels"),
            ("languages", "en"),
        ],
    )
    .await?;
    tally.stale_cache += u64::from(stale);
    let mut labels = BTreeMap::new();
    for qid in qids {
        let label = value["entities"][qid]["labels"]["en"]["value"]
            .as_str()
            .unwrap_or(qid)
            .to_owned();
        labels.insert(qid.clone(), label);
    }
    Ok(labels)
}

async fn record_wikidata_statement(
    database: &Database,
    subject_id: &str,
    subject_qid: &str,
    statement: &WikidataFundingStatement,
    label: &str,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let object_id = database
        .resolve_external_entity("wikidata_qid", &statement.object_qid, "legal_entity", label)
        .await
        .map_err(retryable)?;
    let evidence_class = if statement.referenced {
        "wikidata_referenced_statement"
    } else {
        "third_party_assessment"
    };
    let raw_snapshot = json!({
        "retrieved_from": response_url_for_qid(subject_qid),
        "subject_qid": subject_qid,
        "property": statement.property,
        "statement": statement.raw,
    })
    .to_string()
    .into_bytes();
    let statement_key = stable_hash(&[
        json!(subject_qid),
        json!(statement.property),
        json!(statement.statement_id),
    ]);
    let source_url = format!(
        "https://www.wikidata.org/wiki/{subject_qid}#{}",
        statement.statement_id
    );
    let written = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: format!("doc_wikidata_funding_{}", &statement_key[..32]),
                source_url,
                document_type: "wikidata_funding_statement".to_owned(),
                source_class: evidence_class.to_owned(),
                title: Some(format!("Wikidata {subject_qid} {} statement", statement.property)),
            },
            raw_snapshot,
            retriever: EXTRACTOR.to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/json".to_owned()),
            locator: json!({"property": statement.property, "statement_id": statement.statement_id}),
            structured_value: json!({
                "property": statement.property,
                "subject_qid": subject_qid,
                "funder_qid": statement.object_qid,
                "funder_name": label,
                "referenced": statement.referenced,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: statement.referenced.then(|| ASSERTED_BY.to_owned()),
            subject_entity_id: subject_id.to_owned(),
            predicate: statement.predicate.to_owned(),
            object: StatementObject::Entity(object_id),
            qualifiers: json!({"wikidata_property": statement.property, "wikidata_statement_id": statement.statement_id}),
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: evidence_class.to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if statement.referenced {
        if materialize(database, &written.claim_id).await? {
            tally.accepted += 1;
        } else {
            tally.candidates += 1;
        }
    } else {
        tally.candidates += 1;
    }
    Ok(())
}

pub(super) async fn run_wikidata(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let pending = database
        .identifiers_to_check(WIKIDATA_SOURCE, "wikidata_qid", 7, MAX_WIKIDATA_ITEMS)
        .await
        .map_err(retryable)?;
    for (subject_id, qid) in pending {
        if !valid_qid(&qid) {
            database
                .mark_checked(WIKIDATA_SOURCE, &qid, "invalid_identifier", None)
                .await
                .map_err(retryable)?;
            continue;
        }
        let (item, stale) = cached_wikidata_value(
            database,
            http,
            WIKIDATA_SOURCE,
            &qid,
            &response_url_for_qid(&qid),
            &[
                ("action", "wbgetentities"),
                ("ids", &qid),
                ("props", "claims"),
            ],
        )
        .await?;
        tally.stale_cache += u64::from(stale);
        let claims = &item["entities"][&qid]["claims"];
        if claims.is_null() {
            database
                .mark_checked(WIKIDATA_SOURCE, &qid, "item_unavailable", None)
                .await
                .map_err(retryable)?;
            tally.items_read += 1;
            continue;
        }
        let statements = parse_wikidata_funding(claims);
        let object_qids = statements
            .iter()
            .map(|statement| statement.object_qid.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let labels = wikidata_labels(database, http, &object_qids, tally).await?;
        for statement in &statements {
            let label = labels
                .get(&statement.object_qid)
                .map(String::as_str)
                .unwrap_or(&statement.object_qid);
            record_wikidata_statement(database, &subject_id, &qid, statement, label, tally).await?;
        }
        database
            .mark_checked(
                WIKIDATA_SOURCE,
                &qid,
                if statements.is_empty() {
                    "no_funding_statements"
                } else {
                    "funding_statements"
                },
                Some(&statements.len().to_string()),
            )
            .await
            .map_err(retryable)?;
        tally.items_read += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::parse_wikidata_funding;

    #[test]
    fn wikidata_funder_and_income_statements_are_separate_and_reference_sensitive() {
        let claims = json!({
            "P8324": [
                {"id":"Q1$fund","mainsnak":{"datavalue":{"value":{"id":"Q20"}}},"references":[{"snaks":{}}]},
                {"id":"Q1$uncited","mainsnak":{"datavalue":{"value":{"id":"Q21"}}}}
            ],
            "P2770": [{"id":"Q1$income","mainsnak":{"datavalue":{"value":{"id":"Q22"}}},"references":[{"snaks":{}}]}]
        });
        let parsed = parse_wikidata_funding(&claims);
        assert_eq!(parsed.len(), 3);
        assert_eq!(
            (parsed[0].predicate, parsed[0].referenced),
            ("funded_by", true)
        );
        assert_eq!(
            (parsed[1].predicate, parsed[1].referenced),
            ("funded_by", false)
        );
        assert_eq!(
            (parsed[2].predicate, parsed[2].referenced),
            ("source_of_income", true)
        );
    }
}
