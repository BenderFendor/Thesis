//! Claim review queue and durable, evidence-generation-scoped judgments (plan 05 section 4.7).

use serde_json::{json, Value};
use sqlx::types::Json;
use sqlx::{FromRow, Postgres, Transaction};
use thesis_evidence::{evaluate_acceptance, ObservationEvidence};

use crate::alias_links::ReviewItemWrite;
use crate::{Database, MaterializeClaimError};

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntityMergeReviewOutcome {
    Recorded,
    NotFound,
    WrongKind,
    Stale,
    AlreadyDecided,
}

#[derive(Clone, Debug, FromRow)]
struct EntityMergeCandidateRow {
    resolution_id: String,
    left_entity_id: String,
    left_name: String,
    right_entity_id: String,
    right_name: String,
    decision: String,
    identifiers: Json<Value>,
    impact: f64,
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

/// Read one review item so the API can keep generic alias/QID decisions unchanged.
impl Database {
    pub async fn review_item_by_id(&self, id: i64) -> Result<Option<ReviewItemById>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, kind, subject_key, payload, impact, status FROM review_items WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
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
        .fetch_optional(&self.pool)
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
                OR lower(value) = regexp_replace(lower($2), '^www\\.', '') \
                OR lower($2) = 'www.' || lower(value)))",
        )
        .bind(entity_id)
        .bind(host)
        .fetch_one(&self.pool)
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
    /// Publish unresolved entity-resolution candidates in the unified human review queue. Two
    /// entities with the same normalized name are proposed when they share a domain or country, or
    /// when they are people identified by different sources (a Wikidata item and a LittleSis id,
    /// say) with no identifier scheme in common, so two different items of one source never pair.
    /// A proposal is only a review item; nothing merges until a reviewer accepts it.
    pub async fn refresh_entity_merge_review_items(&self) -> Result<u64, sqlx::Error> {
        sqlx::query(
            "INSERT INTO entity_resolutions \
                (id, left_entity_id, right_entity_id, decision, status, created_at) \
             SELECT 'name_context_' || substr(md5(left_entity.id || ':' || right_entity.id), 1, 32), \
                    left_entity.id, right_entity.id, 'same_as', 'candidate', now() \
             FROM evidence_entities AS left_entity \
             JOIN evidence_entities AS right_entity ON left_entity.id < right_entity.id \
                AND left_entity.record_kind = right_entity.record_kind \
                AND left_entity.entity_kind = right_entity.entity_kind \
                AND regexp_replace(lower(left_entity.canonical_name), '[^[:alnum:]]', '', 'g') = \
                    regexp_replace(lower(right_entity.canonical_name), '[^[:alnum:]]', '', 'g') \
             WHERE left_entity.status <> 'merged' AND right_entity.status <> 'merged' \
               AND regexp_replace(lower(left_entity.canonical_name), '[^[:alnum:]]', '', 'g') <> '' \
               AND ( \
                 EXISTS (SELECT 1 FROM entity_external_ids AS left_id \
                         JOIN entity_external_ids AS right_id \
                           ON right_id.entity_id = right_entity.id \
                          AND right_id.scheme = 'domain' \
                          AND lower(regexp_replace(right_id.value, '^www\\.', '')) = \
                              lower(regexp_replace(left_id.value, '^www\\.', '')) \
                         WHERE left_id.entity_id = left_entity.id AND left_id.scheme = 'domain') \
                 OR EXISTS (SELECT 1 FROM entity_external_ids AS left_id \
                            JOIN entity_external_ids AS right_id \
                              ON right_id.entity_id = right_entity.id \
                             AND right_id.scheme IN ('jurisdiction', 'country') \
                             AND lower(btrim(right_id.value)) = lower(btrim(left_id.value)) \
                            WHERE left_id.entity_id = left_entity.id \
                              AND left_id.scheme IN ('jurisdiction', 'country')) \
                 OR (left_entity.entity_kind = 'person' \
                     AND EXISTS (SELECT 1 FROM entity_external_ids AS left_id \
                                 WHERE left_id.entity_id = left_entity.id) \
                     AND EXISTS (SELECT 1 FROM entity_external_ids AS right_id \
                                 WHERE right_id.entity_id = right_entity.id) \
                     AND NOT EXISTS (SELECT 1 FROM entity_external_ids AS left_id \
                                     JOIN entity_external_ids AS right_id \
                                       ON right_id.entity_id = right_entity.id \
                                      AND right_id.scheme = left_id.scheme \
                                     WHERE left_id.entity_id = left_entity.id)) \
               ) \
               AND NOT EXISTS (SELECT 1 FROM entity_resolutions AS existing \
                               WHERE (existing.left_entity_id, existing.right_entity_id) IN \
                                   ((left_entity.id, right_entity.id), \
                                    (right_entity.id, left_entity.id))) \
             ON CONFLICT DO NOTHING",
        )
        .execute(&self.pool)
        .await?;
        let proposals = sqlx::query_as::<_, EntityMergeCandidateRow>(
            "SELECT resolution.id AS resolution_id, resolution.left_entity_id, \
                    left_entity.canonical_name AS left_name, resolution.right_entity_id, \
                    right_entity.canonical_name AS right_name, resolution.decision, \
                    (SELECT COALESCE(jsonb_agg(jsonb_build_object( \
                        'entity_id', external_id.entity_id, 'scheme', external_id.scheme, \
                        'value', external_id.value) ORDER BY external_id.entity_id, \
                        external_id.scheme, external_id.value), '[]'::jsonb) \
                     FROM entity_external_ids AS external_id \
                     WHERE external_id.entity_id IN \
                        (resolution.left_entity_id, resolution.right_entity_id)) AS identifiers, \
                    (SELECT COUNT(*)::float8 FROM evidence_claims AS claim \
                     WHERE claim.subject_entity_id IN \
                        (resolution.left_entity_id, resolution.right_entity_id) \
                        OR claim.object_entity_id IN \
                        (resolution.left_entity_id, resolution.right_entity_id)) AS impact \
             FROM entity_resolutions AS resolution \
             JOIN evidence_entities AS left_entity ON left_entity.id = resolution.left_entity_id \
             JOIN evidence_entities AS right_entity ON right_entity.id = resolution.right_entity_id \
             WHERE resolution.status = 'candidate' \
               AND resolution.decision IN ('same_wikidata_item', 'same_as') \
             ORDER BY impact DESC, resolution.id",
        )
        .fetch_all(&self.pool)
        .await?;
        let items = proposals
            .into_iter()
            .map(|proposal| ReviewItemWrite {
                subject_key: proposal.resolution_id.clone(),
                payload: json!({
                    "resolution_id": proposal.resolution_id,
                    "left_entity_id": proposal.left_entity_id,
                    "left_name": proposal.left_name,
                    "right_entity_id": proposal.right_entity_id,
                    "right_name": proposal.right_name,
                    "proposal": proposal.decision,
                    "identifiers": proposal.identifiers.0,
                    "failed_gates": [],
                    "policy_failure": null,
                }),
                impact: proposal.impact,
            })
            .collect::<Vec<_>>();
        sqlx::query(
            "UPDATE review_items AS item SET status = 'superseded' \
             WHERE item.kind = $1 AND item.status = 'pending' \
               AND NOT EXISTS (SELECT 1 FROM entity_resolutions AS resolution \
                   WHERE resolution.id = item.subject_key AND resolution.status = 'candidate' \
                     AND resolution.decision IN ('same_wikidata_item', 'same_as'))",
        )
        .bind(ENTITY_MERGE_REVIEW)
        .execute(&self.pool)
        .await?;
        self.queue_review_items(ENTITY_MERGE_REVIEW, &items).await
    }

    /// Apply a same-entity judgement to a queued entity-resolution proposal.
    pub async fn decide_entity_merge_review_item(
        &self,
        item_id: i64,
        judgement: &str,
        reviewer: &str,
    ) -> Result<EntityMergeReviewOutcome, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let item = sqlx::query_as::<_, ReviewItemById>(
            "SELECT id, kind, subject_key, payload, impact, status FROM review_items \
             WHERE id = $1 FOR UPDATE",
        )
        .bind(item_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(item) = item else {
            return Ok(EntityMergeReviewOutcome::NotFound);
        };
        if item.kind != ENTITY_MERGE_REVIEW {
            return Ok(EntityMergeReviewOutcome::WrongKind);
        }
        if item.status != "pending" {
            return Ok(EntityMergeReviewOutcome::AlreadyDecided);
        }
        if !matches!(judgement, "accepted" | "rejected" | "unsure") {
            return Ok(EntityMergeReviewOutcome::AlreadyDecided);
        }
        let resolution_id = item.payload.0["resolution_id"].as_str().unwrap_or_default();
        let resolution = sqlx::query_as::<_, (String, String)>(
            "SELECT left_entity_id, right_entity_id FROM entity_resolutions \
             WHERE id = $1 AND status = 'candidate' FOR UPDATE",
        )
        .bind(resolution_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some((left_entity_id, right_entity_id)) = resolution else {
            sqlx::query("UPDATE review_items SET status = 'superseded' WHERE id = $1")
                .bind(item_id)
                .execute(&mut *transaction)
                .await?;
            transaction.commit().await?;
            return Ok(EntityMergeReviewOutcome::Stale);
        };
        if judgement == "accepted" {
            let duplicate = sqlx::query_scalar::<_, String>(
                "SELECT id FROM entity_resolutions \
                 WHERE left_entity_id = $1 AND right_entity_id = $2 AND decision = 'same_as' \
                   AND id <> $3 LIMIT 1 FOR UPDATE",
            )
            .bind(&left_entity_id)
            .bind(&right_entity_id)
            .bind(resolution_id)
            .fetch_optional(&mut *transaction)
            .await?;
            if let Some(duplicate_id) = duplicate {
                sqlx::query(
                    "UPDATE entity_resolutions SET status = 'accepted', decided_by = $2, \
                     decided_at = now() WHERE id = $1",
                )
                .bind(&duplicate_id)
                .bind(reviewer)
                .execute(&mut *transaction)
                .await?;
                sqlx::query(
                    "UPDATE review_items SET status = 'superseded' \
                     WHERE kind = $1 AND subject_key = $2 AND status = 'pending'",
                )
                .bind(ENTITY_MERGE_REVIEW)
                .bind(&duplicate_id)
                .execute(&mut *transaction)
                .await?;
                sqlx::query("UPDATE entity_resolutions SET status = 'superseded' WHERE id = $1")
                    .bind(resolution_id)
                    .execute(&mut *transaction)
                    .await?;
            } else {
                sqlx::query(
                    "UPDATE entity_resolutions SET decision = 'same_as', status = 'accepted', \
                     decided_by = $2, decided_at = now() WHERE id = $1",
                )
                .bind(resolution_id)
                .bind(reviewer)
                .execute(&mut *transaction)
                .await?;
            }
        } else {
            sqlx::query(
                "UPDATE entity_resolutions SET status = $2, decided_by = $3, decided_at = now() \
                 WHERE id = $1",
            )
            .bind(resolution_id)
            .bind(judgement)
            .bind(reviewer)
            .execute(&mut *transaction)
            .await?;
        }
        sqlx::query(
            "UPDATE review_items SET status = $2, reviewer = $3, decided_at = now() WHERE id = $1",
        )
        .bind(item_id)
        .bind(judgement)
        .bind(reviewer)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(EntityMergeReviewOutcome::Recorded)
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
             WHERE id = $1 FOR UPDATE",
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
                 SET entailment = $2, reviewed_by = $3, reviewed_at = now() \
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
            "UPDATE review_items SET status = $2, reviewer = $3, decided_at = now() WHERE id = $1",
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
    transaction: &mut Transaction<'_, Postgres>,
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
    transaction: &mut Transaction<'_, Postgres>,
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
           AND left(subject_key, length($2) + 1) = $2 || ':' \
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
    transaction: &mut Transaction<'_, Postgres>,
    subject_entity_id: &str,
) -> Result<f64, sqlx::Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE outlet_chain(outlet_id, entity_id, path) AS ( \
             SELECT entity.id, entity.id, ARRAY[entity.id]::varchar[] \
             FROM evidence_entities AS entity WHERE entity.record_kind = 'publication' \
             UNION ALL \
             SELECT outlet_chain.outlet_id, relationship.object_entity_id, \
                    outlet_chain.path || relationship.object_entity_id \
             FROM outlet_chain \
             JOIN accepted_relationships AS relationship \
               ON relationship.subject_entity_id = outlet_chain.entity_id \
              AND relationship.predicate IN ('directly_owns', 'owns_equity_in') \
              AND relationship.retracted_at IS NULL AND relationship.status = 'accepted' \
             WHERE NOT relationship.object_entity_id = ANY(outlet_chain.path) \
         ) \
         SELECT COUNT(DISTINCT outlet_id)::float8 FROM outlet_chain WHERE entity_id = $1",
    )
    .bind(subject_entity_id)
    .fetch_one(&mut **transaction)
    .await
}
#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::PgPool;

    use super::{ClaimReviewOutcome, EntityMergeReviewOutcome, CLAIM_REVIEW, ENTITY_MERGE_REVIEW};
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
    async fn rejected_generation_stays_suppressed_until_new_observation(pool: PgPool) {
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
    async fn unsure_judgement_stays_suppressed_for_its_evidence_generation(pool: PgPool) {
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

    #[sqlx::test(migrations = "./migrations")]
    async fn people_named_alike_by_different_sources_are_proposed_for_review(pool: PgPool) {
        let database = Database::from_pool(pool.clone());
        database
            .resolve_external_entity("wikidata_qid", "Q53944", "person", "Rupert Murdoch")
            .await
            .expect("wikidata person");
        database
            .resolve_external_entity("littlesis_id", "14988", "person", "Rupert Murdoch")
            .await
            .expect("littlesis person");
        database
            .resolve_external_entity("wikidata_qid", "Q1", "person", "Jane Smith")
            .await
            .expect("first item");
        database
            .resolve_external_entity("wikidata_qid", "Q2", "person", "Jane Smith")
            .await
            .expect("second item");

        database
            .refresh_entity_merge_review_items()
            .await
            .expect("queue proposals");
        let names: Vec<String> = database
            .pending_review_items(ENTITY_MERGE_REVIEW, 10)
            .await
            .expect("merge items")
            .into_iter()
            .map(|item| {
                item.payload.0["left_name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            names,
            ["Rupert Murdoch"],
            "two items of one source are different people and are not proposed"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn name_and_domain_candidates_enter_merge_queue_and_can_be_accepted(pool: PgPool) {
        let database = Database::from_pool(pool.clone());
        let first = database
            .resolve_external_entity("test-merge", "first", "legal_entity", "Example Foundation")
            .await
            .expect("first");
        let second = database
            .resolve_external_entity("test-merge", "second", "legal_entity", "Example Foundation")
            .await
            .expect("second");
        database
            .attach_external_id(&first, "domain", "example.org")
            .await
            .expect("first domain");
        database
            .attach_external_id(&second, "domain", "www.example.org")
            .await
            .expect("second domain");

        database
            .refresh_entity_merge_review_items()
            .await
            .expect("queue proposals");
        let item = database
            .pending_review_items(ENTITY_MERGE_REVIEW, 10)
            .await
            .expect("merge items")
            .into_iter()
            .find(|item| item.payload.0["left_name"] == "Example Foundation")
            .expect("contextual merge proposal");
        assert_eq!(
            item.payload.0["identifiers"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|identifier| identifier["scheme"] == "domain")
                .count(),
            2
        );
        assert!(matches!(
            database
                .decide_entity_merge_review_item(item.id, "accepted", "operator")
                .await
                .expect("accept merge"),
            EntityMergeReviewOutcome::Recorded
        ));
        let status: (String, String) =
            sqlx::query_as("SELECT decision, status FROM entity_resolutions WHERE id = $1")
                .bind(item.subject_key)
                .fetch_one(&pool)
                .await
                .expect("resolution");
        assert_eq!(status, ("same_as".to_owned(), "accepted".to_owned()));
    }
}
