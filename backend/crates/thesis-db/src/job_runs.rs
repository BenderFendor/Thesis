//! Ledger of background job runs (`job_runs`), written by the job supervisor.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum JobRunStatus {
    Queued,
    Running,
    Success,
    Partial,
    Failed,
    Skipped,
    Blocked,
}

impl JobRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Success => "success",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Blocked => "blocked",
        }
    }
}

/// How a run ended. `detail` is the failure text, skip reason or missing credential names.
#[derive(Clone, Debug)]
pub struct JobRunOutcome {
    pub status: JobRunStatus,
    pub counts: Value,
    pub detail: Option<String>,
    pub retryable: bool,
}

#[derive(Clone, Debug, FromRow)]
pub struct JobRunRecord {
    pub id: i64,
    pub job: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: JobRunStatus,
    pub counts: Json<Value>,
    pub detail: Option<String>,
    pub retryable: bool,
}

impl Database {
    pub async fn start_job_run(&self, job: &str) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("INSERT INTO job_runs (job, status) VALUES ($1, 'running') RETURNING id")
            .bind(job)
            .fetch_one(&self.pool)
            .await
    }

    pub async fn finish_job_run(
        &self,
        id: i64,
        outcome: &JobRunOutcome,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE job_runs SET finished_at = strftime('%Y-%m-%d %H:%M:%f000', 'now'), status = $2, counts = $3, \
             detail = $4, retryable = $5 WHERE id = $1",
        )
        .bind(id)
        .bind(outcome.status)
        .bind(Json(&outcome.counts))
        .bind(outcome.detail.as_deref())
        .bind(outcome.retryable)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    /// Runs left `running` by a previous process are closed as failed and retryable.
    pub async fn close_abandoned_job_runs(&self) -> Result<u64, sqlx::Error> {
        sqlx::query(
            "UPDATE job_runs SET finished_at = strftime('%Y-%m-%d %H:%M:%f000', 'now'), status = 'failed', retryable = TRUE, \
             detail = 'process stopped before the run finished' WHERE status = 'running'",
        )
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected())
    }

    pub async fn last_successful_job_run(
        &self,
        job: &str,
    ) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT finished_at FROM job_runs WHERE job = $1 AND status = 'success' \
             ORDER BY finished_at DESC LIMIT 1",
        )
        .bind(job)
        .fetch_optional(&self.reader)
        .await
    }

    pub async fn recent_job_runs(&self, limit: i64) -> Result<Vec<JobRunRecord>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, job, started_at, finished_at, status, counts, detail, retryable \
             FROM job_runs ORDER BY started_at DESC, id DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::{JobRunOutcome, JobRunStatus};
    use crate::Database;

    #[sqlx::test(migrations = "./migrations")]
    async fn ledger_records_runs_and_closes_abandoned_ones(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let done = database.start_job_run("rss_refresh").await.expect("start");
        database
            .finish_job_run(
                done,
                &JobRunOutcome {
                    status: JobRunStatus::Success,
                    counts: json!({ "articles": 12 }),
                    detail: None,
                    retryable: false,
                },
            )
            .await
            .expect("finish");
        assert!(database
            .last_successful_job_run("rss_refresh")
            .await
            .expect("last success")
            .is_some());
        assert!(database
            .last_successful_job_run("other")
            .await
            .expect("none")
            .is_none());

        let crashed = database.start_job_run("rss_refresh").await.expect("start");
        assert_eq!(database.close_abandoned_job_runs().await.expect("close"), 1);
        let runs = database.recent_job_runs(10).await.expect("list");
        let crashed_run = runs.iter().find(|run| run.id == crashed).expect("run");
        assert_eq!(crashed_run.status, JobRunStatus::Failed);
        assert!(crashed_run.retryable);
        assert_eq!(
            runs.iter()
                .find(|run| run.id == done)
                .expect("run")
                .counts
                .0["articles"],
            12
        );
    }
}
