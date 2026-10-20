//! Request id, per-request tracing and the bounded recent-request window behind the debug
//! routes.
//!
//! An incoming `x-request-id` is kept, otherwise a UUID is generated. The id is echoed on the
//! response and recorded on a span with method, path, status and latency. Each finished request
//! is also kept in a bounded ring that `/debug/logs/*` reads.

use std::collections::{BTreeMap, VecDeque};

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::HeaderName;
use axum::middleware::{from_fn_with_state, Next};
use axum::response::Response;
use axum::Router;
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};
use tower_http::request_id::{
    MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer,
};
use tracing::Instrument;
use uuid::Uuid;

const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static("x-request-id");
const MAX_EVENTS: usize = 1000;
/// Matches the `request_slow` threshold `/debug/logs/slow` reports.
const SLOW_REQUEST: Duration = Duration::from_secs(5);

const REQUEST_DURATION_BUCKETS: [f64; 11] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

#[derive(Clone, Default)]
pub(crate) struct RuntimeMetrics {
    inner: Arc<Mutex<RuntimeMetricState>>,
}

#[derive(Default)]
struct RuntimeMetricState {
    requests: BTreeMap<(&'static str, u16), DurationHistogram>,
    jobs: BTreeMap<(&'static str, &'static str), DurationHistogram>,
    active_jobs: BTreeMap<&'static str, u64>,
}

#[derive(Clone, Copy, Default)]
struct DurationHistogram {
    count: u64,
    sum_seconds: f64,
    buckets: [u64; REQUEST_DURATION_BUCKETS.len()],
}

impl DurationHistogram {
    fn observe(&mut self, duration: Duration) {
        let seconds = duration.as_secs_f64();
        self.count = self.count.saturating_add(1);
        self.sum_seconds += seconds;
        for (count, bound) in self.buckets.iter_mut().zip(REQUEST_DURATION_BUCKETS) {
            if seconds <= bound {
                *count = count.saturating_add(1);
            }
        }
    }
}

impl RuntimeMetrics {
    pub(crate) fn record_request(&self, method: &str, status: u16, duration: Duration) {
        let method = match method {
            "GET" => "GET",
            "POST" => "POST",
            "PUT" => "PUT",
            "PATCH" => "PATCH",
            "DELETE" => "DELETE",
            "OPTIONS" => "OPTIONS",
            "HEAD" => "HEAD",
            "CONNECT" => "CONNECT",
            "TRACE" => "TRACE",
            _ => "OTHER",
        };

        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .requests
            .entry((method, status))
            .or_default()
            .observe(duration);
    }

    pub(crate) fn start_job(&self, name: &'static str) -> JobMetricsGuard {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let active = state.active_jobs.entry(name).or_default();
        *active = active.saturating_add(1);
        JobMetricsGuard {
            metrics: self.clone(),
            name,
            started_at: Instant::now(),
            finished: false,
        }
    }

    fn finish_job(&self, name: &'static str, status: &'static str, duration: Duration) {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(active) = state.active_jobs.get_mut(name) {
            *active = active.saturating_sub(1);
        }
        state
            .jobs
            .entry((name, status))
            .or_default()
            .observe(duration);
    }

    pub(crate) fn diagnostic_snapshot(&self) -> Value {
        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let request_total = state
            .requests
            .values()
            .fold(0_u64, |total, metric| total.saturating_add(metric.count));
        let request_rows = state
            .requests
            .iter()
            .map(|((method, status), metric)| (format!("{method} {status}"), metric.count))
            .collect::<BTreeMap<_, _>>();
        let names = state
            .jobs
            .keys()
            .map(|(name, _)| *name)
            .chain(state.active_jobs.keys().copied())
            .collect::<std::collections::BTreeSet<_>>();
        let mut jobs = serde_json::Map::new();
        let mut job_runs = 0_u64;
        let mut active_jobs = 0_u64;
        for name in names {
            let statuses = state
                .jobs
                .iter()
                .filter(|((job, _), _)| *job == name)
                .map(|((_, status), metric)| ((*status).to_owned(), metric.count))
                .collect::<BTreeMap<_, _>>();
            let runs = statuses
                .values()
                .fold(0_u64, |total, count| total.saturating_add(*count));
            let active = state.active_jobs.get(name).copied().unwrap_or(0);
            job_runs = job_runs.saturating_add(runs);
            active_jobs = active_jobs.saturating_add(active);
            jobs.insert(
                name.to_owned(),
                json!({
                    "active": active,
                    "completed": runs,
                    "statuses": statuses,
                }),
            );
        }
        json!({
            "available": true,
            "requests": {
                "completed": request_total,
                "by_method_status": request_rows,
            },
            "jobs": {
                "active": active_jobs,
                "completed": job_runs,
                "by_job": jobs,
            }
        })
    }

    pub(crate) fn prometheus_text(&self) -> String {
        use std::fmt::Write as _;

        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let mut output = String::from(
            "# HELP http_requests_total Completed HTTP requests.\n\
             # TYPE http_requests_total counter\n\
             # HELP http_request_duration_seconds HTTP request duration in seconds.\n\
             # TYPE http_request_duration_seconds histogram\n",
        );
        for ((method, status), histogram) in &state.requests {
            let labels = format!("method=\"{method}\",status=\"{status}\"");
            write_histogram(
                &mut output,
                "http_request_duration_seconds",
                &labels,
                histogram,
            );
            let _ = writeln!(
                output,
                "http_requests_total{{{labels}}} {}",
                histogram.count
            );
        }
        output.push_str(
            "# HELP background_job_runs_total Completed background job runs.\n\
             # TYPE background_job_runs_total counter\n\
             # HELP background_job_duration_seconds Background job duration in seconds.\n\
             # TYPE background_job_duration_seconds histogram\n",
        );
        for ((job, status), histogram) in &state.jobs {
            let job = escape_prometheus_label(job);
            let labels = format!("job=\"{job}\",status=\"{status}\"");
            write_histogram(
                &mut output,
                "background_job_duration_seconds",
                &labels,
                histogram,
            );
            let _ = writeln!(
                output,
                "background_job_runs_total{{{labels}}} {}",
                histogram.count
            );
        }
        output.push_str(
            "# HELP background_job_in_flight Background job runs currently executing.\n\
             # TYPE background_job_in_flight gauge\n",
        );
        for (job, active) in &state.active_jobs {
            let job = escape_prometheus_label(job);
            let _ = writeln!(output, "background_job_in_flight{{job=\"{job}\"}} {active}");
        }
        output
    }
}

fn write_histogram(output: &mut String, name: &str, labels: &str, histogram: &DurationHistogram) {
    use std::fmt::Write as _;

    for (bound, count) in REQUEST_DURATION_BUCKETS.iter().zip(histogram.buckets) {
        let _ = writeln!(output, "{name}_bucket{{{labels},le=\"{bound}\"}} {count}");
    }
    let _ = writeln!(
        output,
        "{name}_bucket{{{labels},le=\"+Inf\"}} {}",
        histogram.count
    );
    let _ = writeln!(output, "{name}_sum{{{labels}}} {}", histogram.sum_seconds);
    let _ = writeln!(output, "{name}_count{{{labels}}} {}", histogram.count);
}

fn escape_prometheus_label(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

pub(crate) struct JobMetricsGuard {
    metrics: RuntimeMetrics,
    name: &'static str,
    started_at: Instant,
    finished: bool,
}

impl JobMetricsGuard {
    pub(crate) fn finish(mut self, status: &'static str) {
        self.metrics
            .finish_job(self.name, status, self.started_at.elapsed());
        self.finished = true;
    }
}

impl Drop for JobMetricsGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.metrics
                .finish_job(self.name, "cancelled", self.started_at.elapsed());
        }
    }
}

#[derive(Clone, Copy)]
struct UuidRequestId;

impl MakeRequestId for UuidRequestId {
    fn make_request_id<B>(&mut self, _request: &axum::http::Request<B>) -> Option<RequestId> {
        let id = Uuid::new_v4().to_string().parse().ok()?;
        Some(RequestId::new(id))
    }
}

/// Shared window of recent finished requests and the count of requests in flight.
#[derive(Clone, Default)]
pub(crate) struct RequestEvents {
    inner: Arc<EventsInner>,
}

#[derive(Default)]
struct EventsInner {
    events: Mutex<VecDeque<Value>>,
    in_flight: AtomicU64,
    metrics: RuntimeMetrics,
}

struct InFlight<'a>(&'a AtomicU64);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl RequestEvents {
    pub(crate) fn with_metrics(metrics: RuntimeMetrics) -> Self {
        Self {
            inner: Arc::new(EventsInner {
                events: Mutex::new(VecDeque::new()),
                in_flight: AtomicU64::new(0),
                metrics,
            }),
        }
    }

    #[cfg(test)]
    fn metrics(&self) -> RuntimeMetrics {
        self.inner.metrics.clone()
    }

    fn begin(&self) -> InFlight<'_> {
        self.inner.in_flight.fetch_add(1, Ordering::Relaxed);
        InFlight(&self.inner.in_flight)
    }

    fn record(&self, event: Value) {
        let mut events = self
            .inner
            .events
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if events.len() == MAX_EVENTS {
            events.pop_front();
        }
        events.push_back(event);
    }

    pub(crate) fn recent(&self) -> Vec<Value> {
        self.inner
            .events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }
    fn record_request_metric(&self, method: &str, status: u16, duration: Duration) {
        self.inner.metrics.record_request(method, status, duration);
    }

    pub(crate) fn in_flight(&self) -> u64 {
        self.inner.in_flight.load(Ordering::Relaxed)
    }

    /// Requests in the window that took at least the slow threshold.
    pub(crate) fn slow(&self) -> Vec<Value> {
        let threshold_ms = SLOW_REQUEST.as_secs_f64() * 1000.0;
        self.recent()
            .into_iter()
            .filter(|event| duration_ms(event) >= threshold_ms)
            .collect()
    }

    /// Latency and error counts over the window; `null` latencies when it is empty.
    pub(crate) fn summary(&self) -> Value {
        let events = self.recent();
        let mut durations: Vec<f64> = events.iter().map(duration_ms).collect();
        durations.sort_by(f64::total_cmp);
        let errors = events
            .iter()
            .filter(|event| event.get("error").is_some())
            .count();
        let percentile_95 = durations
            .len()
            .checked_sub(1)
            .map(|last| durations[(last as f64 * 0.95).ceil() as usize]);
        json!({
            "window_requests": events.len(),
            "errors": errors,
            "avg_ms": (!durations.is_empty())
                .then(|| durations.iter().sum::<f64>() / durations.len() as f64),
            "p95_ms": percentile_95,
            "max_ms": durations.last(),
        })
    }
}

fn duration_ms(event: &Value) -> f64 {
    event
        .get("duration_ms")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

async fn trace_request(
    State(events): State<RequestEvents>,
    request: Request,
    next: Next,
) -> Response {
    let request_id = request
        .headers()
        .get(&REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-")
        .to_owned();
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let span = tracing::info_span!("request", %request_id, %method, %path);
    let in_flight = events.begin();
    let started = Instant::now();
    let response = next.run(request).instrument(span.clone()).await;
    drop(in_flight);

    let status = response.status();
    let latency = started.elapsed();
    span.in_scope(|| {
        tracing::info!(
            status = status.as_u16(),
            latency_ms = latency.as_secs_f64() * 1000.0,
            "request finished"
        );
    });
    let mut event = json!({
        "type": "request",
        "timestamp": Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true),
        "request_id": request_id,
        "method": method.as_str(),
        "path": path,
        "status": status.as_u16(),
        "duration_ms": latency.as_secs_f64() * 1000.0,
    });
    if status.is_server_error() {
        event["error"] = json!(format!("HTTP {}", status.as_u16()));
    }
    events.record(event);
    events.record_request_metric(method.as_str(), status.as_u16(), latency);

    response
}

/// Wrap `router` so every request carries an id, logs one finish line and enters `events`.
pub(crate) fn with_request_trace(router: Router, events: RequestEvents) -> Router {
    router
        .layer(from_fn_with_state(events, trace_request))
        .layer(PropagateRequestIdLayer::new(REQUEST_ID_HEADER))
        .layer(SetRequestIdLayer::new(REQUEST_ID_HEADER, UuidRequestId))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use axum::Router;
    use serde_json::json;
    use tower::ServiceExt;

    use super::{with_request_trace, RequestEvents, MAX_EVENTS, REQUEST_ID_HEADER};

    async fn send(
        events: &RequestEvents,
        path: &str,
        request_id: Option<&str>,
    ) -> axum::http::Response<Body> {
        let app = with_request_trace(
            Router::new()
                .route("/ping", get(|| async { "pong" }))
                .route("/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR })),
            events.clone(),
        );
        let mut builder = Request::builder().uri(path);
        if let Some(id) = request_id {
            builder = builder.header(&REQUEST_ID_HEADER, id);
        }
        app.oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("response")
    }

    #[tokio::test]
    async fn generates_an_id_when_the_client_sends_none() {
        let response = send(&RequestEvents::default(), "/ping", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let id = response
            .headers()
            .get(&REQUEST_ID_HEADER)
            .expect("id header");
        assert!(uuid::Uuid::parse_str(id.to_str().expect("ascii")).is_ok());
    }

    #[tokio::test]
    async fn echoes_the_client_supplied_id() {
        let response = send(
            &RequestEvents::default(),
            "/ping",
            Some("trace-from-frontend"),
        )
        .await;
        assert_eq!(
            response
                .headers()
                .get(&REQUEST_ID_HEADER)
                .expect("id header"),
            "trace-from-frontend"
        );
    }

    #[tokio::test]
    async fn finished_requests_enter_the_window_and_server_errors_are_marked() {
        let events = RequestEvents::default();
        send(&events, "/ping", Some("a")).await;
        send(&events, "/boom", Some("b")).await;
        assert_eq!(events.in_flight(), 0);
        let recent = events.recent();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0]["request_id"], "a");
        assert_eq!(recent[0]["status"], 200);
        assert!(recent[0].get("error").is_none());
        assert_eq!(recent[1]["error"], "HTTP 500");
        let summary = events.summary();
        assert_eq!(summary["window_requests"], 2);
        assert_eq!(summary["errors"], 1);
        let metrics = events.metrics().prometheus_text();
        assert!(metrics.contains("http_requests_total{method=\"GET\",status=\"200\"} 1"));
        assert!(metrics.contains("http_requests_total{method=\"GET\",status=\"500\"} 1"));
        assert!(metrics.contains(
            "http_request_duration_seconds_bucket{method=\"GET\",status=\"200\",le=\"+Inf\"} 1"
        ));

        assert!(events.slow().is_empty());
    }

    #[test]
    fn window_is_bounded_and_empty_summary_has_null_latencies() {
        let events = RequestEvents::default();
        let empty = events.summary();
        assert_eq!(empty["window_requests"], 0);
        assert!(empty["p95_ms"].is_null() && empty["avg_ms"].is_null());
        for sequence in 0..MAX_EVENTS + 5 {
            events.record(json!({ "duration_ms": 6000.0, "sequence": sequence }));
        }
        let recent = events.recent();
        assert_eq!(recent.len(), MAX_EVENTS);
        assert_eq!(recent[0]["sequence"], 5);
        assert_eq!(events.slow().len(), MAX_EVENTS);
    }
}
