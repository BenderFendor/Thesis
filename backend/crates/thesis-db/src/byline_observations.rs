//! Byline observations and outlet-scoped author aliases (plan 06).

use serde::Serialize;
use sqlx::types::Json;

use crate::Database;

/// One parsed author of one article, ready to store.
#[derive(Clone, Debug, Serialize)]
pub struct BylineObservationWrite {
    pub article_id: i32,
    pub outlet_scope: String,
    pub ordinal: i32,
    pub raw_text: String,
    pub name: String,
    pub normalized_name: String,
    pub agency_context: Option<String>,
    pub is_collective: bool,
    pub author_url: Option<String>,
    pub same_as: Vec<String>,
}

/// An article whose byline observations are missing or were made by an older parser.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct BylineBacklogRow {
    pub id: i32,
    pub source: String,
    pub author: Option<String>,
    #[sqlx(json(nullable))]
    pub authors: Option<Vec<String>>,
}

/// Counts of the stored byline layers, for run reports and the plan's numbers to beat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct BylineCounts {
    pub observations: i64,
    pub aliases: i64,
    pub articles_with_observations: i64,
}

impl Database {
    /// Replace every `source` observation of `article_ids` with `rows`, creating aliases as
    /// needed. Re-running with the same input leaves the same rows. Returns rows stored.
    pub async fn replace_byline_observations(
        &self,
        source: &str,
        article_ids: &[i32],
        rows: &[BylineObservationWrite],
    ) -> Result<usize, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("DELETE FROM byline_observations WHERE article_id IN (SELECT value FROM json_each($1)) AND source = $2")
            .bind(sqlx::types::Json(article_ids))
            .bind(source)
            .execute(&mut *transaction)
            .await?;
        if rows.is_empty() {
            transaction.commit().await?;
            return Ok(0);
        }
        sqlx::query(
            "INSERT INTO author_aliases (outlet_scope, normalized_name, display_name, is_collective) \
             SELECT outlet_scope, normalized_name, name, is_collective FROM ( \
                 SELECT r.value->>'outlet_scope' AS outlet_scope, \
                        r.value->>'normalized_name' AS normalized_name, \
                        r.value->>'name' AS name, r.value->>'is_collective' AS is_collective, \
                        ROW_NUMBER() OVER (PARTITION BY r.value->>'outlet_scope', \
                            r.value->>'normalized_name' ORDER BY r.value->>'name') AS first_name \
                 FROM json_each($1) AS r) \
             WHERE first_name = 1 \
             ON CONFLICT (outlet_scope, normalized_name) DO UPDATE SET last_seen = strftime('%Y-%m-%d %H:%M:%f000', 'now'), \
                 is_collective = EXCLUDED.is_collective",
        )
        .bind(Json(rows))
        .execute(&mut *transaction)
        .await?;
        let stored = sqlx::query(
            "INSERT INTO byline_observations (article_id, source, ordinal, raw_text, name, \
                 normalized_name, agency_context, is_collective, author_url, same_as, alias_id) \
             SELECT r.value->>'article_id', $2, r.value->>'ordinal', r.value->>'raw_text', \
                    r.value->>'name', r.value->>'normalized_name', r.value->>'agency_context', \
                    r.value->>'is_collective', r.value->>'author_url', r.value->'same_as', a.id \
             FROM json_each($1) AS r \
             JOIN author_aliases a ON a.outlet_scope = r.value->>'outlet_scope' \
                  AND a.normalized_name = r.value->>'normalized_name'",
        )
        .bind(Json(rows))
        .bind(source)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        transaction.commit().await?;
        Ok(stored as usize)
    }

    /// Articles not yet parsed by `parser_version`, oldest id first.
    pub async fn bylines_needing_parse(
        &self,
        parser_version: i32,
        limit: i64,
    ) -> Result<Vec<BylineBacklogRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, source, author, authors FROM articles \
             WHERE bylines_parsed_version IS NULL OR bylines_parsed_version < $1 \
             ORDER BY id LIMIT $2",
        )
        .bind(parser_version)
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }

    /// The subset of `article_ids` not yet parsed by `parser_version`.
    pub async fn bylines_needing_parse_among(
        &self,
        article_ids: &[i32],
        parser_version: i32,
    ) -> Result<Vec<i32>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT id FROM articles WHERE id IN (SELECT value FROM json_each($1)) \
             AND (bylines_parsed_version IS NULL OR bylines_parsed_version < $2) ORDER BY id",
        )
        .bind(sqlx::types::Json(article_ids))
        .bind(parser_version)
        .fetch_all(&self.reader)
        .await
    }

    /// Record that `article_ids` were parsed by `parser_version`, whether or not they held an
    /// author, so they are not picked again until the parser improves.
    pub async fn mark_bylines_parsed(
        &self,
        article_ids: &[i32],
        parser_version: i32,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE articles SET bylines_parsed_version = $2 WHERE id IN (SELECT value FROM json_each($1))")
            .bind(sqlx::types::Json(article_ids))
            .bind(parser_version)
            .execute(&self.pool)
            .await
            .map(|_| ())
    }

    /// Every alias with its normalized name and current collective flag.
    pub async fn alias_collective_flags(&self) -> Result<Vec<(i64, String, bool)>, sqlx::Error> {
        sqlx::query_as("SELECT id, normalized_name, is_collective FROM author_aliases")
            .fetch_all(&self.reader)
            .await
    }

    /// Set the collective flag on `alias_ids`. Returns rows changed.
    pub async fn set_alias_collective(
        &self,
        alias_ids: &[i64],
        is_collective: bool,
    ) -> Result<u64, sqlx::Error> {
        sqlx::query("UPDATE author_aliases SET is_collective = $2 WHERE id IN (SELECT value FROM json_each($1))")
            .bind(sqlx::types::Json(alias_ids))
            .bind(is_collective)
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected())
    }

    /// Remove aliases no observation points at, left behind when a scope rule changes or an
    /// article's authors are replaced. Linked reporters are untouched. Returns rows removed.
    pub async fn prune_orphan_aliases(&self) -> Result<u64, sqlx::Error> {
        sqlx::query(
            "DELETE FROM author_aliases AS a WHERE a.reporter_id IS NULL \
             AND NOT EXISTS (SELECT 1 FROM byline_observations o WHERE o.alias_id = a.id)",
        )
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected())
    }

    pub async fn byline_counts(&self) -> Result<BylineCounts, sqlx::Error> {
        sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM byline_observations) AS observations, \
                    (SELECT COUNT(*) FROM author_aliases) AS aliases, \
                    (SELECT COUNT(DISTINCT article_id) FROM byline_observations) \
                        AS articles_with_observations",
        )
        .fetch_one(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use sqlx::SqlitePool;

    use super::BylineObservationWrite;
    use crate::{ArticleUpsert, Database};

    fn observation(
        article_id: i32,
        scope: &str,
        ordinal: i32,
        name: &str,
    ) -> BylineObservationWrite {
        BylineObservationWrite {
            article_id,
            outlet_scope: scope.to_owned(),
            ordinal,
            raw_text: format!("raw {name}"),
            name: name.to_owned(),
            normalized_name: name.to_lowercase(),
            agency_context: None,
            is_collective: false,
            author_url: None,
            same_as: Vec::new(),
        }
    }

    async fn article(database: &Database, url: &str) -> i32 {
        let article = ArticleUpsert {
            url: url.to_owned(),
            title: "T".to_owned(),
            source: "The Guardian - UK".to_owned(),
            country: None,
            summary: None,
            image_url: None,
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, 2)
                .expect("date")
                .and_hms_opt(8, 0, 0)
                .expect("time"),
            category: None,
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        };
        database.upsert_articles(&[article]).await.expect("article")[url]
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn one_alias_per_outlet_scope_and_replacement_is_idempotent(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let first = article(&database, "https://e.org/1").await;
        let second = article(&database, "https://e.org/2").await;
        let rows = vec![
            observation(first, "The Guardian", 0, "Ana Ruiz"),
            observation(first, "The Guardian", 1, "Ben Cole"),
            observation(second, "The Guardian", 0, "Ana Ruiz"),
            observation(second, "Politico", 1, "Ana Ruiz"),
        ];
        let ids = [first, second];
        for _ in 0..2 {
            let stored = database
                .replace_byline_observations("rss_byline", &ids, &rows)
                .await
                .expect("replace");
            assert_eq!(stored, 4);
        }
        let counts = database.byline_counts().await.expect("counts");
        assert_eq!(counts.observations, 4);
        assert_eq!(counts.aliases, 3, "Ana Ruiz is one alias per outlet scope");
        assert_eq!(counts.articles_with_observations, 2);

        let shrunk = [observation(first, "The Guardian", 0, "Ana Ruiz")];
        database
            .replace_byline_observations("rss_byline", &[first], &shrunk)
            .await
            .expect("shrink");
        let counts = database.byline_counts().await.expect("counts");
        assert_eq!(
            counts.observations, 3,
            "Ben Cole's observation was replaced away"
        );

        database
            .replace_byline_observations("structured", &[first], &[])
            .await
            .expect("empty structured replace");
        assert_eq!(
            database.byline_counts().await.expect("counts").observations,
            3
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reparse_that_marks_a_name_collective_updates_the_existing_alias(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let id = article(&database, "https://e.org/placeholder").await;
        let person = observation(id, "The Guardian", 0, "Jane Doe");
        database
            .replace_byline_observations("rss_byline", &[id], std::slice::from_ref(&person))
            .await
            .expect("first parse");
        let flagged = BylineObservationWrite {
            is_collective: true,
            ..person
        };
        database
            .replace_byline_observations("rss_byline", &[id], &[flagged])
            .await
            .expect("second parse");
        let collective: bool = sqlx::query_scalar(
            "SELECT is_collective FROM author_aliases WHERE normalized_name = 'jane doe'",
        )
        .fetch_one(&pool)
        .await
        .expect("alias");
        assert!(collective, "the alias follows the newest parse");
        let alias_id: i64 =
            sqlx::query_scalar("SELECT id FROM author_aliases WHERE normalized_name = 'jane doe'")
                .fetch_one(&pool)
                .await
                .expect("alias id");
        assert_eq!(
            database
                .set_alias_collective(&[alias_id], false)
                .await
                .expect("clear"),
            1
        );
        let flags = database.alias_collective_flags().await.expect("flags");
        assert_eq!(flags, vec![(alias_id, "jane doe".to_owned(), false)]);
    }
}
