# Plan 01: Platform, lifecycle, jobs, configuration, observability

Parent: `00-master-plan.md`. Priority: first. Every other plan needs a typed error model, typed
configuration, a job supervisor with a run ledger, and request tracing.

## 1. Intent

One Rust process that starts quickly, serves the API, runs scheduled background work without manual
steps, reports what it is doing, and shuts down cleanly. The owner's standing rule: all ingestion and
indexing run automatically from the launcher (`runlocal.sh`), never as manual steps. Manual commands
may exist for ad hoc runs, but a normal start must produce data.

## 2. What the Python process did (specification)

Startup order (`app/main.py`):

1. Prepare the process (file descriptor limits; the RSS fetchers back off for 300 seconds on "too many
   open files").
2. Select the LLM backend from configuration.
3. Initialize the database (create or verify schema).
4. Elect a leader among worker processes using a lock file keyed by repository path and bind address
   (stale locks from dead PIDs are removed). Followers skip background startup.
5. Load the in-memory article cache from the database (limit 10,000 articles at start).
6. Leader only: start background tasks (below).
7. Log "API startup complete" with timings; record startup metrics.

Shutdown: cancel all tracked tasks and wait for them, close pooled HTTP clients, remove the leader
lock.

Background jobs (Python, all leader-only):

| Job | Schedule | Notes |
| --- | --- | --- |
| RSS refresh | every 600 s, plus one initial refresh | per-source adaptive deadlines, late retry (plan 02) |
| Article persistence worker | continuous | writes cached articles to the database |
| Embedding generation worker | continuous | batch 64, 240 per minute, queue 2,000 (only if vector store enabled) |
| Cluster computation worker | every 300 s, 30 s start delay | writes `topic_cluster_snapshots` (plan 03) |
| Chroma sync worker | continuous | keeps vector store in step (plan 03) |
| Conditional migration of cached articles | once | one-off compatibility step; drop |
| Wiki refresh | every 86,400 s | re-index sources older than 7 days (plan 07) |
| Initial reporter index | once at start | plan 06 |
| Auto ingest pipeline | about 10 s after start; network stages skipped if a success exists within 24 h (`SCOOP_AUTO_INGEST_INTERVAL_HOURS`) | entity backfill, evidence ingestion per source, byline ingest, funding-bias (plan 05) |
| Credibility scoring | every 86,400 s | plan 07 |
| Blindspot update | every 86,400 s | plan 03 |

Hidden and operational routes (outside the 178-operation inventory): `/health`, `/resources`,
`/performance`, `/runtime`, the profiling routes (`/profiling/summary`, `metrics`, `queries`,
`slow-endpoints`, `bottlenecks`, `startup`, `health`, `reset`), the debug routes, and the `/ws`
WebSocket that pushes new-article and status messages to the frontend. CORS origins default to
`http://localhost:3000,http://localhost:3001` (`CORS_ORIGINS`, `CORS_ORIGIN_REGEX`).
The origin must match the browser's scheme, host, and port exactly: for example,
`http://127.0.0.1:3000` is not covered by the `localhost` default and must be added to `CORS_ORIGINS`.

Server configuration variables (non-LLM; LLM variables are in plan 04):

| Variable | Default | Meaning |
| --- | --- | --- |
| `ENABLE_DATABASE` | on | disable to run without Postgres |
| `ENABLE_VECTOR_STORE` | on | vector search and embeddings |
| `ENABLE_INCREMENTAL_CACHE` | on | incremental article cache updates |
| `NEWS_CACHE_MAX_ARTICLES`, `NEWS_CACHE_MAX_PER_SOURCE` | 0 (unbounded) | cache caps |
| `STARTUP_CACHE_ARTICLE_LIMIT` | 10,000 | articles loaded at start |
| `EMBEDDING_MODEL_NAME` | `all-MiniLM-L6-v2` | embedding model |
| `EMBEDDING_SERVICE_URL`, `EMBEDDING_SERVICE_TIMEOUT_SECONDS` | `http://127.0.0.1:8002`, 30 | embedding sidecar |
| `EMBEDDING_BATCH_SIZE`, `EMBEDDING_MAX_PER_MINUTE`, `EMBEDDING_QUEUE_SIZE` | 64, 240, 2,000 | embedding worker |
| `SCOOP_AUTO_INGEST`, `SCOOP_AUTO_INGEST_INTERVAL_HOURS` | on, 24 | evidence ingestion |
| `SCOOP_MATERIALIZE_TOKEN` | unset | operator secret; unset means materialization fails closed (503). In the rewrite it applies only to non-loopback clients (section 4.8) |
| `SCOOP_COMMIT_SHA` | `unknown` | recorded in proof bundles |
| `DEBUG`, `ENVIRONMENT`, `DEBUG_LOG_DIR` | off, `development`, `/tmp/scoop_debug_logs` | debug routes |
| `OTEL_ENABLED`, `OTEL_EXPORTER_ENDPOINT`, `OTEL_SAMPLE_RATE` | off, none, 1.0 | tracing export |
| Rust: `THESIS_RUST_DATABASE_URL`, `THESIS_RUST_BIND`, `THESIS_RUST_INGESTION`, `THESIS_RUST_SHUTDOWN_TIMEOUT_SECONDS`, `THESIS_RUST_READINESS_INTERVAL_SECONDS` | see code | existing Rust names |

Local operating envelope (from `docs/flagship-demo-plan.md`): 6 cores, 31 GB, one 12 GB GPU, CPU
embeddings by default; showcase profile ports 3100 (UI), 8100 (API), 8101 (Chroma), 8102
(embedding); persistent vector data lives outside the checkout (`SCOOP_DEMO_STORAGE_ROOT`).

## 3. What exists in Rust

`thesis-server` has configuration from the environment, a dependency monitor for readiness,
graceful serve-until-shutdown, an RSS ingestion scheduler (`ingest.rs`), a WebSocket hub, and
debug configuration. `thesis-runtime` is a formally modelled, `no_std` protocol crate for bounded
jobs, queues, event cursors and shutdown (a state machine reference, no I/O). `thesis-observe`
samples process metrics and keeps history. Gaps: no general job supervisor or run ledger, no
typed error model, debug introspection routes answer 503 for lack of a runtime provider, no
`.env` loading, and background workers beyond RSS are absent.

## 4. Target design

### 4.1 Configuration

- One `Config` struct per concern (server, database, embedding, ingestion, llm, evidence), built at
  startup from environment variables and an optional `.env` file, validated in one place, with defaults
  above. Invalid values stop startup with a message naming the variable. `Config` is immutable and
  shared by reference.
- Secrets are wrapped so they never print in logs or debug routes.
- A `/debug/config` read (debug mode only) shows non-secret values and which optional integrations are
  configured.

### 4.2 Errors

Per-crate `thiserror` enums; the API layer has `ApiError` with variants for `NotFound`,
`InvalidInput`, `Unauthorized`, `Unavailable { reason }`, `RateLimited`, `Upstream`, `Internal`.
`IntoResponse` produces `{ "detail": ... }` with the right status and logs `Internal` and `Upstream`
causes once with the request id. Validation errors keep the frontend-visible shape (`detail` is a list
of `{loc, msg, type}`) because forms read it.

### 4.3 Job supervisor

A `Supervisor` owns every background job. A job is a small value:

```text
JobSpec { name, schedule: Interval|Daily|OnStart{delay}|Continuous, timeout, single_flight,
          backoff: {initial, max}, enabled_by: config key }
trait Job { async fn run(&self, ctx: JobContext) -> Result<JobReport, JobError> }
```

- Runs on a `tokio::task::JoinSet` with a `CancellationToken` for shutdown. One process, so no leader
  election.
- Every run writes a row in a `job_runs` table (id, job, started, finished, status
  `running|success|partial|failed|skipped|blocked`, counts JSON, failure text, retryable). This
  generalizes `evidence_ingest_runs`. A `skipped` run records why (for example "last success 3 hours
  ago, interval 24 hours").
- Missing credentials produce a `blocked` run with the names, not an exception.
- Backoff on repeated failure up to a cap; jitter; a global limit on concurrent network jobs.
- Shutdown: stop admitting new runs, cancel in-flight jobs with a deadline, flush queues, close the
  database pool. The existing `thesis-runtime` `ShutdownController` can model the phases if it helps;
  do not add it only for ceremony.
- The supervisor is also the "debug runtime provider": `/debug/jobs`, `/debug/streams`,
  `/debug/updates/subscribers`, `/debug/metrics/pipeline`, `/debug/system/status` read from the
  supervisor registry, so those routes stop returning 503.

### 4.4 Request handling and observability

- Middleware: request id (accept `x-request-id`, else generate), `tracing` span per request with
  method, path, status, latency; compression; CORS from config.
- Logs: structured to stderr by default, JSON when `ENVIRONMENT=production`. A per-session debug log
  directory holds `llm_calls.log`, `api_errors.log`, and request and stream event logs (the debug
  routes read these files).
- In-process debug event ring (bounded) for `/debug/logs/events`, `/debug/logs/report`, `slow`,
  `performance`, `streams` (slow-operation thresholds are configuration, not constants).
- Readiness (`/health`): database reachable, migrations current, required workers alive. Keep
  liveness separate and cheap. Keep `/runtime`, `/resources`, `/performance` content: process
  metrics from `thesis-observe`, queue depths, job states.
- OpenTelemetry export is optional and last.

### 4.5 WebSocket and streams

Keep the hub in `thesis-server` and a typed message enum shared with the frontend. Rules: bounded
per-client queue, drop a slow client instead of blocking, send a heartbeat, publish a `status` or
`articles_added` message when the refresh job finishes. SSE routes (`/news/stream`, `/updates/stream`,
`/jobs/{id}/stream`, `/cache/refresh/stream`, research streams) share one SSE helper with keep-alive,
disconnect detection, and a bounded buffer.

### 4.6 Database

- Migrations are SQLx files and the only schema authority; Alembic is retired. Add a startup check that
  fails with a clear message when the schema is behind.
- New code uses typed ids and repositories (master plan principle 9). Add the `job_runs` table and a
  `schema_notes` convention to record destructive changes.
- Connection pool sizing from config; statement timeout per request class.

### 4.7 Launcher

`runlocal.sh` starts Postgres, the embedding sidecar if used, the Rust server, and the frontend. It
must not require manual ingestion commands. Port assignments stay configurable (showcase profile).

### 4.8 Jobs and settings from the 2026-10-02 decisions

Source: audit `10-feature-gap-audit.md` section 8. All jobs run under the supervisor, write
`job_runs` rows, and start automatically from the launcher.

| Job | Schedule | Plan | Notes |
| --- | --- | --- | --- |
| `qid_discovery` | daily | 05 4.2 | Wikidata P856 domain match for catalog outlets without a QID; ambiguous results go to the review queue |
| `article_head_metadata` | continuous, fed by new articles | 02 section 6 | replaces the OG image lookup; same limits (5 per domain, 48 total, 4 s, 100,000 bytes) |
| `ownership_datasets` | weekly | 05 4.2 | 13D/13G and DEF 14A for discovered CIKs, `Medias_francais`, EurOMo public tier |
| `funder_imports` | weekly | 05 4.4 | IRS 990 and 990-PF XML, USAspending, curated FARA registrants |
| `alias_linking` | after `article_head_metadata` batches | 06 section 4 | automatic links on identical author or `sameAs` URL; review items for weaker pairs |
| `disclosure_signals` | after each persistence batch and after ownership or funder changes | 05 4.5 | article-to-entity linking and signal rows |

Settings:

| Variable | Default | Meaning |
| --- | --- | --- |
| `SCOOP_OPERATOR` | unset | operator name recorded as reviewer on judgements and materializations; unset disables the review queue with a clear message |
| `SCOOP_MATERIALIZE_TOKEN` | unset | required with `X-Scoop-Reviewer` for review and materialization calls from non-loopback clients; loopback clients use `SCOOP_OPERATOR` |
| `SCOOP_SEC_USER_AGENT` | unset | SEC requires a descriptive User-Agent with contact; unset makes SEC jobs record a `blocked` run |

Loopback rule: review and materialization routes check the connection's peer address, not a
forwarded header. A request from `127.0.0.1` or `::1` is the operator. Any other peer needs the
token. When the server binds only to loopback, the token is never needed.

## 5. Milestones

1. `ApiError`, typed `Config` with `.env`, request id and tracing middleware.
2. `Supervisor`, `job_runs` migration, convert RSS refresh to a job.
3. Debug routes backed by the supervisor and event ring (removes the 503 group).
4. Shutdown path tested (cancel mid-run, restart, no stuck work).
5. Add jobs as plans 02, 03, 05, 06, 07 land. Each plan lists its jobs and schedules.
6. Runtime smoke with readiness, shutdown, and job-ledger evidence; no minimum soak duration.

## 6. Acceptance

- A cold start with an empty database populates articles within minutes with no manual commands and
  records every job in `job_runs`.
- Killing the process mid-job and restarting resumes without duplicate rows (jobs are idempotent).
- `/health` is red when the database is down and green again after it returns, without a restart.
- No handler returns a 500 without a logged cause.

## 7. Capture checklist

- [x] Startup order, job inventory and schedules, shutdown (section 2).
- [x] Configuration variables and defaults (section 2; LLM ones in plan 04).
- [ ] `process_limits`: file descriptor accounting and the EMFILE backoff rule (decide whether Rust
      needs it; tokio and reqwest limits make it mostly unnecessary).
- [ ] `startup_metrics`, `resource_monitor`, `metrics`, `debug_logger` event types and thresholds
      (request, stream, cache, database, RSS events; slow thresholds) for the debug routes.
- [ ] Profiling routes semantics (query timings, slow endpoints thresholds).
- [ ] `/runtime`, `/resources`, `/performance` response fields.
- [ ] CORS, compression, and WebSocket message types.
- [ ] Python tests: `startup_leader_scope`, `startup_cache_readiness`, `shutdown_gdelt_close`,
      `rss_readiness`, `rss_resource_limits`, `resource_monitor`, `console_logging`, `debug_log_pagination`.

## 8. Decisions (resolved 2026-10-02)

Owner (2026-10-02): "use your best judgement" for items not decided by the owner directly. Each
item gives the reason so it can be revisited.

1. Supervisor uses plain tokio (`JoinSet`, `CancellationToken`, bounded channels). `thesis-runtime`
   stays as the verified model for pure state transitions (job status, queue accounting) where a
   Kani harness already covers them; the supervisor calls those reducers only where they fit
   without adapters. Reason: no ceremony, and the proofs stay useful.
2. Human-readable logs in development; JSON when `ENVIRONMENT=production`. Reason: the main user
   reads logs in a terminal; JSON matters only when logs are shipped.
3. Debug routes are served only in development (`DEBUG` on) and only to loopback clients, the same
   peer-address rule as the review queue (4.8). Reason: they expose internals and log files.
