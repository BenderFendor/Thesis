//! Alias links and the review queue (plan 06 section 4, plan 05 section 4.7).

use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

/// Review kind for a proposed link between two aliases.
pub const ALIAS_LINK_REVIEW: &str = "alias_link";

/// What happened to a judgement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionOutcome {
    /// The judgement was stored.
    Recorded,
    /// No such item.
    NotFound,
    /// Accepting a QID match without choosing one of the proposed items.
    InvalidChoice,
}

/// What the planner needs to know about one alias.
#[derive(Clone, Debug, FromRow)]
pub struct AliasProfileRow {
    pub id: i64,
    pub outlet_scope: String,
    pub normalized_name: String,
    pub is_collective: bool,
    pub observations: i64,
    #[sqlx(json)]
    pub author_urls: Vec<String>,
    #[sqlx(json)]
    pub same_as: Vec<String>,
    #[sqlx(json)]
    pub co_authors: Vec<String>,
}

/// A link with hard evidence.
#[derive(Clone, Debug)]
pub struct AliasLinkWrite {
    pub low: i64,
    pub high: i64,
    pub reason: String,
    pub evidence: String,
}

/// An item for people to judge. `subject_key` identifies it across runs.
#[derive(Clone, Debug)]
pub struct ReviewItemWrite {
    pub subject_key: String,
    pub payload: Value,
    pub impact: f64,
}

#[derive(Clone, Debug, FromRow)]
pub struct ReviewItemRecord {
    pub id: i64,
    pub kind: String,
    pub subject_key: String,
    pub payload: Json<Value>,
    pub impact: f64,
    pub status: String,
}

impl Database {
    pub async fn alias_profiles(&self) -> Result<Vec<AliasProfileRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT a.id, a.outlet_scope, a.normalized_name, a.is_collective, \
                (SELECT COUNT(*) FROM byline_observations o WHERE o.alias_id = a.id) AS observations, \
                (SELECT json_group_array(DISTINCT o.author_url ORDER BY o.author_url) \
                    FROM byline_observations o \
                    WHERE o.alias_id = a.id AND o.author_url IS NOT NULL) AS author_urls, \
                (SELECT json_group_array(DISTINCT s.value ORDER BY s.value) \
                    FROM byline_observations o, json_each(o.same_as) s \
                    WHERE o.alias_id = a.id) AS same_as, \
                (SELECT json_group_array(DISTINCT o2.normalized_name ORDER BY o2.normalized_name) \
                    FROM byline_observations o \
                    JOIN byline_observations o2 ON o2.article_id = o.article_id \
                        AND o2.alias_id <> o.alias_id \
                    WHERE o.alias_id = a.id) AS co_authors \
             FROM author_aliases a",
        )
        .fetch_all(&self.reader)
        .await
    }

    /// Store links; existing ones are kept. Returns how many were new.
    pub async fn store_alias_links(&self, links: &[AliasLinkWrite]) -> Result<u64, sqlx::Error> {
        let mut added = 0;
        for link in links {
            added += sqlx::query(
                "INSERT INTO alias_links (low_alias_id, high_alias_id, reason, evidence) \
                 VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
            )
            .bind(link.low)
            .bind(link.high)
            .bind(&link.reason)
            .bind(&link.evidence)
            .execute(&self.pool)
            .await?
            .rows_affected();
        }
        Ok(added)
    }

    /// Queue items of one kind. A pending item is refreshed; a judged one is left exactly as the
    /// reviewer decided. Returns how many were new.
    pub async fn queue_review_items(
        &self,
        kind: &str,
        items: &[ReviewItemWrite],
    ) -> Result<u64, sqlx::Error> {
        let mut added = 0;
        // The transaction holds the only writer connection, so the existence check
        // and the upsert cannot interleave with another writer.
        let mut transaction = self.pool.begin().await?;
        for item in items {
            let existed: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM review_items WHERE kind = $1 AND subject_key = $2)",
            )
            .bind(kind)
            .bind(&item.subject_key)
            .fetch_one(&mut *transaction)
            .await?;
            sqlx::query(
                "INSERT INTO review_items (kind, subject_key, payload, impact) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (kind, subject_key) DO UPDATE SET \
                     payload = EXCLUDED.payload, impact = EXCLUDED.impact \
                     WHERE review_items.status = 'pending'",
            )
            .bind(kind)
            .bind(&item.subject_key)
            .bind(Json(&item.payload))
            .bind(item.impact)
            .execute(&mut *transaction)
            .await?;
            added += u64::from(!existed);
        }
        transaction.commit().await?;
        Ok(added)
    }

    pub async fn pending_review_items(
        &self,
        kind: &str,
        limit: i64,
    ) -> Result<Vec<ReviewItemRecord>, sqlx::Error> {
        self.pending_review_items_page(kind, limit, 0).await
    }

    pub async fn pending_review_items_page(
        &self,
        kind: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ReviewItemRecord>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, kind, subject_key, payload, impact, status FROM review_items \
             WHERE kind = $1 AND status = 'pending' ORDER BY impact DESC, id LIMIT $2 OFFSET $3",
        )
        .bind(kind)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.reader)
        .await
    }

    /// Record a judgement (`accepted`, `rejected` or `unsure`). Accepting an alias link also
    /// stores the link. Accepting a QID match needs `choice`, one of the item ids the item
    /// proposed, and records it for the outlet.
    pub async fn decide_review_item(
        &self,
        id: i64,
        status: &str,
        reviewer: &str,
        choice: Option<&str>,
    ) -> Result<DecisionOutcome, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let current: Option<(String, Json<Value>)> =
            sqlx::query_as("SELECT kind, payload FROM review_items WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut *transaction)
                .await?;
        let Some((kind, payload)) = current else {
            return Ok(DecisionOutcome::NotFound);
        };
        let accepting = status == "accepted";
        if accepting && kind == crate::QID_MATCH_REVIEW {
            let proposed = payload.0["candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|candidate| candidate["qid"].as_str());
            let valid = choice.filter(|choice| proposed.clone().any(|qid| qid == *choice));
            let (Some(qid), Some(source_name)) = (valid, payload.0["source_name"].as_str()) else {
                return Ok(DecisionOutcome::InvalidChoice);
            };
            sqlx::query(
                "UPDATE outlet_qids SET state = 'reviewed', qid = $2, checked_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
                 WHERE source_name = $1",
            )
            .bind(source_name)
            .bind(qid)
            .execute(&mut *transaction)
            .await?;
        }
        sqlx::query(
            "UPDATE review_items SET status = $2, reviewer = $3, decided_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .bind(reviewer)
        .execute(&mut *transaction)
        .await?;
        if accepting && kind == ALIAS_LINK_REVIEW {
            let low = payload.0["low"].as_i64();
            let high = payload.0["high"].as_i64();
            if let (Some(low), Some(high)) = (low, high) {
                sqlx::query(
                    "INSERT INTO alias_links (low_alias_id, high_alias_id, reason, evidence) \
                     VALUES ($1, $2, 'review', $3) ON CONFLICT DO NOTHING",
                )
                .bind(low)
                .bind(high)
                .bind(reviewer)
                .execute(&mut *transaction)
                .await?;
            }
        }
        transaction.commit().await?;
        Ok(DecisionOutcome::Recorded)
    }

    /// Item counts per kind and status, for the review page header.
    pub async fn review_summary(&self) -> Result<Vec<(String, String, i64)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT kind, status, COUNT(*) FROM review_items GROUP BY kind, status ORDER BY kind, status",
        )
        .fetch_all(&self.reader)
        .await
    }

    pub async fn alias_link_count(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT COUNT(*) FROM alias_links")
            .fetch_one(&self.reader)
            .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::{AliasLinkWrite, DecisionOutcome, ReviewItemWrite, ALIAS_LINK_REVIEW};
    use crate::{ArticleUpsert, BylineObservationWrite, Database};

    async fn two_aliases(database: &Database) -> (i64, i64) {
        let article = ArticleUpsert {
            url: "https://e.org/1".to_owned(),
            title: "T".to_owned(),
            source: "S".to_owned(),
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
        let id = database.upsert_articles(&[article]).await.expect("article")["https://e.org/1"];
        let observation = |ordinal: i32, scope: &str, name: &str| BylineObservationWrite {
            article_id: id,
            outlet_scope: scope.to_owned(),
            ordinal,
            raw_text: name.to_owned(),
            name: name.to_owned(),
            normalized_name: name.to_lowercase(),
            agency_context: None,
            is_collective: false,
            author_url: Some(format!("https://{scope}.org/author/{ordinal}")),
            same_as: vec![format!("https://x.com/{ordinal}")],
        };
        database
            .replace_byline_observations(
                "structured",
                &[id],
                &[
                    observation(0, "a", "Ana Ruiz"),
                    observation(1, "b", "Ben Cole"),
                ],
            )
            .await
            .expect("observations");
        let profiles = database.alias_profiles().await.expect("profiles");
        let ana = profiles
            .iter()
            .find(|p| p.normalized_name == "ana ruiz")
            .expect("ana");
        let ben = profiles
            .iter()
            .find(|p| p.normalized_name == "ben cole")
            .expect("ben");
        assert_eq!(ana.author_urls, ["https://a.org/author/0"]);
        assert_eq!(ana.same_as, ["https://x.com/0"]);
        assert_eq!(ana.co_authors, ["ben cole"]);
        assert_eq!(ana.observations, 1);
        (ana.id.min(ben.id), ana.id.max(ben.id))
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn links_are_stored_once_and_judged_items_are_never_requeued(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let (low, high) = two_aliases(&database).await;
        let link = AliasLinkWrite {
            low,
            high,
            reason: "same_as".to_owned(),
            evidence: "x.com/ana".to_owned(),
        };
        assert_eq!(
            database
                .store_alias_links(std::slice::from_ref(&link))
                .await
                .expect("store"),
            1
        );
        assert_eq!(database.store_alias_links(&[link]).await.expect("again"), 0);

        let item = ReviewItemWrite {
            subject_key: format!("{low}:{high}"),
            payload: json!({ "low": low, "high": high, "score": 0.6 }),
            impact: 0.6,
        };
        assert_eq!(
            database
                .queue_review_items(ALIAS_LINK_REVIEW, std::slice::from_ref(&item))
                .await
                .expect("queue"),
            1
        );
        assert_eq!(
            database
                .queue_review_items(ALIAS_LINK_REVIEW, std::slice::from_ref(&item))
                .await
                .expect("requeue"),
            0
        );
        let pending = database
            .pending_review_items(ALIAS_LINK_REVIEW, 10)
            .await
            .expect("pending");
        assert_eq!(pending.len(), 1);

        assert_eq!(
            database
                .decide_review_item(pending[0].id, "rejected", "operator", None)
                .await
                .expect("decide"),
            DecisionOutcome::Recorded
        );
        assert_eq!(
            database
                .queue_review_items(ALIAS_LINK_REVIEW, &[item])
                .await
                .expect("after"),
            0
        );
        assert!(database
            .pending_review_items(ALIAS_LINK_REVIEW, 10)
            .await
            .expect("none")
            .is_empty());
        assert_eq!(
            database
                .decide_review_item(9_999, "accepted", "operator", None)
                .await
                .expect("missing"),
            DecisionOutcome::NotFound
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn accepting_an_alias_link_review_creates_the_link(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let (low, high) = two_aliases(&database).await;
        database
            .queue_review_items(
                ALIAS_LINK_REVIEW,
                &[ReviewItemWrite {
                    subject_key: format!("{low}:{high}"),
                    payload: json!({ "low": low, "high": high }),
                    impact: 0.5,
                }],
            )
            .await
            .expect("queue");
        let id = database
            .pending_review_items(ALIAS_LINK_REVIEW, 1)
            .await
            .expect("pending")[0]
            .id;
        assert_eq!(database.alias_link_count().await.expect("count"), 0);
        database
            .decide_review_item(id, "accepted", "operator", None)
            .await
            .expect("accept");
        assert_eq!(database.alias_link_count().await.expect("count"), 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn accepting_a_qid_match_records_a_proposed_choice_and_refuses_others(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        database
            .store_outlet_qids(&[crate::OutletQidWrite {
                source_name: "Paper".to_owned(),
                domain: Some("paper.org".to_owned()),
                state: "ambiguous".to_owned(),
                qid: None,
                candidates: json!([{ "qid": "Q1" }, { "qid": "Q2" }]),
            }])
            .await
            .expect("outlet");
        database
            .queue_review_items(
                crate::QID_MATCH_REVIEW,
                &[ReviewItemWrite {
                    subject_key: "Paper".to_owned(),
                    payload: json!({ "source_name": "Paper", "candidates": [{ "qid": "Q1" }, { "qid": "Q2" }] }),
                    impact: 0.0,
                }],
            )
            .await
            .expect("queue");
        let id = database
            .pending_review_items(crate::QID_MATCH_REVIEW, 1)
            .await
            .expect("pending")[0]
            .id;
        for bad in [None, Some("Q99")] {
            assert_eq!(
                database
                    .decide_review_item(id, "accepted", "operator", bad)
                    .await
                    .expect("refused"),
                DecisionOutcome::InvalidChoice
            );
        }
        assert_eq!(
            database
                .pending_review_items(crate::QID_MATCH_REVIEW, 1)
                .await
                .expect("still pending")
                .len(),
            1
        );
        assert_eq!(
            database
                .decide_review_item(id, "accepted", "operator", Some("Q2"))
                .await
                .expect("accept"),
            DecisionOutcome::Recorded
        );
        let (state, qid): (String, Option<String>) =
            sqlx::query_as("SELECT state, qid FROM outlet_qids WHERE source_name = 'Paper'")
                .fetch_one(&pool)
                .await
                .expect("row");
        assert_eq!((state.as_str(), qid.as_deref()), ("reviewed", Some("Q2")));
        assert_eq!(
            database
                .decide_review_item(id, "rejected", "operator", None)
                .await
                .expect("reject"),
            DecisionOutcome::Recorded,
            "rejecting needs no choice"
        );
    }
}
