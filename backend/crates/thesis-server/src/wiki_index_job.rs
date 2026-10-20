//! Durable wiki request admission and the supervised queue consumer.
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use thesis_api::wiki::{
    WikiIndexError, WikiIndexFuture, WikiIndexTicket, WikiIndexer, WikiReporterIndexRequest,
    WikiSourceIndexRequest,
};
use thesis_db::{Database, JobRunOutcome, JobRunStatus, WikiIndexJob, WikiIndexKind};

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::providers::wiki::WikiIndexerProvider;

pub(crate) const WIKI_INDEX_JOB: JobSpec = JobSpec {
    name: "wiki_index_queue",
    start_delay: Duration::from_secs(1),
    every: Duration::from_secs(15),
    timeout: Duration::from_secs(660),
    backoff_initial: Duration::from_secs(5),
    backoff_max: Duration::from_secs(60),
};

#[derive(Clone)]
pub(crate) struct QueuedWikiIndexer {
    database: Database,
}

impl QueuedWikiIndexer {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }

    async fn enqueue(
        &self,
        kind: WikiIndexKind,
        request: impl Serialize,
    ) -> Result<WikiIndexTicket, WikiIndexError> {
        let payload = serde_json::to_value(request)
            .map_err(|error| WikiIndexError::Failed(error.to_string()))?;
        self.database
            .enqueue_wiki_index_job(kind, payload)
            .await
            .map_err(|error| WikiIndexError::Failed(error.to_string()))?
            .map(|job_id| WikiIndexTicket { job_id })
            .ok_or(WikiIndexError::QueueFull)
    }
}

impl WikiIndexer for QueuedWikiIndexer {
    fn index_source(
        &self,
        request: WikiSourceIndexRequest,
    ) -> WikiIndexFuture<Result<WikiIndexTicket, WikiIndexError>> {
        let provider = self.clone();
        Box::pin(async move { provider.enqueue(WikiIndexKind::Source, request).await })
    }

    fn index_reporters(
        &self,
        request: WikiReporterIndexRequest,
    ) -> WikiIndexFuture<Result<WikiIndexTicket, WikiIndexError>> {
        let provider = self.clone();
        Box::pin(async move { provider.enqueue(WikiIndexKind::Reporters, request).await })
    }
}

pub(crate) async fn wiki_index_run(
    database: Database,
    indexer: WikiIndexerProvider,
    metrics: crate::request_trace::RuntimeMetrics,
) -> Result<JobReport, JobError> {
    let Some(job) = database
        .claim_wiki_index_job()
        .await
        .map_err(database_error)?
    else {
        return Ok(JobReport::success(json!({"processed":0})).next_run_in(Duration::from_secs(30)));
    };
    let job_id = job.job_id;
    let run_metrics = metrics.start_job(job.kind.job_name());
    let result = tokio::time::timeout(Duration::from_secs(600), execute_job(indexer, job)).await;
    let outcome = match result {
        Ok(Ok((status, counts))) => JobRunOutcome {
            status,
            counts,
            detail: None,
            retryable: false,
        },
        Ok(Err(WikiIndexError::Unavailable)) => JobRunOutcome {
            status: JobRunStatus::Blocked,
            counts: json!({}),
            detail: Some("Wiki research provider is not configured or available".to_owned()),
            retryable: false,
        },
        Ok(Err(error)) => JobRunOutcome {
            status: JobRunStatus::Failed,
            counts: json!({}),
            detail: Some(error.to_string()),
            retryable: false,
        },
        Err(_) => JobRunOutcome {
            status: JobRunStatus::Failed,
            counts: json!({}),
            detail: Some("Wiki indexing exceeded its 600-second deadline".to_owned()),
            retryable: true,
        },
    };
    run_metrics.finish(outcome.status.as_str());
    database
        .finish_job_run(job_id, &outcome)
        .await
        .map_err(database_error)?;
    Ok(
        JobReport::success(
            json!({"processed":1,"job_id":job_id,"outcome":outcome.status.as_str()}),
        )
        .next_run_in(Duration::from_secs(1)),
    )
}

async fn execute_job(
    indexer: WikiIndexerProvider,
    job: WikiIndexJob,
) -> Result<(JobRunStatus, Value), WikiIndexError> {
    match job.kind {
        WikiIndexKind::Source => {
            let request = serde_json::from_value(job.request_json.0).map_err(invalid_payload)?;
            if indexer.index_source(request).await? {
                Ok((JobRunStatus::Success, json!({"sources_indexed":1})))
            } else {
                Err(WikiIndexError::Failed(
                    "Source indexing did not complete".to_owned(),
                ))
            }
        }
        WikiIndexKind::Reporters => {
            let request = serde_json::from_value(job.request_json.0).map_err(invalid_payload)?;
            let result = indexer.index_reporters_work(request).await?;
            let status =
                if result.sparql_seed.failed > 0 || result.unresolved_author_index.failed > 0 {
                    JobRunStatus::Partial
                } else {
                    JobRunStatus::Success
                };
            Ok((
                status,
                serde_json::to_value(result).map_err(invalid_payload)?,
            ))
        }
    }
}

fn invalid_payload(error: serde_json::Error) -> WikiIndexError {
    WikiIndexError::Failed(format!(
        "Invalid persisted wiki indexing request or result: {error}"
    ))
}

fn database_error(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}
