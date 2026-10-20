//! Durable, bounded admission for operator-triggered wiki indexing.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::{Database, JobRunRecord};

/// Work accepted by the wiki indexing worker.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum WikiIndexKind {
    Source,
    Reporters,
}

impl WikiIndexKind {
    /// Bounded ledger and metric name for this work kind.
    pub fn job_name(self) -> &'static str {
        match self {
            Self::Source => "wiki_source_index",
            Self::Reporters => "wiki_reporter_index",
        }
    }
}

/// One claimed request. Its ledger row is already running.
#[derive(Debug, FromRow)]
pub struct WikiIndexJob {
    pub job_id: i64,
    pub kind: WikiIndexKind,
    pub request_json: Json<Value>,
}

impl Database {
    /// Return an existing active identical request or enqueue it atomically.
    /// `None` means the shared 64-job admission limit has been reached.
    pub async fn enqueue_wiki_index_job(
        &self,
        kind: WikiIndexKind,
        request: Value,
    ) -> Result<Option<i64>, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('scoop.wiki_index_queue'))")
            .execute(&mut *transaction)
            .await?;
        let existing: Option<i64> = sqlx::query_scalar(
            "SELECT q.job_id FROM wiki_index_jobs q JOIN job_runs r ON r.id=q.job_id \
             WHERE q.kind=$1 AND q.request_json=$2 \
               AND (r.status IN ('queued','running') OR (r.status='failed' AND r.retryable)) \
             ORDER BY q.job_id LIMIT 1",
        )
        .bind(kind)
        .bind(Json(&request))
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some(id) = existing {
            transaction.commit().await?;
            return Ok(Some(id));
        }
        let active: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM wiki_index_jobs q JOIN job_runs r ON r.id=q.job_id \
             WHERE r.status IN ('queued','running') OR (r.status='failed' AND r.retryable)",
        )
        .fetch_one(&mut *transaction)
        .await?;
        if active >= 64 {
            return Ok(None);
        }
        let id = sqlx::query_scalar(
            "INSERT INTO job_runs (job,status) VALUES ($1,'queued') RETURNING id",
        )
        .bind(kind.job_name())
        .fetch_one(&mut *transaction)
        .await?;
        sqlx::query("INSERT INTO wiki_index_jobs(job_id,kind,request_json) VALUES ($1,$2,$3)")
            .bind(id)
            .bind(kind)
            .bind(Json(request))
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(Some(id))
    }

    /// Claim the oldest queued request without competing workers claiming it twice.
    pub async fn claim_wiki_index_job(&self) -> Result<Option<WikiIndexJob>, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let job = sqlx::query_as::<_, WikiIndexJob>(
            "SELECT q.job_id,q.kind,q.request_json FROM wiki_index_jobs q \
             JOIN job_runs r ON r.id=q.job_id \
             WHERE r.status='queued' OR (r.status='failed' AND r.retryable) \
             ORDER BY q.job_id LIMIT 1 FOR UPDATE OF r SKIP LOCKED",
        )
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some(job) = &job {
            sqlx::query(
                "UPDATE job_runs SET status='running',started_at=now(),finished_at=NULL, \
                 counts='{}'::jsonb,detail=NULL,retryable=FALSE WHERE id=$1",
            )
            .bind(job.job_id)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(job)
    }

    /// Recent wiki requests, including queued and completed runs, with their real outcomes.
    pub async fn wiki_index_job_runs(&self, limit: i64) -> Result<Vec<JobRunRecord>, sqlx::Error> {
        sqlx::query_as(
            "SELECT r.id,r.job,r.started_at,r.finished_at,r.status,r.counts,r.detail,r.retryable \
             FROM job_runs r JOIN wiki_index_jobs q ON q.job_id=r.id \
             ORDER BY r.id DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
    }

    /// Look up a returned wiki job ID even after it leaves the recent-run window.
    pub async fn wiki_index_job_run(&self, id: i64) -> Result<Option<JobRunRecord>, sqlx::Error> {
        sqlx::query_as(
            "SELECT r.id,r.job,r.started_at,r.finished_at,r.status,r.counts,r.detail,r.retryable \
             FROM job_runs r JOIN wiki_index_jobs q ON q.job_id=r.id WHERE r.id=$1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JobRunOutcome, JobRunStatus};
    use serde_json::json;

    #[sqlx::test(migrations = "./migrations")]
    async fn duplicate_admission_claim_and_restart_preserve_pending_work(pool: sqlx::PgPool) {
        let database = Database::from_pool(pool);
        let request = json!({"source_name":"Example"});
        let first = database
            .enqueue_wiki_index_job(WikiIndexKind::Source, request.clone())
            .await
            .expect("enqueue")
            .expect("capacity");
        assert_eq!(
            database
                .enqueue_wiki_index_job(WikiIndexKind::Source, request.clone())
                .await
                .expect("duplicate"),
            Some(first)
        );
        assert_eq!(
            database.close_abandoned_job_runs().await.expect("startup"),
            0
        );
        let job = database
            .claim_wiki_index_job()
            .await
            .expect("claim")
            .expect("queued work");
        assert_eq!(job.job_id, first);
        assert_eq!(job.request_json.0, request);
        assert!(database
            .claim_wiki_index_job()
            .await
            .expect("no duplicate claim")
            .is_none());
        assert_eq!(
            database
                .close_abandoned_job_runs()
                .await
                .expect("startup recovery"),
            1
        );
        assert_eq!(
            database
                .enqueue_wiki_index_job(WikiIndexKind::Source, request.clone())
                .await
                .expect("deduplicate retryable work"),
            Some(first)
        );
        let recovered = database
            .claim_wiki_index_job()
            .await
            .expect("retry claim")
            .expect("retryable work");
        assert_eq!(recovered.job_id, first);
        assert_eq!(recovered.request_json.0, request);
        database
            .finish_job_run(
                first,
                &JobRunOutcome {
                    status: JobRunStatus::Success,
                    counts: json!({"indexed":1}),
                    detail: None,
                    retryable: false,
                },
            )
            .await
            .expect("finish");
        let second = database
            .enqueue_wiki_index_job(WikiIndexKind::Source, request)
            .await
            .expect("new run")
            .expect("capacity");
        assert_ne!(second, first);
        let runs = database.wiki_index_job_runs(10).await.expect("status");
        assert_eq!(runs[0].status, JobRunStatus::Queued);
        assert_eq!(runs[1].status, JobRunStatus::Success);
        assert_eq!(runs[1].counts.0["indexed"], 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn admission_limit_still_returns_an_existing_job(pool: sqlx::PgPool) {
        let database = Database::from_pool(pool);
        let mut first = None;
        for index in 0..64 {
            let id = database
                .enqueue_wiki_index_job(WikiIndexKind::Source, json!({"source":index}))
                .await
                .expect("enqueue")
                .expect("capacity");
            first.get_or_insert(id);
        }
        assert!(database
            .enqueue_wiki_index_job(WikiIndexKind::Source, json!({"source":64}))
            .await
            .expect("full queue")
            .is_none());
        assert_eq!(
            database
                .enqueue_wiki_index_job(WikiIndexKind::Source, json!({"source":0}))
                .await
                .expect("existing under pressure"),
            first
        );
    }
}
