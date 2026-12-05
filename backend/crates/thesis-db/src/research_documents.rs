//! Durable native RAG documents, separate from news articles and their publication semantics.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{types::Json, FromRow};

use crate::{decode_vector, encode_vector, Database};

#[derive(Clone, Debug)]
pub struct ResearchDocumentWrite {
    pub url: String,
    pub title: String,
    pub content: String,
    pub source: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub metadata: Value,
    pub model: String,
    pub vector: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct ResearchDocumentRecord {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub content: String,
    pub source: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub metadata: Value,
    pub model: String,
    pub vector: Vec<f32>,
}

#[derive(FromRow)]
struct StoredDocument {
    id: i64,
    url: String,
    title: String,
    content: String,
    source: Option<String>,
    published_at: Option<DateTime<Utc>>,
    metadata: Json<Value>,
    model: String,
    vector: Vec<u8>,
}

impl TryFrom<StoredDocument> for ResearchDocumentRecord {
    type Error = sqlx::Error;

    fn try_from(row: StoredDocument) -> Result<Self, Self::Error> {
        let vector = decode_vector(&row.vector).ok_or_else(|| {
            sqlx::Error::Protocol("invalid research document vector bytes".to_owned())
        })?;
        Ok(Self {
            id: row.id,
            url: row.url,
            title: row.title,
            content: row.content,
            source: row.source,
            published_at: row.published_at,
            metadata: row.metadata.0,
            model: row.model,
            vector,
        })
    }
}

fn valid_document(document: &ResearchDocumentWrite) -> Result<(), sqlx::Error> {
    if document.url.trim().is_empty()
        || document.title.trim().is_empty()
        || document.content.trim().is_empty()
        || document.model.trim().is_empty()
        || !document.metadata.is_object()
    {
        return Err(sqlx::Error::Protocol(
            "research documents require URL, title, text, model and object metadata".to_owned(),
        ));
    }
    let norm = document
        .vector
        .iter()
        .map(|value| value * value)
        .sum::<f32>();
    if !norm.is_finite() || norm <= 0.0 {
        return Err(sqlx::Error::Protocol(
            "research document embedding must be finite and nonzero".to_owned(),
        ));
    }
    Ok(())
}

impl Database {
    /// Atomically store a fetched document batch. Repeated URLs preserve their stable ids.
    pub async fn upsert_research_documents(
        &self,
        documents: &[ResearchDocumentWrite],
    ) -> Result<Vec<ResearchDocumentRecord>, sqlx::Error> {
        for document in documents {
            valid_document(document)?;
        }
        let mut transaction = self.pool.begin().await?;
        let mut records = Vec::with_capacity(documents.len());
        for document in documents {
            let row: StoredDocument = sqlx::query_as(
                "INSERT INTO research_documents (url,title,content,source,published_at,metadata,model,dimension,vector) \
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) \
                 ON CONFLICT (url) DO UPDATE SET title=EXCLUDED.title, content=EXCLUDED.content, \
                 source=EXCLUDED.source, published_at=EXCLUDED.published_at, metadata=EXCLUDED.metadata, \
                 model=EXCLUDED.model, dimension=EXCLUDED.dimension, vector=EXCLUDED.vector, retrieved_at=strftime('%Y-%m-%d %H:%M:%f000', 'now') \
                 RETURNING id,url,title,content,source,published_at,metadata,model,vector",
            )
            .bind(&document.url).bind(&document.title).bind(&document.content).bind(&document.source)
            .bind(document.published_at).bind(Json(&document.metadata)).bind(&document.model)
            .bind(i32::try_from(document.vector.len()).map_err(|_| sqlx::Error::Protocol("embedding dimension overflow".to_owned()))?)
            .bind(encode_vector(&document.vector)).fetch_one(&mut *transaction).await?;
            records.push(row.try_into()?);
        }
        transaction.commit().await?;
        Ok(records)
    }

    /// Load a bounded keyset page, including documents without a known publication date.
    pub async fn load_research_documents(
        &self,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<ResearchDocumentRecord>, sqlx::Error> {
        let rows = sqlx::query_as::<_, StoredDocument>(
            "SELECT id,url,title,content,source,published_at,metadata,model,vector \
             FROM research_documents WHERE id > $1 ORDER BY id LIMIT $2",
        )
        .bind(after_id)
        .bind(limit.clamp(1, 5_000))
        .fetch_all(&self.reader)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// Hydrate document hits by their own identity namespace; rows are returned in stable id order.
    pub async fn research_documents_by_ids(
        &self,
        ids: &[i64],
    ) -> Result<Vec<ResearchDocumentRecord>, sqlx::Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, StoredDocument>(
            "SELECT id,url,title,content,source,published_at,metadata,model,vector \
             FROM research_documents WHERE id IN (SELECT value FROM json_each($1)) ORDER BY id",
        )
        .bind(sqlx::types::Json(ids))
        .fetch_all(&self.reader)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn rag_documents_keep_unknown_dates_and_stable_ids_without_becoming_news(
        pool: sqlx::SqlitePool,
    ) {
        let database = Database::from_pool(pool.clone());
        let mut input = ResearchDocumentWrite {
            url: "https://example.org/research".into(),
            title: "A reference document".into(),
            content: "Recorded evidence text".into(),
            source: Some("Public archive".into()),
            published_at: None,
            metadata: serde_json::json!({"citation":"archive"}),
            model: "test-model".into(),
            vector: vec![1.0, 0.0],
        };
        let first = database
            .upsert_research_documents(&[input.clone()])
            .await
            .expect("store");
        assert_eq!(first[0].published_at, None);
        input.content = "Revised evidence text".into();
        let revised = database
            .upsert_research_documents(&[input])
            .await
            .expect("update");
        assert_eq!(first[0].id, revised[0].id);
        let loaded = database
            .research_documents_by_ids(&[first[0].id])
            .await
            .expect("hydrate");
        assert_eq!(loaded[0].content, "Revised evidence text");
        assert_eq!(loaded[0].metadata["citation"], "archive");
        assert_eq!(loaded[0].vector, vec![1.0, 0.0]);
        let news_count: i64 = sqlx::query_scalar("SELECT count(*) FROM articles")
            .fetch_one(&pool)
            .await
            .expect("news");
        assert_eq!(news_count, 0);
    }
}
