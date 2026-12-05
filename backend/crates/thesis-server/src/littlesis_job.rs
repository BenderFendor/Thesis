//! LittleSis bulk import (plan 05 sections 1 and 4): link LittleSis entities to known entities by
//! an exact website host, SEC CIK or IRS EIN, then record who owns, consolidates or donated to
//! them. LittleSis is crowd-sourced (CC BY-SA 4.0), so every claim is a `third_party_assessment`
//! candidate for review: none is materialized, and no entity is ever matched by name.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use flate2::read::GzDecoder;
use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, SpineDocument, SpineStatement, StatementObject};
use thesis_ingest::littlesis::{
    claim_edge, for_each_entity, for_each_relationship, ClaimEdge, Entity, Relationship,
    BULK_BASE_URL, ENTITIES_FILE, LICENSE, RELATIONSHIPS_FILE,
};
use tokio::io::AsyncWriteExt;

use crate::jobs::{JobError, JobReport, JobSpec};

/// Each run re-reads the bulk files only when they, or the set of known identifiers, changed.
pub(crate) const LITTLESIS_JOB: JobSpec = JobSpec {
    name: "littlesis_import",
    start_delay: Duration::from_secs(540),
    every: Duration::from_secs(21_600),
    timeout: Duration::from_secs(3_600),
    backoff_initial: Duration::from_secs(600),
    backoff_max: Duration::from_secs(21_600),
};

const SOURCE: &str = "littlesis";
const METHOD_VERSION: &str = "littlesis/1.0";
const EXTRACTOR: &str = "evidence_ingest.littlesis";
const ASSERTED_BY: &str = "evidence_ingest:littlesis";
/// Identifier schemes a LittleSis entity can be linked through.
const BRIDGE_SCHEMES: [&str; 3] = ["domain", "cik", "ein"];
/// Owner levels followed upward from a linked entity.
const MAX_OWNERSHIP_DEPTH: usize = 6;

/// The bundled copy in the repository, then a downloaded copy in the data directory.
fn bulk_dirs() -> [PathBuf; 2] {
    [
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/littlesis"),
        crate::embedder::data_dir().join("littlesis"),
    ]
}

fn has_bulk(dir: &Path) -> bool {
    [ENTITIES_FILE, RELATIONSHIPS_FILE]
        .iter()
        .all(|file| dir.join(file).is_file())
}

fn failed(message: impl ToString) -> JobError {
    JobError {
        message: message.to_string(),
        retryable: true,
    }
}

async fn download(http: &Client, file: &str, dir: &Path) -> Result<(), JobError> {
    let mut response = http
        .get(format!("{BULK_BASE_URL}/{file}"))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(failed)?;
    tokio::fs::create_dir_all(dir).await.map_err(failed)?;
    let partial = dir.join(format!("{file}.part"));
    let mut out = tokio::fs::File::create(&partial).await.map_err(failed)?;
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        out.write_all(&chunk).await.map_err(failed)?;
    }
    out.flush().await.map_err(failed)?;
    tokio::fs::rename(&partial, dir.join(file))
        .await
        .map_err(failed)
}

/// A directory holding both bulk files, downloading them when allowed and absent.
async fn bulk_dir(http: Option<&Client>) -> Result<Option<PathBuf>, JobError> {
    let [bundled, downloaded] = bulk_dirs();
    if let Some(dir) = [&bundled, &downloaded]
        .into_iter()
        .find(|dir| has_bulk(dir))
    {
        return Ok(Some(dir.clone()));
    }
    let Some(http) = http else {
        return Ok(None);
    };
    for file in [ENTITIES_FILE, RELATIONSHIPS_FILE] {
        if !downloaded.join(file).is_file() {
            download(http, file, &downloaded).await?;
        }
    }
    Ok(Some(downloaded))
}

fn modified(path: &Path) -> Result<SystemTime, JobError> {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .map_err(failed)
}

/// Known identifiers, keyed by `(scheme, value)`.
type BridgeIndex = HashMap<(String, String), String>;

/// The one known entity a LittleSis entity's identifiers point to. Identifiers that point to two
/// different entities link neither.
fn bridge_target(entity: &Entity, index: &BridgeIndex) -> Option<String> {
    let targets: HashSet<&String> = [
        ("domain", &entity.website_host),
        ("cik", &entity.sec_cik),
        ("ein", &entity.ein),
    ]
    .into_iter()
    .filter_map(|(scheme, value)| index.get(&(scheme.to_owned(), value.clone()?)))
    .collect();
    let mut targets = targets.into_iter();
    match (targets.next(), targets.next()) {
        (Some(target), None) => Some(target.clone()),
        _ => None,
    }
}

/// Links that name a known entity through exactly one LittleSis entity. When two LittleSis
/// entities share an identifier (a company and its foundation on one website), neither is linked.
fn unambiguous_links(candidates: Vec<(i64, String)>) -> HashMap<i64, String> {
    let mut per_entity = HashMap::<&str, usize>::new();
    for (_, entity) in &candidates {
        *per_entity.entry(entity.as_str()).or_default() += 1;
    }
    let unique: HashSet<String> = per_entity
        .into_iter()
        .filter(|(_, count)| *count == 1)
        .map(|(entity, _)| entity.to_owned())
        .collect();
    candidates
        .into_iter()
        .filter(|(_, entity)| unique.contains(entity))
        .collect()
}

/// Ownership edges reachable upward from the linked entities, nearest first.
fn owner_chains(linked: &HashSet<i64>, ownership: &[(Relationship, ClaimEdge)]) -> Vec<usize> {
    let mut by_subject = HashMap::<i64, Vec<usize>>::new();
    for (position, (_, edge)) in ownership.iter().enumerate() {
        by_subject.entry(edge.subject).or_default().push(position);
    }
    let mut reached = linked.clone();
    let mut frontier: Vec<i64> = linked.iter().copied().collect();
    let mut selected = Vec::new();
    for _ in 0..MAX_OWNERSHIP_DEPTH {
        let mut next = Vec::new();
        for subject in frontier {
            for &position in by_subject.get(&subject).into_iter().flatten() {
                selected.push(position);
                let owner = ownership[position].1.object;
                if reached.insert(owner) {
                    next.push(owner);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    selected
}

/// What one pass over the bulk files found.
struct Bulk {
    entities_read: u64,
    relationships_read: u64,
    /// LittleSis entity id to the known entity it identifies.
    links: HashMap<i64, String>,
    /// LittleSis entity id to its name and whether it is a person.
    names: HashMap<i64, (String, bool)>,
    edges: Vec<(Relationship, ClaimEdge)>,
}

/// Stream both files once each. Blocking: run off the async runtime.
fn read_bulk(dir: &Path, index: &BridgeIndex) -> Result<Bulk, String> {
    let open = |file: &str| {
        std::fs::File::open(dir.join(file))
            .map(GzDecoder::new)
            .map_err(|error| format!("{file}: {error}"))
    };
    let mut names = HashMap::new();
    let mut candidates = Vec::new();
    let entities_read = for_each_entity(open(ENTITIES_FILE)?, |entity| {
        if let Some(target) = bridge_target(&entity, index) {
            candidates.push((entity.id, target));
        }
        names.insert(entity.id, (entity.name, entity.person));
    })?;
    let links = unambiguous_links(candidates);
    let mut ownership = Vec::new();
    let mut edges = Vec::new();
    let relationships_read = for_each_relationship(open(RELATIONSHIPS_FILE)?, |relationship| {
        let Some(edge) = claim_edge(&relationship) else {
            return;
        };
        if edge.predicate == "directly_owns" {
            ownership.push((relationship, edge));
        } else if links.contains_key(&edge.subject) {
            edges.push((relationship, edge));
        }
    })?;
    let linked: HashSet<i64> = links.keys().copied().collect();
    for position in owner_chains(&linked, &ownership) {
        edges.push(ownership[position].clone());
    }
    Ok(Bulk {
        entities_read,
        relationships_read,
        links,
        names,
        edges,
    })
}

fn spine_statement(
    relationship: &Relationship,
    edge: &ClaimEdge,
    subject: &str,
    object: &str,
) -> SpineStatement {
    let title = relationship
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("relationship");
    SpineStatement {
        document: SpineDocument {
            id: format!("doc_littlesis_rel_{}", relationship.id),
            source_url: format!("https://littlesis.org/relationships/{}", relationship.id),
            document_type: "littlesis_relationship".to_owned(),
            source_class: "third_party_assessment".to_owned(),
            title: Some(format!(
                "LittleSis relationship {}: {title} ({LICENSE})",
                relationship.id
            )),
        },
        raw_snapshot: serde_json::to_vec(relationship).unwrap_or_default(),
        retriever: EXTRACTOR.to_owned(),
        retriever_version: METHOD_VERSION.to_owned(),
        content_type: Some("application/json".to_owned()),
        locator: json!({
            "dataset": format!("{BULK_BASE_URL}/{RELATIONSHIPS_FILE}"),
            "relationship_id": relationship.id,
        }),
        structured_value: json!({
            "category_id": relationship.category_id,
            "entity1_id": relationship.entity1_id,
            "entity2_id": relationship.entity2_id,
            "description1": relationship.description1,
            "description2": relationship.description2,
            "license": LICENSE,
            "label": "reported",
        }),
        extractor: EXTRACTOR.to_owned(),
        extractor_version: METHOD_VERSION.to_owned(),
        reviewed_by: None,
        subject_entity_id: subject.to_owned(),
        predicate: edge.predicate.to_owned(),
        object: StatementObject::Entity(object.to_owned()),
        qualifiers: edge.qualifiers.clone(),
        asserted_by: ASSERTED_BY.to_owned(),
        evidence_class: "third_party_assessment".to_owned(),
        method_version: METHOD_VERSION.to_owned(),
    }
}

/// Resolves LittleSis ids to spine entities, creating counterparts once.
struct Resolver<'a> {
    database: &'a Database,
    names: &'a HashMap<i64, (String, bool)>,
    resolved: HashMap<i64, String>,
}

impl Resolver<'_> {
    async fn entity(&mut self, id: i64) -> Result<Option<String>, JobError> {
        if let Some(entity) = self.resolved.get(&id) {
            return Ok(Some(entity.clone()));
        }
        let Some((name, person)) = self.names.get(&id) else {
            return Ok(None);
        };
        let kind = if *person { "person" } else { "legal_entity" };
        let entity = self
            .database
            .resolve_external_entity("littlesis_id", &id.to_string(), kind, name)
            .await
            .map_err(failed)?;
        self.resolved.insert(id, entity.clone());
        Ok(Some(entity))
    }
}

async fn write_bulk(
    database: &Database,
    bulk: &Bulk,
    retrieved_at: chrono::NaiveDateTime,
) -> Result<Value, JobError> {
    for (id, entity) in &bulk.links {
        database
            .attach_external_id(entity, "littlesis_id", &id.to_string())
            .await
            .map_err(failed)?;
    }
    let mut resolver = Resolver {
        database,
        names: &bulk.names,
        resolved: HashMap::new(),
    };
    let (mut recorded, mut created, mut unnamed) = (0_u64, 0_u64, 0_u64);
    for (relationship, edge) in &bulk.edges {
        let (Some(subject), Some(object)) = (
            resolver.entity(edge.subject).await?,
            resolver.entity(edge.object).await?,
        ) else {
            unnamed += 1;
            continue;
        };
        let outcome = database
            .record_statement_at(
                &spine_statement(relationship, edge, &subject, &object),
                retrieved_at,
                None,
            )
            .await
            .map_err(failed)?;
        recorded += 1;
        created += u64::from(outcome.claim_created);
    }
    Ok(json!({
        "entities_read": bulk.entities_read,
        "relationships_read": bulk.relationships_read,
        "linked_entities": bulk.links.len(),
        "candidate_claims": recorded,
        "new_candidate_claims": created,
        "skipped_unnamed_endpoints": unnamed,
    }))
}

/// `http` is `None` when ingestion is off: bundled or earlier downloaded files are still read.
pub(crate) async fn littlesis_run(
    database: Database,
    http: Option<Client>,
) -> Result<JobReport, JobError> {
    let Some(dir) = bulk_dir(http.as_ref()).await? else {
        return Ok(JobReport::skipped(
            "LittleSis bulk files are absent and ingestion is off",
        ));
    };
    let index: BridgeIndex = database
        .external_ids_in_schemes(&BRIDGE_SCHEMES)
        .await
        .map_err(failed)?
        .into_iter()
        .map(|(scheme, value, entity)| ((scheme, value), entity))
        .collect();
    let entities_at = modified(&dir.join(ENTITIES_FILE))?;
    let relationships_at = modified(&dir.join(RELATIONSHIPS_FILE))?;
    let key = thesis_db::stable_hash(&[
        json!(METHOD_VERSION),
        json!(format!("{entities_at:?}|{relationships_at:?}")),
        json!(index.len()),
    ])[..32]
        .to_owned();
    if database
        .source_checked(SOURCE, &key)
        .await
        .map_err(failed)?
    {
        return Ok(JobReport::skipped(
            "the bulk files and known identifiers are unchanged since the last import",
        ));
    }
    let bulk = tokio::task::spawn_blocking(move || read_bulk(&dir, &index))
        .await
        .map_err(failed)?
        .map_err(|message| JobError {
            message,
            retryable: false,
        })?;
    let retrieved_at = chrono::DateTime::<chrono::Utc>::from(relationships_at).naive_utc();
    let counts = write_bulk(&database, &bulk, retrieved_at).await?;
    database
        .mark_checked(SOURCE, &key, "imported", Some(&counts.to_string()))
        .await
        .map_err(failed)?;
    Ok(JobReport::success(counts))
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use serde_json::json;
    use thesis_ingest::littlesis::{claim_edge, Entity, Relationship};

    use super::{bridge_target, owner_chains, spine_statement, unambiguous_links, BridgeIndex};

    fn entity(host: Option<&str>, cik: Option<&str>) -> Entity {
        Entity {
            id: 1,
            name: "Example".to_owned(),
            person: false,
            website_host: host.map(str::to_owned),
            sec_cik: cik.map(str::to_owned),
            ein: None,
        }
    }

    fn index() -> BridgeIndex {
        [
            (("domain", "example.org"), "ent_outlet"),
            (("cik", "42"), "ent_outlet"),
            (("cik", "7"), "ent_other"),
        ]
        .into_iter()
        .map(|((scheme, value), entity)| ((scheme.to_owned(), value.to_owned()), entity.to_owned()))
        .collect()
    }

    #[test]
    fn identifiers_link_only_when_they_agree_on_one_entity() {
        let index = index();
        let target = |host, cik| bridge_target(&entity(host, cik), &index);
        assert_eq!(
            target(Some("example.org"), None).as_deref(),
            Some("ent_outlet")
        );
        assert_eq!(
            target(Some("example.org"), Some("42")).as_deref(),
            Some("ent_outlet")
        );
        assert_eq!(
            target(Some("example.org"), Some("7")),
            None,
            "conflicting identifiers"
        );
        assert_eq!(target(Some("other.org"), None), None);
        let links = unambiguous_links(vec![
            (1, "ent_a".to_owned()),
            (2, "ent_b".to_owned()),
            (3, "ent_b".to_owned()),
        ]);
        assert_eq!(links, HashMap::from([(1, "ent_a".to_owned())]));
    }

    fn ownership(
        id: i64,
        owner: i64,
        owned: i64,
    ) -> (Relationship, thesis_ingest::littlesis::ClaimEdge) {
        let relationship: Relationship = serde_json::from_value(json!({
            "id": id, "entity1_id": owner, "entity2_id": owned, "category_id": 10,
            "description": "owner", "description1": null, "description2": null,
            "amount": null, "currency": null, "start_date": null, "end_date": null,
            "is_current": true,
        }))
        .expect("relationship");
        let edge = claim_edge(&relationship).expect("ownership edge");
        (relationship, edge)
    }

    #[test]
    fn owners_are_followed_upward_from_linked_entities_only() {
        let edges = vec![
            ownership(1, 20, 10),
            ownership(2, 30, 20),
            ownership(3, 10, 30),
            ownership(4, 99, 98),
        ];
        let selected = owner_chains(&HashSet::from([10]), &edges);
        assert_eq!(
            selected,
            vec![0, 1, 2],
            "a cycle ends the walk; unrelated owners stay out"
        );
    }

    #[test]
    fn statements_are_unreviewed_candidates_that_carry_the_licence() {
        let (relationship, edge) = ownership(5, 2, 1);
        let statement = spine_statement(&relationship, &edge, "ent_owned", "ent_owner");
        assert_eq!(statement.reviewed_by, None);
        assert_eq!(statement.evidence_class, "third_party_assessment");
        assert_eq!(statement.document.source_class, "third_party_assessment");
        assert_eq!(statement.structured_value["license"], "CC BY-SA 4.0");
        assert_eq!(statement.structured_value["label"], "reported");
        assert_eq!(statement.subject_entity_id, "ent_owned");
        assert!(statement
            .document
            .title
            .as_deref()
            .is_some_and(|title| title.contains("CC BY-SA 4.0")));
    }

    #[tokio::test]
    #[ignore = "reads the bundled 190 MB LittleSis files"]
    async fn bundled_files_link_an_outlet_and_record_only_candidates() {
        let path = std::env::temp_dir().join(format!("littlesis-{}.sqlite", std::process::id()));
        let pool = thesis_db::sqlx::SqlitePool::connect_with(
            thesis_db::sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .expect("connect");
        let database = thesis_db::Database::from_pool(pool.clone());
        database.migrate().await.expect("migrate");
        let npr = database
            .resolve_external_entity("domain", "npr.org", "publication", "NPR")
            .await
            .expect("outlet");
        let Ok(report) = super::littlesis_run(database.clone(), None).await else {
            panic!("import failed");
        };
        assert!(
            report.counts["linked_entities"].as_u64() >= Some(1),
            "{}",
            report.counts
        );
        let (funders, accepted): (i64, i64) = thesis_db::sqlx::query_as(
            "SELECT count(*) FILTER (WHERE subject_entity_id = $1 AND predicate = 'funded_by' \
                 AND status = 'candidate'), \
                 count(*) FILTER (WHERE status = 'accepted') \
             FROM evidence_claims WHERE asserted_by = 'evidence_ingest:littlesis'",
        )
        .bind(&npr)
        .fetch_one(&pool)
        .await
        .expect("claims");
        assert!(
            funders > 0,
            "NPR donors become candidates: {}",
            report.counts
        );
        assert_eq!(
            accepted, 0,
            "LittleSis claims are never accepted automatically"
        );
        assert!(
            database
                .funder_disclosure_for_entity(&npr)
                .await
                .expect("funders")
                .is_empty(),
            "crowd-sourced donors stay out of the funder disclosure"
        );
        let Ok(again) = super::littlesis_run(database, None).await else {
            panic!("second run failed");
        };
        assert_eq!(again.status, thesis_db::JobRunStatus::Skipped);
        pool.close().await;
        std::fs::remove_file(&path).expect("remove the test database");
    }
}
