//! Cluster snapshot job (plan 03 section 5): compute the lexical clusters of each window and store
//! them, so `/trending/clusters` reads a precomputed snapshot instead of answering "initializing".

use std::time::Duration;

use serde_json::{json, Map, Value};
use thesis_api::discovery::DiscoveryError;

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::providers::discovery::ClusterWorker;

pub(crate) const CLUSTER_SNAPSHOT_JOB: JobSpec = JobSpec {
    name: "cluster_snapshots",
    start_delay: Duration::from_secs(30),
    every: Duration::from_secs(300),
    timeout: Duration::from_secs(600),
    backoff_initial: Duration::from_secs(60),
    backoff_max: Duration::from_secs(900),
};

const WINDOWS: [&str; 3] = ["1d", "1w", "1m"];

fn describe(error: &DiscoveryError) -> String {
    match error {
        DiscoveryError::VectorStoreUnavailable => "the vector store is unavailable".to_owned(),
        DiscoveryError::Backend(detail) => format!("database or provider failure: {detail}"),
        DiscoveryError::InvalidData(detail) => format!("invalid cluster data: {detail}"),
    }
}

/// One window failing does not stop the others. All windows failing is a failed run; some
/// failing is a partial one, and the previous snapshot stays readable for each failed window.
pub(crate) async fn cluster_snapshot_run(worker: ClusterWorker) -> Result<JobReport, JobError> {
    let mut stored = Map::new();
    let mut failures = Vec::new();
    for window in WINDOWS {
        match worker.refresh(window).await {
            Ok(count) => {
                stored.insert(window.to_owned(), json!(count));
            }
            Err(error) => failures.push(format!("{window}: {}", describe(&error))),
        }
    }
    if failures.len() == WINDOWS.len() {
        return Err(JobError {
            message: failures.join("; "),
            retryable: true,
        });
    }
    let mut report = JobReport::success(Value::Object(stored));
    if !failures.is_empty() {
        report.status = thesis_db::JobRunStatus::Partial;
        report.detail = Some(failures.join("; "));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use thesis_api::discovery::DiscoveryError;

    use super::describe;

    #[test]
    fn failures_read_as_plain_text() {
        assert_eq!(
            describe(&DiscoveryError::VectorStoreUnavailable),
            "the vector store is unavailable"
        );
        assert!(describe(&DiscoveryError::Backend("timeout".to_owned())).contains("timeout"));
    }
}
