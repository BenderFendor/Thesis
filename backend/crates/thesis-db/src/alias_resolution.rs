//! Storage for resolving aliases against Wikidata (plan 06 section 5.5).

use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

/// An alias worth looking up, with recent headlines for the context signal.
#[derive(Clone, Debug, FromRow)]
pub struct ResolveCandidate {
    pub alias_id: i64,
    pub display_name: String,
    pub outlet_scope: String,
    #[sqlx(json)]
    pub headlines: Vec<String>,
}

/// The result of one lookup.
#[derive(Clone, Debug)]
pub struct ResolutionWrite {
    pub alias_id: i64,
    /// `matched`, `ambiguous`, `no_journalist` or `failed`.
    pub state: &'static str,
    pub qid: Option<String>,
    pub score: Option<f64>,
    pub explanation: Option<String>,
    pub candidates: Value,
}

impl Database {
    /// Person aliases with at least `min_observations` articles that have no reporter yet and no
    /// fresh lookup: matched or no-journalist results are rechecked after `stale_days`, failures
    /// after `failed_hours`.
    pub async fn aliases_to_resolve(
        &self,
        limit: i64,
        min_observations: i64,
        stale_days: i32,
        failed_hours: i32,
    ) -> Result<Vec<ResolveCandidate>, sqlx::Error> {
        sqlx::query_as(
            "SELECT a.id AS alias_id, a.display_name, a.outlet_scope, \
                    (SELECT json_group_array(latest.title ORDER BY latest.published_at DESC) \
                     FROM (SELECT ar.title, ar.published_at FROM byline_observations o \
                        JOIN articles ar ON ar.id = o.article_id WHERE o.alias_id = a.id \
                        ORDER BY ar.published_at DESC LIMIT 5) AS latest) AS headlines \
             FROM author_aliases a \
             LEFT JOIN alias_resolutions r ON r.alias_id = a.id \
             WHERE NOT a.is_collective AND a.reporter_id IS NULL \
               AND (SELECT COUNT(*) FROM byline_observations o WHERE o.alias_id = a.id) >= $2 \
               AND (r.alias_id IS NULL \
                    OR (r.state = 'failed' AND r.checked_at < strftime('%Y-%m-%d %H:%M:%f000', 'now', '-' || $4 || ' hours')) \
                    OR (r.state <> 'failed' AND r.checked_at < strftime('%Y-%m-%d %H:%M:%f000', 'now', '-' || $3 || ' days'))) \
             ORDER BY (SELECT COUNT(*) FROM byline_observations o WHERE o.alias_id = a.id) DESC, a.id \
             LIMIT $1",
        )
        .bind(limit)
        .bind(min_observations)
        .bind(stale_days)
        .bind(failed_hours)
        .fetch_all(&self.reader)
        .await
    }

    /// Record a lookup. A match also finds or creates the reporter for that Wikidata item and
    /// links the alias to it.
    pub async fn store_resolution(&self, write: &ResolutionWrite) -> Result<(), sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO alias_resolutions (alias_id, state, qid, score, explanation, candidates) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (alias_id) DO UPDATE SET state = EXCLUDED.state, qid = EXCLUDED.qid, \
                 score = EXCLUDED.score, explanation = EXCLUDED.explanation, \
                 candidates = EXCLUDED.candidates, checked_at = strftime('%Y-%m-%d %H:%M:%f000', 'now')",
        )
        .bind(write.alias_id)
        .bind(write.state)
        .bind(write.qid.as_deref())
        .bind(write.score)
        .bind(write.explanation.as_deref())
        .bind(Json(&write.candidates))
        .execute(&mut *transaction)
        .await?;
        if let (true, Some(qid)) = (write.state == "matched", write.qid.as_deref()) {
            let reporter_id: i32 = match sqlx::query_scalar(
                "SELECT id FROM reporters WHERE wikidata_qid = $1 AND merged_into IS NULL \
                 ORDER BY id LIMIT 1",
            )
            .bind(qid)
            .fetch_optional(&mut *transaction)
            .await?
            {
                Some(id) => id,
                None => {
                    sqlx::query_scalar(
                        "INSERT INTO reporters (name, normalized_name, canonical_name, \
                             wikidata_qid, wikidata_url, is_collective, match_status, \
                             created_at, updated_at) \
                         SELECT a.display_name, a.normalized_name, a.display_name, $2, $3, FALSE, \
                                'matched', strftime('%Y-%m-%d %H:%M:%f000', 'now'), strftime('%Y-%m-%d %H:%M:%f000', 'now') \
                         FROM author_aliases a WHERE a.id = $1 RETURNING id",
                    )
                    .bind(write.alias_id)
                    .bind(qid)
                    .bind(format!("https://www.wikidata.org/wiki/{qid}"))
                    .fetch_one(&mut *transaction)
                    .await?
                }
            };
            sqlx::query("UPDATE author_aliases SET reporter_id = $2 WHERE id = $1")
                .bind(write.alias_id)
                .bind(reporter_id)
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

    use super::ResolutionWrite;
    use crate::{ArticleUpsert, BylineObservationWrite, Database};

    async fn alias_with_articles(database: &Database, count: usize) -> i64 {
        let articles: Vec<ArticleUpsert> = (0..count)
            .map(|n| ArticleUpsert {
                url: format!("https://e.org/{n}"),
                title: format!("Headline {n}"),
                source: "S".to_owned(),
                country: None,
                summary: None,
                image_url: None,
                published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, 2)
                    .expect("date")
                    .and_hms_opt(8, n as u32, 0)
                    .expect("time"),
                category: None,
                author: None,
                authors: Vec::new(),
                author_urls: Vec::new(),
                tags: Vec::new(),
                mentioned_countries: Vec::new(),
            })
            .collect();
        let ids = database.upsert_articles(&articles).await.expect("articles");
        let ids: Vec<i32> = ids.values().copied().collect();
        let rows: Vec<BylineObservationWrite> = ids
            .iter()
            .map(|id| BylineObservationWrite {
                article_id: *id,
                outlet_scope: "S".to_owned(),
                ordinal: 0,
                raw_text: "Ana Ruiz".to_owned(),
                name: "Ana Ruiz".to_owned(),
                normalized_name: "ana ruiz".to_owned(),
                agency_context: None,
                is_collective: false,
                author_url: None,
                same_as: Vec::new(),
            })
            .collect();
        database
            .replace_byline_observations("rss_byline", &ids, &rows)
            .await
            .expect("observations");
        database.alias_profiles().await.expect("profiles")[0].id
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn candidates_need_enough_articles_and_are_not_retried_while_fresh(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let alias = alias_with_articles(&database, 3).await;
        assert!(database
            .aliases_to_resolve(10, 4, 7, 6)
            .await
            .expect("few")
            .is_empty());
        let found = database
            .aliases_to_resolve(10, 2, 7, 6)
            .await
            .expect("found");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].headlines.len(), 3);
        assert_eq!(found[0].headlines[0], "Headline 2", "newest first");

        let write = ResolutionWrite {
            alias_id: alias,
            state: "no_journalist",
            qid: None,
            score: None,
            explanation: None,
            candidates: json!([]),
        };
        database.store_resolution(&write).await.expect("store");
        assert!(database
            .aliases_to_resolve(10, 2, 7, 6)
            .await
            .expect("fresh")
            .is_empty());
        let failed = ResolutionWrite {
            state: "failed",
            ..write
        };
        database.store_resolution(&failed).await.expect("failed");
        assert!(database
            .aliases_to_resolve(10, 2, 7, 6)
            .await
            .expect("fresh failure")
            .is_empty());
        assert_eq!(
            database
                .aliases_to_resolve(10, 2, 7, 0)
                .await
                .expect("retry failed")
                .len(),
            1
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_match_creates_one_reporter_per_item_and_links_the_alias(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let alias = alias_with_articles(&database, 2).await;
        let matched = ResolutionWrite {
            alias_id: alias,
            state: "matched",
            qid: Some("Q42".to_owned()),
            score: Some(0.9),
            explanation: None,
            candidates: json!([{ "qid": "Q42" }]),
        };
        database.store_resolution(&matched).await.expect("match");
        database.store_resolution(&matched).await.expect("again");
        let (reporters, linked): (i64, Option<i32>) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM reporters WHERE wikidata_qid = 'Q42'), reporter_id \
             FROM author_aliases WHERE id = $1",
        )
        .bind(alias)
        .fetch_one(&pool)
        .await
        .expect("rows");
        assert_eq!(reporters, 1);
        assert!(linked.is_some());
        assert!(database
            .aliases_to_resolve(10, 2, 7, 6)
            .await
            .expect("linked")
            .is_empty());
    }
}
