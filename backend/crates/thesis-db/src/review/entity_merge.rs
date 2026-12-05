//! Entity merge review: propose unmerged entities that look like one entity, and record a
//! reviewer's merge decision.

use serde_json::{json, Value};
use sqlx::types::Json;
use sqlx::FromRow;

use super::{ReviewItemById, ENTITY_MERGE_REVIEW};
use crate::alias_links::ReviewItemWrite;
use crate::Database;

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

/// Letters and digits of `name`, lowercased: two entity names are the same when these match.
fn comparable_name(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// `[left_id, right_id, resolution_id]` for every two unmerged entities of one record and
/// entity kind whose comparable names match, left id first.
fn same_name_pairs(entities: Vec<(String, String, String, String)>) -> Vec<[String; 3]> {
    let mut groups: std::collections::BTreeMap<(String, String, String), Vec<String>> =
        std::collections::BTreeMap::new();
    for (id, record_kind, entity_kind, name) in entities {
        let key = comparable_name(&name);
        if !key.is_empty() {
            groups
                .entry((record_kind, entity_kind, key))
                .or_default()
                .push(id);
        }
    }
    let mut pairs = Vec::new();
    for mut ids in groups.into_values() {
        ids.sort();
        for (index, left) in ids.iter().enumerate() {
            for right in &ids[index + 1..] {
                let digest = crate::sha256_hex(format!("{left}:{right}").as_bytes());
                pairs.push([
                    left.clone(),
                    right.clone(),
                    format!("name_context_{}", &digest[..32]),
                ]);
            }
        }
    }
    pairs
}

impl Database {
    /// Publish unresolved entity-resolution candidates in the unified human review queue. Two
    /// entities with the same normalized name are proposed when they share a domain or country, or
    /// when they are people identified by different sources (a Wikidata item and a LittleSis id,
    /// say) with no identifier scheme in common, so two different items of one source never pair.
    /// A proposal is only a review item; nothing merges until a reviewer accepts it.
    pub async fn refresh_entity_merge_review_items(&self) -> Result<u64, sqlx::Error> {
        let entities = sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT id, record_kind, entity_kind, canonical_name FROM evidence_entities \
             WHERE status <> 'merged'",
        )
        .fetch_all(&self.pool)
        .await?;
        let pairs = same_name_pairs(entities);
        sqlx::query(
            "INSERT INTO entity_resolutions \
                (id, left_entity_id, right_entity_id, decision, status, created_at) \
             SELECT pair.value->>2, left_entity.id, right_entity.id, 'same_as', 'candidate', \
                    strftime('%Y-%m-%d %H:%M:%f000', 'now') \
             FROM json_each($1) AS pair \
             JOIN evidence_entities AS left_entity ON left_entity.id = pair.value->>0 \
             JOIN evidence_entities AS right_entity ON right_entity.id = pair.value->>1 \
             WHERE ( \
                 EXISTS (SELECT 1 FROM entity_external_ids AS left_id \
                         JOIN entity_external_ids AS right_id \
                           ON right_id.entity_id = right_entity.id \
                          AND right_id.scheme = 'domain' \
                          AND lower(CASE WHEN substr(right_id.value, 1, 4) = 'www.' \
                                    THEN substr(right_id.value, 5) ELSE right_id.value END) = \
                              lower(CASE WHEN substr(left_id.value, 1, 4) = 'www.' \
                                    THEN substr(left_id.value, 5) ELSE left_id.value END) \
                         WHERE left_id.entity_id = left_entity.id AND left_id.scheme = 'domain') \
                 OR EXISTS (SELECT 1 FROM entity_external_ids AS left_id \
                            JOIN entity_external_ids AS right_id \
                              ON right_id.entity_id = right_entity.id \
                             AND right_id.scheme IN ('jurisdiction', 'country') \
                             AND lower(trim(right_id.value)) = lower(trim(left_id.value)) \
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
                               WHERE (existing.left_entity_id = left_entity.id \
                                      AND existing.right_entity_id = right_entity.id) \
                                  OR (existing.left_entity_id = right_entity.id \
                                      AND existing.right_entity_id = left_entity.id)) \
             ON CONFLICT DO NOTHING",
        )
        .bind(Json(pairs))
        .execute(&self.pool)
        .await?;
        let proposals = sqlx::query_as::<_, EntityMergeCandidateRow>(
            "SELECT resolution.id AS resolution_id, resolution.left_entity_id, \
                    left_entity.canonical_name AS left_name, resolution.right_entity_id, \
                    right_entity.canonical_name AS right_name, resolution.decision, \
                    (SELECT json_group_array(json_object( \
                        'entity_id', external_id.entity_id, 'scheme', external_id.scheme, \
                        'value', external_id.value) ORDER BY external_id.entity_id, \
                        external_id.scheme, external_id.value) \
                     FROM entity_external_ids AS external_id \
                     WHERE external_id.entity_id IN \
                        (resolution.left_entity_id, resolution.right_entity_id)) AS identifiers, \
                    (SELECT CAST(COUNT(*) AS REAL) FROM evidence_claims AS claim \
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
             WHERE id = $1",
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
             WHERE id = $1 AND status = 'candidate'",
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
                   AND id <> $3 LIMIT 1",
            )
            .bind(&left_entity_id)
            .bind(&right_entity_id)
            .bind(resolution_id)
            .fetch_optional(&mut *transaction)
            .await?;
            if let Some(duplicate_id) = duplicate {
                sqlx::query(
                    "UPDATE entity_resolutions SET status = 'accepted', decided_by = $2, \
                     decided_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') WHERE id = $1",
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
                     decided_by = $2, decided_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') WHERE id = $1",
                )
                .bind(resolution_id)
                .bind(reviewer)
                .execute(&mut *transaction)
                .await?;
            }
        } else {
            sqlx::query(
                "UPDATE entity_resolutions SET status = $2, decided_by = $3, decided_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
                 WHERE id = $1",
            )
            .bind(resolution_id)
            .bind(judgement)
            .bind(reviewer)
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
        Ok(EntityMergeReviewOutcome::Recorded)
    }
}

#[cfg(test)]
mod tests {
    use sqlx::SqlitePool;

    use super::{EntityMergeReviewOutcome, ENTITY_MERGE_REVIEW};
    use crate::Database;

    #[sqlx::test(migrations = "./migrations")]
    async fn people_named_alike_by_different_sources_are_proposed_for_review(pool: SqlitePool) {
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
    async fn name_and_domain_candidates_enter_merge_queue_and_can_be_accepted(pool: SqlitePool) {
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
