//! Storage for the article head metadata job.

use serde_json::Value;
use sqlx::types::Json;

use crate::Database;

/// Articles whose head was last fetched longer ago than this are fetched again.
const REFETCH_AFTER_DAYS: i32 = 7;

/// An article waiting for its head to be fetched.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct HeadFetchCandidate {
    pub id: i32,
    pub url: String,
    pub source: String,
}

/// What one head fetch observed. `error` set means the fetch failed and the other fields are empty.
#[derive(Clone, Debug, Default)]
pub struct HeadMetadataWrite {
    pub article_id: i32,
    pub error: Option<String>,
    pub og_image: Option<String>,
    pub authors: Value,
    pub accessible_for_free: Option<bool>,
    pub publisher: Option<Value>,
}

impl Database {
    /// Articles with no fetch yet or a stale one. Articles lacking an image come first, then the
    /// newest.
    pub async fn head_fetch_candidates(
        &self,
        limit: i64,
    ) -> Result<Vec<HeadFetchCandidate>, sqlx::Error> {
        sqlx::query_as(
            "SELECT a.id, a.url, a.source FROM articles a \
             LEFT JOIN article_head_metadata h ON h.article_id = a.id \
             WHERE h.article_id IS NULL \
                OR h.fetched_at < strftime('%Y-%m-%d %H:%M:%f000', 'now', '-' || $2 || ' days') \
             ORDER BY (a.image_url IS NULL OR a.image_url = '') DESC, \
                      a.published_at DESC, a.id DESC \
             LIMIT $1",
        )
        .bind(limit)
        .bind(REFETCH_AFTER_DAYS)
        .fetch_all(&self.reader)
        .await
    }

    /// Record one fetch. Observed paywall markup sets `paywall_status` unless a catalog rule or a
    /// reviewed value already decided it; a missing image is filled from the page.
    pub async fn store_head_metadata(&self, write: &HeadMetadataWrite) -> Result<(), sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO article_head_metadata \
                 (article_id, fetched_at, state, error, og_image, authors, accessible_for_free, publisher) \
             VALUES ($1, strftime('%Y-%m-%d %H:%M:%f000', 'now'), $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (article_id) DO UPDATE SET \
                 fetched_at = strftime('%Y-%m-%d %H:%M:%f000', 'now'), state = EXCLUDED.state, error = EXCLUDED.error, \
                 og_image = EXCLUDED.og_image, authors = EXCLUDED.authors, \
                 accessible_for_free = EXCLUDED.accessible_for_free, publisher = EXCLUDED.publisher",
        )
        .bind(write.article_id)
        .bind(if write.error.is_some() { "failed" } else { "ok" })
        .bind(write.error.as_deref())
        .bind(write.og_image.as_deref())
        .bind(Json(&write.authors))
        .bind(write.accessible_for_free)
        .bind(write.publisher.as_ref().map(Json))
        .execute(&mut *transaction)
        .await?;
        if write.error.is_none() {
            sqlx::query(
                "UPDATE articles SET \
                     image_url = CASE WHEN image_url IS NULL OR image_url = '' THEN $2 ELSE image_url END, \
                     paywall_status = CASE WHEN $3 IS NOT NULL \
                         AND (paywall_source IS NULL OR paywall_source = 'markup') \
                         THEN CASE WHEN $3 THEN 'free' ELSE 'paywalled' END ELSE paywall_status END, \
                     paywall_source = CASE WHEN $3 IS NOT NULL \
                         AND (paywall_source IS NULL OR paywall_source = 'markup') \
                         THEN 'markup' ELSE paywall_source END \
                 WHERE id = $1",
            )
            .bind(write.article_id)
            .bind(write.og_image.as_deref())
            .bind(write.accessible_for_free)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::HeadMetadataWrite;
    use crate::{ArticleUpsert, Database};

    fn article(url: &str, image: Option<&str>, day: u32) -> ArticleUpsert {
        ArticleUpsert {
            url: url.to_owned(),
            title: "T".to_owned(),
            source: "S".to_owned(),
            country: None,
            summary: None,
            image_url: image.map(str::to_owned),
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, day)
                .expect("date")
                .and_hms_opt(8, 0, 0)
                .expect("time"),
            category: None,
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn candidates_prefer_missing_images_and_skip_fresh_fetches(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let ids = database
            .upsert_articles(&[
                article("https://e.org/with-image", Some("https://e.org/i.jpg"), 2),
                article("https://e.org/no-image-old", None, 1),
                article("https://e.org/no-image-new", None, 3),
            ])
            .await
            .expect("articles");
        let order: Vec<i32> = database
            .head_fetch_candidates(10)
            .await
            .expect("candidates")
            .into_iter()
            .map(|candidate| candidate.id)
            .collect();
        assert_eq!(
            order,
            vec![
                ids["https://e.org/no-image-new"],
                ids["https://e.org/no-image-old"],
                ids["https://e.org/with-image"]
            ]
        );

        database
            .store_head_metadata(&HeadMetadataWrite {
                article_id: ids["https://e.org/no-image-new"],
                og_image: Some("https://e.org/og.jpg".to_owned()),
                authors: json!([{ "source": "json_ld", "name": "Ana" }]),
                accessible_for_free: Some(false),
                ..HeadMetadataWrite::default()
            })
            .await
            .expect("store");
        assert_eq!(
            database
                .head_fetch_candidates(10)
                .await
                .expect("rest")
                .len(),
            2
        );
        let (image, status, source): (Option<String>, Option<String>, Option<String>) =
            sqlx::query_as(
                "SELECT image_url, paywall_status, paywall_source FROM articles WHERE id = $1",
            )
            .bind(ids["https://e.org/no-image-new"])
            .fetch_one(&pool)
            .await
            .expect("article");
        assert_eq!(image.as_deref(), Some("https://e.org/og.jpg"));
        assert_eq!(status.as_deref(), Some("paywalled"));
        assert_eq!(source.as_deref(), Some("markup"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn failures_are_recorded_and_catalog_decided_status_is_not_overridden(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let ids = database
            .upsert_articles(&[article("https://e.org/a", Some("https://e.org/i.jpg"), 2)])
            .await
            .expect("article");
        let id = ids["https://e.org/a"];
        sqlx::query("UPDATE articles SET paywall_status = 'metered', paywall_source = 'catalog' WHERE id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .expect("catalog status");
        database
            .store_head_metadata(&HeadMetadataWrite {
                article_id: id,
                accessible_for_free: Some(true),
                authors: json!([]),
                ..HeadMetadataWrite::default()
            })
            .await
            .expect("store");
        let status: Option<String> =
            sqlx::query_scalar("SELECT paywall_status FROM articles WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("status");
        assert_eq!(status.as_deref(), Some("metered"));

        database
            .store_head_metadata(&HeadMetadataWrite {
                article_id: id,
                error: Some("not HTML".to_owned()),
                authors: json!([]),
                ..HeadMetadataWrite::default()
            })
            .await
            .expect("failure");
        let state: String =
            sqlx::query_scalar("SELECT state FROM article_head_metadata WHERE article_id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("state");
        assert_eq!(state, "failed");
    }
}
