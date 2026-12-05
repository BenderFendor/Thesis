//! Supervisor for background jobs: schedule, timeout, backoff, a run ledger and clean shutdown.
//!
//! Each job runs in its own task, one run at a time. With a run limit (the profile's job
//! slots), a due run waits for a free slot first; its timeout starts once it has one. Every run
//! is recorded in the ledger (`job_runs`), including runs that failed, timed out or were cut off
//! by shutdown. While the gate (`JobControl::pause`) is closed no run starts; a run that came
//! due waits and starts when it opens.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use crate::request_trace::RuntimeMetrics;
use serde_json::{json, Value};
use thesis_db::{Database, JobRunOutcome, JobRunStatus};
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

/// Where run records go. `Database` is the production ledger.
pub(crate) trait RunLedger: Clone + Send + Sync + 'static {
    fn start(&self, job: &str) -> impl Future<Output = Result<i64, String>> + Send;
    fn finish(
        &self,
        id: i64,
        outcome: JobRunOutcome,
    ) -> impl Future<Output = Result<(), String>> + Send;
}

impl RunLedger for Database {
    async fn start(&self, job: &str) -> Result<i64, String> {
        self.start_job_run(job)
            .await
            .map_err(|error| error.to_string())
    }

    async fn finish(&self, id: i64, outcome: JobRunOutcome) -> Result<(), String> {
        self.finish_job_run(id, &outcome)
            .await
            .map_err(|error| error.to_string())
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct JobSpec {
    pub(crate) name: &'static str,
    /// Wait before the first run.
    pub(crate) start_delay: Duration,
    /// Gap between the end of one run and the start of the next.
    pub(crate) every: Duration,
    /// A run that exceeds this is cancelled and recorded as failed.
    pub(crate) timeout: Duration,
    /// Wait after the first consecutive failure; doubles per failure up to `backoff_max`.
    pub(crate) backoff_initial: Duration,
    pub(crate) backoff_max: Duration,
}

pub(crate) struct JobReport {
    /// `Success`, `Partial`, `Skipped` or `Blocked`; failures are `JobError`s.
    pub(crate) status: JobRunStatus,
    pub(crate) counts: Value,
    pub(crate) detail: Option<String>,
    /// Overrides the schedule's interval for the next run (adaptive polling).
    pub(crate) next_run_in: Option<Duration>,
}

impl JobReport {
    pub(crate) fn success(counts: Value) -> Self {
        Self {
            status: JobRunStatus::Success,
            counts,
            detail: None,
            next_run_in: None,
        }
    }

    pub(crate) fn next_run_in(mut self, delay: Duration) -> Self {
        self.next_run_in = Some(delay);
        self
    }

    pub(crate) fn skipped(reason: impl Into<String>) -> Self {
        Self {
            status: JobRunStatus::Skipped,
            counts: json!({}),
            detail: Some(reason.into()),
            next_run_in: None,
        }
    }
}

pub(crate) struct JobError {
    pub(crate) message: String,
    pub(crate) retryable: bool,
}

type JobFuture = Pin<Box<dyn Future<Output = Result<JobReport, JobError>> + Send>>;

pub(crate) struct Supervisor<L: RunLedger> {
    ledger: L,
    cancel: CancellationToken,
    tasks: JoinSet<()>,
    metrics: RuntimeMetrics,
    slots: Option<Arc<Semaphore>>,
    /// True while runs may start.
    gate: watch::Receiver<bool>,
}

impl<L: RunLedger> Supervisor<L> {
    pub(crate) fn with_metrics(ledger: L, metrics: RuntimeMetrics) -> Self {
        Self {
            ledger,
            cancel: CancellationToken::new(),
            tasks: JoinSet::new(),
            metrics,
            slots: None,
            gate: watch::Sender::new(true).subscribe(),
        }
    }

    /// Start runs of jobs spawned afterwards only while `gate` holds true.
    pub(crate) fn gated_by(mut self, gate: watch::Receiver<bool>) -> Self {
        self.gate = gate;
        self
    }

    /// Let at most `slots` runs, across every job spawned afterwards, be in progress at once.
    /// `None` leaves runs unlimited.
    pub(crate) fn limit_runs(mut self, slots: Option<usize>) -> Self {
        self.slots = slots.map(|slots| Arc::new(Semaphore::new(slots.max(1))));
        self
    }

    pub(crate) fn metrics(&self) -> RuntimeMetrics {
        self.metrics.clone()
    }

    pub(crate) fn new(ledger: L) -> Self {
        Self::with_metrics(ledger, RuntimeMetrics::default())
    }

    pub(crate) fn spawn<F, Fut>(&mut self, spec: JobSpec, job: F)
    where
        F: Fn(CancellationToken) -> Fut + Send + 'static,
        Fut: Future<Output = Result<JobReport, JobError>> + Send + 'static,
    {
        let ledger = self.ledger.clone();
        let cancel = self.cancel.clone();
        let metrics = self.metrics.clone();
        let slots = self.slots.clone();
        let gate = self.gate.clone();

        let job = move |token| -> JobFuture { Box::pin(job(token)) };
        self.tasks.spawn(run_job(
            spec,
            ledger,
            cancel,
            Limits { slots, gate },
            metrics,
            job,
        ));
    }

    /// Stop admitting runs, cancel in-flight ones, and wait up to `deadline` before aborting.
    pub(crate) async fn shutdown(mut self, deadline: Duration) {
        self.cancel.cancel();
        let drained = timeout(deadline, async {
            while let Some(joined) = self.tasks.join_next().await {
                if let Err(error) = joined {
                    tracing::error!(%error, "job task ended abnormally");
                }
            }
        })
        .await;
        if drained.is_err() {
            tracing::warn!("jobs did not stop before the shutdown deadline; aborting");
            self.tasks.abort_all();
        }
    }
}

/// What a due run waits for before it starts.
struct Limits {
    slots: Option<Arc<Semaphore>>,
    gate: watch::Receiver<bool>,
}

async fn run_job<L: RunLedger>(
    spec: JobSpec,
    ledger: L,
    cancel: CancellationToken,
    mut limits: Limits,
    metrics: RuntimeMetrics,
    job: impl Fn(CancellationToken) -> JobFuture,
) {
    if !wait(&cancel, spec.start_delay).await {
        return;
    }
    let mut failures = 0u32;
    loop {
        if !wait_open(&cancel, &mut limits.gate).await {
            return;
        }
        let Some(slot) = take_slot(&cancel, limits.slots.as_ref()).await else {
            return;
        };
        let end = execute(
            &spec,
            &ledger,
            &cancel,
            metrics.clone(),
            job(cancel.child_token()),
        )
        .await;
        drop(slot);

        failures = if end.failed {
            failures.saturating_add(1)
        } else {
            0
        };
        let next = if end.failed {
            backoff(&spec, failures)
        } else {
            end.next_run_in.unwrap_or(spec.every)
        };
        if !wait(&cancel, next).await {
            return;
        }
    }
}

/// A free run slot, or `Some(None)` when runs are unlimited; `None` when shutdown came first.
async fn take_slot(
    cancel: &CancellationToken,
    slots: Option<&Arc<Semaphore>>,
) -> Option<Option<OwnedSemaphorePermit>> {
    let Some(slots) = slots else {
        return Some(None);
    };
    // Biased: once shutdown starts, a slot freed by the cancelled run must not start another.
    tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        permit = Arc::clone(slots).acquire_owned() => permit.ok().map(Some),
    }
}

/// Wait until the gate is open; false when shutdown came first. A gate whose control was
/// dropped counts as open.
async fn wait_open(cancel: &CancellationToken, gate: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        _ = gate.wait_for(|open| *open) => true,
    }
}

/// Run `job` once outside any schedule (an app's on-demand refresh) with the job's timeout,
/// and record it in the ledger. True when it succeeded.
pub(crate) async fn run_once<L: RunLedger>(
    spec: &JobSpec,
    ledger: &L,
    metrics: RuntimeMetrics,
    job: impl Future<Output = Result<JobReport, JobError>> + Send + 'static,
) -> bool {
    let end = execute(
        spec,
        ledger,
        &CancellationToken::new(),
        metrics,
        Box::pin(job),
    )
    .await;
    !end.failed
}

/// Returns false when shutdown interrupted the wait.
async fn wait(cancel: &CancellationToken, duration: Duration) -> bool {
    tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        () = sleep(duration) => true,
    }
}

fn backoff(spec: &JobSpec, failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    spec.backoff_initial
        .saturating_mul(1 << doublings)
        .min(spec.backoff_max)
}

struct RunEnd {
    failed: bool,
    next_run_in: Option<Duration>,
}

/// Run once and record it.
async fn execute<L: RunLedger>(
    spec: &JobSpec,
    ledger: &L,
    cancel: &CancellationToken,
    metrics: RuntimeMetrics,
    run: JobFuture,
) -> RunEnd {
    let run_metrics = metrics.start_job(spec.name);

    let id = match ledger.start(spec.name).await {
        Ok(id) => Some(id),
        Err(error) => {
            tracing::error!(job = spec.name, %error, "could not record job start");
            None
        }
    };
    let result = tokio::select! {
        biased;
        () = cancel.cancelled() => Err(JobError {
            message: "cancelled by shutdown".to_owned(),
            retryable: true,
        }),
        finished = timeout(spec.timeout, run) => finished.unwrap_or_else(|_| Err(JobError {
            message: format!("timed out after {} seconds", spec.timeout.as_secs()),
            retryable: true,
        })),
    };
    let failed = result.is_err();
    let mut next_run_in = None;
    let outcome = match result {
        Ok(report) => {
            next_run_in = report.next_run_in;
            JobRunOutcome {
                status: report.status,
                counts: report.counts,
                detail: report.detail,
                retryable: false,
            }
        }
        Err(error) => {
            tracing::warn!(job = spec.name, error = %error.message, "job run failed");
            JobRunOutcome {
                status: JobRunStatus::Failed,
                counts: json!({}),
                detail: Some(error.message),
                retryable: error.retryable,
            }
        }
    };
    let metric_status = outcome.status.as_str();
    if let Some(id) = id {
        if let Err(error) = ledger.finish(id, outcome).await {
            tracing::error!(job = spec.name, %error, "could not record job outcome");
        }
    }
    run_metrics.finish(metric_status);

    RunEnd {
        failed,
        next_run_in,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use serde_json::json;
    use thesis_db::{JobRunOutcome, JobRunStatus};

    use super::{backoff, run_once, JobError, JobReport, JobSpec, RunLedger, Supervisor};
    use crate::request_trace::RuntimeMetrics;
    use tokio::sync::watch;

    type LedgerRow = (String, Option<JobRunOutcome>);

    #[derive(Clone, Default)]
    struct MemoryLedger(Arc<Mutex<Vec<LedgerRow>>>);

    impl MemoryLedger {
        fn finished(&self) -> Vec<(String, JobRunStatus, Option<String>)> {
            self.0
                .lock()
                .expect("ledger")
                .iter()
                .filter_map(|(job, outcome)| {
                    let outcome = outcome.as_ref()?;
                    Some((job.clone(), outcome.status, outcome.detail.clone()))
                })
                .collect()
        }
    }

    impl RunLedger for MemoryLedger {
        async fn start(&self, job: &str) -> Result<i64, String> {
            let mut rows = self.0.lock().expect("ledger");
            rows.push((job.to_owned(), None));
            Ok(i64::try_from(rows.len() - 1).expect("row index"))
        }

        async fn finish(&self, id: i64, outcome: JobRunOutcome) -> Result<(), String> {
            let index = usize::try_from(id).expect("row index");
            self.0.lock().expect("ledger")[index].1 = Some(outcome);
            Ok(())
        }
    }

    fn spec(start_delay: Duration, every: Duration, timeout: Duration) -> JobSpec {
        JobSpec {
            name: "test_job",
            start_delay,
            every,
            timeout,
            backoff_initial: Duration::from_millis(5),
            backoff_max: Duration::from_millis(20),
        }
    }

    const HOUR: Duration = Duration::from_secs(3600);
    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// Poll until `condition` holds, so a loaded machine slows the test instead of failing it.
    async fn wait_until(condition: impl Fn() -> bool) {
        for _ in 0..500 {
            if condition() {
                return;
            }
            tokio::time::sleep(MS(10)).await;
        }
        panic!("condition did not hold within five seconds");
    }

    #[tokio::test]
    async fn once_job_runs_a_single_time_and_is_recorded() {
        let ledger = MemoryLedger::default();

        let metrics = RuntimeMetrics::default();
        let mut supervisor = Supervisor::with_metrics(ledger.clone(), metrics.clone());

        supervisor.spawn(spec(MS(1), HOUR, MS(500)), |_| async {
            Ok(JobReport::success(json!({ "rows": 3 })))
        });
        tokio::time::sleep(MS(80)).await;
        supervisor.shutdown(MS(200)).await;
        assert_eq!(
            ledger.finished(),
            vec![("test_job".to_owned(), JobRunStatus::Success, None)]
        );
        let exposition = metrics.prometheus_text();
        assert!(
            exposition.contains("background_job_runs_total{job=\"test_job\",status=\"success\"} 1")
        );
    }

    #[tokio::test]
    async fn a_closed_gate_holds_due_runs_until_it_opens() {
        let ledger = MemoryLedger::default();
        let (gate, opened) = watch::channel(false);
        let mut supervisor = Supervisor::new(ledger.clone()).gated_by(opened);
        supervisor.spawn(spec(MS(0), HOUR, MS(500)), |_| async {
            Ok(JobReport::success(json!({})))
        });
        tokio::time::sleep(MS(50)).await;
        assert!(ledger.finished().is_empty(), "no run starts while closed");
        gate.send_replace(true);
        wait_until(|| ledger.finished().len() == 1).await;
        supervisor.shutdown(MS(200)).await;
    }

    #[tokio::test]
    async fn shutdown_is_not_held_by_a_closed_gate() {
        let (_gate, opened) = watch::channel(false);
        let mut supervisor = Supervisor::new(MemoryLedger::default()).gated_by(opened);
        supervisor.spawn(spec(MS(0), HOUR, MS(500)), |_| async {
            Ok(JobReport::success(json!({})))
        });
        tokio::time::timeout(MS(1000), supervisor.shutdown(MS(5000)))
            .await
            .expect("a paused supervisor stops at once");
    }

    #[tokio::test]
    async fn a_run_outside_the_schedule_is_recorded() {
        let ledger = MemoryLedger::default();
        let job = async { Ok(JobReport::success(json!({ "rows": 1 }))) };
        assert!(
            run_once(
                &spec(MS(0), HOUR, MS(500)),
                &ledger,
                RuntimeMetrics::default(),
                job
            )
            .await
        );
        assert_eq!(
            ledger.finished(),
            vec![("test_job".to_owned(), JobRunStatus::Success, None)]
        );
    }

    #[tokio::test]
    async fn interval_job_repeats_and_failures_do_not_stop_it() {
        let ledger = MemoryLedger::default();
        let calls = Arc::new(AtomicU32::new(0));
        let mut supervisor = Supervisor::new(ledger.clone());
        let counter = Arc::clone(&calls);
        supervisor.spawn(spec(MS(0), MS(5), MS(500)), move |_| {
            let attempt = counter.fetch_add(1, Ordering::SeqCst);
            async move {
                if attempt == 0 {
                    Err(JobError {
                        message: "feed down".to_owned(),
                        retryable: true,
                    })
                } else {
                    Ok(JobReport::skipped("nothing due"))
                }
            }
        });
        wait_until(|| ledger.finished().len() >= 3).await;
        supervisor.shutdown(MS(200)).await;
        let rows = ledger.finished();
        assert_eq!(rows[0].1, JobRunStatus::Failed);
        assert_eq!(rows[0].2.as_deref(), Some("feed down"));
        assert!(rows.len() >= 3);
        assert!(rows[1..].iter().all(|row| row.1 == JobRunStatus::Skipped));
    }

    #[tokio::test]
    async fn timeout_is_recorded_as_a_retryable_failure() {
        let ledger = MemoryLedger::default();
        let mut supervisor = Supervisor::new(ledger.clone());
        supervisor.spawn(spec(MS(0), HOUR, MS(10)), |_| async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(JobReport::success(json!({})))
        });
        tokio::time::sleep(MS(100)).await;
        supervisor.shutdown(MS(200)).await;
        let rows = ledger.finished();
        assert_eq!(rows[0].1, JobRunStatus::Failed);
        assert!(rows[0]
            .2
            .as_deref()
            .is_some_and(|text| text.starts_with("timed out")));
    }

    #[tokio::test]
    async fn shutdown_cancels_an_in_flight_run_and_records_it() {
        let ledger = MemoryLedger::default();
        let metrics = RuntimeMetrics::default();
        let mut supervisor = Supervisor::with_metrics(ledger.clone(), metrics.clone());

        supervisor.spawn(spec(MS(0), HOUR, Duration::from_secs(60)), |_| async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(JobReport::success(json!({})))
        });
        tokio::time::sleep(MS(30)).await;
        supervisor.shutdown(Duration::from_secs(2)).await;
        assert_eq!(
            ledger.finished(),
            vec![(
                "test_job".to_owned(),
                JobRunStatus::Failed,
                Some("cancelled by shutdown".to_owned())
            )]
        );
        let snapshot = metrics.diagnostic_snapshot();
        assert_eq!(snapshot["jobs"]["by_job"]["test_job"]["active"], 0);
        assert_eq!(
            snapshot["jobs"]["by_job"]["test_job"]["statuses"]["failed"],
            1
        );
    }

    #[test]
    fn dropping_a_run_guard_releases_the_active_gauge() {
        let metrics = RuntimeMetrics::default();
        let run = metrics.start_job("test_job");
        assert_eq!(
            metrics.diagnostic_snapshot()["jobs"]["by_job"]["test_job"]["active"],
            1
        );

        drop(run);

        let snapshot = metrics.diagnostic_snapshot();
        assert_eq!(snapshot["jobs"]["by_job"]["test_job"]["active"], 0);
        assert_eq!(
            snapshot["jobs"]["by_job"]["test_job"]["statuses"]["cancelled"],
            1
        );
    }

    #[tokio::test]
    async fn one_slot_runs_jobs_one_at_a_time() {
        let ledger = MemoryLedger::default();
        let mut supervisor = Supervisor::new(ledger.clone()).limit_runs(Some(1));
        let running = Arc::new(AtomicU32::new(0));
        let most = Arc::new(AtomicU32::new(0));
        for _ in 0..3 {
            let (running, most) = (Arc::clone(&running), Arc::clone(&most));
            supervisor.spawn(spec(MS(0), MS(1), MS(500)), move |_| {
                let (running, most) = (Arc::clone(&running), Arc::clone(&most));
                async move {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    tokio::time::sleep(MS(5)).await;
                    running.fetch_sub(1, Ordering::SeqCst);
                    Ok(JobReport::skipped("done"))
                }
            });
        }
        wait_until(|| ledger.finished().len() >= 9).await;
        supervisor.shutdown(MS(200)).await;
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let spec = spec(MS(0), HOUR, MS(1));
        assert_eq!(backoff(&spec, 1), MS(5));
        assert_eq!(backoff(&spec, 2), MS(10));
        assert_eq!(backoff(&spec, 3), MS(20));
        assert_eq!(backoff(&spec, 40), MS(20));
    }
}
