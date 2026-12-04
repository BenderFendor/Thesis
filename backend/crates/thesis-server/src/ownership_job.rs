//! Wikidata ownership walk (plan 05 section 4.2): from each outlet's Wikidata item, read the
//! owner (P127), parent organisation (P749) and founder (P112) statements, write each through
//! the evidence spine, and let the acceptance policy decide. Owners are read too, upward through
//! their own owners and outward through "owner of" (P1830), so a person's or a company's other
//! holdings appear without starting from each outlet. A statement that
//! carries a reference is attributable third-party evidence and is submitted for acceptance; one
//! without stays a candidate, visible but not a fact. Chief executive (P169) is not read: a chief
//! executive runs an outlet but does not own or control it, and ownership readers treat
//! `controls` as control.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{
    stable_hash, Database, MaterializeClaimError, SpineDocument, SpineStatement, StatementObject,
};

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::wikidata_api::{self, Failure, MAX_RETRY_WAIT};

pub(crate) const OWNERSHIP_WALK_JOB: JobSpec = JobSpec {
    name: "wikidata_ownership_walk",
    start_delay: Duration::from_secs(240),
    every: Duration::from_secs(600),
    timeout: Duration::from_secs(1_500),
    backoff_initial: Duration::from_secs(300),
    backoff_max: Duration::from_secs(7_200),
};

const METHOD_VERSION: &str = "evidence_ingest/1.0";
const EXTRACTOR: &str = "evidence_ingest.wikidata";
const ASSERTED_BY: &str = "evidence_ingest:wikidata";
/// Items read per run (two requests each), so a run stays within its time limit.
const ITEMS_PER_RUN: usize = 40;
/// Generations above an outlet that are followed.
const MAX_DEPTH: usize = 3;
/// An item is read again after this many days.
const FRESH_DAYS: i32 = 7;
/// Properties read, with the predicate they become, the kind of entity the object is, and whether
/// the statement runs the other way. The spine subject "is directly owned by" its object for every
/// ownership source, so an item's owner (P127) is the object, while for "owner of" (P1830) the
/// owned item is the subject and the item read is the object.
const PROPERTIES: [(&str, &str, &str, bool); 4] = [
    ("P127", "directly_owns", "legal_entity", false),
    ("P749", "directly_owns", "legal_entity", false),
    ("P112", "founded_by", "person", false),
    ("P1830", "directly_owns", "legal_entity", true),
];

#[derive(Clone, Debug, PartialEq)]
struct Statement {
    property: &'static str,
    predicate: &'static str,
    object_kind: &'static str,
    /// The object owns nothing here: it is the item owned by the item read (P1830).
    inverse: bool,
    statement_id: String,
    object_qid: String,
    referenced: bool,
    proportion_pct: Option<f64>,
    raw: Value,
}

/// A statement's `P1107` (proportion) qualifier as a percentage.
fn proportion_pct(statement: &Value) -> Option<f64> {
    statement["qualifiers"]["P1107"]
        .as_array()?
        .iter()
        .find_map(|snak| {
            let amount = snak["datavalue"]["value"]["amount"].as_str()?;
            amount
                .trim_start_matches('+')
                .parse::<f64>()
                .ok()
                .map(|share| share * 100.0)
        })
}

/// First value of `property` that `normalize` accepts.
fn identifier(
    claims: &Value,
    property: &str,
    normalize: fn(&str) -> Option<String>,
) -> Option<String> {
    claims[property]
        .as_array()?
        .iter()
        .find_map(|statement| normalize(statement["mainsnak"]["datavalue"]["value"].as_str()?))
}

/// A Legal Entity Identifier: 20 letters and digits.
fn normalize_lei(raw: &str) -> Option<String> {
    let lei = raw.trim().to_ascii_uppercase();
    (lei.len() == 20 && lei.chars().all(|c| c.is_ascii_alphanumeric())).then_some(lei)
}

/// An SEC Central Index Key: digits, kept without leading zeros.
fn normalize_cik(raw: &str) -> Option<String> {
    let digits = raw.trim().trim_start_matches('0');
    (!digits.is_empty() && digits.len() <= 10 && digits.chars().all(|c| c.is_ascii_digit()))
        .then(|| digits.to_owned())
}

/// An IRS Employer Identification Number: nine digits, written with or without the hyphen.
fn normalize_ein(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(|c| *c != '-').collect();
    (digits.len() == 9 && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits)
}

/// Identifier bridges an item carries: `(scheme, value)`.
fn bridge_identifiers(claims: &Value) -> Vec<(&'static str, String)> {
    [
        ("lei", identifier(claims, "P1278", normalize_lei)),
        ("cik", identifier(claims, "P5531", normalize_cik)),
        ("ein", identifier(claims, "P1297", normalize_ein)),
    ]
    .into_iter()
    .filter_map(|(scheme, value)| Some((scheme, value?)))
    .collect()
}

/// The ownership, founder and executive statements of one Wikidata item's `claims` object.
fn parse_statements(claims: &Value) -> Vec<Statement> {
    PROPERTIES
        .iter()
        .flat_map(|(property, predicate, object_kind, inverse)| {
            claims[*property]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |statement| {
                    let object_qid = statement["mainsnak"]["datavalue"]["value"]["id"]
                        .as_str()?
                        .to_owned();
                    let statement_id = statement["id"].as_str().map_or_else(
                        || stable_hash(&[json!(property), statement.clone()])[..16].to_owned(),
                        str::to_owned,
                    );
                    Some(Statement {
                        property,
                        predicate,
                        object_kind,
                        inverse: *inverse,
                        statement_id,
                        object_qid,
                        referenced: statement["references"]
                            .as_array()
                            .is_some_and(|refs| !refs.is_empty()),
                        proportion_pct: proportion_pct(statement),
                        raw: statement.clone(),
                    })
                })
        })
        .collect()
}

/// The spine statement for one Wikidata statement. A cited one is marked reviewed by the pipeline
/// (the tier that stands in for a reviewer); an uncited one is left unevaluated.
fn spine_statement(
    subject_entity_id: &str,
    object_entity_id: &str,
    subject_qid: &str,
    object_label: &str,
    statement: &Statement,
) -> SpineStatement {
    let class = if statement.referenced {
        "wikidata_referenced_statement"
    } else {
        "third_party_assessment"
    };
    let mut qualifiers = json!({});
    if statement.predicate == "directly_owns" {
        qualifiers = json!({ "direct": true, "interest": "economic" });
        if let Some(pct) = statement.proportion_pct {
            qualifiers["pct"] = json!(pct);
        }
    }
    let document_id = format!(
        "doc_wikidata_{}",
        &stable_hash(&[
            json!(subject_qid),
            json!(statement.property),
            json!(statement.statement_id)
        ])[..40]
    );
    SpineStatement {
        document: SpineDocument {
            id: document_id,
            source_url: format!("https://www.wikidata.org/wiki/{subject_qid}#{}", statement.statement_id),
            document_type: "wikidata_statement".to_owned(),
            source_class: class.to_owned(),
            title: Some(format!(
                "Wikidata item {subject_qid}, property {}, statement {}",
                statement.property, statement.statement_id
            )),
        },
        raw_snapshot: json!({ "qid": subject_qid, "property": statement.property, "statement": statement.raw })
            .to_string()
            .into_bytes(),
        retriever: EXTRACTOR.to_owned(),
        retriever_version: METHOD_VERSION.to_owned(),
        content_type: Some("application/json".to_owned()),
        locator: json!({ "property": statement.property, "statement_id": statement.statement_id }),
        structured_value: json!({
            "property": statement.property,
            "subject_qid": subject_qid,
            "object_qid": statement.object_qid,
            "object_label": object_label,
            "referenced": statement.referenced,
            "proportion_pct": statement.proportion_pct,
            "inverse": statement.inverse,
        }),
        extractor: EXTRACTOR.to_owned(),
        extractor_version: METHOD_VERSION.to_owned(),
        reviewed_by: statement.referenced.then(|| ASSERTED_BY.to_owned()),
        subject_entity_id: subject_entity_id.to_owned(),
        predicate: statement.predicate.to_owned(),
        object: StatementObject::Entity(object_entity_id.to_owned()),
        qualifiers,
        asserted_by: ASSERTED_BY.to_owned(),
        evidence_class: class.to_owned(),
        method_version: METHOD_VERSION.to_owned(),
    }
}

#[derive(Default)]
struct Tally {
    items_read: u64,
    statements: u64,
    accepted: u64,
    candidates: u64,
    refused_reasons: BTreeMap<String, u64>,
    limited: bool,
    failed: u64,
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

/// What one item read gives: its claims, and for every item involved (itself and the objects of its
/// statements) a label and the classes ("instance of") Wikidata lists.
struct ItemData {
    claims: Value,
    labels: BTreeMap<String, String>,
    classes: BTreeMap<String, Vec<String>>,
}

/// An item's English label, or its language-neutral (`mul`) label, where Wikidata now keeps
/// most names that are the same in every language.
fn english_label(entity: &Value) -> Option<&str> {
    ["en", "mul"]
        .into_iter()
        .find_map(|language| entity["labels"][language]["value"].as_str())
}

/// The spine kind of a statement's object: a human (`P31` = `Q5`) is a person whatever the
/// property, so an individual owner is not recorded as a company.
fn object_kind(statement: &Statement, classes: Option<&Vec<String>>) -> &'static str {
    if classes.is_some_and(|classes| classes.iter().any(|class| class == "Q5")) {
        "person"
    } else {
        statement.object_kind
    }
}

/// The item ids named by a claims object's "instance of" (P31) statements.
fn instance_of(claims: &Value) -> Vec<String> {
    claims["P31"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|statement| statement["mainsnak"]["datavalue"]["value"]["id"].as_str())
        .map(str::to_owned)
        .collect()
}

/// Fetch one item's claims and the labels and classes of the objects they name.
async fn fetch_item(http: &Client, qid: &str) -> Result<ItemData, Failure> {
    let item = wikidata_api::get(
        http,
        &[
            ("action", "wbgetentities"),
            ("ids", qid),
            ("props", "claims"),
            ("languages", "en|mul"),
        ],
    )
    .await?;
    let claims = item["entities"][qid]["claims"].clone();
    let mut classes = BTreeMap::from([(qid.to_owned(), instance_of(&claims))]);
    let objects: BTreeSet<String> = parse_statements(&claims)
        .into_iter()
        .map(|s| s.object_qid)
        .collect();
    let mut labels = BTreeMap::new();
    if !objects.is_empty() {
        let ids = objects.into_iter().collect::<Vec<_>>().join("|");
        let named = wikidata_api::get(
            http,
            &[
                ("action", "wbgetentities"),
                ("ids", &ids),
                ("props", "labels|claims"),
                ("languages", "en|mul"),
            ],
        )
        .await?;
        for (id, entity) in named["entities"].as_object().into_iter().flatten() {
            if let Some(label) = english_label(entity) {
                labels.insert(id.clone(), label.to_owned());
            }
            classes.insert(id.clone(), instance_of(&entity["claims"]));
        }
    }
    Ok(ItemData {
        claims,
        labels,
        classes,
    })
}

/// Fetch an item, waiting out one rate limit. `None` means the item could not be read this run;
/// the tally says whether that was a rate limit or another failure.
async fn fetch_with_retry(http: &Client, qid: &str, tally: &mut Tally) -> Option<ItemData> {
    match fetch_item(http, qid).await {
        Ok(found) => Some(found),
        Err(Failure::RateLimited(wait)) => {
            tokio::time::sleep(wait.min(MAX_RETRY_WAIT)).await;
            let retried = fetch_item(http, qid).await.ok();
            tally.limited |= retried.is_none();
            retried
        }
        Err(Failure::Other(_)) => {
            tally.failed += 1;
            None
        }
    }
}

/// Submit a cited statement's claim to the acceptance policy; `true` when it was accepted.
async fn submit_for_acceptance(
    database: &Database,
    claim_id: &str,
    tally: &mut Tally,
) -> Result<bool, JobError> {
    match database
        .materialize_claim(claim_id, ASSERTED_BY, false)
        .await
    {
        Ok(_) => {
            tally.accepted += 1;
            Ok(true)
        }
        Err(MaterializeClaimError::EvidenceSpine(reason)) => {
            tally.candidates += 1;
            *tally
                .refused_reasons
                .entry(reason.chars().take(90).collect())
                .or_default() += 1;
            Ok(false)
        }
        Err(MaterializeClaimError::Database(error)) => Err(retryable(error)),
    }
}

/// Record one statement of `qid` about `entity_id`. Returns the object entity and
/// whether the statement was accepted.
async fn record_one(
    database: &Database,
    entity_id: &str,
    qid: &str,
    data: &ItemData,
    statement: &Statement,
    tally: &mut Tally,
) -> Result<(String, bool), JobError> {
    let label = data
        .labels
        .get(&statement.object_qid)
        .cloned()
        .unwrap_or_else(|| statement.object_qid.clone());
    let kind = object_kind(statement, data.classes.get(&statement.object_qid));
    let object_entity = database
        .resolve_external_entity("wikidata_qid", &statement.object_qid, kind, &label)
        .await
        .map_err(retryable)?;
    if label != statement.object_qid {
        database
            .replace_placeholder_name(&object_entity, &statement.object_qid, &label)
            .await
            .map_err(retryable)?;
    }
    if let Some(classes) = data.classes.get(&statement.object_qid) {
        database
            .add_entity_classes(&object_entity, classes)
            .await
            .map_err(retryable)?;
    }
    let (subject, object) = if statement.inverse {
        (object_entity.as_str(), entity_id)
    } else {
        (entity_id, object_entity.as_str())
    };
    let recorded = database
        .record_statement(&spine_statement(subject, object, qid, &label, statement))
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    let accepted = if statement.referenced {
        submit_for_acceptance(database, &recorded.claim_id, tally).await?
    } else {
        tally.candidates += 1;
        false
    };
    Ok((object_entity, accepted))
}

/// Whether the walk continues to a statement's object: only to owners (P127, P749), company or
/// person. A founder does not own the item, and an item owned through P1830 is below, not above.
fn continues_upward(statement: &Statement) -> bool {
    statement.predicate == "directly_owns" && !statement.inverse
}

/// Read one item, record its statements about `entity_id`, and return owner `(entity, qid)` pairs
/// to continue from.
async fn read_item(
    database: &Database,
    http: &Client,
    entity_id: &str,
    qid: &str,
    tally: &mut Tally,
) -> Result<Vec<(String, String)>, JobError> {
    let Some(data) = fetch_with_retry(http, qid, tally).await else {
        return Ok(Vec::new());
    };
    if let Some(classes) = data.classes.get(qid) {
        database
            .add_entity_classes(entity_id, classes)
            .await
            .map_err(retryable)?;
    }
    for (scheme, value) in bridge_identifiers(&data.claims) {
        database
            .attach_external_id(entity_id, scheme, &value)
            .await
            .map_err(retryable)?;
    }
    let (mut owners, mut accepted_here, mut seen_here) = (Vec::new(), 0, 0);
    for statement in parse_statements(&data.claims) {
        let (object_entity, accepted) =
            record_one(database, entity_id, qid, &data, &statement, tally).await?;
        seen_here += 1;
        accepted_here += i32::from(accepted);
        if continues_upward(&statement) {
            owners.push((object_entity, statement.object_qid.clone()));
        }
    }
    database
        .mark_qid_walked(qid, seen_here, accepted_here)
        .await
        .map_err(retryable)?;
    tally.items_read += 1;
    Ok(owners)
}

pub(crate) async fn ownership_walk_run(
    database: Database,
    http: Client,
) -> Result<JobReport, JobError> {
    let fresh: HashSet<String> = database
        .recently_walked_qids(FRESH_DAYS)
        .await
        .map_err(retryable)?
        .into_iter()
        .collect();
    let publications = database.publications_with_qid().await.map_err(retryable)?;
    let mut tally = Tally::default();
    let mut visited: HashSet<String> = HashSet::new();
    'outlets: for (entity_id, qid) in publications {
        let mut queue = VecDeque::from([(entity_id, qid, 0_usize)]);
        while let Some((entity, qid, depth)) = queue.pop_front() {
            if !visited.insert(qid.clone()) {
                continue;
            }
            let owners = if fresh.contains(&qid) {
                // Read on an earlier run: continue upward from the owners already on record.
                database
                    .recorded_owner_qids(&entity)
                    .await
                    .map_err(retryable)?
            } else {
                if tally.items_read as usize >= ITEMS_PER_RUN || tally.limited {
                    break 'outlets;
                }
                read_item(&database, &http, &entity, &qid, &mut tally).await?
            };
            if depth + 1 < MAX_DEPTH {
                queue.extend(
                    owners
                        .into_iter()
                        .map(|(owner, owner_qid)| (owner, owner_qid, depth + 1)),
                );
            }
        }
    }
    if tally.items_read == 0 && !tally.limited && tally.failed == 0 {
        return Ok(JobReport::skipped(
            "every item with a Wikidata id was read recently",
        ));
    }
    let mut report = JobReport::success(json!({
        "items_read": tally.items_read,
        "statements": tally.statements,
        "accepted": tally.accepted,
        "candidates": tally.candidates,
        "failed_fetches": tally.failed,
        "refusals": tally.refused_reasons,
    }));
    if tally.limited {
        report.status = thesis_db::JobRunStatus::Partial;
        report.detail =
            Some("Wikidata rate-limited the walk; the rest waits for the next run".to_owned());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{bridge_identifiers, parse_statements, proportion_pct, spine_statement};

    fn claims() -> serde_json::Value {
        json!({
            "P127": [
                { "id": "Q1$A", "mainsnak": { "datavalue": { "value": { "id": "Q10" } } },
                  "references": [{ "snaks": {} }],
                  "qualifiers": { "P1107": [{ "datavalue": { "value": { "amount": "+0.51" } } }] } },
                { "id": "Q1$B", "mainsnak": { "datavalue": { "value": { "id": "Q11" } } } },
                { "id": "Q1$C", "mainsnak": { "snaktype": "somevalue" } }
            ],
            "P112": [{ "id": "Q1$D", "mainsnak": { "datavalue": { "value": { "id": "Q20" } } }, "references": [] }],
            "P169": [{ "id": "Q1$F", "mainsnak": { "datavalue": { "value": { "id": "Q21" } } }, "references": [{ "snaks": {} }] }],
            "P31": [{ "id": "Q1$E", "mainsnak": { "datavalue": { "value": { "id": "Q5" } } } }],
            "P1830": [{ "id": "Q1$G", "mainsnak": { "datavalue": { "value": { "id": "Q30" } } }, "references": [{ "snaks": {} }] }]
        })
    }

    #[test]
    fn only_ownership_and_founder_statements_with_an_item_are_read() {
        let statements = parse_statements(&claims());
        let ids: Vec<_> = statements.iter().map(|s| s.statement_id.as_str()).collect();
        assert_eq!(
            ids,
            ["Q1$A", "Q1$B", "Q1$D", "Q1$G"],
            "an unknown-value snak, a chief executive and unrelated properties are skipped"
        );
        assert!(statements[0].referenced && !statements[1].referenced);
        assert!(
            !statements[2].referenced,
            "an empty reference list is not a citation"
        );
        assert_eq!(
            (statements[2].predicate, statements[2].object_kind),
            ("founded_by", "person")
        );
        assert!((statements[0].proportion_pct.expect("share") - 51.0).abs() < 1e-9);
        assert_eq!(proportion_pct(&json!({})), None);
        assert!(statements[3].inverse && !statements[0].inverse);
    }

    #[test]
    fn the_walk_continues_only_to_owners() {
        let statements = parse_statements(&claims());
        let continues: Vec<bool> = statements.iter().map(super::continues_upward).collect();
        assert_eq!(
            continues,
            [true, true, false, false],
            "owners continue; a founder and an owned item (P1830) do not"
        );
    }

    #[test]
    fn a_human_owner_is_a_person_and_other_owners_keep_the_property_kind() {
        let statements = parse_statements(&claims());
        let human = vec!["Q5".to_owned()];
        let company = vec!["Q4830453".to_owned()];
        assert_eq!(super::object_kind(&statements[0], Some(&human)), "person");
        assert_eq!(
            super::object_kind(&statements[0], Some(&company)),
            "legal_entity"
        );
        assert_eq!(super::object_kind(&statements[0], None), "legal_entity");
    }

    #[test]
    fn labels_fall_back_to_the_language_neutral_name() {
        let neutral = json!({ "labels": { "mul": { "value": "ARD" } } });
        let both =
            json!({ "labels": { "en": { "value": "English" }, "mul": { "value": "Neutral" } } });
        assert_eq!(super::english_label(&neutral), Some("ARD"));
        assert_eq!(super::english_label(&both), Some("English"));
        assert_eq!(super::english_label(&json!({})), None);
    }

    #[test]
    fn instance_of_lists_the_class_items_and_ignores_unknown_values() {
        let claims = json!({ "P31": [
            { "mainsnak": { "datavalue": { "value": { "id": "Q1916382" } } } },
            { "mainsnak": { "snaktype": "somevalue" } } ] });
        assert_eq!(super::instance_of(&claims), ["Q1916382"]);
        assert!(super::instance_of(&json!({})).is_empty());
    }

    #[test]
    fn lei_and_cik_bridges_are_normalized_and_malformed_ones_ignored() {
        let claims = json!({
            "P1278": [{ "mainsnak": { "datavalue": { "value": "7260jqni6scf9fiv2392" } } }],
            "P5531": [{ "mainsnak": { "datavalue": { "value": "0001437107" } } }]
        });
        assert_eq!(
            bridge_identifiers(&claims),
            [
                ("lei", "7260JQNI6SCF9FIV2392".to_owned()),
                ("cik", "1437107".to_owned())
            ]
        );
        let bad = json!({
            "P1278": [{ "mainsnak": { "datavalue": { "value": "short" } } }],
            "P5531": [{ "mainsnak": { "datavalue": { "value": "12ab" } } }],
            "P1297": [{ "mainsnak": { "datavalue": { "value": "123" } } }]
        });
        assert!(bridge_identifiers(&bad).is_empty());
        assert!(bridge_identifiers(&json!({})).is_empty());
    }

    #[test]
    fn a_cited_statement_is_reviewed_and_an_uncited_one_is_not() {
        let statements = parse_statements(&claims());
        let cited = spine_statement("ent_a", "ent_b", "Q1", "Parent", &statements[0]);
        assert_eq!(cited.evidence_class, "wikidata_referenced_statement");
        assert_eq!(
            cited.reviewed_by.as_deref(),
            Some("evidence_ingest:wikidata")
        );
        assert_eq!(cited.qualifiers["pct"], 51.0);
        assert_eq!(cited.qualifiers["direct"], true);
        assert!(cited.document.id.starts_with("doc_wikidata_"));
        assert!(cited.document.source_url.ends_with("#Q1$A"));
        let uncited = spine_statement("ent_a", "ent_c", "Q1", "Other", &statements[1]);
        assert_eq!(uncited.evidence_class, "third_party_assessment");
        assert_eq!(uncited.reviewed_by, None);
        let founder = spine_statement("ent_a", "ent_d", "Q1", "Person", &statements[2]);
        assert_eq!(founder.qualifiers, json!({}));
    }
}
