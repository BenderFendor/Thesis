//! GLEIF parent relationships (plan 05 section 4.2): for each entity that carries an LEI, ask
//! GLEIF who consolidates it. The answer comes from regulated Level 2 filings, so an ACTIVE direct
//! parent is recorded as `registry_filing` evidence and submitted for acceptance. A reporting
//! exception (no parent, natural persons, non-consolidating) is stored as the answer it is, never
//! as a gap to guess at.

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, SpineDocument, SpineStatement, StatementObject};

use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const GLEIF_JOB: JobSpec = JobSpec {
    name: "gleif_parents",
    start_delay: Duration::from_secs(300),
    every: Duration::from_secs(900),
    timeout: Duration::from_secs(900),
    backoff_initial: Duration::from_secs(300),
    backoff_max: Duration::from_secs(7_200),
};

const SOURCE: &str = "gleif";
const API: &str = "https://api.gleif.org/api/v1/lei-records";
const METHOD_VERSION: &str = "gleif/1.0";
const EXTRACTOR: &str = "evidence_ingest.gleif";
const ASSERTED_BY: &str = "evidence_ingest:gleif";
/// GLEIF allows 60 requests a minute; stay under it.
const REQUEST_DELAY: Duration = Duration::from_millis(1_100);
const LEIS_PER_RUN: i64 = 120;
const FRESH_DAYS: i32 = 14;

/// A direct parent as GLEIF reports it.
#[derive(Clone, Debug, PartialEq)]
struct Parent {
    child_lei: String,
    parent_lei: String,
    relationship_type: String,
    status: String,
    record_id: String,
    corroboration: Option<String>,
}

/// What GLEIF answered about one LEI.
#[derive(Clone, Debug, PartialEq)]
enum Answer {
    Parent(Parent),
    /// A reporting exception, with GLEIF's reason code.
    Exception(String),
    /// Neither a relationship nor an exception is on file.
    Nothing,
}

fn parse_parent(body: &Value) -> Option<Parent> {
    let data = &body["data"];
    let relationship = &data["attributes"]["relationship"];
    Some(Parent {
        child_lei: relationship["startNode"]["id"].as_str()?.to_owned(),
        parent_lei: relationship["endNode"]["id"].as_str()?.to_owned(),
        relationship_type: relationship["type"].as_str()?.to_owned(),
        status: relationship["status"]
            .as_str()
            .unwrap_or("UNKNOWN")
            .to_owned(),
        record_id: data["id"].as_str()?.to_owned(),
        corroboration: data["attributes"]["registration"]["corroborationLevel"]
            .as_str()
            .map(str::to_owned),
    })
}

fn parse_exception(body: &Value) -> Option<String> {
    body["data"]["attributes"]["reason"]
        .as_str()
        .map(str::to_owned)
}

/// One paced GET. `Ok(None)` is a 404, which GLEIF uses for "nothing on file".
async fn get(http: &Client, url: &str) -> Result<Option<Value>, JobError> {
    tokio::time::sleep(REQUEST_DELAY).await;
    let response = http
        .get(url)
        .header("Accept", "application/vnd.api+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|error| JobError {
            message: format!("GLEIF request failed: {error}"),
            retryable: true,
        })?;
    match response.status().as_u16() {
        404 => Ok(None),
        200 => response.json().await.map(Some).map_err(|error| JobError {
            message: format!("GLEIF sent unreadable JSON: {error}"),
            retryable: true,
        }),
        status => Err(JobError {
            message: format!("GLEIF answered HTTP {status}"),
            retryable: status == 429 || status >= 500,
        }),
    }
}

async fn ask(http: &Client, lei: &str) -> Result<Answer, JobError> {
    if let Some(body) = get(http, &format!("{API}/{lei}/direct-parent-relationship")).await? {
        if let Some(parent) = parse_parent(&body) {
            return Ok(Answer::Parent(parent));
        }
    }
    if let Some(body) = get(
        http,
        &format!("{API}/{lei}/direct-parent-reporting-exception"),
    )
    .await?
    {
        if let Some(reason) = parse_exception(&body) {
            return Ok(Answer::Exception(reason));
        }
    }
    Ok(Answer::Nothing)
}

/// The legal name GLEIF holds for an LEI.
async fn legal_name(http: &Client, lei: &str) -> Result<Option<String>, JobError> {
    let record = get(http, &format!("{API}/{lei}")).await?;
    Ok(record.and_then(|body| {
        body["data"]["attributes"]["entity"]["legalName"]["name"]
            .as_str()
            .map(str::to_owned)
    }))
}

/// The spine statement for an ACTIVE parent: the child is directly consolidated by the parent.
fn spine_statement(child_entity: &str, parent_entity: &str, parent: &Parent) -> SpineStatement {
    SpineStatement {
        document: SpineDocument {
            id: format!(
                "doc_gleif_{}",
                &thesis_db::stable_hash(&[json!(parent.record_id)])[..40]
            ),
            source_url: format!("{API}/{}/direct-parent-relationship", parent.child_lei),
            document_type: "gleif_relationship_record".to_owned(),
            source_class: "registry_filing".to_owned(),
            title: Some(format!(
                "GLEIF relationship record: {} {} {}",
                parent.child_lei, parent.relationship_type, parent.parent_lei
            )),
        },
        raw_snapshot: json!({
            "record_id": parent.record_id,
            "child": parent.child_lei,
            "parent": parent.parent_lei,
            "type": parent.relationship_type,
            "status": parent.status,
        })
        .to_string()
        .into_bytes(),
        retriever: EXTRACTOR.to_owned(),
        retriever_version: METHOD_VERSION.to_owned(),
        content_type: Some("application/vnd.api+json".to_owned()),
        locator: json!({ "record_id": parent.record_id }),
        structured_value: json!({
            "child_lei": parent.child_lei,
            "parent_lei": parent.parent_lei,
            "relationship_type": parent.relationship_type,
            "status": parent.status,
            "corroboration_level": parent.corroboration,
        }),
        extractor: EXTRACTOR.to_owned(),
        extractor_version: METHOD_VERSION.to_owned(),
        reviewed_by: Some(ASSERTED_BY.to_owned()),
        subject_entity_id: child_entity.to_owned(),
        predicate: "directly_owns".to_owned(),
        object: StatementObject::Entity(parent_entity.to_owned()),
        qualifiers: json!({ "direct": true, "interest": "accounting_consolidation" }),
        asserted_by: ASSERTED_BY.to_owned(),
        evidence_class: "registry_filing".to_owned(),
        method_version: METHOD_VERSION.to_owned(),
    }
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

#[derive(Default)]
struct Tally {
    checked: u64,
    accepted: u64,
    inactive: u64,
    exceptions: u64,
    none_on_file: u64,
    refused: u64,
}

/// The parent's entity: an existing one that already carries the LEI, else a new one named from
/// GLEIF. Parents are new entities with an LEI, so the next run asks about them in turn.
async fn parent_entity(
    database: &Database,
    http: &Client,
    parent_lei: &str,
) -> Result<String, JobError> {
    let name = legal_name(http, parent_lei)
        .await?
        .unwrap_or_else(|| parent_lei.to_owned());
    database
        .resolve_external_entity("lei", parent_lei, "legal_entity", &name)
        .await
        .map_err(retryable)
}

async fn record_parent(
    database: &Database,
    http: &Client,
    entity_id: &str,
    parent: &Parent,
    tally: &mut Tally,
) -> Result<&'static str, JobError> {
    if parent.status != "ACTIVE" {
        tally.inactive += 1;
        return Ok("inactive");
    }
    let owner = parent_entity(database, http, &parent.parent_lei).await?;
    let recorded = database
        .record_statement(&spine_statement(entity_id, &owner, parent))
        .await
        .map_err(retryable)?;
    match database
        .materialize_claim(&recorded.claim_id, ASSERTED_BY, false)
        .await
    {
        Ok(_) => {
            tally.accepted += 1;
            Ok("parent")
        }
        Err(thesis_db::MaterializeClaimError::EvidenceSpine(_)) => {
            tally.refused += 1;
            Ok("refused")
        }
        Err(thesis_db::MaterializeClaimError::Database(error)) => Err(retryable(error)),
    }
}

pub(crate) async fn gleif_run(database: Database, http: Client) -> Result<JobReport, JobError> {
    let pending = database
        .identifiers_to_check(SOURCE, "lei", FRESH_DAYS, LEIS_PER_RUN)
        .await
        .map_err(retryable)?;
    if pending.is_empty() {
        return Ok(JobReport::skipped("every known LEI was checked recently"));
    }
    let mut tally = Tally::default();
    for (entity_id, lei) in pending {
        let (outcome, detail) = match ask(&http, &lei).await? {
            Answer::Parent(parent) => (
                record_parent(&database, &http, &entity_id, &parent, &mut tally).await?,
                Some(parent.parent_lei),
            ),
            Answer::Exception(reason) => {
                tally.exceptions += 1;
                ("exception", Some(reason))
            }
            Answer::Nothing => {
                tally.none_on_file += 1;
                ("none", None)
            }
        };
        database
            .mark_checked(SOURCE, &lei, outcome, detail.as_deref())
            .await
            .map_err(retryable)?;
        tally.checked += 1;
    }
    Ok(JobReport::success(json!({
        "checked": tally.checked,
        "accepted_parents": tally.accepted,
        "inactive_relationships": tally.inactive,
        "reporting_exceptions": tally.exceptions,
        "none_on_file": tally.none_on_file,
        "refused": tally.refused,
    })))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{parse_exception, parse_parent, spine_statement};

    fn record() -> serde_json::Value {
        json!({ "data": { "id": "A|LEI|IS_DIRECTLY_CONSOLIDATED_BY|2|h|",
            "attributes": {
                "relationship": { "startNode": { "id": "A" }, "endNode": { "id": "B" },
                    "type": "IS_DIRECTLY_CONSOLIDATED_BY", "status": "ACTIVE" },
                "registration": { "corroborationLevel": "ENTITY_SUPPLIED_ONLY" } } } })
    }

    #[test]
    fn a_relationship_record_yields_the_child_parent_and_status() {
        let parent = parse_parent(&record()).expect("parent");
        assert_eq!(
            (
                parent.child_lei.as_str(),
                parent.parent_lei.as_str(),
                parent.status.as_str()
            ),
            ("A", "B", "ACTIVE")
        );
        assert_eq!(
            parent.corroboration.as_deref(),
            Some("ENTITY_SUPPLIED_ONLY")
        );
        assert_eq!(parse_parent(&json!({ "errors": [] })), None);
    }

    #[test]
    fn an_exception_reports_its_reason_and_is_not_a_parent() {
        let body = json!({ "data": { "attributes": { "reason": "NATURAL_PERSONS" } } });
        assert_eq!(parse_exception(&body).as_deref(), Some("NATURAL_PERSONS"));
        assert_eq!(parse_parent(&body), None);
    }

    #[test]
    fn the_statement_is_registry_evidence_reviewed_by_the_pipeline() {
        let parent = parse_parent(&record()).expect("parent");
        let statement = spine_statement("ent_a", "ent_b", &parent);
        assert_eq!(statement.evidence_class, "registry_filing");
        assert_eq!(statement.document.source_class, "registry_filing");
        assert_eq!(
            statement.reviewed_by.as_deref(),
            Some("evidence_ingest:gleif")
        );
        assert_eq!(statement.predicate, "directly_owns");
        assert!(statement
            .document
            .source_url
            .ends_with("/A/direct-parent-relationship"));
    }
}
