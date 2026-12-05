//! Durable funding-source payload cache, used by public-source adapters for offline replay.

use crate::Database;
use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

#[derive(Clone, Debug, FromRow)]
pub struct FundingEvidenceRecord {
    pub claim_id: String,
    pub subject_entity_id: String,
    pub funder_entity_id: String,
    pub funder_name: String,
    pub claim_status: String,
    pub document_type: String,
    pub source_class: String,
    pub source_url: String,
    pub qualifiers: Json<Value>,
}

/// One stored funded-by claim and its linked source observations for a requested entity.
#[derive(Clone, Debug, FromRow)]
pub struct FunderDisclosureRecord {
    pub claim_id: String,
    pub subject_entity_id: String,
    pub funder_entity_id: String,
    pub funder_name: String,
    pub claim_status: String,
    pub qualifiers: Json<Value>,
    pub observation_id: Option<String>,
    pub snapshot_id: Option<String>,
    pub sha256: Option<String>,
    pub locator: Option<Json<Value>>,
    pub excerpt: Option<String>,
    pub source_class: Option<String>,
    pub source_url: Option<String>,
}

#[derive(Clone, Debug, FromRow)]
pub struct DisclosureCountryEvent {
    pub id: i64,
    pub title: Option<String>,
    pub url: Option<String>,
    pub actor1_country: String,
    pub actor2_country: String,
    pub event_root_code: Option<String>,
    pub published_at: Option<chrono::NaiveDateTime>,
}

#[derive(Clone, Debug, FromRow)]
pub struct FundingSourceCacheRecord {
    pub source: String,
    pub cache_key: String,
    pub request_url: String,
    pub response_status: i32,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub sha256_raw: String,
    pub body: Vec<u8>,
    pub provenance: Json<Value>,
    pub retrieved_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Debug)]
pub struct FundingSourceCacheWrite<'a> {
    pub source: &'a str,
    pub cache_key: &'a str,
    pub request_url: &'a str,
    pub response_status: i32,
    pub content_type: Option<&'a str>,
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
    pub sha256_raw: &'a str,
    pub body: &'a [u8],
    pub provenance: &'a Value,
}

impl Database {
    /// Existing entities indexed by exact external identifiers; never resolves or creates by name.
    pub async fn funding_entities_by_external_ids(
        &self,
        scheme: &str,
        values: &[String],
    ) -> Result<std::collections::HashMap<String, String>, sqlx::Error> {
        if values.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT value, entity_id FROM entity_external_ids \
             WHERE scheme = $1 AND value IN (SELECT value FROM json_each($2)) ORDER BY value, entity_id",
        )
        .bind(scheme)
        .bind(sqlx::types::Json(values))
        .fetch_all(&self.reader)
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// All values for an identifier scheme, ordered for bounded adapter batches.
    pub async fn funding_identifier_page(
        &self,
        scheme: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT entity_id, value FROM entity_external_ids \
             WHERE scheme = $1 ORDER BY value, entity_id LIMIT $2 OFFSET $3",
        )
        .bind(scheme)
        .bind(limit.clamp(1, 1_000))
        .bind(offset.max(0))
        .fetch_all(&self.reader)
        .await
    }
    /// Evidence-backed funder claims on the supplied outlet/owner entities.
    pub async fn funding_evidence_for_subjects(
        &self,
        subject_entity_ids: &[String],
    ) -> Result<Vec<FundingEvidenceRecord>, sqlx::Error> {
        if subject_entity_ids.is_empty() {
            return Ok(Vec::new());
        }
        sqlx::query_as::<_, FundingEvidenceRecord>(
            "SELECT * FROM ( \
             SELECT claim.id AS claim_id, claim.subject_entity_id, \
                    claim.object_entity_id AS funder_entity_id, funder.canonical_name AS funder_name, \
                    claim.status AS claim_status, document.document_type, document.source_class, \
                    document.source_url, claim.qualifiers, \
                    ROW_NUMBER() OVER (PARTITION BY claim.id ORDER BY \
                        CASE WHEN document.document_type LIKE 'fara%' THEN 0 ELSE 1 END, \
                        CASE WHEN document.source_class = 'government_record' THEN 0 ELSE 1 END, \
                        document.id) AS preferred \
             FROM evidence_claims AS claim \
             JOIN evidence_entities AS funder ON funder.id = claim.object_entity_id \
             JOIN claim_evidence_links AS link ON link.claim_id = claim.id \
             JOIN evidence_observations AS observation ON observation.id = link.observation_id \
             JOIN document_snapshots AS snapshot ON snapshot.id = observation.snapshot_id \
             JOIN evidence_documents AS document ON document.id = snapshot.document_id \
             WHERE claim.predicate = 'funded_by' AND claim.retracted_at IS NULL \
               AND claim.status IN ('accepted', 'candidate') \
               AND claim.subject_entity_id IN (SELECT value FROM json_each($1)) \
               AND (claim.status = 'accepted' OR document.source_class IN \
                    ('government_record', 'grantor_record', 'audited_statement', \
                     'appropriation_record', 'wikidata_referenced_statement', 'own_site')) \
             ) WHERE preferred = 1 ORDER BY claim_id",
        )
        .bind(sqlx::types::Json(subject_entity_ids))
        .fetch_all(&self.reader)
        .await
    }
    /// Return funded-by claims for one exact subject, with each stored snapshot observation.
    /// Candidates are visible only when at least one observation meets the funded-by policy's
    /// evidence-class gate; accepted claims retain their linked provenance for review.
    pub async fn funder_disclosure_for_entity(
        &self,
        entity_id: &str,
    ) -> Result<Vec<FunderDisclosureRecord>, sqlx::Error> {
        let allowed_classes = thesis_evidence::policy_for("funded_by")
            .map(|policy| policy.allowed_evidence_classes.clone())
            .unwrap_or_default();
        sqlx::query_as::<_, FunderDisclosureRecord>(
            "SELECT claim.id AS claim_id, claim.subject_entity_id, \
                    claim.object_entity_id AS funder_entity_id, funder.canonical_name AS funder_name, \
                    claim.status AS claim_status, claim.qualifiers, observation.id AS observation_id, \
                    snapshot.id AS snapshot_id, snapshot.sha256_raw AS sha256, observation.locator, \
                    observation.quoted_text AS excerpt, document.source_class, document.source_url \
             FROM evidence_claims AS claim \
             JOIN evidence_entities AS funder ON funder.id = claim.object_entity_id \
             LEFT JOIN claim_evidence_links AS link ON link.claim_id = claim.id \
             LEFT JOIN evidence_observations AS observation ON observation.id = link.observation_id \
             LEFT JOIN document_snapshots AS snapshot ON snapshot.id = observation.snapshot_id \
             LEFT JOIN evidence_documents AS document ON document.id = snapshot.document_id \
             WHERE claim.predicate = 'funded_by' AND claim.retracted_at IS NULL \
               AND claim.status IN ('accepted', 'candidate') AND claim.subject_entity_id = $1 \
               AND (claim.status = 'accepted' OR EXISTS ( \
                   SELECT 1 FROM claim_evidence_links AS candidate_link \
                   JOIN evidence_observations AS candidate_observation \
                     ON candidate_observation.id = candidate_link.observation_id \
                   JOIN document_snapshots AS candidate_snapshot \
                     ON candidate_snapshot.id = candidate_observation.snapshot_id \
                   JOIN evidence_documents AS candidate_document \
                     ON candidate_document.id = candidate_snapshot.document_id \
                   WHERE candidate_link.claim_id = claim.id \
                     AND candidate_document.source_class IN (SELECT value FROM json_each($2)) \
               )) \
             ORDER BY claim.id, snapshot.id NULLS LAST, observation.id NULLS LAST",
        )
        .bind(entity_id)
        .bind(sqlx::types::Json(allowed_classes))
        .fetch_all(&self.reader)
        .await
    }

    /// Match only GDELT events between two requested countries; codes must be canonical GDELT alpha-3.
    pub async fn disclosure_country_events(
        &self,
        gdelt_codes: &[String],
        since: chrono::NaiveDateTime,
        limit: i64,
    ) -> Result<Vec<DisclosureCountryEvent>, sqlx::Error> {
        if gdelt_codes.len() < 2 {
            return Ok(Vec::new());
        }
        sqlx::query_as::<_, DisclosureCountryEvent>(
            "SELECT id, title, url, actor1_country, actor2_country, \
                    event_root_code, published_at \
             FROM gdelt_events \
             WHERE published_at >= $1 AND actor1_country IN (SELECT value FROM json_each($2)) \
               AND actor2_country IN (SELECT value FROM json_each($2)) AND actor1_country <> actor2_country \
               AND CAST(NULLIF(event_root_code, '') AS FLOAT) BETWEEN 14 AND 20 \
             ORDER BY published_at DESC, id DESC LIMIT $3",
        )
        .bind(since)
        .bind(sqlx::types::Json(gdelt_codes))
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.reader)
        .await
    }

    /// Return the latest recorded response for one public source cache key.
    pub async fn funding_source_cache(
        &self,
        source: &str,
        cache_key: &str,
    ) -> Result<Option<FundingSourceCacheRecord>, sqlx::Error> {
        sqlx::query_as(
            "SELECT source, cache_key, request_url, response_status, content_type, etag, \
                    last_modified, sha256_raw, body, provenance, retrieved_at \
             FROM funding_source_cache WHERE source = $1 AND cache_key = $2",
        )
        .bind(source)
        .bind(cache_key)
        .fetch_optional(&self.reader)
        .await
    }

    /// Atomically replace a cache entry with a successfully retrieved response and its provenance.
    pub async fn store_funding_source_cache(
        &self,
        write: &FundingSourceCacheWrite<'_>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO funding_source_cache \
                 (source, cache_key, request_url, response_status, content_type, etag, \
                  last_modified, sha256_raw, body, provenance, retrieved_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
             ON CONFLICT (source, cache_key) DO UPDATE SET \
                 request_url = EXCLUDED.request_url, response_status = EXCLUDED.response_status, \
                 content_type = EXCLUDED.content_type, etag = EXCLUDED.etag, \
                 last_modified = EXCLUDED.last_modified, sha256_raw = EXCLUDED.sha256_raw, \
                 body = EXCLUDED.body, provenance = EXCLUDED.provenance, \
                 retrieved_at = EXCLUDED.retrieved_at",
        )
        .bind(write.source)
        .bind(write.cache_key)
        .bind(write.request_url)
        .bind(write.response_status)
        .bind(write.content_type)
        .bind(write.etag)
        .bind(write.last_modified)
        .bind(write.sha256_raw)
        .bind(write.body)
        .bind(Json(write.provenance))
        .execute(&self.pool)
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::FundingSourceCacheWrite;
    use crate::Database;

    #[sqlx::test(migrations = "./migrations")]
    async fn funding_cache_keeps_body_and_provenance_for_offline_replay(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let first = FundingSourceCacheWrite {
            source: "test_source",
            cache_key: "record-1",
            request_url: "https://records.example/1",
            response_status: 200,
            content_type: Some("application/json"),
            etag: Some("v1"),
            last_modified: None,
            sha256_raw: "aabb",
            body: br#"{"value":1}"#,
            provenance: &json!({"license": "public_domain", "fixture": true}),
        };
        database
            .store_funding_source_cache(&first)
            .await
            .expect("cache write");
        let cached = database
            .funding_source_cache("test_source", "record-1")
            .await
            .expect("cache read")
            .expect("cached record");
        assert_eq!(cached.body, first.body);
        assert_eq!(cached.provenance.0["license"], "public_domain");
    }
}
