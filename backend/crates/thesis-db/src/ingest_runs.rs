//! Runs of the jobs that feed the evidence spine, shown as the Atlas ingestion status.

use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

/// Jobs that write evidence the Atlas shows, by their `job_runs` name.
const EVIDENCE_JOBS: &[&str] = &[
    "qid_discovery",
    "publication_entities",
    "wikidata_ownership_walk",
    "wikidata_entity_profiles",
    "gleif_parents",
    "edgar_subsidiaries",
    "nonprofit_revenue",
    "funding_evidence",
    "littlesis_import",
];

#[derive(Clone, Debug, FromRow)]
pub struct WikiIngestRunRecord {
    pub id: String,
    pub adapter: String,
    pub adapter_version: String,
    pub scope: Json<Value>,
    pub started_at: chrono::NaiveDateTime,
    pub completed_at: Option<chrono::NaiveDateTime>,
    pub status: String,
    pub network_mode: String,
    pub documents_count: i32,
    pub snapshots_count: i32,
    pub observations_count: i32,
    pub claims_count: i32,
    pub accepted_count: i32,
    pub candidate_count: i32,
    pub failure: Option<String>,
    pub retryable: bool,
    pub missing_credentials: Json<Value>,
}

impl Database {
    /// Recent runs of the jobs that feed the evidence spine, newest first.
    pub async fn wiki_ingest_runs(
        &self,
        limit: i64,
    ) -> Result<Vec<WikiIngestRunRecord>, sqlx::Error> {
        // Native evidence jobs record their runs in `job_runs`; `evidence_ingest_runs` was the
        // retired Python adapters' table and is never written. Skipped runs mean nothing was due
        // and are left out so they do not crowd real runs out of the window.
        sqlx::query_as::<_, WikiIngestRunRecord>(
            "SELECT CAST(id AS TEXT) AS id, job AS adapter, 'native' AS adapter_version, \
                '{}' AS scope, started_at, finished_at AS completed_at, \
                CASE status WHEN 'queued' THEN 'running' ELSE status END AS status, \
                'live' AS network_mode, 0 AS documents_count, 0 AS snapshots_count, \
                0 AS observations_count, \
                COALESCE(CAST(counts->>'statements' AS INTEGER), \
                    CAST(counts->>'candidate_claims' AS INTEGER), 0) AS claims_count, \
                COALESCE(CAST(counts->>'accepted' AS INTEGER), 0) AS accepted_count, \
                COALESCE(CAST(counts->>'candidates' AS INTEGER), \
                    CAST(counts->>'new_candidate_claims' AS INTEGER), 0) AS candidate_count, \
                CASE WHEN status IN ('failed', 'partial', 'blocked') THEN detail END AS failure, \
                retryable, '[]' AS missing_credentials \
             FROM job_runs WHERE job IN (SELECT value FROM json_each($2)) AND status <> 'skipped' \
             ORDER BY started_at DESC LIMIT $1",
        )
        .bind(limit)
        .bind(Json(EVIDENCE_JOBS))
        .fetch_all(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use crate::Database;

    #[sqlx::test(migrations = "./migrations")]
    async fn evidence_job_runs_are_listed_without_skipped_or_unrelated_runs(
        pool: sqlx::SqlitePool,
    ) {
        sqlx::query(
            "INSERT INTO job_runs (job, started_at, finished_at, status, counts, detail, retryable) VALUES \
             ('wikidata_ownership_walk', strftime('%Y-%m-%d %H:%M:%f000', 'now', '-3 minutes'), strftime('%Y-%m-%d %H:%M:%f000', 'now'), 'success', \
                 '{\"statements\": 12, \"accepted\": 5, \"candidates\": 7}', NULL, false), \
             ('wikidata_ownership_walk', strftime('%Y-%m-%d %H:%M:%f000', 'now', '-2 minutes'), strftime('%Y-%m-%d %H:%M:%f000', 'now'), 'skipped', '{}', NULL, false), \
             ('funding_evidence', strftime('%Y-%m-%d %H:%M:%f000', 'now', '-1 minute'), strftime('%Y-%m-%d %H:%M:%f000', 'now'), 'failed', '{}', 'rate limited', true), \
             ('rss_refresh', strftime('%Y-%m-%d %H:%M:%f000', 'now'), strftime('%Y-%m-%d %H:%M:%f000', 'now'), 'success', '{}', NULL, false)",
        )
        .execute(&pool)
        .await
        .expect("seed runs");
        let runs = Database::from_pool(pool)
            .wiki_ingest_runs(10)
            .await
            .expect("runs");
        let seen: Vec<(&str, &str)> = runs
            .iter()
            .map(|run| (run.adapter.as_str(), run.status.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("funding_evidence", "failed"),
                ("wikidata_ownership_walk", "success")
            ]
        );
        assert_eq!(runs[0].failure.as_deref(), Some("rate limited"));
        assert_eq!(
            (
                runs[1].claims_count,
                runs[1].accepted_count,
                runs[1].candidate_count
            ),
            (12, 5, 7)
        );
    }
}
