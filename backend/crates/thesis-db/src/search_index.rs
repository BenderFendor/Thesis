//! Keyset reads for the native lexical index, independent of embedding availability.

use chrono::NaiveDateTime;
use sqlx::FromRow;

use crate::Database;

/// Text indexed by BM25 alongside the native vector index.
#[derive(Clone, Debug, FromRow)]
pub struct SearchIndexArticle {
    pub id: i64,
    pub title: String,
    pub summary: Option<String>,
    pub category: Option<String>,
}

/// An article revision for bounded lexical refreshes, ordered by revision and id.
#[derive(Clone, Debug, FromRow)]
pub struct SearchIndexArticleWithRevision {
    pub id: i64,
    pub title: String,
    pub summary: Option<String>,
    pub category: Option<String>,
    pub updated_at: NaiveDateTime,
}

impl Database {
    /// Read the next bounded page in stable id order, including articles without vectors.
    pub async fn search_index_page(
        &self,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<SearchIndexArticle>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, title, summary, category FROM articles \
             WHERE id > $1 AND NULLIF(trim(title), '') IS NOT NULL \
             AND NULLIF(trim(url), '') IS NOT NULL ORDER BY id LIMIT $2",
        )
        .bind(after_id)
        .bind(limit.clamp(1, 5_000))
        .fetch_all(&self.reader)
        .await
    }

    /// Read changed text using a stable two-column cursor. This is a cache refresh, not a commit log.
    pub async fn search_index_changes_page(
        &self,
        updated_after: NaiveDateTime,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<SearchIndexArticleWithRevision>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, title, summary, category, \
             COALESCE(updated_at, created_at, published_at, '1970-01-01 00:00:00') AS updated_at \
             FROM articles WHERE \
             (COALESCE(updated_at, created_at, published_at, '1970-01-01 00:00:00'), id) > ($1, $2) \
             AND NULLIF(trim(title), '') IS NOT NULL AND NULLIF(trim(url), '') IS NOT NULL \
             ORDER BY COALESCE(updated_at, created_at, published_at, '1970-01-01 00:00:00'), id LIMIT $3",
        )
        .bind(updated_after)
        .bind(after_id)
        .bind(limit.clamp(1, 5_000))
        .fetch_all(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use sqlx::SqlitePool;

    use crate::Database;

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn lexical_pages_include_unembedded_articles_without_duplicates(pool: SqlitePool) {
        sqlx::query(
            "INSERT INTO articles (id, title, source, published_at, url, summary, category, embedding_generated) VALUES \
             (10, 'First climate story', 'Fixture', '2026-10-01 00:00:00.000000', 'https://example.org/10', 'Carbon policy', 'science', false), \
             (20, 'Second climate story', 'Fixture', '2026-10-02 00:00:00.000000', 'https://example.org/20', NULL, NULL, true), \
             (30, '  ', 'Fixture', '2026-10-03 00:00:00.000000', 'https://example.org/30', NULL, NULL, false), \
             (40, 'Missing URL', 'Fixture', '2026-10-04 00:00:00.000000', '', NULL, NULL, false)",
        )
        .execute(&pool)
        .await
        .expect("insert articles");
        let database = Database::from_pool(pool);
        let first = database.search_index_page(0, 1).await.expect("first page");
        assert_eq!(first[0].id, 10);
        assert_eq!(first[0].summary.as_deref(), Some("Carbon policy"));
        let second = database
            .search_index_page(first[0].id, 1)
            .await
            .expect("second page");
        assert_eq!(second[0].id, 20);
        assert!(database
            .search_index_page(second[0].id, 1)
            .await
            .expect("end")
            .is_empty());
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn revision_cursor_pages_ties_and_finds_edits_to_existing_articles(pool: SqlitePool) {
        sqlx::query(
            "INSERT INTO articles (id, title, source, published_at, url, updated_at) VALUES \
             (10, 'Original', 'Fixture', '2026-10-01 00:00:00.000000', 'https://example.org/10', '2026-10-01 00:00:00.000000'), \
             (20, 'Other', 'Fixture', '2026-10-01 00:00:00.000000', 'https://example.org/20', '2026-10-01 00:00:00.000000')",
        )
        .execute(&pool)
        .await
        .expect("articles");
        let database = Database::from_pool(pool.clone());
        let epoch = chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
            .expect("epoch")
            .and_hms_opt(0, 0, 0)
            .expect("time");
        let first = database
            .search_index_changes_page(epoch, 0, 1)
            .await
            .expect("first revision");
        let next = database
            .search_index_changes_page(first[0].updated_at, first[0].id, 1)
            .await
            .expect("tie");
        assert_eq!(next[0].id, 20);
        sqlx::query("UPDATE articles SET title='Corrected', updated_at='2026-10-02 00:00:00.000000' WHERE id=10")
            .execute(&pool)
            .await
            .expect("edit old article");
        let edited = database
            .search_index_changes_page(next[0].updated_at, next[0].id, 1)
            .await
            .expect("changed row");
        assert_eq!(edited[0].id, 10);
        assert_eq!(edited[0].title, "Corrected");
    }
}
