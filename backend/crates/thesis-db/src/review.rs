//! Claim review queue and durable, evidence-generation-scoped judgments (plan 05 section 4.7).

use serde_json::{json, Value};
use sqlx::types::Json;
use sqlx::{FromRow, Sqlite, Transaction};
use thesis_evidence::{evaluate_acceptance, ObservationEvidence};

use crate::{Database, MaterializeClaimError};

mod entity_merge;

pub use entity_merge::EntityMergeReviewOutcome;

pub const CLAIM_REVIEW: &str = "claim";
pub const ENTITY_MERGE_REVIEW: &str = "entity_merge";

#[derive(Clone, Debug, FromRow)]
pub struct ReviewItemById {
    pub id: i64,
    pub kind: String,
    pub subject_key: String,
    pub payload: Json<Value>,
    pub impact: f64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimReviewResult {
    pub claim_id: String,
    pub judgement: String,
    pub reviewer: String,
    pub materialized: bool,
    pub relationship_id: Option<String>,
    pub policy_failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimReviewOutcome {
    Recorded(ClaimReviewResult),
    NotFound,
    WrongKind,
    Stale,
    AlreadyDecided,
}
#[derive(Clone, Debug, FromRow)]
struct ReviewClaimRow {
    id: String,
    subject_entity_id: String,
    predicate: String,
    object_entity_id: Option<String>,
    object_value: Option<Json<Value>>,
    qualifiers: Json<Value>,
    status: String,
}

#[derive(Clone, Debug, FromRow)]
pub struct ReviewSnapshotRecord {
    pub id: String,
    pub sha256_raw: String,
    pub content_type: Option<String>,
    pub content_bytes: Option<Vec<u8>>,
}

#[derive(Clone, Debug, FromRow)]
struct ReviewEvidenceRow {
    observation_id: String,
    snapshot_id: String,
    sha256_raw: String,
    document_id: String,
    source_url: String,
    source_class: String,
    locator: Json<Value>,
    quoted_text: Option<String>,
    structured_value: Option<Json<Value>>,
    entailment: String,
    reviewed_by: Option<String>,
}

impl Database {
    /// Read one review item so the API can keep generic alias/QID decisions unchanged.
    pub async fn review_item_by_id(&self, id: i64) -> Result<Option<ReviewItemById>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, kind, subject_key, payload, impact, status FROM review_items WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.reader)
        .await
    }

    /// Return the original bytes for a content-addressed snapshot.
    pub async fn review_snapshot(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<ReviewSnapshotRecord>, sqlx::Error> {
        sqlx::query_as::<_, ReviewSnapshotRecord>(
            "SELECT id, sha256_raw, content_type, content_bytes \
             FROM document_snapshots WHERE id = $1",
        )
        .bind(snapshot_id)
        .fetch_optional(&self.reader)
        .await
    }

    /// Verify an operator-supplied own-site URL against the subject's persisted domain identifier.
    pub async fn review_entity_domain_matches(
        &self,
        entity_id: &str,
        host: &str,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM entity_external_ids \
             WHERE entity_id = $1 AND scheme = 'domain' AND \
               (lower(value) = lower($2) \
                OR lower(value) = CASE WHEN substr(lower($2), 1, 4) = 'www.' \
                                  THEN substr(lower($2), 5) ELSE lower($2) END \
                OR lower($2) = 'www.' || lower(value)))",
        )
        .bind(entity_id)
        .bind(host)
        .fetch_one(&self.reader)
        .await
    }

    /// Refresh pending claim generations from the live evidence spine before presenting the queue.
    /// A changed observation set gets a new item; previous decisions remain in the audit history.
    pub async fn refresh_claim_review_items(&self) -> Result<u64, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let claim_ids = sqlx::query_scalar::<_, String>(
            "SELECT id FROM evidence_claims WHERE status IN ('candidate', 'rejected') \
             AND retracted_at IS NULL ORDER BY recorded_at, id",
        )
        .fetch_all(&mut *transaction)
        .await?;
        let mut queued = 0_u64;
        for claim_id in claim_ids {
            queued += u64::from(queue_claim_generation(&mut transaction, &claim_id).await?);
        }
        transaction.commit().await?;
        Ok(queued)
    }
    /// Store a claim-level decision and then run the existing acceptance policy/materializer.
    /// The judgment and observation entailment changes commit together. Materialization itself is
    /// independently atomic and never bypasses the predicate policy.
    pub async fn decide_claim_review_item(
        &self,
        item_id: i64,
        judgement: &str,
        reviewer: &str,
    ) -> Result<ClaimReviewOutcome, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let item = sqlx::query_as::<_, ReviewItemById>(
            "SELECT id, kind, subject_key, payload, impact, status FROM review_items \
             WHERE id = $1",
        )
        .bind(item_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(item) = item else {
            return Ok(ClaimReviewOutcome::NotFound);
        };
        if item.kind != CLAIM_REVIEW {
            return Ok(ClaimReviewOutcome::WrongKind);
        }
        if !matches!(judgement, "accepted" | "rejected" | "unsure") {
            return Ok(ClaimReviewOutcome::AlreadyDecided);
        }
        if item.status != "pending" {
            if item.status != judgement {
                return Ok(ClaimReviewOutcome::AlreadyDecided);
            }
            let claim_id = item.payload.0["claim_id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            transaction.commit().await?;
            return self
                .finish_claim_decision(claim_id, judgement, reviewer.to_owned())
                .await;
        }
        let claim_id = item.payload.0["claim_id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let evidence_fingerprint = item.payload.0["evidence_fingerprint"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if claim_id.is_empty() || evidence_fingerprint.is_empty() {
            return Ok(ClaimReviewOutcome::Stale);
        }
        let current_fingerprint = evidence_fingerprint_for(&mut transaction, &claim_id).await?;
        if current_fingerprint.as_deref() != Some(evidence_fingerprint.as_str()) {
            sqlx::query("UPDATE review_items SET status = 'superseded' WHERE id = $1")
                .bind(item_id)
                .execute(&mut *transaction)
                .await?;
            transaction.commit().await?;
            return Ok(ClaimReviewOutcome::Stale);
        }
        let existing = sqlx::query_scalar::<_, String>(
            "SELECT judgement FROM claim_review_decisions \
             WHERE claim_id = $1 AND evidence_fingerprint = $2",
        )
        .bind(&claim_id)
        .bind(&evidence_fingerprint)
        .fetch_optional(&mut *transaction)
        .await?;
        if existing.is_some() {
            return Ok(ClaimReviewOutcome::AlreadyDecided);
        }
        sqlx::query(
            "INSERT INTO claim_review_decisions (claim_id, evidence_fingerprint, judgement, reviewer) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(&claim_id)
        .bind(&evidence_fingerprint)
        .bind(judgement)
        .bind(reviewer)
        .execute(&mut *transaction)
        .await?;
        if matches!(judgement, "accepted" | "rejected") {
            let entailment = if judgement == "accepted" {
                "reviewed_yes"
            } else {
                "reviewed_no"
            };
            sqlx::query(
                "UPDATE evidence_observations AS observation \
                 SET entailment = $2, reviewed_by = $3, reviewed_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
                 FROM claim_evidence_links AS link \
                 WHERE link.claim_id = $1 AND observation.id = link.observation_id",
            )
            .bind(&claim_id)
            .bind(entailment)
            .bind(reviewer)
            .execute(&mut *transaction)
            .await?;
        }
        if judgement == "rejected" {
            sqlx::query("UPDATE evidence_claims SET status = 'rejected' WHERE id = $1")
                .bind(&claim_id)
                .execute(&mut *transaction)
                .await?;
        }
        sqlx::query(
            "UPDATE review_items SET status = $2, reviewer = $3, decided_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') WHERE id = $1",
        )
        .bind(item_id)
        .bind(judgement)
        .bind(reviewer)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        self.finish_claim_decision(claim_id, judgement, reviewer.to_owned())
            .await
    }

    async fn finish_claim_decision(
        &self,
        claim_id: String,
        judgement: &str,
        reviewer: String,
    ) -> Result<ClaimReviewOutcome, sqlx::Error> {
        let mut result = ClaimReviewResult {
            claim_id: claim_id.clone(),
            judgement: judgement.to_owned(),
            reviewer: reviewer.clone(),
            materialized: false,
            relationship_id: None,
            policy_failure: None,
        };
        if judgement != "accepted" {
            return Ok(ClaimReviewOutcome::Recorded(result));
        }
        let claim = sqlx::query_as::<_, ReviewClaimRow>(
            "SELECT id, subject_entity_id, predicate, object_entity_id, object_value, qualifiers, status \
             FROM evidence_claims WHERE id = $1",
        )
        .bind(&claim_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(claim) = claim else {
            return Ok(ClaimReviewOutcome::NotFound);
        };
        let outcome = if claim.object_entity_id.is_some() {
            match self.materialize_claim(&claim.id, &reviewer, false).await {
                Ok(relationship) => {
                    result.materialized = true;
                    result.relationship_id = Some(relationship.id);
                    Ok(())
                }
                Err(MaterializeClaimError::EvidenceSpine(reason)) => {
                    result.policy_failure = Some(reason);
                    Ok(())
                }
                Err(MaterializeClaimError::Database(error)) => Err(error),
            }
        } else if claim.object_value.is_some() {
            match self.accept_attribute_claim(&claim.id, &reviewer).await {
                Ok(()) => {
                    result.materialized = true;
                    Ok(())
                }
                Err(MaterializeClaimError::EvidenceSpine(reason)) => {
                    result.policy_failure = Some(reason);
                    Ok(())
                }
                Err(MaterializeClaimError::Database(error)) => Err(error),
            }
        } else {
            result.policy_failure = Some("claim has no materializable object".to_owned());
            Ok(())
        };
        outcome?;
        Ok(ClaimReviewOutcome::Recorded(result))
    }
}

async fn evidence_fingerprint_for(
    transaction: &mut Transaction<'_, Sqlite>,
    claim_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    let observation_ids = sqlx::query_scalar::<_, String>(
        "SELECT observation_id FROM claim_evidence_links WHERE claim_id = $1 ORDER BY observation_id",
    )
    .bind(claim_id)
    .fetch_all(&mut **transaction)
    .await?;
    if observation_ids.is_empty() {
        return Ok(None);
    }
    let parts = observation_ids
        .into_iter()
        .map(Value::String)
        .collect::<Vec<_>>();
    Ok(Some(crate::spine::stable_hash(&parts)))
}

async fn queue_claim_generation(
    transaction: &mut Transaction<'_, Sqlite>,
    claim_id: &str,
) -> Result<bool, sqlx::Error> {
    let claim = sqlx::query_as::<_, ReviewClaimRow>(
        "SELECT id, subject_entity_id, predicate, object_entity_id, object_value, qualifiers, status \
         FROM evidence_claims WHERE id = $1 AND status IN ('candidate', 'rejected') \
           AND retracted_at IS NULL",
    )
    .bind(claim_id)
    .fetch_optional(&mut **transaction)
    .await?;
    let Some(claim) = claim else {
        return Ok(false);
    };
    let observation_ids = sqlx::query_scalar::<_, String>(
        "SELECT observation_id FROM claim_evidence_links WHERE claim_id = $1 ORDER BY observation_id",
    )
    .bind(claim_id)
    .fetch_all(&mut **transaction)
    .await?;
    if observation_ids.is_empty() {
        return Ok(false);
    }
    let parts = observation_ids
        .iter()
        .cloned()
        .map(Value::String)
        .collect::<Vec<_>>();
    let evidence_fingerprint = crate::spine::stable_hash(&parts);
    let judged = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM claim_review_decisions \
         WHERE claim_id = $1 AND evidence_fingerprint = $2)",
    )
    .bind(claim_id)
    .bind(&evidence_fingerprint)
    .fetch_one(&mut **transaction)
    .await?;
    if judged {
        return Ok(false);
    }
    if claim.status == "rejected" {
        sqlx::query("UPDATE evidence_claims SET status = 'candidate' WHERE id = $1")
            .bind(claim_id)
            .execute(&mut **transaction)
            .await?;
    }
    let evidence_rows = sqlx::query_as::<_, ReviewEvidenceRow>(
        "SELECT observation.id AS observation_id, snapshot.id AS snapshot_id, snapshot.sha256_raw, \
                snapshot.document_id, document.source_url, document.source_class, observation.locator, \
                observation.quoted_text, observation.structured_value, observation.entailment, \
                observation.reviewed_by \
         FROM claim_evidence_links AS link \
         JOIN evidence_observations AS observation ON observation.id = link.observation_id \
         JOIN document_snapshots AS snapshot ON snapshot.id = observation.snapshot_id \
         JOIN evidence_documents AS document ON document.id = snapshot.document_id \
         WHERE link.claim_id = $1 ORDER BY observation.id",
    )
    .bind(claim_id)
    .fetch_all(&mut **transaction)
    .await?;
    let lineage = sqlx::query_as::<_, crate::atlas::AtlasSourceLineageRecord>(
        "SELECT parent_document_id, child_document_id FROM source_lineage",
    )
    .fetch_all(&mut **transaction)
    .await?;
    let roots = crate::atlas::lineage_root_map(&lineage);
    let policy_evidence = evidence_rows
        .iter()
        .map(|row| ObservationEvidence {
            observation_id: row.observation_id.clone(),
            evidence_class: row.source_class.clone(),
            root_id: roots
                .get(&row.document_id)
                .cloned()
                .unwrap_or_else(|| row.document_id.clone()),
            entailment: row.entailment.clone(),
            reviewed_by: row.reviewed_by.clone(),
        })
        .collect::<Vec<_>>();
    let failed_gates = evaluate_acceptance(&claim.predicate, &policy_evidence, false).reasons;
    let policy_failure = (!failed_gates.is_empty()).then(|| failed_gates.join("; "));
    let evidence = evidence_rows
        .into_iter()
        .map(|row| {
            json!({
                "observation_id": row.observation_id,
                "snapshot_id": row.snapshot_id,
                "snapshot_url": format!("/api/review/snapshots/{}", row.snapshot_id),
                "sha256": row.sha256_raw,
                "document_id": row.document_id,
                "source_url": row.source_url,
                "source_class": row.source_class,
                "locator": row.locator.0,
                "excerpt": row.quoted_text,
                "structured_value": row.structured_value.map(|value| value.0),
                "entailment": row.entailment,
                "reviewed_by": row.reviewed_by,
            })
        })
        .collect::<Vec<_>>();
    let impact = claim_review_impact(transaction, &claim.subject_entity_id).await?;
    let payload = json!({
        "claim_id": claim.id,
        "evidence_fingerprint": evidence_fingerprint,
        "subject_entity_id": claim.subject_entity_id,
        "predicate": claim.predicate,
        "object_entity_id": claim.object_entity_id,
        "object_value": claim.object_value.map(|value| value.0),
        "qualifiers": claim.qualifiers.0,
        "evidence": evidence,
        "policy_failure": policy_failure,
        "failed_gates": failed_gates,
    });
    let subject_key = format!("{}:{}", claim.id, evidence_fingerprint);
    sqlx::query(
        "UPDATE review_items SET status = 'superseded' \
         WHERE kind = $1 AND status = 'pending' \
           AND substr(subject_key, 1, length($2) + 1) = $2 || ':' \
           AND subject_key <> $2 || ':' || $3",
    )
    .bind(CLAIM_REVIEW)
    .bind(claim_id)
    .bind(&evidence_fingerprint)
    .execute(&mut **transaction)
    .await?;
    let inserted = sqlx::query(
        "INSERT INTO review_items (kind, subject_key, payload, impact) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, subject_key) DO UPDATE SET payload = EXCLUDED.payload, impact = EXCLUDED.impact \
         WHERE review_items.status = 'pending'",
    )
    .bind(CLAIM_REVIEW)
    .bind(&subject_key)
    .bind(Json(payload))
    .bind(impact)
    .execute(&mut **transaction)
    .await?
    .rows_affected();
    Ok(inserted > 0)
}

async fn claim_review_impact(
    transaction: &mut Transaction<'_, Sqlite>,
    subject_entity_id: &str,
) -> Result<f64, sqlx::Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE outlet_chain(outlet_id, entity_id, path) AS ( \
             SELECT entity.id, entity.id, json_array(entity.id) \
             FROM evidence_entities AS entity WHERE entity.record_kind = 'publication' \
             UNION ALL \
             SELECT outlet_chain.outlet_id, relationship.object_entity_id, \
                    json_insert(outlet_chain.path, '$[#]', relationship.object_entity_id) \
             FROM outlet_chain \
             JOIN accepted_relationships AS relationship \
               ON relationship.subject_entity_id = outlet_chain.entity_id \
              AND relationship.predicate IN ('directly_owns', 'owns_equity_in') \
              AND relationship.retracted_at IS NULL AND relationship.status = 'accepted' \
             WHERE relationship.object_entity_id \
                   NOT IN (SELECT value FROM json_each(outlet_chain.path)) \
         ) \
         SELECT CAST(COUNT(DISTINCT outlet_id) AS REAL) FROM outlet_chain WHERE entity_id = $1",
    )
    .bind(subject_entity_id)
    .fetch_one(&mut **transaction)
    .await
}
#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::{ClaimReviewOutcome, CLAIM_REVIEW};
    use crate::{Database, SpineDocument, SpineStatement, StatementObject};

    fn statement(subject: &str, object: &str, body: &[u8]) -> SpineStatement {
        SpineStatement {
            document: SpineDocument {
                id: format!("doc_{}", subject),
                source_url: "https://records.example/source".to_owned(),
                document_type: "registry_filing".to_owned(),
                source_class: "registry_filing".to_owned(),
                title: Some("Captured filing".to_owned()),
            },
            raw_snapshot: body.to_vec(),
            retriever: "offline_fixture".to_owned(),
            retriever_version: "test/1".to_owned(),
            content_type: Some("text/html".to_owned()),
            locator: json!({"excerpt":"Outlet receives grants."}),
            structured_value: json!({"source":"fixture"}),
            extractor: "review_test".to_owned(),
            extractor_version: "1".to_owned(),
            reviewed_by: None,
            subject_entity_id: subject.to_owned(),
            predicate: "directly_owns".to_owned(),
            object: StatementObject::Entity(object.to_owned()),
            qualifiers: json!({}),
            asserted_by: "fixture".to_owned(),
            evidence_class: "registry_filing".to_owned(),
            method_version: "test/1".to_owned(),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rejected_generation_stays_suppressed_until_new_observation(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let subject = database
            .resolve_external_entity("test", "outlet", "publication", "Outlet")
            .await
            .expect("subject");
        let owner = database
            .resolve_external_entity("test", "owner", "legal_entity", "Owner")
            .await
            .expect("owner");
        let first = database
            .record_statement(&statement(&subject, &owner, b"first filing"))
            .await
            .expect("first evidence");
        database.refresh_claim_review_items().await.expect("queue");
        let first_item = database
            .pending_review_items(CLAIM_REVIEW, 10)
            .await
            .expect("items")
            .into_iter()
            .find(|item| item.payload.0["claim_id"] == first.claim_id)
            .expect("first item");
        database
            .refresh_claim_review_items()
            .await
            .expect("refresh unchanged generation");
        let refreshed_item = database
            .pending_review_items(CLAIM_REVIEW, 10)
            .await
            .expect("refreshed items")
            .into_iter()
            .find(|item| item.payload.0["claim_id"] == first.claim_id)
            .expect("unchanged generation remains pending");
        assert_eq!(refreshed_item.id, first_item.id);
        let rejected = database
            .decide_claim_review_item(first_item.id, "rejected", "operator")
            .await
            .expect("reject");
        assert!(matches!(rejected, ClaimReviewOutcome::Recorded(_)));
        database
            .record_statement(&statement(&subject, &owner, b"second filing"))
            .await
            .expect("new evidence");
        database
            .refresh_claim_review_items()
            .await
            .expect("requeue");
        let current = database
            .pending_review_items(CLAIM_REVIEW, 10)
            .await
            .expect("items")
            .into_iter()
            .find(|item| item.payload.0["claim_id"] == first.claim_id)
            .expect("new generation");
        assert_ne!(
            current.payload.0["evidence_fingerprint"],
            first_item.payload.0["evidence_fingerprint"]
        );
    }
    #[sqlx::test(migrations = "./migrations")]
    async fn unsure_judgement_stays_suppressed_for_its_evidence_generation(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let subject = database
            .resolve_external_entity("test", "unsure-outlet", "publication", "Outlet")
            .await
            .expect("subject");
        let owner = database
            .resolve_external_entity("test", "unsure-owner", "legal_entity", "Owner")
            .await
            .expect("owner");
        let recorded = database
            .record_statement(&statement(&subject, &owner, b"unchanged evidence"))
            .await
            .expect("evidence");
        database.refresh_claim_review_items().await.expect("queue");
        let item = database
            .pending_review_items(CLAIM_REVIEW, 10)
            .await
            .expect("pending")
            .into_iter()
            .find(|item| item.payload.0["claim_id"] == recorded.claim_id)
            .expect("claim item");

        assert!(matches!(
            database
                .decide_claim_review_item(item.id, "unsure", "operator")
                .await
                .expect("unsure"),
            ClaimReviewOutcome::Recorded(_)
        ));
        database
            .refresh_claim_review_items()
            .await
            .expect("refresh");
        assert!(database
            .pending_review_items(CLAIM_REVIEW, 10)
            .await
            .expect("pending")
            .is_empty());
        let judgement: String =
            sqlx::query_scalar("SELECT judgement FROM claim_review_decisions WHERE claim_id = $1")
                .bind(recorded.claim_id)
                .fetch_one(&pool)
                .await
                .expect("saved judgement");
        assert_eq!(judgement, "unsure");
    }
}
