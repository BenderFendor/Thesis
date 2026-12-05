//! Corporate-record adapter into the shared evidence spine.

use serde_json::{json, Value};

use crate::{
    stable_hash, CapturedEvidence, Database, SpineDocument, SpineStatement, StatementObject,
    StatementOutcome,
};

impl Database {
    /// Normalize and persist one corporate record and its immutable capture.
    ///
    /// Invalid records return `Ok(None)` without creating evidence rows.
    pub async fn record_corporate_evidence(
        &self,
        record: &Value,
        capture: CapturedEvidence<'_>,
        record_index: usize,
    ) -> Result<Option<StatementOutcome>, sqlx::Error> {
        let Some(fields) = thesis_ingest::corporate::normalize_corporate_record(record) else {
            return Ok(None);
        };
        let subject = self
            .resolve_external_entity_with_kind(
                &fields.subject_id_scheme,
                &fields.subject_id,
                corporate_record_kind(&fields.subject_kind),
                &fields.subject_kind,
                &fields.subject_name,
            )
            .await?;
        let object = self
            .resolve_external_entity_with_kind(
                &fields.object_id_scheme,
                &fields.object_id,
                corporate_record_kind(&fields.object_kind),
                &fields.object_kind,
                &fields.object_name,
            )
            .await?;
        let document_key = format!(
            "{}:{}:{}:{}:{record_index}",
            fields.subject_name, fields.predicate, fields.object_name, fields.lifecycle_state
        );
        let document_id = format!(
            "doc_corporate_records_{}",
            &stable_hash(&[json!(document_key)])[..28]
        );
        let statement = SpineStatement {
            document: SpineDocument {
                id: document_id,
                source_url: capture.source_url.to_owned(),
                document_type: fields.document_type,
                source_class: fields.source_class.clone(),
                title: None,
            },
            raw_snapshot: capture.raw_snapshot.to_vec(),
            retriever: "evidence_adapter.corporate_records".to_owned(),
            retriever_version: "evidence_ingest/1.0".to_owned(),
            content_type: capture.content_type.map(str::to_owned),
            locator: json!({
                "record_index": record_index,
                "locator": record.get("locator"),
                "quoted_text": fields.quoted_text
            }),
            structured_value: fields.structured_value,
            extractor: "evidence_adapter.corporate_records".to_owned(),
            extractor_version: "evidence_ingest/1.0".to_owned(),
            reviewed_by: None,
            subject_entity_id: subject,
            predicate: fields.predicate,
            object: StatementObject::Entity(object),
            qualifiers: fields.qualifiers,
            asserted_by: "evidence_adapter:corporate_records".to_owned(),
            evidence_class: fields.source_class,
            method_version: "evidence_ingest/1.0".to_owned(),
        };
        self.record_statement_at(&statement, capture.retrieved_at, capture.http_status)
            .await
            .map(Some)
    }
}
fn corporate_record_kind(entity_kind: &str) -> &'static str {
    if entity_kind == "person" {
        "person"
    } else {
        "legal_entity"
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use sqlx::SqlitePool;

    use crate::{CapturedEvidence, Database};
    #[sqlx::test(migrations = "./migrations")]
    async fn frozen_corporate_captures_replay_through_the_rust_evidence_spine(pool: SqlitePool) {
        use std::fs;
        use std::path::Path;

        let database = Database::from_pool(pool.clone());
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus");
        let manifest: Value =
            serde_json::from_slice(&fs::read(corpus.join("manifest.json")).expect("manifest"))
                .expect("valid corpus manifest");
        let mut replayed = 0;
        for case in manifest["cases"].as_array().expect("cases") {
            if case["adapter"] != "corporate_records" {
                continue;
            }
            let captures = case["captures"].as_array().expect("captures");
            for (index, record) in case["records"]
                .as_array()
                .expect("records")
                .iter()
                .enumerate()
            {
                let capture_index = record["capture_index"].as_u64().unwrap_or(0) as usize;
                let capture = captures.get(capture_index).expect("referenced capture");
                let raw = fs::read(corpus.join(capture["path"].as_str().expect("capture path")))
                    .expect("capture bytes");
                assert_eq!(
                    crate::wiki::sha256_hex(&raw),
                    capture["sha256"].as_str().expect("capture digest")
                );
                let retrieved_at = chrono::DateTime::parse_from_rfc3339(
                    capture["retrieved_at"].as_str().expect("capture timestamp"),
                )
                .expect("RFC3339 timestamp")
                .naive_utc();
                let outcome = database
                    .record_corporate_evidence(
                        record,
                        CapturedEvidence {
                            source_url: capture["source_url"].as_str().expect("source URL"),
                            raw_snapshot: &raw,
                            retrieved_at,
                            http_status: capture["http_status"]
                                .as_i64()
                                .and_then(|status| i32::try_from(status).ok()),
                            content_type: capture["content_type"].as_str(),
                        },
                        index,
                    )
                    .await
                    .expect("persist corporate record");
                assert!(outcome.is_some(), "case {}", case["case_id"]);
                replayed += 1;
            }
        }
        assert_eq!(replayed, 17);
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
                .expect("table count");
            assert_eq!(rows, replayed, "{table}");
        }
        let non_candidates: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM evidence_claims WHERE status <> 'candidate'")
                .fetch_one(&pool)
                .await
                .expect("candidate statuses");
        assert_eq!(non_candidates, 0, "replay must not auto-accept claims");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn corporate_record_adapter_persists_candidate_and_immutable_capture(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let record = json!({
            "subject_name": "Example News",
            "subject_id_scheme": "domain",
            "subject_id": "example.test",
            "object_name": "Example Holdings",
            "object_id": "holdings-1",
            "object_kind": "public_company",
            "predicate": "operated_by",
            "source_class": "own_site",
            "quoted_text": "Example News is operated by Example Holdings.",
            "locator": {"heading": "About"},
            "economic_interest_min": "12.5000"
        });
        let raw = b"immutable corporate capture";
        let retrieved_at = chrono::NaiveDate::from_ymd_opt(2024, 5, 6)
            .expect("date")
            .and_hms_opt(7, 8, 9)
            .expect("time");
        let capture = CapturedEvidence {
            source_url: "https://example.test/about",
            raw_snapshot: raw,
            retrieved_at,
            http_status: Some(200),
            content_type: Some("text/html"),
        };
        let first = database
            .record_corporate_evidence(&record, capture, 0)
            .await
            .expect("record")
            .expect("valid corporate record");
        let repeated = database
            .record_corporate_evidence(&record, capture, 0)
            .await
            .expect("repeat")
            .expect("valid corporate record");
        assert!(first.claim_created);
        assert!(!repeated.claim_created);
        assert_eq!(first.claim_id, repeated.claim_id);

        let observation: (String, Value, Value) = sqlx::query_as(
            "SELECT quoted_text, locator, structured_value FROM evidence_observations",
        )
        .fetch_one(&pool)
        .await
        .expect("observation");
        assert_eq!(
            observation.0,
            "Example News is operated by Example Holdings."
        );
        assert_eq!(observation.1["locator"]["heading"], "About");
        assert_eq!(
            observation.2["economic_interest_min"], "12.5000",
            "the original structured record remains unchanged"
        );
        let stored_capture: (Vec<u8>, chrono::NaiveDateTime, Option<i32>, String) = sqlx::query_as(
            "SELECT content_bytes, retrieved_at, http_status, content_type \
                 FROM document_snapshots",
        )
        .fetch_one(&pool)
        .await
        .expect("capture");
        assert_eq!(
            stored_capture,
            (
                raw.to_vec(),
                retrieved_at,
                Some(200),
                "text/html".to_owned()
            )
        );
        let kind: (String, String) = sqlx::query_as(
            "SELECT record_kind, entity_kind FROM evidence_entities \
             WHERE canonical_name = 'Example News'",
        )
        .fetch_one(&pool)
        .await
        .expect("subject kind");
        assert_eq!(
            kind,
            ("legal_entity".to_owned(), "publication_brand".to_owned())
        );
        let invalid = database
            .record_corporate_evidence(&json!({"subject_name": "No predicate"}), capture, 1)
            .await
            .expect("invalid record is skipped");
        assert!(invalid.is_none());
        let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM evidence_claims")
            .fetch_one(&pool)
            .await
            .expect("claim count");
        assert_eq!(claims, 1);
    }
}
