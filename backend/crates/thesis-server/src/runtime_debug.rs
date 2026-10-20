//! Runtime state behind the `/debug` routes: recent requests, WebSocket and SSE counters,
//! job-run metrics, and the latest ledger entry for each supervised job.

use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{HeaderValue, CONTENT_TYPE};
use axum::middleware::{from_fn_with_state, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use thesis_api::cache_stream::{SseStreamRegistry, SseStreamSnapshot};
use thesis_api::debug::{
    DebugFuture, DebugLoggerSnapshot, DebugProviderError, DebugRuntimeProvider,
    DebugRuntimeSnapshot, DebugStreamsSnapshot, DebugUpdateSubscribers,
};
use thesis_api::websocket::WebSocketHub;
use thesis_db::{Database, JobRunRecord};

use crate::request_trace::{RequestEvents, RuntimeMetrics};

const JOB_HISTORY_WINDOW: i64 = 200;
/// Cache routes track their own bodies; this covers the other SSE response owners.
pub(crate) fn with_stream_tracking(app: Router, registry: SseStreamRegistry) -> Router {
    app.layer(from_fn_with_state(registry, track_stream_response))
}

async fn track_stream_response(
    State(registry): State<SseStreamRegistry>,
    request: Request,
    next: Next,
) -> Response {
    let label = match request.uri().path() {
        "/news/stream" | "/cache/refresh/stream" | "/updates/stream" => None,
        path if path.starts_with("/api/news/research") => Some("research"),
        path if path.starts_with("/api/verification") => Some("verification"),
        path if path.starts_with("/jobs/") => Some("image_jobs"),
        _ => Some("other"),
    };
    let response = next.run(request).await;
    let is_sse = response.headers().get(CONTENT_TYPE).is_some_and(|value| {
        value
            .to_str()
            .is_ok_and(|value| value.split(';').next() == Some("text/event-stream"))
    });
    match label.filter(|_| is_sse) {
        Some(label) => {
            let (parts, body) = response.into_parts();
            Response::from_parts(
                parts,
                Body::from_stream(registry.track_stream(label, body.into_data_stream())),
            )
        }
        None => response,
    }
}

pub(crate) fn metrics_router(metrics: RuntimeMetrics) -> Router {
    Router::new()
        .route("/metrics", get(export_metrics))
        .with_state(metrics)
}

async fn export_metrics(State(metrics): State<RuntimeMetrics>) -> Response {
    let mut response = metrics.prometheus_text().into_response();
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
    );
    response
}

pub(crate) struct ServerRuntime {
    pub(crate) events: RequestEvents,
    pub(crate) hub: WebSocketHub,
    pub(crate) streams: SseStreamRegistry,
    pub(crate) metrics: RuntimeMetrics,
    pub(crate) database: Database,
    pub(crate) session_id: String,
    pub(crate) search: crate::embedding_job::SearchIndex,
}

impl DebugRuntimeProvider for ServerRuntime {
    fn snapshot(&self) -> DebugFuture<DebugRuntimeSnapshot> {
        let events = self.events.clone();
        let hub = self.hub.clone();
        let streams = self.streams.clone();
        let metrics = self.metrics.clone();
        let database = self.database.clone();
        let session_id = self.session_id.clone();
        let search = self.search.clone();
        Box::pin(async move {
            let runs = database
                .recent_job_runs(JOB_HISTORY_WINDOW)
                .await
                .map_err(|error| DebugProviderError::Failed(error.to_string()))?;
            let (subscriber_count, total_events_sent) = hub.stats();
            let jobs = latest_run_per_job(runs);
            let stream_snapshot = stream_snapshot(streams.snapshot());
            let mut pipeline = pipeline_metrics(&metrics, &events, &jobs);
            pipeline["vector_store"] = search.diagnostic_snapshot().await;
            Ok(DebugRuntimeSnapshot {
                pipeline_metrics: pipeline,
                streams: stream_snapshot.clone(),
                logger: DebugLoggerSnapshot {
                    session_id,
                    events: events.recent(),
                    active_streams: active_stream_snapshot(&stream_snapshot),
                    active_requests: events.in_flight(),
                    slow_operations: events.slow(),
                    performance_summary: events.summary(),
                    frontend_reports: Vec::new(),
                },
                jobs,
                update_subscribers: DebugUpdateSubscribers {
                    subscriber_count,
                    total_events_sent,
                },
                // The embedding worker polls the database backlog directly; no in-memory queue
                // exists to report a depth for.
                embedding_queue_depth: None,
            })
        })
    }
}

fn pipeline_metrics(
    metrics: &RuntimeMetrics,
    events: &RequestEvents,
    latest_runs: &BTreeMap<String, Value>,
) -> Value {
    let mut snapshot = metrics.diagnostic_snapshot();
    snapshot["requests"]["in_flight"] = json!(events.in_flight());
    snapshot["jobs"]["latest_runs"] = json!(latest_runs);
    let worker = snapshot["jobs"]["by_job"].get("embedding_worker").cloned();
    let latest_embedding_run = latest_runs.get("embedding_worker").cloned();
    let worker_available = worker.is_some() || latest_embedding_run.is_some();
    snapshot["embedding"] = json!({
        "available": worker_available,
        "worker": worker,
        "latest_run": latest_embedding_run,
        "queue": {
            "available": false,
            "depth": null,
            "reason": "The embedding worker polls the database backlog and has no in-memory queue"
        }
    });
    snapshot
}

fn stream_snapshot(snapshot: SseStreamSnapshot) -> DebugStreamsSnapshot {
    let streams = snapshot
        .streams
        .iter()
        .map(|(name, counts)| {
            (
                name.clone(),
                json!({
                    "active": counts.active,
                    "created": counts.created,
                }),
            )
        })
        .collect();
    DebugStreamsSnapshot {
        active_streams: snapshot.active_streams,
        total_streams_created: snapshot.total_streams_created,
        streams,
        source_throttling: BTreeMap::from([(
            "availability".to_owned(),
            json!({
                "available": false,
                "reason": "The live-news provider does not expose per-source throttle counters"
            }),
        )]),
        stream_manager_streams: active_stream_snapshot_from_registry(&snapshot),
    }
}

fn active_stream_snapshot(snapshot: &DebugStreamsSnapshot) -> BTreeMap<String, Value> {
    snapshot
        .stream_manager_streams
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn active_stream_snapshot_from_registry(snapshot: &SseStreamSnapshot) -> BTreeMap<String, Value> {
    snapshot
        .streams
        .iter()
        .filter(|(_, counts)| counts.active > 0)
        .map(|(name, counts)| {
            (
                name.clone(),
                json!({
                    "active": counts.active,
                    "created": counts.created,
                }),
            )
        })
        .collect()
}

/// `runs` is newest first, so the first row seen for a job is its latest run.
fn latest_run_per_job(runs: Vec<JobRunRecord>) -> BTreeMap<String, Value> {
    let mut latest = BTreeMap::new();
    for run in runs {
        latest.entry(run.job.clone()).or_insert_with(|| {
            json!({
                "status": run.status.as_str(),
                "started_at": run.started_at.to_rfc3339(),
                "progress": run.counts.0,
                "error": run.detail,
            })
        });
    }
    latest
}

#[cfg(test)]
mod tests {
    use axum::body::{to_bytes, Body};
    use std::collections::BTreeMap;

    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use tower::ServiceExt;

    use super::{metrics_router, pipeline_metrics, stream_snapshot};
    use crate::request_trace::{RequestEvents, RuntimeMetrics};
    use thesis_api::cache_stream::SseStreamRegistry;

    #[tokio::test]
    async fn metrics_route_exports_recorded_request_and_job_metrics() {
        let metrics = RuntimeMetrics::default();
        metrics.record_request("GET", 200, std::time::Duration::from_millis(12));
        metrics.start_job("embedding_worker").finish("success");
        let response = metrics_router(metrics)
            .oneshot(
                Request::get("/metrics")
                    .body(Body::empty())
                    .expect("metrics request"),
            )
            .await
            .expect("metrics response");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-type"],
            "text/plain; version=0.0.4; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), 16 * 1024)
            .await
            .expect("metrics body");
        let body = String::from_utf8(body.to_vec()).expect("Prometheus text");
        assert!(body.contains("http_requests_total{method=\"GET\",status=\"200\"} 1"));
        assert!(body
            .contains("background_job_runs_total{job=\"embedding_worker\",status=\"success\"} 1"));
    }

    #[test]
    fn diagnostics_report_live_streams_job_runs_requests_and_unavailable_queue_state() {
        let registry = SseStreamRegistry::new();
        let news = registry.register("news");
        let updates = registry.register("updates");
        let metrics = RuntimeMetrics::default();
        metrics.record_request("GET", 200, std::time::Duration::from_millis(12));
        metrics.start_job("embedding_worker").finish("success");
        let latest_runs = BTreeMap::from([(
            "embedding_worker".to_owned(),
            json!({"status": "success", "progress": {"embedded": 2}}),
        )]);
        let events = RequestEvents::with_metrics(metrics.clone());

        let pipeline = pipeline_metrics(&metrics, &events, &latest_runs);
        assert_eq!(pipeline["requests"]["completed"], 1);
        assert_eq!(
            pipeline["jobs"]["by_job"]["embedding_worker"]["statuses"]["success"],
            1
        );
        assert_eq!(
            pipeline["embedding"]["latest_run"]["progress"]["embedded"],
            2
        );
        assert_eq!(pipeline["embedding"]["queue"]["available"], false);
        assert!(pipeline["embedding"]["queue"]["depth"].is_null());

        let streams = stream_snapshot(registry.snapshot());
        assert_eq!(streams.active_streams, 2);
        assert_eq!(streams.total_streams_created, 2);
        assert_eq!(streams.streams["news"]["active"], 1);
        assert_eq!(streams.stream_manager_streams.len(), 2);
        assert_eq!(
            streams.source_throttling["availability"]["available"],
            false
        );
        drop((news, updates));
        assert_eq!(registry.snapshot().active_streams, 0);
    }

    #[tokio::test]
    async fn streaming_response_lifetime_counts_disconnect() {
        use axum::routing::get;
        use axum::Router;
        use futures_util::{stream, StreamExt};

        let registry = SseStreamRegistry::new();
        let app = super::with_stream_tracking(
            Router::new().route(
                "/api/news/research/stream",
                get(|| async {
                    axum::response::sse::Sse::new(
                        stream::once(async {
                            Ok::<_, std::convert::Infallible>(
                                axum::response::sse::Event::default().data("ready"),
                            )
                        })
                        .chain(stream::pending()),
                    )
                }),
            ),
            registry.clone(),
        );
        let response = app
            .oneshot(
                Request::get("/api/news/research/stream")
                    .body(Body::empty())
                    .expect("stream request"),
            )
            .await
            .expect("stream response");
        assert_eq!(registry.snapshot().streams["research"].active, 1);
        let mut body = response.into_body().into_data_stream();
        assert_eq!(
            body.next().await.expect("event").expect("event bytes"),
            "data: ready\n\n"
        );
        drop(body);
        let snapshot = registry.snapshot();
        assert_eq!(snapshot.active_streams, 0);
        assert_eq!(snapshot.total_streams_created, 1);
    }
}
