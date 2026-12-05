//! Stored article embeddings and the queue of articles still waiting for one.

use sqlx::FromRow;

use crate::Database;

/// An article that needs an embedding for the current model.
#[derive(Clone, Debug, FromRow)]
pub struct EmbeddingBacklogRow {
    pub id: i32,
    pub title: String,
    pub summary: Option<String>,
    /// Lowercase category, stored with the vector to narrow searches.
    pub category: Option<String>,
    /// Revision of the title and summary used as embedding input.
    pub text_revision: i64,
}

/// A stored embedding with the category used to narrow searches.
#[derive(Clone, Debug)]
pub struct StoredEmbedding {
    pub article_id: i32,
    pub vector: Vec<f32>,
    pub category: Option<String>,
}

#[derive(FromRow)]
struct StoredRow {
    article_id: i32,
    vector: Vec<u8>,
    category: Option<String>,
}

/// Little-endian bytes of `vector`.
pub fn encode_vector(vector: &[f32]) -> Vec<u8> {
    vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// The vector in `bytes`, or `None` when the length is not a whole number of floats.
pub fn decode_vector(bytes: &[u8]) -> Option<Vec<f32>> {
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    Some(
        bytes
            .chunks_exact(4)
            .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .collect(),
    )
}

impl Database {
    /// Newest articles missing an embedding of their current text from `model`.
    pub async fn articles_needing_embedding(
        &self,
        model: &str,
        limit: i64,
    ) -> Result<Vec<EmbeddingBacklogRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT a.id, a.title, a.summary, lower(a.category) AS category, \
                 a.embedding_text_revision AS text_revision FROM articles a \
             LEFT JOIN article_embeddings e ON e.article_id = a.id AND e.model = $1 \
             WHERE e.article_id IS NULL OR e.text_revision <> a.embedding_text_revision \
             ORDER BY a.published_at DESC, a.id DESC LIMIT $2",
        )
        .bind(model)
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }

    /// Store only vectors computed from the article's current text revision.
    /// The returned IDs exclude stale computations, which remain in the backlog.
    pub async fn store_embeddings(
        &self,
        model: &str,
        rows: &[(i32, Vec<f32>, i64)],
    ) -> Result<Vec<i32>, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let mut stored = Vec::with_capacity(rows.len());
        for (article_id, vector, revision) in rows {
            // Lock before writing the vector so a concurrent correction cannot commit
            // between the revision check and persistence.
            let matched: Option<i32> = sqlx::query_scalar(
                "UPDATE articles SET embedding_generated = TRUE \
                 WHERE id = $1 AND embedding_text_revision = $2 RETURNING id",
            )
            .bind(article_id)
            .bind(revision)
            .fetch_optional(&mut *transaction)
            .await?;
            if matched.is_none() {
                continue;
            }
            sqlx::query(
                "INSERT INTO article_embeddings (article_id, model, dimension, vector, text_revision) \
                 VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (article_id) DO UPDATE SET model = EXCLUDED.model, \
                     dimension = EXCLUDED.dimension, vector = EXCLUDED.vector, \
                     text_revision = EXCLUDED.text_revision, created_at = strftime('%Y-%m-%d %H:%M:%f000', 'now')",
            )
            .bind(article_id)
            .bind(model)
            .bind(i32::try_from(vector.len()).unwrap_or(i32::MAX))
            .bind(encode_vector(vector))
            .bind(revision)
            .execute(&mut *transaction)
            .await?;
            stored.push(*article_id);
        }
        transaction.commit().await?;
        Ok(stored)
    }

    /// Stored embeddings of `model` for these article ids; ids without one are absent.
    pub async fn embeddings_by_ids(
        &self,
        model: &str,
        ids: &[i32],
    ) -> Result<Vec<(i32, Vec<f32>)>, sqlx::Error> {
        let rows: Vec<(i32, Vec<u8>)> = sqlx::query_as(
            "SELECT e.article_id, e.vector FROM article_embeddings e \
             JOIN articles a ON a.id = e.article_id \
             WHERE e.model = $1 AND e.article_id IN (SELECT value FROM json_each($2)) \
                 AND e.text_revision = a.embedding_text_revision",
        )
        .bind(model)
        .bind(sqlx::types::Json(ids))
        .fetch_all(&self.reader)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, bytes)| Some((id, decode_vector(&bytes)?)))
            .collect())
    }

    /// The newest `limit` stored embeddings of `model` for one source slug.
    pub async fn embeddings_for_source(
        &self,
        model: &str,
        source_id: &str,
        limit: i64,
    ) -> Result<Vec<Vec<f32>>, sqlx::Error> {
        let rows: Vec<(Vec<u8>,)> = sqlx::query_as(
            "SELECT e.vector FROM article_embeddings e JOIN articles a ON a.id = e.article_id \
             WHERE e.model = $1 AND a.source_id = $2 \
                 AND e.text_revision = a.embedding_text_revision \
             ORDER BY a.published_at DESC, a.id DESC LIMIT $3",
        )
        .bind(model)
        .bind(source_id)
        .bind(limit)
        .fetch_all(&self.reader)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(bytes,)| decode_vector(&bytes))
            .collect())
    }

    /// A page of stored embeddings of `model` with id above `after_id`, for rebuilding the index.
    /// Rows whose bytes do not decode are skipped.
    pub async fn load_embeddings(
        &self,
        model: &str,
        after_id: i32,
        limit: i64,
    ) -> Result<Vec<StoredEmbedding>, sqlx::Error> {
        let rows: Vec<StoredRow> = sqlx::query_as(
            "SELECT e.article_id, e.vector, lower(a.category) AS category \
             FROM article_embeddings e JOIN articles a ON a.id = e.article_id \
             WHERE e.model = $1 AND e.article_id > $2 \
                 AND e.text_revision = a.embedding_text_revision \
             ORDER BY e.article_id LIMIT $3",
        )
        .bind(model)
        .bind(after_id)
        .bind(limit)
        .fetch_all(&self.reader)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                Some(StoredEmbedding {
                    article_id: row.article_id,
                    vector: decode_vector(&row.vector)?,
                    category: row.category,
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use sqlx::SqlitePool;

    use super::{decode_vector, encode_vector};
    use crate::{ArticleUpsert, Database};

    #[test]
    fn vectors_round_trip_through_bytes_and_bad_lengths_are_refused() {
        let vector = vec![0.5, -1.25, 3.0e-3, f32::MAX];
        assert_eq!(decode_vector(&encode_vector(&vector)), Some(vector));
        assert_eq!(decode_vector(&[1, 2, 3]), None);
        assert_eq!(decode_vector(&[]), Some(Vec::new()));
    }

    fn article(url: &str, title: &str, category: &str, day: u32) -> ArticleUpsert {
        ArticleUpsert {
            url: url.to_owned(),
            title: title.to_owned(),
            source: "S".to_owned(),
            country: None,
            summary: Some("summary".to_owned()),
            image_url: None,
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, day)
                .expect("date")
                .and_hms_opt(8, 0, 0)
                .expect("time"),
            category: Some(category.to_owned()),
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn backlog_is_newest_first_and_stored_vectors_load_back(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let ids = database
            .upsert_articles(&[
                article("https://e.org/old", "Old", "World", 1),
                article("https://e.org/new", "New", "Sport", 2),
            ])
            .await
            .expect("articles");
        let backlog = database
            .articles_needing_embedding("m1", 10)
            .await
            .expect("backlog");
        assert_eq!(
            backlog.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
            ["New", "Old"]
        );

        let stored = database
            .store_embeddings(
                "m1",
                &[(
                    ids["https://e.org/new"],
                    vec![1.0, 0.0, 0.5],
                    backlog[0].text_revision,
                )],
            )
            .await
            .expect("store");
        assert_eq!(stored, vec![ids["https://e.org/new"]]);
        assert_eq!(
            database
                .articles_needing_embedding("m1", 10)
                .await
                .expect("rest")
                .len(),
            1
        );
        assert_eq!(
            database
                .articles_needing_embedding("m2", 10)
                .await
                .expect("new model")
                .len(),
            2
        );
        let flagged: bool =
            sqlx::query_scalar("SELECT embedding_generated FROM articles WHERE id = $1")
                .bind(ids["https://e.org/new"])
                .fetch_one(&pool)
                .await
                .expect("flag");
        assert!(flagged);

        let loaded = database.load_embeddings("m1", 0, 10).await.expect("load");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].vector, vec![1.0, 0.0, 0.5]);
        assert_eq!(loaded[0].category.as_deref(), Some("sport"));
        assert!(database
            .load_embeddings("m1", loaded[0].article_id, 10)
            .await
            .expect("after")
            .is_empty());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn corrections_hide_stale_vectors_and_reject_in_flight_old_text(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let original = article("https://e.org/correction", "Original", "World", 1);
        let ids = database
            .upsert_articles(std::slice::from_ref(&original))
            .await
            .expect("original");
        let id = ids["https://e.org/correction"];
        let pending = database
            .articles_needing_embedding("m1", 1)
            .await
            .expect("pending");
        let revision = pending[0].text_revision;
        database
            .store_embeddings("m1", &[(id, vec![1.0, 0.0], revision)])
            .await
            .expect("initial vector");
        database
            .upsert_articles(std::slice::from_ref(&original))
            .await
            .expect("same text");
        assert!(database
            .articles_needing_embedding("m1", 1)
            .await
            .expect("unchanged")
            .is_empty());

        let mut corrected = original;
        corrected.title = "Corrected title".to_owned();
        database
            .upsert_articles(&[corrected])
            .await
            .expect("correction");
        assert!(database
            .embeddings_by_ids("m1", &[id])
            .await
            .expect("lookup")
            .is_empty());
        assert!(database
            .load_embeddings("m1", 0, 10)
            .await
            .expect("reload")
            .is_empty());
        assert!(database
            .store_embeddings("m1", &[(id, vec![1.0, 0.0], revision)])
            .await
            .expect("stale calculation")
            .is_empty());
        let pending = database
            .articles_needing_embedding("m1", 1)
            .await
            .expect("retry");
        assert_eq!(pending[0].title, "Corrected title");
        let stored = database
            .store_embeddings("m1", &[(id, vec![0.0, 1.0], pending[0].text_revision)])
            .await
            .expect("corrected vector");
        assert_eq!(stored, vec![id]);
        assert_eq!(
            database
                .embeddings_by_ids("m1", &[id])
                .await
                .expect("current vector"),
            vec![(id, vec![0.0, 1.0])]
        );
    }
}
