//! Inputs for the funding-versus-bias statistic (plan 05 section 4.4): ownership links, entity
//! classes and dominant revenue streams read from the evidence spine, so the statistic derives its
//! categories from evidence instead of two catalog labels.

use std::collections::{HashMap, HashSet};

use sqlx::FromRow;

use crate::Database;

/// An ownership link from an owned entity to its owner.
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct OwnershipLinkRow {
    pub owned: String,
    pub owner: String,
    pub percentage: Option<f64>,
    /// True for an accepted relationship; false for a cited candidate claim.
    pub accepted: bool,
}

/// What the category derivation needs beyond the links.
#[derive(Clone, Debug, Default)]
pub struct OwnershipInputs {
    pub links: Vec<OwnershipLinkRow>,
    pub person_ids: HashSet<String>,
    pub classes: HashMap<String, Vec<String>>,
}

/// The largest revenue stream of an entity's latest period with accepted claims.
#[derive(Clone, Debug, PartialEq)]
pub struct DominantStream {
    pub stream: String,
    pub period: String,
    pub share_pct: f64,
}

#[derive(Clone, Debug, FromRow)]
struct StreamRow {
    entity_id: String,
    period: String,
    stream: String,
    amount: i64,
    total: i64,
}

impl Database {
    /// Accepted ownership relationships plus candidate claims backed by a document that is not a
    /// catalog-only assessment (the `cited` rung of the confidence ladder).
    pub async fn ownership_inputs(&self) -> Result<OwnershipInputs, sqlx::Error> {
        let links = sqlx::query_as::<_, OwnershipLinkRow>(
            "SELECT subject_entity_id AS owned, object_entity_id AS owner, \
                    CASE WHEN qualifiers->>'pct' GLOB '[0-9]*' \
                          AND qualifiers->>'pct' NOT GLOB '*[^0-9.]*' \
                          AND qualifiers->>'pct' NOT GLOB '*.*.*' \
                          AND qualifiers->>'pct' NOT GLOB '*.' \
                         THEN CAST(qualifiers->>'pct' AS REAL) END AS percentage, TRUE AS accepted \
             FROM accepted_relationships \
             WHERE predicate IN ('directly_owns', 'owns_equity_in') AND retracted_at IS NULL \
             UNION ALL \
             SELECT c.subject_entity_id, c.object_entity_id, \
                    CASE WHEN c.qualifiers->>'pct' GLOB '[0-9]*' \
                          AND c.qualifiers->>'pct' NOT GLOB '*[^0-9.]*' \
                          AND c.qualifiers->>'pct' NOT GLOB '*.*.*' \
                          AND c.qualifiers->>'pct' NOT GLOB '*.' \
                         THEN CAST(c.qualifiers->>'pct' AS REAL) END, FALSE \
             FROM evidence_claims c \
             WHERE c.status = 'candidate' AND c.retracted_at IS NULL \
               AND c.predicate IN ('directly_owns', 'owns_equity_in') AND c.object_entity_id IS NOT NULL \
               AND EXISTS (SELECT 1 FROM claim_evidence_links l \
                           JOIN evidence_observations o ON o.id = l.observation_id \
                           JOIN document_snapshots s ON s.id = o.snapshot_id \
                           JOIN evidence_documents d ON d.id = s.document_id \
                           WHERE l.claim_id = c.id AND d.source_class <> 'third_party_assessment')",
        )
        .fetch_all(&self.pool)
        .await?;
        let person_ids = sqlx::query_scalar::<_, String>(
            "SELECT id FROM evidence_entities WHERE record_kind = 'person'",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect();
        Ok(OwnershipInputs {
            links,
            person_ids,
            classes: self.entity_class_map().await?,
        })
    }

    /// Evidence entity ids of catalog outlets, keyed by the outlet id (`rss_catalog_key`).
    pub async fn outlet_entity_ids(
        &self,
        outlet_ids: &[String],
    ) -> Result<HashMap<String, String>, sqlx::Error> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT value, entity_id FROM entity_external_ids \
             WHERE scheme = 'rss_catalog_key' AND value IN (SELECT value FROM json_each($1))",
        )
        .bind(sqlx::types::Json(outlet_ids))
        .fetch_all(&self.reader)
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// The dominant revenue stream of each entity's latest period, from accepted `revenue_share`
    /// claims. Entities without such claims are absent.
    pub async fn dominant_revenue_streams(
        &self,
        entity_ids: &[String],
    ) -> Result<HashMap<String, DominantStream>, sqlx::Error> {
        let rows = sqlx::query_as::<_, StreamRow>(
            "SELECT subject_entity_id AS entity_id, qualifiers->>'period' AS period, \
                    object_value->>'stream' AS stream, \
                    CAST(object_value->>'amount' AS INTEGER) AS amount, \
                    CAST(object_value->>'total_revenue' AS INTEGER) AS total \
             FROM evidence_claims \
             WHERE predicate = 'revenue_share' AND status = 'accepted' AND retracted_at IS NULL \
               AND subject_entity_id IN (SELECT value FROM json_each($1)) AND object_value->>'total_revenue' IS NOT NULL",
        )
        .bind(sqlx::types::Json(entity_ids))
        .fetch_all(&self.reader)
        .await?;
        Ok(dominant_streams(rows))
    }
}

/// For each entity, the largest stream of its latest period; the first by name on a tie.
fn dominant_streams(rows: Vec<StreamRow>) -> HashMap<String, DominantStream> {
    let mut best = HashMap::<String, StreamRow>::new();
    for row in rows.into_iter().filter(|row| row.total > 0) {
        let replace = best.get(&row.entity_id).is_none_or(|held| {
            (
                row.period.as_str(),
                row.amount,
                std::cmp::Reverse(row.stream.as_str()),
            ) > (
                held.period.as_str(),
                held.amount,
                std::cmp::Reverse(held.stream.as_str()),
            )
        });
        if replace {
            best.insert(row.entity_id.clone(), row);
        }
    }
    best.into_values()
        .map(|row| {
            let share_pct = ((row.amount * 10_000 + row.total / 2) / row.total) as f64 / 100.0;
            (
                row.entity_id,
                DominantStream {
                    stream: row.stream,
                    period: row.period,
                    share_pct,
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{dominant_streams, StreamRow};

    fn row(entity: &str, period: &str, stream: &str, amount: i64) -> StreamRow {
        StreamRow {
            entity_id: entity.to_owned(),
            period: period.to_owned(),
            stream: stream.to_owned(),
            amount,
            total: 1000,
        }
    }

    #[test]
    fn the_largest_stream_of_the_latest_period_is_dominant() {
        let found = dominant_streams(vec![
            row("e", "FY2022", "advertising", 900),
            row("e", "FY2023", "contributions_and_grants", 300),
            row("e", "FY2023", "program_service_revenue", 650),
            row("other", "FY2023", "advertising", 500),
        ]);
        assert_eq!(found["e"].stream, "program_service_revenue");
        assert_eq!(
            (found["e"].period.as_str(), found["e"].share_pct),
            ("FY2023", 65.0)
        );
        assert_eq!(found["other"].stream, "advertising");
    }
}
