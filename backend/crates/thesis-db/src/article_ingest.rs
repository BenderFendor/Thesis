//! Captured article, profile, and syndication records written to the evidence spine.

use serde_json::{json, Value};

use crate::{
    stable_hash, CapturedEvidence, Database, SpineDocument, SpineStatement, StatementObject,
    StatementOutcome,
};
type ArticleBranch = (String, &'static str, StatementObject, &'static str);

impl Database {
    /// Normalize and persist one captured article-source record.
    ///
    /// Invalid records return `Ok(None)` without creating evidence rows.
    pub async fn record_article_evidence(
        &self,
        record: &Value,
        capture: CapturedEvidence<'_>,
        record_index: usize,
    ) -> Result<Option<StatementOutcome>, sqlx::Error> {
        let article_url = first_text(record, &["article_url", "profile_url"]);
        let outlet_name = first_text(record, &["outlet_name"]);
        if article_url.is_empty() || outlet_name.is_empty() {
            return Ok(None);
        }
        let record_type = first_text(record, &["record_type"]);
        let record_type = if record_type.is_empty() {
            "byline"
        } else {
            &record_type
        };
        let outlet_domain = first_text(record, &["outlet_domain"]);
        let outlet = self
            .resolve_article_entity(
                "domain",
                if outlet_domain.is_empty() {
                    &outlet_name
                } else {
                    &outlet_domain
                },
                "publication_brand",
                &outlet_name,
            )
            .await?;
        let branch = self
            .article_branch(record, record_type, &article_url, &outlet)
            .await?;
        let Some((subject, predicate, object, source_class)) = branch else {
            return Ok(None);
        };
        let document_key = format!("{article_url}:{record_type}:{record_index}");
        let document_id = format!(
            "doc_article_records_{}",
            &stable_hash(&[json!(document_key)])[..28]
        );
        let captured_at = capture
            .retrieved_at
            .format("%Y-%m-%dT%H:%M:%S%.f")
            .to_string();
        let statement = SpineStatement {
            document: SpineDocument {
                id: document_id,
                source_url: capture.source_url.to_owned(),
                document_type: record_type.to_owned(),
                source_class: source_class.to_owned(),
                title: None,
            },
            raw_snapshot: capture.raw_snapshot.to_vec(),
            retriever: "evidence_adapter.article_records".to_owned(),
            retriever_version: "evidence_ingest/1.0".to_owned(),
            content_type: capture.content_type.map(str::to_owned),
            locator: json!({
                "record_index": record_index,
                "selector": record.get("selector"),
                "quoted_text": record.get("text").and_then(Value::as_str)
            }),
            structured_value: record.clone(),
            extractor: "evidence_adapter.article_records".to_owned(),
            extractor_version: "evidence_ingest/1.0".to_owned(),
            reviewed_by: None,
            subject_entity_id: subject,
            predicate: predicate.to_owned(),
            object,
            qualifiers: json!({
                "article_url": record.get("article_url"),
                "captured_at": captured_at,
                "reporter_id": record.get("reporter_id")
            }),
            asserted_by: "evidence_adapter:article_records".to_owned(),
            evidence_class: source_class.to_owned(),
            method_version: "evidence_ingest/1.0".to_owned(),
        };
        self.record_statement_at(&statement, capture.retrieved_at, capture.http_status)
            .await
            .map(Some)
    }

    async fn article_branch(
        &self,
        record: &Value,
        record_type: &str,
        article_url: &str,
        outlet: &str,
    ) -> Result<Option<ArticleBranch>, sqlx::Error> {
        if record_type == "byline" || record_type == "jsonld_author" {
            return self
                .article_author_branch(record, record_type, article_url)
                .await;
        }
        if record_type == "reporter_byline" {
            return self.reporter_byline_branch(record, outlet).await;
        }
        if record_type == "staff_profile" || record_type == "masthead" {
            return self.staff_profile_branch(record, article_url, outlet).await;
        }
        if record_type == "syndication" {
            return self.syndication_branch(record, outlet).await;
        }
        Ok(Some((
            outlet.to_owned(),
            "publishing_notice",
            StatementObject::Value(json!({
                "notice_type": record_type,
                "text": record.get("text")
            })),
            "own_site",
        )))
    }

    async fn article_author_branch(
        &self,
        record: &Value,
        record_type: &str,
        article_url: &str,
    ) -> Result<Option<ArticleBranch>, sqlx::Error> {
        let author_name = first_text(record, &["author_name"]);
        if author_name.is_empty() {
            return Ok(None);
        }
        let author_url = first_text(record, &["author_url"]);
        let author_id = if author_url.is_empty() {
            format!("{article_url}#{author_name}")
        } else {
            author_url
        };
        let author = self
            .resolve_article_entity("author_profile", &author_id, "person", &author_name)
            .await?;
        let headline = first_text(record, &["headline"]);
        let article_name = if headline.is_empty() {
            article_url
        } else {
            &headline
        };
        let article = self
            .resolve_article_entity(
                "article_url",
                article_url,
                "publication_brand",
                article_name,
            )
            .await?;
        let source_class = if record_type == "jsonld_author" {
            "article_structured_data"
        } else {
            "article_byline"
        };
        Ok(Some((
            article,
            "authored_by",
            StatementObject::Entity(author),
            source_class,
        )))
    }

    async fn reporter_byline_branch(
        &self,
        record: &Value,
        outlet: &str,
    ) -> Result<Option<ArticleBranch>, sqlx::Error> {
        let author_name = first_text(record, &["author_name"]);
        let reporter_id = first_text(record, &["reporter_id"]);
        if author_name.is_empty() || reporter_id.is_empty() {
            return Ok(None);
        }
        let author = self
            .resolve_article_entity("scoop_reporter_id", &reporter_id, "person", &author_name)
            .await?;
        Ok(Some((
            author,
            "authored_by",
            StatementObject::Entity(outlet.to_owned()),
            "article_byline",
        )))
    }

    async fn staff_profile_branch(
        &self,
        record: &Value,
        article_url: &str,
        outlet: &str,
    ) -> Result<Option<ArticleBranch>, sqlx::Error> {
        let person_name = first_text(record, &["person_name"]);
        if person_name.is_empty() {
            return Ok(None);
        }
        let person = self
            .resolve_article_entity("staff_profile", article_url, "person", &person_name)
            .await?;
        Ok(Some((
            person,
            "employed_by",
            StatementObject::Entity(outlet.to_owned()),
            "employer_profile",
        )))
    }

    async fn syndication_branch(
        &self,
        record: &Value,
        outlet: &str,
    ) -> Result<Option<ArticleBranch>, sqlx::Error> {
        let origin_name = first_text(record, &["origin_name"]);
        if origin_name.is_empty() {
            return Ok(None);
        }
        let origin_domain = first_text(record, &["origin_domain"]);
        let origin_id = if origin_domain.is_empty() {
            &origin_name
        } else {
            &origin_domain
        };
        let origin = self
            .resolve_article_entity("domain", origin_id, "publication_brand", &origin_name)
            .await?;
        Ok(Some((
            outlet.to_owned(),
            "syndicated_by",
            StatementObject::Entity(origin),
            "article_structured_data",
        )))
    }

    async fn resolve_article_entity(
        &self,
        scheme: &str,
        value: &str,
        entity_kind: &str,
        name: &str,
    ) -> Result<String, sqlx::Error> {
        let record_kind = if entity_kind == "person" {
            "person"
        } else {
            "legal_entity"
        };
        self.resolve_external_entity_with_kind(scheme, value, record_kind, entity_kind, name)
            .await
    }
}

fn first_text(record: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| record.get(*key).and_then(value_text))
        .unwrap_or_default()
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(true) => Some("True".to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::Value;
    use sqlx::SqlitePool;

    use crate::{CapturedEvidence, Database};

    #[sqlx::test(migrations = "./migrations")]
    async fn frozen_article_captures_replay_into_expected_relationships(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus");
        let manifest: Value =
            serde_json::from_slice(&fs::read(corpus.join("manifest.json")).expect("manifest"))
                .expect("valid corpus manifest");
        let mut replayed = 0;
        for case in manifest["cases"].as_array().expect("cases") {
            if case["adapter"] != "article_records" {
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
                    .record_article_evidence(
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
                    .expect("persist article record");
                assert!(outcome.is_some(), "case {}", case["case_id"]);
                replayed += 1;
            }
        }
        assert_eq!(replayed, 3);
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
                    "Daisy Veerasingham".to_owned(),
                    "employed_by".to_owned(),
                    "Associated Press".to_owned(),
                ),
                (
                    "Katherine Maher".to_owned(),
                    "employed_by".to_owned(),
                    "NPR".to_owned(),
                ),
                (
                    "Reuters client publication".to_owned(),
                    "syndicated_by".to_owned(),
                    "Reuters".to_owned(),
                ),
            ]
        );
        let accepted: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM evidence_claims WHERE status <> 'candidate'")
                .fetch_one(&pool)
                .await
                .expect("candidate statuses");
        assert_eq!(accepted, 0);
    }
}
