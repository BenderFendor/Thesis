//! Publication entities job (plan 05 sections 4.2 and 4.3): one `publication` entity per catalog
//! outlet, with its catalog key, domain and Wikidata item as identifiers. This is what the
//! ownership walk attaches claims to. It never merges by name: an item that two outlets share
//! becomes a candidate resolution for review.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::{json, Value};
use thesis_db::{Database, OutletQidRow, PublicationWrite};
use thesis_search::entity_id::stable_source_id;

use crate::catalog::flattened_sources;
use crate::jobs::{JobError, JobReport, JobSpec};
use crate::qid_job::site_host;

pub(crate) const PUBLICATION_ENTITIES_JOB: JobSpec = JobSpec {
    name: "publication_entities",
    start_delay: Duration::from_secs(45),
    every: Duration::from_secs(600),
    timeout: Duration::from_secs(300),
    backoff_initial: Duration::from_secs(60),
    backoff_max: Duration::from_secs(1_800),
};

/// The outlet name with feed variants collapsed: the part before ` - `.
fn base_name(name: &str) -> &str {
    name.split(" - ").next().unwrap_or(name).trim()
}

/// Rows for the entity writer: one per base name (the first catalog entry in name order supplies
/// the domain). A Wikidata item is attached only when every usable lookup under that base name
/// agrees on one; disagreement means ambiguity, which is the review queue's to settle.
fn publication_rows(
    catalog: &BTreeMap<String, Value>,
    qids: &[OutletQidRow],
) -> Vec<PublicationWrite> {
    let mut found: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in qids {
        if let (Some(qid), "matched" | "catalog" | "reviewed") =
            (row.qid.as_deref(), row.state.as_str())
        {
            found
                .entry(base_name(&row.source_name))
                .or_default()
                .insert(qid);
        }
    }
    let mut rows: BTreeMap<&str, PublicationWrite> = BTreeMap::new();
    for (name, entry) in catalog {
        let base = base_name(name);
        rows.entry(base).or_insert_with(|| PublicationWrite {
            source_name: base.to_owned(),
            catalog_key: stable_source_id(base),
            domain: site_host(entry),
            qid: found
                .get(base)
                .filter(|items| items.len() == 1)
                .and_then(|items| items.iter().next())
                .map(|qid| (*qid).to_owned()),
        });
    }
    rows.into_values().collect()
}

pub(crate) async fn publication_entities_run(database: Database) -> Result<JobReport, JobError> {
    let retryable = |error: thesis_db::sqlx::Error| JobError {
        message: error.to_string(),
        retryable: true,
    };
    let qids = database.outlet_qid_rows().await.map_err(retryable)?;
    let rows = publication_rows(&flattened_sources(), &qids);
    let counts = database
        .sync_catalog_publications(&rows)
        .await
        .map_err(retryable)?;
    let (publications, with_qid) = database.publication_counts().await.map_err(retryable)?;
    if counts.entities_created == 0 && counts.identifiers_added == 0 && counts.qid_collisions == 0 {
        return Ok(JobReport::skipped("publication entities are current"));
    }
    Ok(JobReport::success(json!({
        "entities_created": counts.entities_created,
        "identifiers_added": counts.identifiers_added,
        "qid_collisions_proposed": counts.qid_collisions,
        "publications": publications,
        "publications_with_qid": with_qid,
    })))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::Utc;
    use serde_json::json;
    use thesis_db::OutletQidRow;

    use super::{base_name, publication_rows};

    fn row(name: &str, state: &str, qid: Option<&str>) -> OutletQidRow {
        OutletQidRow {
            source_name: name.to_owned(),
            state: state.to_owned(),
            qid: qid.map(str::to_owned),
            checked_at: Utc::now(),
        }
    }

    #[test]
    fn feed_variants_collapse_to_one_publication_with_one_item() {
        let catalog = BTreeMap::from([
            (
                "The Economist".to_owned(),
                json!({ "url": "https://www.economist.com/rss" }),
            ),
            (
                "The Economist - Finance".to_owned(),
                json!({ "url": "https://www.economist.com/finance/rss" }),
            ),
            (
                "Other".to_owned(),
                json!({ "url": "https://other.example/feed" }),
            ),
        ]);
        let qids = [
            row("The Economist", "matched", Some("Q1")),
            row("The Economist - Finance", "matched", Some("Q1")),
            row("Other", "none", None),
        ];
        let rows = publication_rows(&catalog, &qids);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].source_name, "Other");
        assert_eq!(rows[0].qid, None);
        let economist = &rows[1];
        assert_eq!(
            (economist.qid.as_deref(), economist.domain.as_deref()),
            (Some("Q1"), Some("economist.com"))
        );
        assert!(economist.catalog_key.starts_with("outlet:"));
        assert_eq!(base_name("A - B - C"), "A");
    }

    #[test]
    fn disagreeing_or_unusable_lookups_attach_no_item() {
        let catalog = BTreeMap::from([
            (
                "Paper".to_owned(),
                json!({ "url": "https://paper.example/a" }),
            ),
            (
                "Paper - World".to_owned(),
                json!({ "url": "https://paper.example/b" }),
            ),
            ("Mag".to_owned(), json!({ "url": "https://mag.example/a" })),
        ]);
        let qids = [
            row("Paper", "matched", Some("Q1")),
            row("Paper - World", "matched", Some("Q2")),
            row("Mag", "ambiguous", None),
        ];
        let rows = publication_rows(&catalog, &qids);
        assert!(rows.iter().all(|row| row.qid.is_none()), "{rows:?}");
    }
}
