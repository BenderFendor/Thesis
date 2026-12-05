//! Captured broadcast-registry and sponsorship disclosures written to the evidence spine.

use serde_json::{json, Value};

use crate::{
    stable_hash, CapturedEvidence, Database, SpineDocument, SpineStatement, StatementObject,
    StatementOutcome,
};

impl Database {
    /// Normalize and persist one FCC station ownership or political-file record.
    pub async fn record_fcc_evidence(
        &self,
        record: &Value,
        capture: CapturedEvidence<'_>,
        record_index: usize,
    ) -> Result<Option<StatementOutcome>, sqlx::Error> {
        let facility_id = text(record, "facility_id");
        if facility_id.is_empty() {
            return Ok(None);
        }
        let call_sign = nonempty_or(text(record, "call_sign"), &facility_id);
        let record_type = nonempty_or(text(record, "record_type"), "ownership");
        let station = self
            .resolve_external_entity_with_kind(
                "fcc_facility_id",
                &facility_id,
                "legal_entity",
                "broadcast_station",
                &call_sign,
            )
            .await?;
        let (predicate, object, source_class) = if record_type == "ownership" {
            let owner_name = text(record, "owner_name");
            if owner_name.is_empty() {
                return Ok(None);
            }
            let owner_id = nonempty_or(text(record, "owner_frn"), &owner_name);
            let owner = self
                .resolve_external_entity_with_kind(
                    "fcc_frn",
                    &owner_id,
                    "legal_entity",
                    "legal_entity",
                    &owner_name,
                )
                .await?;
            ("directly_owns", owner, "fcc_filing")
        } else {
            let buyer_name = text(record, "buyer_name");
            if buyer_name.is_empty() {
                return Ok(None);
            }
            let buyer_id = nonempty_or(text(record, "buyer_id"), &buyer_name);
            let buyer = self
                .resolve_external_entity_with_kind(
                    "fcc_political_buyer",
                    &buyer_id,
                    "legal_entity",
                    "legal_entity",
                    &buyer_name,
                )
                .await?;
            ("political_ad_purchase", buyer, "fcc_political_file")
        };
        let filing_id = text(record, "filing_id");
        let document_key = format!(
            "{facility_id}:{record_type}:{}",
            nonempty_or(filing_id, &record_index.to_string())
        );
        let document_id = format!("doc_fcc_{}", &stable_hash(&[json!(document_key)])[..28]);
        let amount = record.get("amount").and_then(decimal_text);
        let currency = amount.as_ref().map(|_| "USD");
        let statement = SpineStatement {
            document: SpineDocument {
                id: document_id,
                source_url: capture.source_url.to_owned(),
                document_type: format!("fcc_{record_type}_record"),
                source_class: source_class.to_owned(),
                title: None,
            },
            raw_snapshot: capture.raw_snapshot.to_vec(),
            retriever: "evidence_adapter.fcc".to_owned(),
            retriever_version: "evidence_ingest/1.0".to_owned(),
            content_type: capture.content_type.map(str::to_owned),
            locator: json!({ "record_index": record_index, "filing_id": record.get("filing_id") }),
            structured_value: record.clone(),
            extractor: "evidence_adapter.fcc".to_owned(),
            extractor_version: "evidence_ingest/1.0".to_owned(),
            reviewed_by: None,
            subject_entity_id: station,
            predicate: predicate.to_owned(),
            object: StatementObject::Entity(object),
            qualifiers: json!({
                "filing_id": record.get("filing_id"),
                "reporting_date": record.get("reporting_date"),
                "amount": amount,
                "currency": currency,
                "lifecycle_state": nonempty_or(text(record, "lifecycle_state"), "current")
            }),
            asserted_by: "evidence_adapter:fcc".to_owned(),
            evidence_class: source_class.to_owned(),
            method_version: "evidence_ingest/1.0".to_owned(),
        };
        self.record_statement_at(&statement, capture.retrieved_at, capture.http_status)
            .await
            .map(Some)
    }

    /// Persist an explicit sponsorship disclosure without inferring advertising relationships.
    pub async fn record_sponsorship_evidence(
        &self,
        record: &Value,
        capture: CapturedEvidence<'_>,
        record_index: usize,
    ) -> Result<Option<StatementOutcome>, sqlx::Error> {
        let publisher_name = text(record, "publisher_name");
        let sponsor_name = text(record, "sponsor_name");
        if publisher_name.is_empty() || sponsor_name.is_empty() {
            return Ok(None);
        }
        let publisher_domain = nonempty_or(text(record, "publisher_domain"), &publisher_name);
        let publisher = self
            .resolve_external_entity_with_kind(
                "domain",
                &publisher_domain,
                "legal_entity",
                "publication_brand",
                &publisher_name,
            )
            .await?;
        let sponsor_id = nonempty_or(text(record, "sponsor_id"), &sponsor_name);
        let sponsor = self
            .resolve_external_entity_with_kind(
                "sponsor_identity",
                &sponsor_id,
                "legal_entity",
                "legal_entity",
                &sponsor_name,
            )
            .await?;
        let disclosure_url = nonempty_or(text(record, "disclosure_url"), capture.source_url);
        let document_id = format!(
            "doc_sponsorship_{}",
            &stable_hash(&[json!(format!("{disclosure_url}:{sponsor_name}"))])[..28]
        );
        let captured_at = capture
            .retrieved_at
            .format("%Y-%m-%dT%H:%M:%S%.f")
            .to_string();
        let statement = SpineStatement {
            document: SpineDocument {
                id: document_id,
                source_url: capture.source_url.to_owned(),
                document_type: "sponsorship_disclosure".to_owned(),
                source_class: "sponsorship_disclosure".to_owned(),
                title: None,
            },
            raw_snapshot: capture.raw_snapshot.to_vec(),
            retriever: "evidence_adapter.sponsorship".to_owned(),
            retriever_version: "evidence_ingest/1.0".to_owned(),
            content_type: capture.content_type.map(str::to_owned),
            locator: json!({
                "record_index": record_index,
                "selector": record.get("selector"),
                "quoted_text": record.get("disclosure_text").and_then(Value::as_str)
            }),
            structured_value: record.clone(),
            extractor: "evidence_adapter.sponsorship".to_owned(),
            extractor_version: "evidence_ingest/1.0".to_owned(),
            reviewed_by: None,
            subject_entity_id: publisher,
            predicate: "sponsors_content".to_owned(),
            object: StatementObject::Entity(sponsor),
            qualifiers: json!({
                "disclosure_url": disclosure_url,
                "campaign": record.get("campaign"),
                "captured_at": captured_at,
                "lifecycle_state": nonempty_or(text(record, "lifecycle_state"), "current")
            }),
            asserted_by: "evidence_adapter:sponsorship".to_owned(),
            evidence_class: "sponsorship_disclosure".to_owned(),
            method_version: "evidence_ingest/1.0".to_owned(),
        };
        self.record_statement_at(&statement, capture.retrieved_at, capture.http_status)
            .await
            .map(Some)
    }
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(true)) => "True".to_owned(),
        _ => String::new(),
    }
}

fn nonempty_or(value: String, fallback: &str) -> String {
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value
    }
}

fn decimal_text(value: &Value) -> Option<String> {
    let raw = match value {
        Value::String(value) => value.trim().to_owned(),
        Value::Number(value) => value.to_string(),
        _ => return None,
    };
    if raw.is_empty() {
        return None;
    }
    let Some((integer, fraction)) = raw.split_once('.') else {
        return Some(raw);
    };
    let fraction = fraction.trim_end_matches('0');
    Some(if fraction.is_empty() {
        integer.to_owned()
    } else {
        format!("{integer}.{fraction}")
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::Value;
    use sqlx::SqlitePool;

    use crate::{CapturedEvidence, Database};

    #[sqlx::test(migrations = "./migrations")]
    async fn frozen_fcc_and_sponsorship_captures_replay_as_disclosed_claims(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus");
        let manifest: Value =
            serde_json::from_slice(&fs::read(corpus.join("manifest.json")).expect("manifest"))
                .expect("valid corpus manifest");
        let mut replayed = 0;
        for case in manifest["cases"].as_array().expect("cases") {
            let adapter = case["adapter"].as_str().expect("adapter");
            if !matches!(adapter, "fcc" | "sponsorship") {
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
                let evidence_capture = CapturedEvidence {
                    source_url: capture["source_url"].as_str().expect("source URL"),
                    raw_snapshot: &raw,
                    retrieved_at,
                    http_status: capture["http_status"]
                        .as_i64()
                        .and_then(|status| i32::try_from(status).ok()),
                    content_type: capture["content_type"].as_str(),
                };
                let outcome = match adapter {
                    "fcc" => {
                        database
                            .record_fcc_evidence(record, evidence_capture, index)
                            .await
                    }
                    "sponsorship" => {
                        database
                            .record_sponsorship_evidence(record, evidence_capture, index)
                            .await
                    }
                    _ => unreachable!("adapter filtered above"),
                }
                .expect("persist source record");
                assert!(outcome.is_some(), "case {}", case["case_id"]);
                replayed += 1;
            }
        }
        assert_eq!(replayed, 2);
        let relationships: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT subject.canonical_name, claim.predicate, object.canonical_name \
             FROM evidence_claims AS claim \
             JOIN evidence_entities AS subject ON subject.id = claim.subject_entity_id \
             JOIN evidence_entities AS object ON object.id = claim.object_entity_id \
             ORDER BY subject.canonical_name",
        )
        .fetch_all(&pool)
        .await
        .expect("replayed relationships");
        assert_eq!(
            relationships,
            vec![
                (
                    "Bravo".to_owned(),
                    "sponsors_content".to_owned(),
                    "Target".to_owned(),
                ),
                (
                    "WBFF".to_owned(),
                    "directly_owns".to_owned(),
                    "Chesapeake Television Licensee, LLC".to_owned(),
                ),
            ]
        );
        let forbidden: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM evidence_claims WHERE predicate = 'advertises_with'",
        )
        .fetch_one(&pool)
        .await
        .expect("forbidden claims");
        assert_eq!(forbidden, 0);
        let accepted: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM evidence_claims WHERE status <> 'candidate'")
                .fetch_one(&pool)
                .await
                .expect("candidate statuses");
        assert_eq!(accepted, 0);
    }
}
