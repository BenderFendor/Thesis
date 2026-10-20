# Rust migration completion

Goal: complete remaining Rust-native backend behavior and consumer integration.
Status: implementation in progress; final verification and cutover remain open.
Contract: docs/plans/rust-rewrite/00-master-plan.md and plans 01–10.
Risk tier: high; persistence, evidence policy, providers, concurrency and UI.
Cutover gate: do not delete Python or change defaults before all required gates pass.
Working tree before this slice: 0 staged, 161 unstaged, and 117 untracked paths; preserve this WIP.

Owner update, 2026-10-19: the mandatory 24-hour soak is removed. Historical
soak requirements below describe earlier plans; the current acceptance contract
is in the master plan and `rust-native-cutover-20261018.md`.

## Runtime baseline

Private scratch directory: `/home/bender/.cache/rust-completion-3da13dfy`.
PostgreSQL resumed as service `RustMigrationPostgresResume`: port 58463, user bender, database thesis_migration, SQL timezone UTC.
The former Rust and frontend baseline services have exited. Rebuild and restart them before further HTTP or browser claims.

Observed curl baseline: readiness 200; all five live blindspot-analysis operations 503; unconfigured POST /api/news/research returns plain 500. Both wiki indexing triggers were already mounted, despite being absent from ApiDoc. Query validation on reporter indexing returns 422. Baseline artifacts are `baseline.json` and `preview-membership-baseline.json` in the scratch directory.

A private 13-article coverage regression scenario demonstrated the existing preview limit: GET /trending reported article_count 13, articles preview length 12, no complete member IDs. The scratch database contains these clearly named regression fixtures, so it is not a real-data cold-start/soak database. Final cold-start verification must use a new database.

## Parent-owned implementation

- `thesis-api/src/blindspots/analysis.rs`: relevance-based expected coverers from recent category observations and complete 1w snapshot membership; source/topic/report/statistics operations, with production-path tests.
- `thesis-api/src/blindspots.rs`: removed the obsolete Chroma provider and its algorithm-specific test; reduced monolith from 3526 to 2629 lines; permits a truthful zero-article source response.
- Discovery snapshot DTO, writer and decoder: `member_article_ids` stores complete membership while `articles` stays a bounded preview. Old incomplete snapshots report analysis unavailable until refreshed.
- `thesis-db/src/search_index.rs`: bounded keyset corpus reads include unembedded articles. Exported `SearchIndexArticle` and Database::search_index_page.
- Migration 202610160101 plus `thesis-db/src/research_documents.rs`: durable RAG documents, unknown publication dates remain nullable; stable URL identity and atomic batches, separate from news.
- Typed byline DTOs and ApiDoc registration; both wiki indexing triggers added to ApiDoc; missing AtlasIndexSort schema registered.
- `wiki_atlas/funding_quality.rs`: adequacy, merge audit, input tiers and secondary analysis are surfaced from stored methodology-v3 traces; absent historical adequacy remains null.
- `review_evidence.rs`: SafeHttpFetcher adapter for operator attachments; DNS pinning/private-address rejection, 15 s timeout, three redirects, 2 MiB, checked status and allowed MIME types. Root sidecar/route/trait integration is staged for EvidenceFunding.
- `protocols.rs`: Rust-generated x-scoop-websockets metadata for CLI discovery.
- `tools/export-openapi.mjs`: locked offline Rust export/check; `--openapi` exits before dotenv or provider initialization. Local references are validated. npm/frontend/CLI schema commands call it; verify.sh and Rust CI check the complete generated contract.
- `tools/rust-soak.mjs`: read-only JSONL readiness/cache/job/process-memory recording; explicitly distinguishes a short smoke from the 24-hour gate.

## Current parallel ownership

- FinishNativeSearch: BM25/hybrid search, embedding worker, research/verification/entity/article providers, news-research and verification APIs. Parent owns shared roots, wiring and DB embedding persistence.
- FinishEvidenceFunding: review/disclosure/claims APIs, funding/review DB modules and migrations, funding/nonprofit/ownership jobs, pure evidence helpers.
- FinishFrontend: frontend consumers except generated OpenAPI and manifests; review, bylines, evidence, funding and source cross-reference UI.
- Parent: runtime diagnostics, request/job metrics integration, bounded WebSocket lifecycle, schema tools, canonical assets, shared DB search/document/embedding interfaces, final gates and docs.

The four previous workers failed before verification. Their source is partial and must pass the parent gates. Current workers resumed the same disjoint areas.

Agents must not run build/test/lint/formatter commands. Parent runs deterministic gates after integration, one heavy job at a time. Rust LSP is unavailable; the configured server is TypeScript only.

## Integration contracts

- ReviewEvidenceFetcher::fetch(String) -> ReviewEvidenceFetchFuture yielding Result<FetchedReviewEvidence,String>; fields final_url:String, content_type:String, body:Vec<u8>.
- Source disclosure: GET /api/wiki/sources/{source_name}/disclosure-signals?limit=20, bounded 1..50. Response source, sampled_articles, signals[{article_id,url,title,signal}], unavailable. Evaluate actual stored article text only.
- New funding job: funding_job::FUNDING_JOB and funding_run(Database,reqwest::Client) -> Result<JobReport,JobError>. Main registration added; implementation owned by EvidenceFunding.
- DB funding/review root exports are integrated. New evidence module declarations still need integration when files land.
- Native provider builders now receive the shared SearchIndex. Runtime streams and job/request metrics share one registry/state. Final compilation remains open.

## Commands and verification

- Inspected git status, unstaged diff statistics and staged diff statistics before work.
- Initialized private PostgreSQL with initdb; started actual server, migrated empty schema and exercised HTTP endpoints with curl.
- Started actual Next dev server and browser. Existing reporter page rendered; debug frontend-log POST failed because baseline DEBUG is off.
- Ran production trending request for 13-member preview-loss regression.
- `node tools/export-openapi.mjs --help` and `node tools/rust-soak.mjs --help`: pass.
- `bash -n verify.sh`: pass.
- Soak recorder smoke: 2 samples, 1 second elapsed, readiness true, zero failures; NOT a 24-hour soak. Output `soak-recorder-smoke.jsonl` in scratch.
- Changed-source cargo checks exposed missing braces in cache_stream.rs and review.rs, then a modifier path unsupported by the utoipa macro. Those parser/registration defects were corrected.
- Targeted DB embedding tests attempted; compilation stopped on missing CLAIM_REVIEW and ClaimReviewOutcome imports in the interrupted review tests. Evidence worker notified.
- Final Rust format/Clippy/tests/build, generated schema, frontend type/lint/tests/build, CLI/browser workflows, self-test and long soak remain open.

## Continuation changes and tests

- Canonical RSS/country assets moved to `backend/data`; Rust, Python, scripts, CI and Docker consumers updated. Actual Python smoke loaded 261 sources and resolved US, Canada and Japan. Python runtime stays available.
- WebSocket writer cancellation no longer keeps a watch borrow across await. A completed writer handle is not polled a second time. Startup signal closes the hub before HTTP drain and aborts/joins the dependency monitor on exit.
- Shared request/job metrics now reach `/metrics`; cache SSE bodies and the remaining SSE responses share live stream accounting. Disconnect regression test added in runtime_debug.
- `/debug/system/status` probes the database rather than treating configuration as health. Native vector status will come from SearchIndex diagnostics; missing diagnostics stay unknown.
- Migration `202610160103_embedding_text_revision.sql` and embeddings repository reject old-text computations after a correction. Backlog rows carry text_revision; storage locks the matching article revision and returns only accepted IDs. Reads exclude stale vectors.
- Embedding regression covers identical-text refresh, changed title, hidden stale vectors, rejection of an old in-flight result and successful corrected-vector persistence. A second DB test attempt reached review.rs line 317 and stopped on an undefined `decision`; the evidence worker was notified. No changed DB test pass yet.
- Plan 04 decision confirmed: verification is source cross-reference with related sources, no support verdict or claim-truth confidence. API/provider/UI cutover assigned to the current workers.
- Migration `202610160104_source_cross_reference_cache.sql`: Rust cache repository stores related sources without claim confidence. The legacy verification_cache table is preserved for the still-retained Python runtime and is not read or written by the new Rust cache.
- Plan 07 queue requirement implemented in source: both wiki POST triggers acknowledge durable admission with status queued, job_id and message. Migration `202610160105_wiki_index_jobs.sql`, new wiki_jobs repository and wiki_index_job worker persist and claim requests, cap active admission at 64, deduplicate active identical requests, apply a 600-second work deadline and record real success/partial/blocked/failed outcomes.
- GET /api/wiki/index/status includes recent job outcomes, and optional job_id reads an older stable ID. Worker and individual indexing runs use shared runtime metrics. Queue tests cover duplicate admission, capacity, claim uniqueness, queued work across startup and completed-run visibility.
- Obsolete synchronous response-copy tests were removed. HTTP boundary regression keeps invalid reporter limits/modes rejected before admission. These new queue tests and routes still need compiler/runtime proof.
- Source indexing now preserves EntityResearchError::Unavailable through the executor, rather than reducing it to a boolean failure and HTTP 500. Queued optional-provider failures appear as blocked in the job ledger.
- Kani 0.68.0 and CBMC 6.11.0 are installed. The selected RRF production-kernel proof was attempted, but timed out and remains unproved; see the next entry.
- Native search tests passed (76 passed, 1 ignored) and Clippy passed with `-D warnings`. The Kani harness was repaired to use local assertion conventions; the 300-second run timed out during repeated propositional reduction after one SAT result, so proof is not established.
- Wiki queue review found that startup marked interrupted jobs retryable in `job_runs` but the queue could only reclaim `queued` rows. Claim, dedupe, and capacity now include retryable failures; claim resets run state. Added a crash/restart regression scenario; compile and DB test remain unverified.
- `GET /api/wiki/disclosure-signals/funders?entity_id=...` now has a persisted-evidence repository query, typed response, OpenAPI registration, and SQLx/API regressions for accepted/candidate claims, stored provenance, empty states, and malformed evidence. Tests remain unrun; response size is currently unbounded.
- Funding adapter review found that checking a final URL after Reqwest followed redirects did not prevent a cross-origin fetch. Funding jobs now use a dedicated client that follows only same-origin HTTPS redirects; tests cover origin, scheme, port, and credentials. No test has run yet.
- Read-only Python audit: 151 pytest files and 30 backend scripts; 70 test intents to preserve, 42 uncovered prerequisites, 34 Python wrappers/incidental tests eligible for later retirement, and 5 optional external/infrastructure tests. No tests were run for that classification.
- Remaining deletion blockers include legacy entity/reporter migrations, Python proof-corpus replay and clean-room scanning, uncovered source/reporter capture rules, and a full live RSS catalog sweep. No Python deletion is authorized until these gates pass.

## Risks, blockers and next steps

No completion or production-readiness claim yet. Await agent implementations; integrate all roots/wiring, serialize deterministic checks, fix failures, restart against a fresh database with real RSS ingestion, exercise browser/CLI paths, then run and inspect the 24-hour soak. Missing credentials must produce honest blocked/unavailable states; never weaken evidence acceptance. Do not infer publication times or source authority from arbitrary retrieved text.

Asset relocation is complete in source. Exhaustive Python test/intent capture and Python/PyO3 deletion remain gated. Do not delete the reference backend prematurely. Update affected docs, Log, known-errors, learnings and test-catalog with exercised evidence.

## Rollback

Revert only changes authored for this task. Keep all prior WIP, the pre-cutover Python runtime and private verification evidence. No commits or tags have been created.

## 2026-10-18 continuation: focused fixes and verification

- Initial inspection used `scripts/agent-summary`; the continuation began with 143 modified tracked paths and 105 untracked paths. All prior worktree paths were preserved except for scoped task changes.
- `thesis-api/src/websocket.rs`: writer shutdown prioritized the cancellation watch over a simultaneously closed outbound channel. The original `websocket_disconnects_binary_and_oversized_messages` regression failed intermittently with early EOF; ten consecutive runs passed after adding `biased;` to the writer select. Temporary diagnostics were removed.
- `thesis-db/src/lib.rs`: empty-schema migration coverage now compares against the latest registered migration instead of a stale literal. `search_index.rs` test fixtures now include required database columns; the merge-queue assertion distinguishes the two domain identifiers from resolver intrinsic IDs.
- Focused PostgreSQL tests passed for schema migration/idempotency, unembedded lexical paging, revision cursor ties/edits, and merge-queue acceptance. Rust workspace formatting and strict Clippy passed.
- Frontend review page changes typechecked. Oxlint completed with 406 warnings and no reported errors. After configuring `CORS_ORIGINS=http://127.0.0.1:3000`, the actual Next.js review page consumed Rust `GET /api/review/summary` and `GET /api/review/items`; the UI showed empty queues and the expected unconfigured-operator warning. Browser console had no errors.
- The smoke Rust service started on `127.0.0.1:8121` against the private PostgreSQL database, applied/confirmed schema version `202610160106`, returned 200 from `/health` and both review GET endpoints, and loaded zero cached articles. This was not a fresh-data cold start or production soak.
- The required `scripts/self-test` ran three times during this continuation; each exited 1 at the first repository quality gate before Cargo/OpenAPI. The latest run exited after 64.54 seconds. Measurement `e175338b28c02ed10422e056` records 11 CCCC violations, 406 Oxlint warnings (zero errors), 161 code-multivitals violations, and zero CRAP violations. Direct Rust formatting and strict Clippy passed, and the full workspace passed 875 tests (2 ignored) before the Google News change. The updated `rss_parser_rust` crate passed 23 tests and strict Clippy afterward. The migration remains incomplete: FastAPI is public, parity/proof gates remain open, and fresh-data cold-start plus 24-hour soak have not passed.
- The first full frontend run found `search-inline-edit.test.tsx` lacked App Router context for the imported `GlobalNavigation`; the isolated failure reproduced `invariant expected app router to be mounted`. Added explicit optional `GlobalNavigationServices` injection at the research page view boundary and provided deterministic navigation in the test. Targeted test passed; complete frontend suite passed 61 suites / 208 tests. TypeScript passed. Final frontend Oxlint reported 407 warnings, no errors.
- Browser smoke of `/search` against the Rust server rendered the research workspace, displayed `MODELS UNAVAILABLE` with the model selector disabled, and had no console errors. This exercises the UI empty/unconfigured state, not a provider-backed research request.

## 2026-10-18 continuation: native Google News redirect decoder

- `backend/rss_parser_rust/src/google_news.rs` implements Google News article ID parsing, signature/timestamp retrieval, bounded response reading, the `Fbv4je` form RPC, and publisher URL decoding. `rss_parser_rust` exports it through PyO3; `backend/scripts/google_news_decoder.py` now imports the binding directly, with no Python fallback.
- The Rust regression uses an offline local HTTP server for the GET/POST protocol and validates the response shape. The crate suite passed 23 tests at that stage; strict Clippy passed. A public Google News RSS search endpoint returned HTTP 200 with `application/xml`. The Rust RSS validator is now implemented; its full live-catalog sweep remains unverified.
- `maturin develop --manifest-path backend/rss_parser_rust/Cargo.toml --release --locked` rebuilt the extension. A Python smoke through `backend/scripts/google_news_decoder.py` imported the binding and rejected a non-Google URL. The initial smoke used the stale backend Python 3.13 environment instead of the rebuilt root Python 3.14 environment; the papercut records the distinction. No live article RPC was made; the protocol test is offline.

## 2026-10-18 continuation: Rust RSS catalog validator

- `rss_catalog_validator.rs` now owns RSS catalog JSON loading and per-entry schema checks, feed requests/parsing, item counts, HTTP/error reporting, and source-domain guard output. The Python CLI directly calls the PyO3 function; `_parse_feed_xml`, `count_items`, and `iter_urls` remain because `reporter_source_verifier.py` imports them.
- `schema_accepts_absent_optional_fields_and_rejects_missing_required_fields` checks field semantics. `production_catalog_satisfies_rust_schema_checks` checks each current catalog entry offline. Local HTTP tests cover feed parsing, empty feeds, HTML, article-domain extraction, selected-name filtering, and the guard. No live full-catalog sweep was run.
- `cargo test --manifest-path backend/Cargo.toml -p rss_parser_rust` passed 29 tests; strict Clippy passed. `maturin develop --manifest-path backend/rss_parser_rust/Cargo.toml --release --locked` succeeded. The root Python 3.14 interpreter ran `backend/scripts/validate_rss_sources.py --only BBC`: 200, 28 items, guard `ok`, zero failures.
- Rollback: revert only `backend/rss_parser_rust/src/rss_catalog_validator.rs`, the PyO3 registration in `backend/rss_parser_rust/src/lib.rs`, and the Python CLI facade. Restore the prior validator implementation only if preserving legacy Python behavior is needed; keep reporter helper imports intact.

## 2026-10-18 continuation: funding ingestion validation

- The funding ingestion code was already registered with the Rust worker supervisor. It handles Wikidata P8324/P2770, USAspending awards keyed by exact UEI, configured IRS 990-PF XML, and reviewed FARA manifests; nonprofit revenue shares use a separate job.
- `cargo test --manifest-path backend/Cargo.toml -p thesis-server funding_job` passed 8 focused tests. These cover parser, exact-identifier, evidence-provenance, and redirect-policy behavior. They do not exercise database writes or live provider responses.
- Plan 05 now distinguishes implemented adapters from the remaining live-run, database-parity, SEC, DEF 14A, and FCC work. FastAPI remains public.

## 2026-10-18 continuation: disclosure signals and wiki index trigger audit

- Goal: finish the material-interest Rust signals and resolve whether the two legacy wiki index triggers still need implementation.
- Files changed: `backend/crates/thesis-api/src/disclosure.rs`; `docs/plans/rust-rewrite/05-evidence-ownership-funding.md`; `docs/plans/rust-rewrite/07-wiki-sources-credibility.md`; `docs/agent/test-catalog.md`; `docs/Log.md`; this trace. No Python or queue provider files changed.
- Disclosure implementation: `funding_overlap` and distinct `foreign_principal` use persisted outlet/owner `funded_by` records; `country_context` resolves country names to GDELT alpha-3 codes and selects stored 90-day economic events. Unavailable fields now state source-coverage limits; trade/commodity remain unavailable.
- Wiki trigger finding: both Rust endpoints already exist, are wired to durable `QueuedWikiIndexer` admission and the supervised `wiki_index_queue`, execute source/reporter providers, and report through job-ledger status. Updated plan 07 to stop calling these routes missing; the synchronous Python completion response is intentionally replaced with queued admission.
- Commands: `rustfmt --edition 2021 backend/crates/thesis-api/src/disclosure.rs`; `cargo test --manifest-path backend/Cargo.toml -p thesis-api disclosure::tests`; targeted disclosure unit tests; `cargo clippy --manifest-path backend/Cargo.toml -p thesis-api --all-targets -- -D warnings`; `cargo test --manifest-path backend/Cargo.toml -p thesis-api wiki::indexing::tests`; `scripts/self-test`.
- Results: two offline disclosure tests passed; strict API Clippy passed; wiki indexing validation/enrichment tests passed 2/2. The full disclosure filter passed 7 tests but two SQLx tests (one pre-existing funder route and the new GDELT query) could not start because `DATABASE_URL` is unset and local PostgreSQL does not respond. The wiki queue SQLx regressions also require PostgreSQL and were not run. `scripts/self-test` exited 1 at `verification repo: failed`, before Cargo/OpenAPI.
- Assumptions: FARA `fara_supplemental_payment` records provide the foreign-principal classification; existing database query ordering prioritizes FARA documents per claim. Canonical-name matching remains alias-free by design in this patch.
- Risk tier: medium; output affects public disclosure assessments, but evidence remains sourced and incomplete coverage is explicit.
- Rollback: revert the disclosure source and its focused tests, then restore corresponding plan/test-catalog/log text. Do not revert the pre-existing Rust wiki queue implementation.
- Status: disclosure signal logic implemented; PostgreSQL query behavior and provider coverage remain unverified. Wiki index triggers are already implemented; their queue persistence tests remain pending database availability.
## 2026-10-18 continuation: native research and verification retrieval audit

- Goal: remove Rust research/verification dependence on the legacy Python embedder and Chroma.
- Finding: this work was already implemented. `providers/news_research/retrieval.rs` and
  `providers/verification.rs` share `SearchIndex`, which uses the Rust `LocalEmbedder`, persisted
  Postgres vectors, an in-memory exact `FlatIndex`, and BM25. The measured `fastembed` benchmark
  and Rust/Python vector agreement are recorded in `docs/Log.md`.
- Chroma remains only in the Rust debug collection-inspection route and in the still-public Python
  FastAPI/reference runtime. `runlocal.sh --rust` treats standalone Chroma as optional. Global
  Python dependency removal remains gated on public cutover.
- Files changed: migration plan 03, test catalog, Log, and this trace. No runtime code changed.
- Commands: focused Rust test suites for `embedding_job::tests`, `providers::verification::tests`,
  and `providers::news_research::retrieval::tests`.
- Results: 4, 7, and 2 tests passed, respectively. These do not call live providers, query a vector
  DB, or download the model; the ignored local model test remains separate. `scripts/self-test`
  still fails at the repository quality gate and did not reach Cargo.
- Assumptions: keep Chroma for the debug endpoint and Python reference runtime; do not remove these
  compatibility paths before the public cutover gate.
- Risk tier: low for the verified Rust provider path; high for global dependency deletion, which
  remains out of scope and blocked by cutover.
- Rollback: restore the previous plan and Log status text if code inspection later shows either
  provider still queries Chroma.
- Status: Rust news research and verification are off Chroma/HTTP embedding services; repository-wide
  Chroma/Python removal remains pending.
## 2026-10-18 continuation: research provider unavailable responses

- Goal: ensure missing research provider configuration produces explicit Rust API errors rather
  than fabricated success or an opaque server error.
- Finding: this behavior was already implemented. Non-streaming research returns 503 JSON when the
  provider is absent or `is_configured()` is false; streaming keeps its SSE contract and emits a
  nonretryable `provider_unavailable` error event after the start event. The provider readiness
  check requires a chat client and at least one configured model.
- Files changed: plan 04, test catalog, Log, and this trace. No runtime source changed.
- Command: `cargo test --manifest-path backend/Cargo.toml -p thesis-api news_research::tests`.
- Result: 11 tests passed, including both missing/unconfigured request paths. No live model request
  was made; FastAPI remains the public listener.
- Assumptions: clients consume the stable JSON `detail` for POST and `provider_unavailable` SSE
  event for stream errors; no HTTP status change is possible after an SSE response starts.
- Risk tier: low for the Rust shadow behavior; public parity remains gated on backend cutover.
- Rollback: revert the test-catalog/plan/log status text if a live route audit contradicts the
  recorded handler contract.
- Status: Rust unavailable responses are implemented and regression-covered; public FastAPI
  behavior and live provider configuration remain unverified.

## 2026-10-18 continuation: Rust proof-tooling port

- Goal: move the evidence clean-room source scan and frozen-corpus release-gate validation into Rust without deleting the Python end-to-end replay before equivalent adapter behavior exists.
- Files changed: `backend/crates/thesis-evidence/Cargo.toml`, `src/lib.rs`, new `src/clean_room.rs`, new `src/corpus.rs`, binaries `src/bin/thesis-proof-clean-room.rs` and `src/bin/thesis-proof-corpus.rs`; explicit clean-room allow markers in Rust source-domain fixtures; `.github/workflows/evidence-spine.yml`; `docs/scoop-evidence-spine.md`, `docs/agent/test-catalog.md`, `docs/agent/known-errors.md`, `docs/plans/rust-rewrite/05-evidence-ownership-funding.md`, `docs/plans/rust-rewrite/09-quality-testing-cutover.md`, `docs/Log.md`, this trace.
- Implementation: scanner ports normalized alias matching, multiline name detection, word boundaries, path scope/exclusions, line-window classification, suppression markers, and deterministic diagnostics. The corpus validator checks the exact 20 registered case IDs, network-disabled manifest, immutable capture hashes, containment, request metadata, HTTP status, independent reviewer signoff, expectations, adapter/record fields, and capture indexes. Both commands have `--help`.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-evidence`; `cargo clippy --locked --manifest-path backend/Cargo.toml -p thesis-evidence --all-targets -- -D warnings`; `cargo run --locked --manifest-path backend/Cargo.toml -p thesis-evidence --bin thesis-proof-clean-room`; both binaries with `--help`; `cargo run --locked --manifest-path backend/Cargo.toml -p thesis-evidence --bin thesis-proof-corpus`.
- Results: all 35 thesis-evidence tests passed; strict Clippy and formatting check passed; Rust and Python scanners completed with zero findings on their respective evidence paths. The corpus command exits 2 on the actual manifest because the first case is not independently approved; this is the required fail-closed state, not a replay pass. The Rust validator does not yet run adapters or database proof assertions. Latest `scripts/self-test` exited 1 after 72.67 seconds at `verification repo: failed`, before Rust/OpenAPI checks and without a fresh measurement ID.
- Next concrete replay gap: the frozen manifest uses `corporate_records` for 15 cases, `article_records` for 3, and `fcc`/`sponsorship` once each. The Rust workspace has no generic corporate-record adapter; this is the first adapter to port before an end-to-end Rust replay is feasible.
- Assumptions: the current 20-case manifest is the release input; the scanner allowlist reflects the current Rust/Python evidence pipeline paths, and source-domain labels marked `clean-room-allow` are not answer-key logic.
- Risk tier: high for equivalence claims; scanner behavior is now exercised in Rust CI, but parity with all scanner edge cases and the corpus runtime replay is still outstanding.
- Rollback: revert the two new Rust proof modules/binaries and `sha2` dependency, Rust scanner CI invocation/trigger paths, and suppression markers; restore corresponding catalog, plan, and log entries. Leave Python replay/scanner intact throughout.
- Status: Rust scanner and corpus metadata gate are implemented and verified. Python scanner/replay have not been retired. Rust adapter replay, real migration behavior, counts, measurements, dossier projection, and full 20-case run remain required before this todo can close.

## 2026-10-18 continuation: cache refresh diagnostics

- Goal: replace the Rust system-status cache update-count placeholder with measured refresh state.
- Files changed: `backend/crates/thesis-api/src/cache_stream.rs`, `backend/crates/thesis-api/src/debug/overview.rs`, `backend/crates/thesis-api/src/debug.rs`, `docs/agent/test-catalog.md`, `docs/agent/known-errors.md`, `docs/Log.md`, `docs/agents/traces/rust-migration-completion.md`, and `papercuts.md`.
- Implementation: `CacheStreamState` records committed full refreshes, increments only after a provider result is accepted, and exposes the count in `/debug/system/status`. Failed refreshes and trusted snapshot replacement do not increment it. Source-by-source updates are not counted.
- Assumptions: the Python `NewsCache.update_count` advances on full `update_cache` and per-source `update_source_cache`; Rust's current refresh pipeline is full-cache only. This patch does not claim per-source parity.
- Risk tier: low; diagnostic-only counter does not alter cache contents or refresh admission.
- Rollback: revert the counter and diagnostic projection in the three Rust files, plus this catalog/log/trace entry.
- Commands: `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-api cache_stream::tests`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-api missing_debug_integrations_return_unavailable_instead_of_empty_data`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-api full_client_queue_drops_only_the_slow_client_and_preserves_payloads`; `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; `cargo clippy --locked --manifest-path backend/Cargo.toml -p thesis-api --all-targets -- -D warnings`; `scripts/self-test`; live server start and `curl` to `/debug/system/status`.
- Results: cache-stream tests passed 21/21; the debug system-status regression and WebSocket slow-client isolation regression each passed 1/1; formatting and strict `thesis-api` Clippy passed. A live Rust `thesis-server` instance started against the private migrated PostgreSQL database with ingestion disabled; `GET /debug/system/status` returned `update_count: 0`, `update_count_available: true`, and `healthy: true`. `scripts/self-test` exited 1 after 48.50 seconds at `verification repo: failed`, before Cargo/OpenAPI checks, with no fresh measurement ID.

## 2026-10-18 continuation: shared Rust OpenAPI consumer verification

- Goal: verify frontend and CLI consumers use the Rust-generated OpenAPI contract.
- Files changed: `frontend/lib/generated/openapi.ts`, `docs/agent/test-catalog.md`, `docs/Log.md`, and this trace.
- Implementation: the Rust schema exporter is current; generated frontend types were refreshed from `backend/openapi.json`. CLI request resolution and schema check use that same spec.
- Commands: `node tools/export-openapi.mjs --check`; `npm --prefix frontend run openapi:types`; `npm run cli:schema:check`; `npm run cli:typecheck`; `frontend/node_modules/.bin/tsc --noEmit -p frontend/tsconfig.json`; `npm run cli:test`.
- Results: export and CLI schema checks passed; CLI and frontend TypeScript checks passed; all 14 CLI tests passed, including OpenAPI operation and request preparation coverage.
- Assumptions: the generated OpenAPI file remains the shared contract; no live Rust/FastAPI parity is claimed.
- Risk tier: low for generated type/CLI integration; runtime API parity remains gated elsewhere.
- Rollback: restore the previous generated type file and remove the matching catalog/log/trace entry.
- Status: shared contract generation and consumer checks pass; this does not complete Rust API parity or cutover.

## 2026-10-18 continuation: Rust review and byline frontend smoke

- Goal: verify the frontend review queue and outlet-scoped byline directory against Rust API routes.
- Files changed: `docs/Log.md` and this trace. Frontend components were already present; no UI code changed in this verification.
- Runtime: Rust `thesis-server` on `127.0.0.1:8122` and Next.js on `127.0.0.1:3001`, using the private migrated PostgreSQL database with ingestion disabled.
- Results: `/wiki/review` rendered the empty alias-link queue, five pending QID matches in the queue selector, and the expected operator-unconfigured warning. Requests to `/api/review/summary` and `/api/review/items?kind=alias_link&limit=50&offset=0` returned 200. `/wiki/reporters` rendered the empty-directory state; `/api/bylines?include_collective=true&limit=50&offset=0` returned 200. The browser reported no console errors. Screenshots were captured for both pages.
- Limitation: the scratch database has no byline rows, so the individual byline-profile detail route was not exercised with a record.
- Risk tier: low for the observed empty and operator-unconfigured states; populated profile/decision submissions were not tested.
- Rollback: remove this trace/log note only; no frontend behavior changed.
- Status: review and byline list consumer paths are wired and smoke-tested. Populated profile and write workflows remain unverified.

## 2026-10-18 continuation: funding and disclosure frontend integration audit

- Goal: verify frontend consumption of Rust revenue-mix, funder, ownership-tier, disclosure, and funding-analysis outputs.
- Files changed: `docs/agent/test-catalog.md`, `docs/Log.md`, and this trace. UI code was already integrated; no frontend source changed.
- Implementation evidence: source and organization views query Rust Atlas funder and source-disclosure endpoints, project ownership-category and revenue-mix data, and render evidence panels. The funding-bias view renders stored methodology, analysis provenance, secondary statistics, and limitations.
- Commands: `npm --prefix frontend test -- --runInBand features/intelligence-atlas/tests/funding-bias-panel.test.tsx features/intelligence-atlas/tests/atlas-schema.test.ts`; `frontend/node_modules/.bin/tsc --noEmit -p frontend/tsconfig.json`.
- Results: 2 suites / 13 tests passed; frontend TypeScript passed. Tests cover analysis schema/empty states, source attribution, evidence links, and uncited legacy values.
- Limitation: this verifies component/schema behavior, not populated source/organization rendering or live funding/disclosure requests.
- Risk tier: low for component data projection; live provider/database coverage remains open.
- Rollback: remove the catalog/log/trace entry; no UI source changed.
- Status: funding and disclosure consumer components are integrated. Populated runtime evidence and provider-backed pages remain unverified.

## 2026-10-18 continuation: final repository gate

- Goal: run the required self-test after Rust API and frontend contract verification.
- Files changed: `docs/agent/known-errors.md`, `docs/Log.md`, and this trace.
- Command: `scripts/self-test`.
- Result: the latest run exited 1 after 79.04 seconds at `verification repo: failed`, before Cargo/OpenAPI checks. No fresh measurement ID was printed. Scoped Rust database tests, formatting, and strict Clippy passed separately.
- Risk tier: migration-wide gate remains failed; the scoped checks do not establish full-repository readiness.
- Rollback: preserve the test output/history; remove only this trace/log and matching known-errors update if a later rerun supplies a newer accurate measurement.
- Status: full self-test is still blocked by the repository quality gate; no claim of cutover.

## 2026-10-18 continuation: corporate evidence record normalization

- Goal: port the normalized corporate-record contract used by the first group of frozen proof cases.
- Files changed: `backend/crates/thesis-ingest/src/corporate.rs`, `backend/crates/thesis-ingest/src/lib.rs`, `docs/agent/test-catalog.md`, `docs/Log.md`, and this trace.
- Implementation: `thesis-ingest::corporate::normalize_corporate_record` validates endpoint names and the supported predicate set, applies Python-compatible defaults for expected scalar fields, retains external identifiers and quoted text, builds typed qualifiers, and converts decimal values to exact non-exponent strings without floating-point parsing.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-ingest corporate::tests`.
- Results: all 4 normalization tests passed. The parser is not yet wired to `Database::record_statement`; it does not establish capture persistence or end-to-end corpus replay.
- Assumptions: frozen `corporate_records` inputs are normalized JSON records, not raw page parsers; captured bytes and metadata remain separate replay inputs.
- Risk tier: medium; invalid records are skipped by returning `None`, matching the Python adapter's behavior.
- Rollback: remove the new ingestion module and its catalog/log/trace entry.
- Status: pure normalization is ported and tested. Database adapter wiring, corpus replay, and review-gated assertions remain open.

## 2026-10-18 continuation: captured corporate evidence persistence contract

- Goal: preserve captured response metadata and corporate domain entity kinds in Rust evidence-spine writes.
- Files changed: `backend/crates/thesis-db/src/spine.rs`, `docs/agent/test-catalog.md`, `docs/Log.md`, and this trace.
- Implementation: `record_statement_at` accepts capture retrieval time and HTTP status while `record_statement` retains its current-time wrapper. `resolve_external_entity_with_kind` stores constrained `record_kind` independently from source-specific `entity_kind` and promotes a generic existing kind when a more specific kind is supplied.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all`; `cargo check --locked --manifest-path backend/Cargo.toml -p thesis-db`; `DATABASE_URL=postgres://bender@127.0.0.1:58463/thesis_migration cargo test --locked --manifest-path backend/Cargo.toml -p thesis-db spine::tests::captured_metadata_and_domain_entity_kinds_survive_spine_writes -- --nocapture`.
- Results: formatting and `thesis-db` check passed; the SQLx test passed against an isolated database created from the scratch PostgreSQL instance.
- Risk tier: medium; entity kind promotion is based on the existing generic-kind convention and does not revise entity identity or merge records.
- Rollback: restore the two spine methods to their original signatures/behavior and remove the persistence test and this entry.
- Status: persistence primitives and database behavior are verified. Corporate normalized records are not yet translated into statements or replayed across the frozen corpus; Python replay remains authoritative.

## 2026-10-18 continuation: Rust corporate adapter and frozen capture replay

- Goal: connect normalized corporate assertions and immutable response metadata to the evidence spine and replay their frozen proof-corpus cases without network access.
- Files changed: `backend/crates/thesis-db/Cargo.toml`, `backend/Cargo.lock`, `backend/crates/thesis-db/src/lib.rs`, `backend/crates/thesis-db/src/corporate_ingest.rs`, `backend/crates/thesis-db/src/spine.rs`, `docs/agent/test-catalog.md`, `docs/Log.md`, and this trace.
- Implementation: `Database::record_corporate_evidence` resolves subject/object IDs with separate domain kinds, normalizes the source record, derives the compatible document key, persists the original capture and provenance, and writes an unevaluated candidate through `record_statement_at`. The frozen corpus SQLx test verifies capture digests and replays 17 corporate records from 15 cases.
- Commands: `cargo check --offline --manifest-path backend/Cargo.toml -p thesis-db`; `DATABASE_URL=postgres://bender@127.0.0.1:58463/thesis_migration cargo test --locked --manifest-path backend/Cargo.toml -p thesis-db corporate_ingest::tests`; same command with `spine::tests`; `cargo clippy --locked --manifest-path backend/Cargo.toml -p thesis-db --all-targets -- -D warnings`; `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; `git diff --check`.
- Results: both SQLx filters passed, 8 tests total, including the 17-record frozen corporate subset; strict Clippy, formatting, and diff checks passed. A separate `scripts/self-test` run before this adapter work exited 1 at `verification repo: failed` after 79.04 seconds, before Rust/OpenAPI verification.
- Assumptions: corporate corpus records are already normalized JSON inputs; this port does not include raw-page extraction or call internet providers.
- Risk tier: medium; this verifies durable candidate creation, not acceptance-policy parity or claim relationship expectations.
- Rollback: revert `record_corporate_evidence`, the `thesis-ingest` dependency, module/export wiring, SQLx replay tests, lock update, and this entry.
- Status: the Rust adapter now persists and replays all 17 corporate records offline. Three article-record cases, one FCC case, one sponsorship case, review-gated assertions, aggregate checks, and dossier projection remain unported. Python replay remains authoritative.

## 2026-10-18 continuation: full frozen evidence-corpus adapter replay

- Goal: port all frozen evidence record adapters into Rust's evidence spine and compare persisted claims with the corpus expectations without network access.
- Files changed: `backend/crates/thesis-db/src/article_ingest.rs`, `backend/crates/thesis-db/src/capture.rs`, `backend/crates/thesis-db/src/disclosure_ingest.rs`, `backend/crates/thesis-db/src/proof_corpus_replay.rs`, `backend/crates/thesis-db/src/lib.rs`, `backend/crates/thesis-db/src/spine.rs`, `backend/crates/thesis-db/Cargo.toml`, `backend/Cargo.lock`, `docs/agent/test-catalog.md`, `docs/architecture/rust-backend-migration.md`, `docs/Log.md`, `docs/agent/known-errors.md`, `docs/agent/learnings.md`, `papercuts.md`, and this trace.
- Implementation: article byline, staff profile, syndication, and publishing-notice records; FCC ownership and political-file records; and explicit sponsorship disclosures now persist through dedicated Rust adapters. The corpus SQLx test replays all 20 cases and 22 records, checks capture SHA-256, required and forbidden claims/endpoints, and confirms candidate-only status plus 22 rows in each evidence-spine table.
- Commands: `DATABASE_URL=postgres://bender@127.0.0.1:58463/thesis_migration cargo test --locked --manifest-path backend/Cargo.toml -p thesis-db proof_corpus_replay::every_frozen_case_replays_and_matches_its_claim_expectations -- --nocapture`; `DATABASE_URL=postgres://bender@127.0.0.1:58463/thesis_migration cargo test --locked --manifest-path backend/Cargo.toml -p thesis-db`; `cargo check --locked --manifest-path backend/Cargo.toml -p thesis-server`; `cargo clippy --locked --manifest-path backend/Cargo.toml -p thesis-db --all-targets -- -D warnings`; `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; `git diff --check`; `cargo run --locked --manifest-path backend/Cargo.toml -p thesis-evidence --bin thesis-proof-clean-room -- backend/app backend/crates`; `cargo run --locked --manifest-path backend/Cargo.toml -p thesis-evidence --bin thesis-proof-corpus`; `scripts/self-test`.
- Results: the exact corpus replay passed; all 88 `thesis-db` tests passed; `thesis-server` check, strict Clippy, formatting, diff check, and Rust clean-room scan passed. The corpus validation command exited 2 because Washington Post lacks independent reviewer signoff. `scripts/self-test` exited 1 after 53.67 seconds at `verification repo: failed`, before Cargo/OpenAPI checks; no fresh measurement ID was printed.
- Assumptions: frozen records represent already extracted source assertions; this work does not port raw-page extraction, external collection, or the Python release runner.
- Risk tier: medium; one isolated scratch PostgreSQL instance proves the fixture replay behavior, not populated production database parity or an independent review signoff.
- Rollback: remove the new article, disclosure, capture, and corpus replay modules and their module wiring; restore the prior spine behavior and remove this entry.
- Status: all captured fixture adapters replay in Rust. Python replay remains authoritative because the Rust implementation lacks release CLI/report parity, independent reviewer signoff, policy acceptance/materialization parity, and CNN dossier projection. The Rust clean-room scanner is implemented, exercised successfully, and called by the evidence-spine workflow; the clean-room scanner port is complete.

## 2026-10-18 continuation: assert Rust replay aggregate manifest counts

- Goal: make the Rust fixture replay enforce the corpus manifest's aggregate `documents`, `observations`, and `claims` totals.
- Files changed: `backend/crates/thesis-db/src/proof_corpus_replay.rs`, `docs/agent/test-catalog.md`, and this trace.
- Implementation: the SQLx replay now compares the three manifest totals with replayed table rows while retaining explicit assertions for snapshots and evidence links. The first test run exposed a mismatch between manifest aliases and SQL table names; the assertion now maps each manifest key to the corresponding table count.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all`; `DATABASE_URL=postgres://bender@127.0.0.1:58463/thesis_migration cargo test --locked --manifest-path backend/Cargo.toml -p thesis-db proof_corpus_replay::every_frozen_case_replays_and_matches_its_claim_expectations -- --nocapture`; full `thesis-db` test suite with the same URL; strict Clippy; fmt check; `git diff --check`; `scripts/self-test`.
- Results: targeted replay passed; all 88 `thesis-db` tests passed; Clippy, formatting, and diff checks passed. `scripts/self-test` exited 1 after 43.21 seconds at `verification repo: failed`, before Cargo/OpenAPI checks.
- Assumptions: manifest aggregate keys remain `documents`, `observations`, and `claims`; the corpus defines only these aggregate totals.
- Risk tier: low; this strengthens the fixture oracle without changing production persistence or claim review behavior.
- Rollback: remove the manifest aggregate assertions and this trace section.
- Status: Rust fixture replay now checks manifest aggregate totals in addition to per-case claim expectations.

## 2026-10-18 continuation: aggregate Rust corpus release-gate diagnostics

- Goal: align the Rust metadata validator with the Python validator's case-wide review-gate reporting while continuing to fail closed.
- Files changed: `backend/crates/thesis-evidence/src/corpus.rs`, `docs/agent/test-catalog.md`, `docs/architecture/rust-backend-migration.md`, `docs/Log.md`, and this trace.
- Implementation: `validate_corpus` now accumulates case validation errors before returning. The regression test asserts all 20 pending cases are reported as missing independent reviewer signoff; it does not approve or replay any case.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-evidence corpus::tests::validates_frozen_manifest_and_reports_independent_review_gate -- --nocapture`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-evidence`; `cargo clippy --locked --manifest-path backend/Cargo.toml -p thesis-evidence --all-targets -- -D warnings`; `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; `git diff --check`; `cargo run --locked --manifest-path backend/Cargo.toml -p thesis-evidence --bin thesis-proof-corpus`; `scripts/self-test`.
- Results: focused validator test and all 35 `thesis-evidence` tests passed; strict Clippy, formatting, and diff checks passed. The CLI exited 2 and listed all 20 cases as missing independent reviewer signoff. The final `scripts/self-test` result is recorded in `docs/agent/known-errors.md` and `docs/Log.md`.
- Assumptions: corpus case payloads and captures are otherwise valid; the CLI is still metadata validation, not database replay.
- Risk tier: low; error reporting changed, review policy and persistence behavior did not.
- Rollback: restore fail-fast case validation and remove the regression assertions and this trace entry.
- Status: all missing-review case IDs are visible from one Rust CLI run; Python replay remains authoritative pending reviewer approval and complete release workflow parity.

## 2026-10-18 continuation: Rust reporter RSS extraction

- Goal: move feed counts and bounded RSS/Atom reporter-candidate parsing out of the Python reporter verifier and remove its Python XML dependency.
- Files changed: `backend/crates/thesis-ingest/src/feed/parser.rs`, `backend/rss_parser_rust/src/lib.rs`, `backend/app/services/rss_parser_rust_bindings.py`, `backend/scripts/reporter_source_verifier.py`, `backend/scripts/validate_rss_sources.py`, `backend/scripts/google_news_decoder.py`, `backend/app/services/funding_researcher.py`, `backend/tests/test_reporter_source_verifier.py`, the RSS/reporter migration plans, `docs/architecture/rust-backend-migration.md`, `docs/agent/test-catalog.md`, `docs/agent/learnings.md`, `docs/Log.md`, `papercuts.md`, and this trace.
- Implementation: `thesis-ingest` counts feed entries and extracts bounded reporter candidates; PyO3 exposes both functions. The Python verifier maps the Rust tuples into its existing report records and keeps fetching/profile checks. RSS creator metadata keeps priority over the generic author field; Atom selects alternate links. A zero candidate limit now returns an empty result. Repository-wide call-site search found no users of the old Python RSS XML helpers, so they were removed.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; full locked `thesis-ingest` and `rss_parser_rust` tests; strict `rss_parser_rust` Clippy; `maturin build` and wheel extraction to `/tmp/thesis-rss-migration.6tpPWm`; backend pytest for `test_reporter_source_verifier.py`; targeted mypy and Ruff.
- Results: Rust formatting passed; 52 `thesis-ingest` and 29 `rss_parser_rust` tests passed; strict Clippy passed; the ABI3 wheel rebuilt without installation; Python reporter tests passed 19/19 with one existing SQLAlchemy deprecation warning; mypy and Ruff passed. The first Python import attempt exposed `OpenAI` referenced in a runtime annotation without an import; adding the import fixed module loading. Capturing the client in a typed closure also resolved mypy's `asyncio.to_thread` overload.
- Assumptions: the Rust parser only replaces feed XML counting and candidate extraction; network fetching, source/profile matching, confidence decisions, and report behavior remain Python-owned.
- Risk tier: medium; feed extraction affects reporter-source verification, but the workflow remains non-mutating and no reporter records are promoted by this change.
- Rollback: restore the Python XML helpers and reporter-verifier call path, then remove the two Rust functions, PyO3 exports, wrappers, and regressions. Keep the independent `OpenAI` import correction.
- Status: reporter feed counting/candidate extraction uses Rust and is covered by unit and PyO3-facing tests. Full reporter-service migration, live catalog coverage, real-data migration, and public Rust cutover remain open.

## 2026-10-18 continuation: exact funding decimals and review redirect policy

- Goal: preserve exact source money values in Rust funding evidence and lock review attachment classification to the fetched final URL.
- Files changed: `backend/crates/thesis-ingest/src/corporate.rs`, `backend/crates/thesis-server/Cargo.toml`, `backend/crates/thesis-server/src/funding_job.rs`, `backend/crates/thesis-api/src/disclosure.rs`, `backend/crates/thesis-api/src/review.rs`, `docs/plans/rust-rewrite/05-evidence-ownership-funding.md`, `docs/agent/test-catalog.md`, `docs/Log.md`, `docs/agent/learnings.md`, `papercuts.md`, and this trace.
- Implementation: exposed the existing exact decimal normalizer and reused it for USAspending, IRS 990-PF, and curated FARA. `serde_json` arbitrary precision preserves raw JSON number digits. Funding evidence stores decimal strings; the funder API accepts string and legacy numeric qualifiers while retaining its numeric response schema. Review test proves a cross-host redirect is classified using the final URL and does not bypass evidence policy.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-server funding_job::tests`; `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-ingest corporate::tests`; `DATABASE_URL=postgres://bender@127.0.0.1:58463/thesis_migration cargo test --locked --manifest-path backend/Cargo.toml -p thesis-api funder_route_returns_persisted_accepted_candidates_and_truthful_empty_state`; the same database URL with `-p thesis-api review::tests`; `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; strict Clippy for `thesis-ingest`, `thesis-api`, and `thesis-server`.
- Results: 9 funding adapter tests, 4 decimal normalization tests, the funder route SQLx test, and 4 review-route tests passed. Formatting and strict Clippy passed. A first review test call used `--exact` with a short name and matched zero tests; the corrected module-qualified filter passed. The mismatch is recorded in `papercuts.md`.
- Assumptions: public funding responses must remain numeric for existing clients; exact persistence is carried as decimal strings. Existing legacy numeric evidence remains readable.
- Risk tier: medium; source value representation in stored evidence changes, while API shape remains numeric. Provider-backed funding-job writes are not exercised here.
- Rollback: restore funding amount fields/parsers to `f64`, remove `serde_json` arbitrary precision and the shared decimal export, restore numeric-only funder decoding, and revert the associated tests/docs. The review assertion can be removed independently without changing route behavior.
- Status: exact parser output, string-qualifier API projection, and review redirect policy are tested. Live provider responses, production funding writes, Python deletion, and Rust public cutover remain blocked by broader migration gates.


## 2026-10-18 continuation: Rust primary-source normalization

- Goal: move remaining captured primary-source and article evidence parsers into `thesis-ingest` and exercise the existing Python consumers through PyO3.
- Files changed: `backend/crates/thesis-ingest/Cargo.toml`, `backend/Cargo.lock`, `backend/crates/thesis-ingest/src/lib.rs`, `backend/crates/thesis-ingest/src/article_records.rs`, `backend/crates/thesis-ingest/src/companies_house.rs`, `backend/crates/thesis-ingest/src/irs_990.rs`, `backend/crates/thesis-ingest/src/primary_source.rs`, `backend/rss_parser_rust/src/lib.rs`, `backend/app/services/rss_parser_rust_bindings.py`, `backend/app/services/primary_source_adapters.py`, `backend/app/services/ad_supply_transparency.py`, `backend/app/database.py`, `backend/tests/test_primary_source_adapters.py`, `backend/tests/test_entity_wiki_service.py`, the evidence/funding plan, migration architecture, test catalog, log, learnings, papercuts, and this trace.
- Implementation: Rust now normalizes GLEIF, Companies House, IRS 990 XML, USAspending, FCC, sellers.json, and JSON-LD article/correction records. PyO3 keeps the Python API entry points. Seller mapping reconstruction preserves first-seen key order and last-value wins for duplicate IDs. Article notice text preserves Python whitespace splitting and Unicode-safe 500-character truncation. Removed duplicate Python parser implementations; Python retains HTTP retrieval and SQL candidate writers. The date-range helper now returns an explicit tuple from the SQLAlchemy row so strict mypy accepts its annotation without changing its values.
- Commands: `cargo fmt --manifest-path backend/Cargo.toml --all`; `cargo check --offline --manifest-path backend/Cargo.toml -p thesis-ingest` to update the lock entry for the already-locked `quick-xml` crate; full `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-ingest` (65 passed); `cargo test --locked --manifest-path backend/Cargo.toml -p rss_parser_rust` (29 passed); strict Clippy for both crates; `backend/.venv/bin/maturin build --manifest-path backend/rss_parser_rust/Cargo.toml --release --locked`; ABI3 wheel extraction; Python pytest for `test_primary_source_adapters.py` and the two sellers service cases (11 passed); strict mypy and Ruff for the touched services and test files.
- Results: Rust parser unit tests and the PyO3 consumer tests passed. Formatting, strict Clippy, strict mypy, and Ruff passed. The Python tests reported one existing SQLAlchemy deprecation warning. A focused mypy run initially surfaced a `Row`/tuple return mismatch in `backend/app/database.py`; indexing the returned row preserves the tuple values and resolves the type mismatch.
- Assumptions: the previous Python parser inputs and outputs are the compatibility contract. The port does not move authenticated network requests, database candidate writers, or public HTTP routes.
- Risk tier: medium; no live source response was used. The unauthenticated Companies House probe returned HTTP 401 (`Empty Authorization header`); an authenticated API response remains unverified.
- Rollback: restore the Python parser implementations and their imports, remove the new Rust parser modules and PyO3 bindings, and remove the direct `quick-xml` dependency. Revert the SQLAlchemy row indexing separately if its type contract changes.
- Status: the pure parser slice is ported and covered through Rust unit tests and rebuilt PyO3 paths. Candidate persistence, live provider behavior, Python corpus release parity, reviewer approvals, representative database migration outcomes, and public Rust cutover remain open.

## 2026-10-18 continuation: shared SEC facts and parser boundaries

- Goal: preserve SEC company-fact fallback precedence in a shared Rust implementation and close malformed-XML/RSS-enclosure gaps exposed by capture tests.
- Files changed: `thesis-ingest/src/sec_facts.rs`, `thesis-ingest/src/irs_990.rs`, `thesis-ingest/src/feed/parser.rs`, `thesis-ingest/src/feed/parser_contract_tests.rs`, `thesis-ingest/src/lib.rs`, `rss_parser_rust/src/lib.rs`, Python Rust bindings and funding researcher, native organization research, plans 02/05, architecture, test catalog, log, known errors, learnings, and both migration traces.
- Tests added: three SEC selection cases; two XML boundary cases; five RSS projection contracts. The temporary native SEC regression failed before the fix and passed after it, then moved into the shared core.
- Commands and results: full `thesis-ingest` passed 70 tests before the five RSS additions; all 29 `rss_parser_rust` and 20 native entity-research tests passed; strict Clippy for ingestion/PyO3/server and Python strict mypy/Ruff passed. The rebuilt ABI3 wheel passed 112 funding/primary-source/wiki Python tests. A 2,000-case seeded SEC differential and seven-input malformed-XML smoke passed. All five RSS contract tests passed. Final rerun evidence is recorded below.
- Assumptions: SEC dates are string/null fields from the existing USD company-facts shape. No authenticated provider request, production database migration, or public HTTP cutover is included.
- Risk tier: medium; source selection and lead-image behavior change only where the captured contract showed a mismatch. Untyped media remains eligible.
- Rollback: restore the two old SEC selectors and their callers, remove shared exports; restore the former XML event loop and RSS first-media selection. Keep evidence traces for any rollback decision.
- Status: shared SEC selection is implemented and malformed XML/audio-enclosure regressions are fixed. Broader source/reporter capture, live-provider parity, independent review, real-data migration, and 24-hour soak remain open.

### Final consumer verification and reflection

- Rebuilt ABI3 wheel: `/tmp/rust-parser-smoke.Ut5sBA/wheel`, extracted without installation. The Python suites for funding researcher, primary-source adapters, entity wiki service, and reporter verifier passed 131 tests with one existing SQLAlchemy deprecation warning.
- Strict mypy checked all five touched Python source files; Ruff passed. The rebuilt PyO3 SEC differential matched all 2,000 seeded examples and rejected the seven malformed XML probes.
- Runtime smoke: a separate-process loopback RSS server fed the production `parse_feeds_parallel` binding. It returned two articles, preserved the source variant and dates, selected the JPEG enclosure, and did not project the audio enclosure as an image.
- Reflection: ordinary happy-path parser tests missed document-level XML state, an annual fallback outside the eligible set, and audio MIME selection. Keep those boundary cases in the owning Rust core and verify the rebuilt FFI consumer. No AGENTS or skill changes were needed; the runtime-before-patch rule already covers this workflow. The only additional user prerequisites remain the previously recorded real database and independent reviewer signoff.
- Final Rust gate: `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`; locked tests for `thesis-ingest`, `rss_parser_rust`, and `thesis-server` passed 286 cases with one ignored; strict Clippy for those crates and all targets passed. `git diff --check` passed.
- Final required self-test: `scripts/self-test` exited 1 after 174.25 seconds at `verification repo: failed`, before Cargo/OpenAPI checks, with no fresh measurement ID. This remains a repository-level blocker; the scoped checks do not establish full migration readiness.

## 2026-10-18 continuation: category, source scope and reference capture

- Goal: share category and Google News scope rules across native/PyO3 callers;
  capture remaining ingestion/reporter/funding references without changing public
  article payloads to satisfy obsolete assertions.
- Files changed: `thesis-search/src/category_filter.rs` and exports; native news,
  stream and blindspot handlers; `thesis-ingest/src/source_url_guard.rs`; native
  wiki indexer and its source-guard tests; PyO3 exports/catalog/source guard;
  Python filters/source guard/bindings; plans 02/05/06; new scoped test-triage
  table; architecture, test catalog, known errors, learnings and this trace.
- Tests added: category sentinel/preservation cases, stream control-whitespace
  regression, repeated-query/punctuation scope cases and native guard outcomes.
  Deleted the two obsolete tests in `backend/tests/test_article_contract.py`:
  source inspection and runtime output confirmed that public news serializers
  retain differing projections/aliases and semantic results are dictionaries.
  No serializer or response model was changed to satisfy those pins.
- Commands and results: locked full Rust workspace with scratch PostgreSQL,
  935 passed across 25 suites, 2 ignored; strict Clippy for search/ingest/API/
  PyO3/server and Rust formatting passed. Rebuilt ABI3 wheel extracted to
  `/tmp/rust-guard-smoke.4zScTq/unpacked`; strict mypy and Ruff passed for the
  three Python source files. Seeded production-wrapper probes matched 500
  categories and 500 site-query examples. Fourteen Python reference files
  passed 200 tests. The first ingestion run passed 57 and failed the two obsolete
  article-contract assertions; after retirement, all ten retained files passed
  57 tests with 8 deprecation warnings. Existing frontend browse-index and
  API-mapping suites passed 8 tests across 2 suites.
- Assumptions: query normalization preserves arbitrary non-sentinel categories;
  catalog vocabulary is not query validation. Site-host diagnostics are identity
  checks, not network-address authorization. Test capture is not native parity.
- Risk tier: medium; shared normalization changes native query/scope results at
  observed mismatches while preserving captured Python behavior.
- Rollback: restore the former category/scope callers and selectors, then remove
  shared exports and regressions. Restore retired tests only if their contracts
  become explicit product requirements; do not mutate public payloads to repin them.
- Status: scoped references are captured and the shared paths pass. Native CMS,
  OpenAlex/Wayback and bulk byline workflow replacement, broader test triage,
  representative data, reviewer approvals, full quality gate and soak remain open.
