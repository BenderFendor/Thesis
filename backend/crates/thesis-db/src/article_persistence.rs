//! Batch upsert of refreshed feed articles, keyed on the unique article URL.

use std::collections::HashMap;

use chrono::NaiveDateTime;
use serde::Serialize;
use sqlx::types::Json;

use crate::Database;

/// One feed article as stored. A database trigger invalidates embeddings when title or
/// summary changes; credibility state remains owned by its enrichment jobs.
#[derive(Clone, Debug, Serialize)]
pub struct ArticleUpsert {
    pub url: String,
    pub title: String,
    pub source: String,
    pub country: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub published_at: NaiveDateTime,
    pub category: Option<String>,
    pub author: Option<String>,
    pub authors: Vec<String>,
    pub author_urls: Vec<String>,
    pub tags: Vec<String>,
    pub mentioned_countries: Vec<String>,
}

/// An article row as bound to the upsert, with the derived `source_id` and the stored text of
/// `published_at` (serde writes chrono values in another form).
#[derive(Serialize)]
struct UpsertRow<'a> {
    #[serde(flatten)]
    article: &'a ArticleUpsert,
    source_id: String,
    stored_published_at: String,
}

/// The source name trimmed, lowercased, with each whitespace run replaced by `-`.
fn source_id(source: &str) -> String {
    source
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

impl Database {
    /// Insert new articles and refresh the feed-owned fields of known ones. Returns the id of
    /// every URL in `articles`. A later duplicate of a URL within one batch wins. A known article
    /// whose source or authors change is marked unparsed, so its byline observations are redone.
    pub async fn upsert_articles(
        &self,
        articles: &[ArticleUpsert],
    ) -> Result<HashMap<String, i32>, sqlx::Error> {
        let mut by_url: HashMap<&str, &ArticleUpsert> = HashMap::with_capacity(articles.len());
        for article in articles {
            by_url.insert(article.url.as_str(), article);
        }
        let rows: Vec<UpsertRow<'_>> = by_url
            .into_values()
            .map(|article| UpsertRow {
                article,
                source_id: source_id(&article.source),
                stored_published_at: crate::timestamp_text(article.published_at),
            })
            .collect();
        if rows.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<(String, i32)> = sqlx::query_as(
            "INSERT INTO articles (url, title, source, source_id, country, summary, image_url, published_at, \
                 category, author, authors, author_urls, tags, mentioned_countries, created_at, updated_at) \
             SELECT r.value->>'url', r.value->>'title', r.value->>'source', r.value->>'source_id', \
                 r.value->>'country', r.value->>'summary', r.value->>'image_url', \
                 r.value->>'stored_published_at', r.value->>'category', \
                 r.value->>'author', r.value->'authors', r.value->'author_urls', r.value->'tags', \
                 r.value->'mentioned_countries', \
                 strftime('%Y-%m-%d %H:%M:%f000', 'now'), strftime('%Y-%m-%d %H:%M:%f000', 'now') \
             FROM json_each($1) AS r WHERE TRUE \
             ON CONFLICT (url) DO UPDATE SET \
                 title = EXCLUDED.title, \
                 source = EXCLUDED.source, \
                 source_id = EXCLUDED.source_id, \
                 country = COALESCE(EXCLUDED.country, articles.country), \
                 summary = COALESCE(EXCLUDED.summary, articles.summary), \
                 image_url = COALESCE(EXCLUDED.image_url, articles.image_url), \
                 category = COALESCE(EXCLUDED.category, articles.category), \
                 author = COALESCE(EXCLUDED.author, articles.author), \
                 authors = EXCLUDED.authors, \
                 author_urls = EXCLUDED.author_urls, \
                 tags = EXCLUDED.tags, \
                 mentioned_countries = EXCLUDED.mentioned_countries, \
                 bylines_parsed_version = CASE \
                     WHEN articles.source IS NOT EXCLUDED.source \
                       OR articles.authors IS NOT EXCLUDED.authors \
                       OR articles.author IS NOT COALESCE(EXCLUDED.author, articles.author) \
                     THEN NULL ELSE articles.bylines_parsed_version END, \
                 updated_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
             RETURNING url, id",
        )
        .bind(Json(&rows))
        .fetch_all(&self.pool)
        .await?;
        Ok(ids.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use sqlx::SqlitePool;

    use sqlx::types::Json;

    use super::{source_id, ArticleUpsert};
    use crate::Database;

    #[test]
    fn source_id_collapses_whitespace_and_lowercases() {
        assert_eq!(source_id("  Example \t Wire News "), "example-wire-news");
        assert_eq!(source_id("BBC"), "bbc");
    }

    fn article(url: &str, title: &str) -> ArticleUpsert {
        ArticleUpsert {
            url: url.to_owned(),
            title: title.to_owned(),
            source: "Example Wire".to_owned(),
            country: Some("US".to_owned()),
            summary: Some("summary".to_owned()),
            image_url: None,
            published_at: NaiveDate::from_ymd_opt(2026, 10, 2)
                .expect("date")
                .and_hms_opt(9, 30, 0)
                .expect("time"),
            category: Some("world".to_owned()),
            author: Some("A. Reporter".to_owned()),
            authors: vec!["A. Reporter".to_owned(), "B. Writer".to_owned()],
            author_urls: Vec::new(),
            tags: vec!["politics".to_owned()],
            mentioned_countries: vec!["France".to_owned()],
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn upsert_is_idempotent_and_keeps_feed_fields_current(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let first = database
            .upsert_articles(&[
                article("https://e.org/a", "Old title"),
                article("https://e.org/b", "B"),
            ])
            .await
            .expect("first upsert");
        assert_eq!(first.len(), 2);

        let mut newest = article("https://e.org/a", "Newest title");
        newest.summary = None;
        newest.authors = vec!["C. Editor".to_owned()];
        let second = database
            .upsert_articles(&[article("https://e.org/a", "New title"), newest])
            .await
            .expect("second upsert with an in-batch duplicate");
        assert_eq!(second.len(), 1);
        assert_eq!(second["https://e.org/a"], first["https://e.org/a"]);

        type StoredArticle = (String, Option<String>, Json<Vec<String>>, Json<Vec<String>>);
        let (title, summary, Json(authors), Json(countries)): StoredArticle = sqlx::query_as(
            "SELECT title, summary, authors, mentioned_countries FROM articles WHERE url = $1",
        )
        .bind("https://e.org/a")
        .fetch_one(&pool)
        .await
        .expect("row");
        assert_eq!(title, "Newest title");
        assert_eq!(summary.as_deref(), Some("summary"));
        assert_eq!(authors, vec!["C. Editor".to_owned()]);
        assert_eq!(countries, vec!["France".to_owned()]);
        let source_id: Option<String> =
            sqlx::query_scalar("SELECT source_id FROM articles WHERE url = $1")
                .bind("https://e.org/a")
                .fetch_one(&pool)
                .await
                .expect("source id");
        assert_eq!(source_id.as_deref(), Some("example-wire"));
        let Json(tags): Json<Vec<String>> =
            sqlx::query_scalar("SELECT tags FROM articles WHERE url = $1")
                .bind("https://e.org/a")
                .fetch_one(&pool)
                .await
                .expect("tags");
        assert_eq!(tags, vec!["politics".to_owned()]);
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM articles")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(total, 2);
        assert!(database
            .upsert_articles(&[])
            .await
            .expect("empty")
            .is_empty());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn only_new_or_reattributed_articles_need_their_bylines_parsed(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let ids = database
            .upsert_articles(&[
                article("https://e.org/same", "T"),
                article("https://e.org/authors", "T"),
                article("https://e.org/source", "T"),
            ])
            .await
            .expect("insert");
        let all: Vec<i32> = ids.values().copied().collect();
        assert_eq!(
            database
                .bylines_needing_parse_among(&all, 3)
                .await
                .expect("needing")
                .len(),
            3,
            "new articles need parsing"
        );
        database.mark_bylines_parsed(&all, 3).await.expect("mark");

        let mut reattributed = article("https://e.org/authors", "Retitled");
        reattributed.authors = vec!["C. Editor".to_owned()];
        let mut moved = article("https://e.org/source", "T");
        moved.source = "Other Wire".to_owned();
        let mut unchanged = article("https://e.org/same", "Retitled");
        unchanged.author = None;
        database
            .upsert_articles(&[unchanged, reattributed, moved])
            .await
            .expect("refresh");
        let mut expected = vec![ids["https://e.org/authors"], ids["https://e.org/source"]];
        expected.sort_unstable();
        assert_eq!(
            database
                .bylines_needing_parse_among(&all, 3)
                .await
                .expect("needing"),
            expected
        );
        assert_eq!(
            database
                .bylines_needing_parse_among(&[ids["https://e.org/same"]], 4)
                .await
                .expect("newer parser"),
            vec![ids["https://e.org/same"]]
        );
    }
}
