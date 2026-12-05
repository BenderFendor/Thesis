//! The evidence spine writer (plan 05 section 4.2): document, snapshot, observation, claim and the
//! link between them, written together and idempotently by content hash. Every ingestion adapter
//! goes through `record_statement`, so rows are shaped one way and the acceptance policy reads them
//! the same way whatever the source.

use serde_json::{json, Value};

use crate::{sha256_hex, Database};

/// A source document for a statement. One document per statement keeps each citation's status on
/// its own row, because acceptance reads the linked document's `source_class`.
#[derive(Clone, Debug)]
pub struct SpineDocument {
    pub id: String,
    pub source_url: String,
    pub document_type: String,
    pub source_class: String,
    pub title: Option<String>,
}

/// What a claim says about its subject: another entity, or a value (an amount, a share).
#[derive(Clone, Debug)]
pub enum StatementObject {
    Entity(String),
    Value(Value),
}

/// One extracted statement and everything that supports it.
#[derive(Clone, Debug)]
pub struct SpineStatement {
    pub document: SpineDocument,
    /// The retrieved bytes; their hash names the snapshot.
    pub raw_snapshot: Vec<u8>,
    pub retriever: String,
    pub retriever_version: String,
    pub content_type: Option<String>,
    pub locator: Value,
    pub structured_value: Value,
    pub extractor: String,
    pub extractor_version: String,
    /// Set when a reviewer (or an automatic tier that stands in for one) found the observation
    /// entails the claim; unset leaves it `unevaluated`.
    pub reviewed_by: Option<String>,
    pub subject_entity_id: String,
    pub predicate: String,
    pub object: StatementObject,
    pub qualifiers: Value,
    pub asserted_by: String,
    pub evidence_class: String,
    pub method_version: String,
}

/// Ids of what was written, and whether the claim was new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementOutcome {
    pub claim_id: String,
    pub observation_id: String,
    pub claim_created: bool,
}

/// JSON with object keys in sorted order at every depth, so equal values hash equally.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let body: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", Value::String(key.clone()), canonical(&map[key])))
                .collect();
            format!("{{{}}}", body.join(","))
        }
        Value::Array(items) => {
            format!(
                "[{}]",
                items.iter().map(canonical).collect::<Vec<_>>().join(",")
            )
        }
        other => other.to_string(),
    }
}

/// SHA-256 over the canonical JSON of `parts`, separated by the unit separator.
pub fn stable_hash(parts: &[Value]) -> String {
    let joined = parts
        .iter()
        .map(canonical)
        .collect::<Vec<_>>()
        .join("\u{1f}");
    sha256_hex(joined.as_bytes())
}

impl Database {
    /// Find the entity that carries an external identifier, or create one. Entities are never
    /// matched by name. Returns the entity id.
    pub async fn resolve_external_entity(
        &self,
        scheme: &str,
        value: &str,
        record_kind: &str,
        name: &str,
    ) -> Result<String, sqlx::Error> {
        self.resolve_external_entity_with_kind(scheme, value, record_kind, record_kind, name)
            .await
    }

    /// Resolve an external identifier while preserving a domain entity kind separately from its
    /// constrained evidence-spine record kind.
    pub async fn resolve_external_entity_with_kind(
        &self,
        scheme: &str,
        value: &str,
        record_kind: &str,
        entity_kind: &str,
        name: &str,
    ) -> Result<String, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let existing: Option<(String, String, String)> = sqlx::query_as(
            "SELECT entity_id, record_kind, entity_kind FROM entity_external_ids \
             JOIN evidence_entities ON evidence_entities.id = entity_external_ids.entity_id \
             WHERE scheme = $1 AND value = $2",
        )
        .bind(scheme)
        .bind(value)
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some((id, existing_record_kind, existing_entity_kind)) = existing {
            if existing_entity_kind == existing_record_kind && entity_kind != record_kind {
                sqlx::query(
                    "UPDATE evidence_entities SET entity_kind = $2, updated_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
                     WHERE id = $1",
                )
                .bind(&id)
                .bind(entity_kind)
                .execute(&mut *transaction)
                .await?;
            }
            transaction.commit().await?;
            return Ok(id);
        }
        let id = format!(
            "ent_{}",
            &sha256_hex(format!("{scheme}|{value}").as_bytes())[..16]
        );
        sqlx::query(
            "INSERT INTO evidence_entities (id, record_kind, entity_kind, canonical_name, status, \
                 privacy_scope, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, 'accepted', 'public', strftime('%Y-%m-%d %H:%M:%f000', 'now'), \
                 strftime('%Y-%m-%d %H:%M:%f000', 'now')) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(record_kind)
        .bind(entity_kind)
        .bind(name)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO entity_external_ids (entity_id, scheme, value, merge_authority, created_at) \
             VALUES ($1, $2, $3, 'candidate_only', strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
             ON CONFLICT (scheme, value) DO NOTHING",
        )
        .bind(&id)
        .bind(scheme)
        .bind(value)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(id)
    }

    /// Attach an external identifier to an entity. An identifier already held by another entity
    /// stays where it is: merging is a resolution decision, not an insert side effect.
    pub async fn attach_external_id(
        &self,
        entity_id: &str,
        scheme: &str,
        value: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO entity_external_ids (entity_id, scheme, value, merge_authority, created_at) \
             VALUES ($1, $2, $3, 'candidate_only', strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
             ON CONFLICT (scheme, value) DO NOTHING",
        )
        .bind(entity_id)
        .bind(scheme)
        .bind(value)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    /// Every identifier in one of `schemes`: `(scheme, value, entity id)`.
    pub async fn external_ids_in_schemes(
        &self,
        schemes: &[&str],
    ) -> Result<Vec<(String, String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT scheme, value, entity_id FROM entity_external_ids WHERE scheme IN (SELECT value FROM json_each($1)) \
             ORDER BY scheme, value",
        )
        .bind(sqlx::types::Json(schemes))
        .fetch_all(&self.reader)
        .await
    }

    /// Whether `source` has ever recorded a check of `key`.
    pub async fn source_checked(&self, source: &str, key: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM source_checks WHERE source = $1 AND key = $2)",
        )
        .bind(source)
        .bind(key)
        .fetch_one(&self.reader)
        .await
    }

    /// Canonical names of the given entities, keyed by entity id.
    pub async fn entity_names(
        &self,
        entity_ids: &[String],
    ) -> Result<std::collections::HashMap<String, String>, sqlx::Error> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, canonical_name FROM evidence_entities WHERE id IN (SELECT value FROM json_each($1))")
                .bind(sqlx::types::Json(entity_ids))
                .fetch_all(&self.reader)
                .await?;
        Ok(rows.into_iter().collect())
    }

    /// Replace an entity name that is only an identifier placeholder (such as a bare QID recorded
    /// before a label was known). A real name is never overwritten.
    pub async fn replace_placeholder_name(
        &self,
        entity_id: &str,
        placeholder: &str,
        name: &str,
    ) -> Result<bool, sqlx::Error> {
        let result = sqlx::query(
            "UPDATE evidence_entities SET canonical_name = $3, updated_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
             WHERE id = $1 AND canonical_name = $2",
        )
        .bind(entity_id)
        .bind(placeholder)
        .bind(name)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Record the classes (Wikidata "instance of" items) a source gives an entity.
    pub async fn add_entity_classes(
        &self,
        entity_id: &str,
        classes: &[String],
    ) -> Result<(), sqlx::Error> {
        for class in classes {
            sqlx::query(
                "INSERT INTO entity_classes (entity_id, class_qid) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(entity_id)
            .bind(class)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// Every entity's classes, keyed by entity id.
    pub async fn entity_class_map(
        &self,
    ) -> Result<std::collections::HashMap<String, Vec<String>>, sqlx::Error> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT entity_id, class_qid FROM entity_classes ORDER BY entity_id, class_qid",
        )
        .fetch_all(&self.reader)
        .await?;
        let mut map = std::collections::HashMap::<String, Vec<String>>::new();
        for (entity, class) in rows {
            map.entry(entity).or_default().push(class);
        }
        Ok(map)
    }

    /// Entities with an identifier of `scheme` that `source` has not been asked about within
    /// `fresh_days`: `(entity id, identifier)`, never-checked first.
    pub async fn identifiers_to_check(
        &self,
        source: &str,
        scheme: &str,
        fresh_days: i32,
        limit: i64,
    ) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT x.entity_id, x.value FROM entity_external_ids x \
             LEFT JOIN source_checks c ON c.source = $1 AND c.key = x.value \
             WHERE x.scheme = $2 AND (c.key IS NULL OR c.checked_at < strftime('%Y-%m-%d %H:%M:%f000', 'now', '-' || $3 || ' days')) \
             ORDER BY c.checked_at NULLS FIRST, x.value LIMIT $4",
        )
        .bind(source)
        .bind(scheme)
        .bind(fresh_days)
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }

    pub async fn mark_checked(
        &self,
        source: &str,
        key: &str,
        outcome: &str,
        detail: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO source_checks (source, key, outcome, detail) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (source, key) DO UPDATE SET checked_at = strftime('%Y-%m-%d %H:%M:%f000', 'now'), outcome = EXCLUDED.outcome, \
                 detail = EXCLUDED.detail",
        )
        .bind(source)
        .bind(key)
        .bind(outcome)
        .bind(detail)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    /// Items walked within `fresh_days` days; they are skipped by the walker.
    pub async fn recently_walked_qids(&self, fresh_days: i32) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT qid FROM wikidata_walks WHERE walked_at > strftime('%Y-%m-%d %H:%M:%f000', 'now', '-' || $1 || ' days')",
        )
        .bind(fresh_days)
        .fetch_all(&self.reader)
        .await
    }

    pub async fn mark_qid_walked(
        &self,
        qid: &str,
        statements: i32,
        accepted: i32,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO wikidata_walks (qid, statements, accepted) VALUES ($1, $2, $3) \
             ON CONFLICT (qid) DO UPDATE SET walked_at = strftime('%Y-%m-%d %H:%M:%f000', 'now'), statements = EXCLUDED.statements, \
                 accepted = EXCLUDED.accepted",
        )
        .bind(qid)
        .bind(statements)
        .bind(accepted)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    /// Owner entities already recorded for `entity_id` that carry a Wikidata item, so a walk can
    /// continue upward from an item that was read on an earlier run.
    pub async fn recorded_owner_qids(
        &self,
        entity_id: &str,
    ) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT DISTINCT o.entity_id, o.value FROM evidence_claims c \
             JOIN entity_external_ids o ON o.entity_id = c.object_entity_id AND o.scheme = 'wikidata_qid' \
             WHERE c.subject_entity_id = $1 AND c.predicate = 'directly_owns'",
        )
        .bind(entity_id)
        .fetch_all(&self.reader)
        .await
    }

    /// Publication entities that carry a Wikidata item: `(entity id, qid)`.
    pub async fn publications_with_qid(&self) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT e.id, x.value FROM evidence_entities e \
             JOIN entity_external_ids x ON x.entity_id = e.id AND x.scheme = 'wikidata_qid' \
             WHERE e.record_kind = 'publication' ORDER BY e.canonical_name",
        )
        .fetch_all(&self.reader)
        .await
    }

    /// Write one statement and its support using the current time as its capture timestamp.
    /// Re-recording the same statement changes nothing and returns the same ids.
    pub async fn record_statement(
        &self,
        statement: &SpineStatement,
    ) -> Result<StatementOutcome, sqlx::Error> {
        self.record_statement_at(statement, chrono::Utc::now().naive_utc(), None)
            .await
    }

    /// Write a statement using immutable capture metadata from a previously fetched response.
    pub async fn record_statement_at(
        &self,
        statement: &SpineStatement,
        retrieved_at: chrono::NaiveDateTime,
        http_status: Option<i32>,
    ) -> Result<StatementOutcome, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let document = &statement.document;
        sqlx::query(
            "INSERT INTO evidence_documents (id, source_url, document_type, title, source_class, created_at) \
             VALUES ($1, $2, $3, $4, $5, strftime('%Y-%m-%d %H:%M:%f000', 'now')) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&document.id)
        .bind(&document.source_url)
        .bind(&document.document_type)
        .bind(document.title.as_deref())
        .bind(&document.source_class)
        .execute(&mut *transaction)
        .await?;

        let sha = sha256_hex(&statement.raw_snapshot);
        let snapshot_id = format!("snap_{}", &sha[..32]);
        sqlx::query(
            "INSERT INTO document_snapshots (id, document_id, sha256_raw, storage_path, retrieved_at, \
                 http_status, content_type, retriever, retriever_version, response_headers, created_at, content_bytes) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, '{}', \
                 strftime('%Y-%m-%d %H:%M:%f000', 'now'), $10) ON CONFLICT (id) DO UPDATE \
                 SET content_bytes = COALESCE(document_snapshots.content_bytes, EXCLUDED.content_bytes)",
        )
        .bind(&snapshot_id)
        .bind(&document.id)
        .bind(&sha)
        .bind(format!("ingest://{}/{sha}", document.id))
        .bind(retrieved_at)
        .bind(http_status)
        .bind(statement.content_type.as_deref())
        .bind(&statement.retriever)
        .bind(&statement.retriever_version)
        .bind(&statement.raw_snapshot)
        .execute(&mut *transaction)
        .await?;

        // Snapshots are content-addressed, so identical bytes for two documents are one row. Judging
        // the second document's evidence by the first document's source class would be wrong, so
        // refuse rather than attach it.
        let owner: String =
            sqlx::query_scalar("SELECT document_id FROM document_snapshots WHERE id = $1")
                .bind(&snapshot_id)
                .fetch_one(&mut *transaction)
                .await?;
        if owner != document.id {
            return Err(sqlx::Error::Protocol(format!(
                "snapshot {snapshot_id} already belongs to document {owner}; document {} carries identical bytes",
                document.id
            )));
        }

        let observation_id = format!(
            "obs_{}",
            &stable_hash(&[
                json!(snapshot_id),
                statement.locator.clone(),
                Value::Null,
                statement.structured_value.clone(),
            ])[..32]
        );
        sqlx::query(
            "INSERT INTO evidence_observations (id, snapshot_id, locator, quoted_text, structured_value, extractor, \
                 extractor_version, entailment, reviewed_by, reviewed_at, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, \
                 CASE WHEN $8 IS NULL THEN 'unevaluated' ELSE 'reviewed_yes' END, $8, \
                 CASE WHEN $8 IS NULL THEN NULL ELSE strftime('%Y-%m-%d %H:%M:%f000', 'now') END, \
                 strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
             ON CONFLICT (id) DO UPDATE SET entailment = 'reviewed_yes', reviewed_by = EXCLUDED.reviewed_by, \
                 reviewed_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
             WHERE evidence_observations.entailment <> 'reviewed_yes' AND EXCLUDED.reviewed_by IS NOT NULL",
        )
        .bind(&observation_id)
        .bind(&snapshot_id)
        .bind(sqlx::types::Json(&statement.locator))
        .bind(
            statement
                .locator
                .get("excerpt")
                .or_else(|| statement.locator.get("quoted_text"))
                .and_then(Value::as_str),
        )
        .bind(sqlx::types::Json(&statement.structured_value))
        .bind(&statement.extractor)
        .bind(&statement.extractor_version)
        .bind(statement.reviewed_by.as_deref())
        .execute(&mut *transaction)
        .await?;

        let (object_entity, object_value) = match &statement.object {
            StatementObject::Entity(id) => (Some(id.as_str()), None),
            StatementObject::Value(value) => (None, Some(value.clone())),
        };
        let claim_hash = stable_hash(&[
            json!(statement.subject_entity_id),
            json!(statement.predicate),
            json!(object_entity),
            object_value.clone().unwrap_or(Value::Null),
            statement.qualifiers.clone(),
            json!(statement.method_version),
        ]);
        let claim_id = format!("claim_{}", &claim_hash[..32]);
        let claim_created = sqlx::query(
            "INSERT INTO evidence_claims (id, subject_entity_id, predicate, object_entity_id, qualifiers, \
                 recorded_at, asserted_by, evidence_class, status, method_version, claim_hash, object_value) \
             VALUES ($1, $2, $3, $4, $5, strftime('%Y-%m-%d %H:%M:%f000', 'now'), $6, $7, 'candidate', $8, $9, $10) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(&claim_id)
        .bind(&statement.subject_entity_id)
        .bind(&statement.predicate)
        .bind(object_entity)
        .bind(sqlx::types::Json(&statement.qualifiers))
        .bind(&statement.asserted_by)
        .bind(&statement.evidence_class)
        .bind(&statement.method_version)
        .bind(&claim_hash)
        .bind(object_value.as_ref().map(sqlx::types::Json))
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            > 0;
        let inserted_link = sqlx::query(
            "INSERT INTO claim_evidence_links (claim_id, observation_id, role, created_at) \
             VALUES ($1, $2, 'supporting', strftime('%Y-%m-%d %H:%M:%f000', 'now')) ON CONFLICT DO NOTHING",
        )
        .bind(&claim_id)
        .bind(&observation_id)
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            > 0;
        if inserted_link {
            sqlx::query(
                "UPDATE evidence_claims SET status = 'candidate' \
                 WHERE id = $1 AND status = 'rejected' AND retracted_at IS NULL",
            )
            .bind(&claim_id)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(StatementOutcome {
            claim_id,
            observation_id,
            claim_created,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::{stable_hash, SpineDocument, SpineStatement, StatementObject};
    use crate::Database;

    fn statement(subject: &str, object: &str, referenced: bool) -> SpineStatement {
        SpineStatement {
            document: SpineDocument {
                id: "doc_test_1".to_owned(),
                source_url: "https://www.wikidata.org/wiki/Q1#S1".to_owned(),
                document_type: "wikidata_statement".to_owned(),
                source_class: if referenced {
                    "wikidata_referenced_statement"
                } else {
                    "third_party_assessment"
                }
                .to_owned(),
                title: Some("Wikidata item Q1, property P127".to_owned()),
            },
            raw_snapshot: br#"{"qid":"Q1","property":"P127"}"#.to_vec(),
            retriever: "test".to_owned(),
            retriever_version: "1".to_owned(),
            content_type: Some("application/json".to_owned()),
            locator: json!({ "property": "P127", "statement_id": "S1" }),
            structured_value: json!({ "subject_qid": "Q1", "object_qid": "Q2", "referenced": referenced }),
            extractor: "test".to_owned(),
            extractor_version: "1".to_owned(),
            reviewed_by: referenced.then(|| "evidence_ingest:test".to_owned()),
            subject_entity_id: subject.to_owned(),
            predicate: "directly_owns".to_owned(),
            object: StatementObject::Entity(object.to_owned()),
            qualifiers: json!({ "direct": true, "interest": "economic" }),
            asserted_by: "evidence_ingest:test".to_owned(),
            evidence_class: if referenced {
                "wikidata_referenced_statement"
            } else {
                "third_party_assessment"
            }
            .to_owned(),
            method_version: "test/1".to_owned(),
        }
    }

    #[test]
    fn the_hash_ignores_key_order_at_every_depth() {
        let a = stable_hash(&[json!({ "b": 1, "a": { "y": 2, "x": 3 } }), json!("p")]);
        let b = stable_hash(&[json!({ "a": { "x": 3, "y": 2 }, "b": 1 }), json!("p")]);
        assert_eq!(a, b);
        assert_ne!(a, stable_hash(&[json!({ "a": 1 }), json!("p")]));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_placeholder_name_is_replaced_but_a_real_name_is_kept(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let entity = database
            .resolve_external_entity("wikidata_qid", "Q49653", "legal_entity", "Q49653")
            .await
            .expect("entity");
        assert!(database
            .replace_placeholder_name(&entity, "Q49653", "ARD")
            .await
            .expect("rename"));
        assert!(!database
            .replace_placeholder_name(&entity, "Q49653", "Other")
            .await
            .expect("second rename"));
        let name: String =
            sqlx::query_scalar("SELECT canonical_name FROM evidence_entities WHERE id = $1")
                .bind(&entity)
                .fetch_one(&pool)
                .await
                .expect("name");
        assert_eq!(name, "ARD");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn recording_is_idempotent_and_a_referenced_claim_materializes_under_the_real_policy(
        pool: SqlitePool,
    ) {
        let database = Database::from_pool(pool.clone());
        let outlet = database
            .resolve_external_entity("wikidata_qid", "Q1", "publication", "Outlet")
            .await
            .expect("outlet");
        let owner = database
            .resolve_external_entity("wikidata_qid", "Q2", "legal_entity", "Owner Inc")
            .await
            .expect("owner");
        assert_eq!(
            database
                .resolve_external_entity("wikidata_qid", "Q2", "legal_entity", "Other Name")
                .await
                .expect("again"),
            owner,
            "an identifier finds its entity, never a name"
        );

        let first = database
            .record_statement(&statement(&outlet, &owner, true))
            .await
            .expect("record");
        let again = database
            .record_statement(&statement(&outlet, &owner, true))
            .await
            .expect("again");
        assert!(first.claim_created && !again.claim_created);
        assert_eq!(
            (first.claim_id.clone(), first.observation_id.clone()),
            (again.claim_id, again.observation_id)
        );
        for table in [
            "evidence_documents",
            "document_snapshots",
            "evidence_observations",
            "evidence_claims",
            "claim_evidence_links",
        ] {
            let rows: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
                .fetch_one(&pool)
                .await
                .expect("count");
            assert_eq!(rows, 1, "{table}");
        }

        let relationship = database
            .materialize_claim(&first.claim_id, "evidence_ingest:test", false)
            .await
            .expect("a cited, reviewed Wikidata statement passes the acceptance policy");
        assert_eq!(relationship.predicate, "directly_owns");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn captured_metadata_and_domain_entity_kinds_survive_spine_writes(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let entity = database
            .resolve_external_entity_with_kind(
                "corporate_test",
                "publication-1",
                "legal_entity",
                "publication_brand",
                "Example Brand",
            )
            .await
            .expect("entity");
        let kinds: (String, String) =
            sqlx::query_as("SELECT record_kind, entity_kind FROM evidence_entities WHERE id = $1")
                .bind(&entity)
                .fetch_one(&pool)
                .await
                .expect("entity kinds");
        assert_eq!(
            kinds,
            ("legal_entity".to_owned(), "publication_brand".to_owned())
        );

        let promoted = database
            .resolve_external_entity("corporate_test", "publication-2", "legal_entity", "Second")
            .await
            .expect("generic entity");
        assert_eq!(
            database
                .resolve_external_entity_with_kind(
                    "corporate_test",
                    "publication-2",
                    "legal_entity",
                    "publication_brand",
                    "Second",
                )
                .await
                .expect("promoted entity"),
            promoted
        );
        let promoted_kind: String =
            sqlx::query_scalar("SELECT entity_kind FROM evidence_entities WHERE id = $1")
                .bind(promoted)
                .fetch_one(&pool)
                .await
                .expect("promoted kind");
        assert_eq!(promoted_kind, "publication_brand");

        let other = database
            .resolve_external_entity("corporate_test", "person-1", "person", "Reporter")
            .await
            .expect("other endpoint");
        let mut statement = statement(&entity, &other, true);
        statement.document.id = "doc_captured_metadata".to_owned();
        statement.raw_snapshot = br#"{"captured":true}"#.to_vec();
        let retrieved_at = chrono::NaiveDate::from_ymd_opt(2024, 5, 6)
            .expect("date")
            .and_hms_opt(7, 8, 9)
            .expect("time");
        database
            .record_statement_at(&statement, retrieved_at, Some(206))
            .await
            .expect("record captured statement");
        let captured: (chrono::NaiveDateTime, Option<i32>) = sqlx::query_as(
            "SELECT retrieved_at, http_status FROM document_snapshots WHERE document_id = $1",
        )
        .bind(&statement.document.id)
        .fetch_one(&pool)
        .await
        .expect("snapshot metadata");
        assert_eq!(captured, (retrieved_at, Some(206)));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unreferenced_statement_stays_a_candidate_the_policy_refuses(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let outlet = database
            .resolve_external_entity("wikidata_qid", "Q1", "publication", "Outlet")
            .await
            .expect("outlet");
        let owner = database
            .resolve_external_entity("wikidata_qid", "Q2", "legal_entity", "Owner Inc")
            .await
            .expect("owner");
        let recorded = database
            .record_statement(&statement(&outlet, &owner, false))
            .await
            .expect("record");
        let refused = database
            .materialize_claim(&recorded.claim_id, "evidence_ingest:test", false)
            .await;
        assert!(
            refused.is_err(),
            "third-party assessment evidence cannot establish an accepted fact"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn bridge_identifiers_are_listed_by_scheme_and_checks_are_remembered(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let outlet = database
            .resolve_external_entity("domain", "example.org", "publication", "Outlet")
            .await
            .expect("outlet");
        database
            .resolve_external_entity("wikidata_qid", "Q9", "legal_entity", "Other")
            .await
            .expect("other");
        let listed = database
            .external_ids_in_schemes(&["domain", "cik"])
            .await
            .expect("list");
        assert_eq!(
            listed,
            vec![("domain".to_owned(), "example.org".to_owned(), outlet)]
        );
        assert!(!database.source_checked("test", "k").await.expect("check"));
        database
            .mark_checked("test", "k", "imported", None)
            .await
            .expect("mark");
        assert!(database.source_checked("test", "k").await.expect("check"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reviewed_registry_filing_is_accepted_once_however_often_it_is_recorded(
        pool: SqlitePool,
    ) {
        let database = Database::from_pool(pool.clone());
        let child = database
            .resolve_external_entity("lei", "A", "legal_entity", "Child")
            .await
            .expect("child");
        let owner = database
            .resolve_external_entity("lei", "B", "legal_entity", "Parent")
            .await
            .expect("parent");
        let mut registry = statement(&child, &owner, true);
        registry.document.source_class = "registry_filing".to_owned();
        registry.evidence_class = "registry_filing".to_owned();
        registry.qualifiers = json!({ "direct": true, "interest": "accounting_consolidation" });
        for _ in 0..2 {
            let recorded = database.record_statement(&registry).await.expect("record");
            database
                .materialize_claim(&recorded.claim_id, "evidence_ingest:gleif", false)
                .await
                .expect("a reviewed registry filing passes the acceptance policy");
        }
        let accepted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accepted_relationships")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(accepted, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_government_record_value_claim_is_accepted_as_an_attribute_and_an_assessment_is_not(
        pool: SqlitePool,
    ) {
        let database = Database::from_pool(pool.clone());
        let outlet = database
            .resolve_external_entity("ein", "520907625", "publication", "NPR") // clean-room-allow
            .await
            .expect("outlet");
        let mut revenue = statement(&outlet, "unused", true);
        revenue.document.source_class = "government_record".to_owned();
        revenue.evidence_class = "government_record".to_owned();
        revenue.predicate = "revenue_share".to_owned();
        revenue.object = super::StatementObject::Value(
            json!({ "stream": "program_service_revenue", "amount": 5, "total_revenue": 10 }),
        );
        let recorded = database.record_statement(&revenue).await.expect("record");
        database
            .accept_attribute_claim(&recorded.claim_id, "evidence_ingest:test")
            .await
            .expect("accepted");
        let status: String = sqlx::query_scalar("SELECT status FROM evidence_claims WHERE id = $1")
            .bind(&recorded.claim_id)
            .fetch_one(&pool)
            .await
            .expect("status");
        assert_eq!(status, "accepted");
        let relationships: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accepted_relationships")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(
            relationships, 0,
            "an attribute never becomes a relationship"
        );

        let mut assessed = revenue.clone();
        assessed.document.id = "doc_assessed".to_owned();
        assessed.document.source_class = "third_party_assessment".to_owned();
        assessed.evidence_class = "third_party_assessment".to_owned();
        assessed.object = super::StatementObject::Value(
            json!({ "stream": "advertising", "amount": 1, "total_revenue": 10 }),
        );
        let identical = database.record_statement(&assessed).await;
        assert!(
            identical.is_err(),
            "identical bytes under another document are refused, not misattributed"
        );
        assessed.raw_snapshot = br#"{"assessed":true}"#.to_vec();
        let weak = database.record_statement(&assessed).await.expect("record");
        assert!(database
            .accept_attribute_claim(&weak.claim_id, "evidence_ingest:test")
            .await
            .is_err());
        let entity_claim = database
            .record_statement(&statement(&outlet, &outlet, true))
            .await
            .expect("record");
        assert!(
            database
                .accept_attribute_claim(&entity_claim.claim_id, "evidence_ingest:test")
                .await
                .is_err(),
            "entity claims use materialize_claim"
        );
    }
}
