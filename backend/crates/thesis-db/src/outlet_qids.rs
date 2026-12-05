//! Wikidata items found for catalog outlets.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

/// Review kind for choosing among several Wikidata items for one outlet.
pub const QID_MATCH_REVIEW: &str = "qid_match";

#[derive(Clone, Debug, Serialize)]
pub struct OutletQidWrite {
    pub source_name: String,
    pub domain: Option<String>,
    pub state: String,
    pub qid: Option<String>,
    pub candidates: serde_json::Value,
}

#[derive(Clone, Debug, FromRow)]
pub struct OutletQidRow {
    pub source_name: String,
    pub state: String,
    pub qid: Option<String>,
    pub checked_at: DateTime<Utc>,
}

/// How many catalog outlets have an item, by how it was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QidCounts {
    pub total: i64,
    pub with_qid: i64,
    pub ambiguous: i64,
    pub none: i64,
}

impl Database {
    pub async fn outlet_qid_rows(&self) -> Result<Vec<OutletQidRow>, sqlx::Error> {
        sqlx::query_as("SELECT source_name, state, qid, checked_at FROM outlet_qids")
            .fetch_all(&self.reader)
            .await
    }

    /// Store results. A `reviewed` row is a person's decision and is never overwritten; a
    /// `catalog` row is replaced only by another catalog statement.
    pub async fn store_outlet_qids(&self, rows: &[OutletQidWrite]) -> Result<u64, sqlx::Error> {
        if rows.is_empty() {
            return Ok(0);
        }
        sqlx::query(
            "INSERT INTO outlet_qids AS o (source_name, domain, state, qid, candidates) \
             SELECT r.value->>'source_name', r.value->>'domain', r.value->>'state', \
                 r.value->>'qid', r.value->'candidates' \
             FROM json_each($1) AS r WHERE TRUE \
             ON CONFLICT (source_name) DO UPDATE SET domain = EXCLUDED.domain, \
                 state = EXCLUDED.state, qid = EXCLUDED.qid, candidates = EXCLUDED.candidates, \
                 checked_at = strftime('%Y-%m-%d %H:%M:%f000', 'now') \
             WHERE o.state <> 'reviewed' AND (o.state <> 'catalog' OR EXCLUDED.state = 'catalog')",
        )
        .bind(Json(rows))
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected())
    }

    pub async fn outlet_qid_counts(&self) -> Result<QidCounts, sqlx::Error> {
        let (total, with_qid, ambiguous, none): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE qid IS NOT NULL), \
                    COUNT(*) FILTER (WHERE state = 'ambiguous'), \
                    COUNT(*) FILTER (WHERE state = 'none') FROM outlet_qids",
        )
        .fetch_one(&self.reader)
        .await?;
        Ok(QidCounts {
            total,
            with_qid,
            ambiguous,
            none,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::OutletQidWrite;
    use crate::Database;

    fn write(name: &str, state: &str, qid: Option<&str>) -> OutletQidWrite {
        OutletQidWrite {
            source_name: name.to_owned(),
            domain: Some("example.org".to_owned()),
            state: state.to_owned(),
            qid: qid.map(str::to_owned),
            candidates: json!([]),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn reviewed_and_catalog_rows_are_protected_and_counts_add_up(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        database
            .store_outlet_qids(&[
                write("A", "matched", Some("Q1")),
                write("B", "none", None),
                write("C", "ambiguous", None),
                write("D", "catalog", Some("Q4")),
            ])
            .await
            .expect("insert");
        let counts = database.outlet_qid_counts().await.expect("counts");
        assert_eq!(
            (counts.total, counts.with_qid, counts.ambiguous, counts.none),
            (4, 2, 1, 1)
        );

        sqlx::query(
            "UPDATE outlet_qids SET state = 'reviewed', qid = 'Q9' WHERE source_name = 'C'",
        )
        .execute(&pool)
        .await
        .expect("review");
        let changed = database
            .store_outlet_qids(&[
                write("C", "none", None),
                write("D", "matched", Some("Q5")),
                write("A", "matched", Some("Q2")),
            ])
            .await
            .expect("rediscover");
        assert_eq!(changed, 1, "only the plain matched row is refreshed");
        let rows = database.outlet_qid_rows().await.expect("rows");
        let qid = |name: &str| {
            rows.iter()
                .find(|r| r.source_name == name)
                .and_then(|r| r.qid.clone())
        };
        assert_eq!(qid("C").as_deref(), Some("Q9"), "a reviewed choice stays");
        assert_eq!(qid("D").as_deref(), Some("Q4"), "a catalog statement stays");
        assert_eq!(qid("A").as_deref(), Some("Q2"));
    }
}
