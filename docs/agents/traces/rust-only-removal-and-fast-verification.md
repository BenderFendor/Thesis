# Rust-only removal and verification timing

Goal: remove the Python backend and bridges, verify the native launcher, and
reduce repeated verification work without changing quality thresholds.

Owner decision, 2026-10-20: existing lint, complexity and maintainability debt
does not block Python removal. Logic tests should finish within 10 seconds;
the warm repository gate should target one minute. Network waits and compilation
are measured separately. PostgreSQL may be started directly. No subagents.

Status: Python removal and native launcher verification complete. The warm gate meets the one-minute target and still reports existing quality debt. Preserve unrelated dirty frontend/Rust work and all data.
Initial status: 184 modified, 154 untracked and 7 deleted paths.

Safety: inventoried 424 Python/bridge/config sources and copied their current
working versions to `~/.cache/thesis-python-removal-20261020/sources.tar` before
removal. This includes dirty sources; credentials and runtime data are excluded.
Fixtures, captures, SQLx migrations, local environments and databases stay intact.

Commands and evidence:

- Started the existing user-owned PostgreSQL cluster in
  `~/.cache/rust-completion-3da13dfy/pgdata`, loopback port 58463.
- PostgreSQL 18.6 responds as role `bender`; no privileged host service changed.
- Baseline workspace timing runs against this database with libtest timing.
  Log: `/tmp/thesis-before-rust-tests.log`.
- Earlier audit: model-enabled Rust check and 14 CLI tests/typecheck passed;
  OpenAPI drift affects SourceStats URL/null timestamp fields.

Implementation: removed the 424 inventoried source/config files, 12 obsolete Python workflows, the PyO3 workspace member and unused local Python dependency environments. Catalog backups and polling state were moved intact from the retired app tree to `runtime-data/retired-python-data/`. No committed capture was removed.
Independent corpus reviewer approval remains a release requirement and must
continue to fail closed in Rust. Existing quality debt remains reported.


## Implementation and verification

- Native `scoop evidence replay` replaces the Python module invocation. Rust
  release replay still validates independent review before database access.
- Rust-only launcher/container, AGENTS, README, active architecture/setup/testing
  pages and workflow commands are consistent. Preserved the existing 4,262-line
  change log intact in `docs/Log/through-2026-10-19.md`; `docs/Log.md` is now an
  index including the current dated entry.
- Regenerated Rust OpenAPI and frontend types. The SourceStats URL union and
  nullable timestamp are current; exporter comparison passes.
- Gate measurement overlaps checks. One Cargo queue runs format, strict Clippy,
  workspace tests, model-enabled build and OpenAPI validation with consistent
  embedding features. Removed duplicate schema/Cargo invocations, not checks.
- `scripts/self-test` forwards arguments directly to verify.sh. Reports expose
  each check's duration and failure output. No quality threshold was relaxed.
- The cycle checker uses locked Madge 8.0.0 rather than runtime npx downloads.
- Generated Cargo target output is excluded from source-file line accounting.
- Test PostgreSQL starts on a private Unix socket. Durability is relaxed only
  in the newly created throwaway cluster. Explicit DATABASE_URL is checked and
  used without reconfiguration. Startup, command failure propagation and cleanup
  are covered by a real-process regression.
- The unavailable jobs/image test closes its lazy pool before assertions. This
  preserves the failure path without waiting through real connection deadlines.
- Regression verifies quality measurement and a real command overlap; bounded
  worker and dirty-worktree detection regressions also pass.

### Timings

- Original API suite: 366 tests, 90.54 s. Original database suite: 88 tests,
  80.41 s. Baseline log `/tmp/thesis-before-rust-tests.log`; its final obsolete
  bridge doctest was interrupted by authorized source removal, so only completed
  native suites are used for these comparisons.
- After: API 3.82 s, database 5.62 s; 952 native tests passed, two ignored across
  24 suites, with no failures. Largest individual test 3.251 s. The run included
  29.50 s compilation, which is separate from test execution.
- First full gate: 83.791 s including cold model-enabled test/Clippy compilation.
- Warm full gate: 54.169 s, exit 1, tracked_unchanged=true.
  Machine-readable report: `/tmp/thesis-rust-only-warm-gate.json`.
  Measurement: `qh-measure:c97dc4c481c11b2af8bf2339`.
- Warm gate checks: Rust 37.518 s; frontend build 48.301 s; frontend tests 9.710 s;
  cycles 5.843 s; CLI tests 4.323 s; frontend typecheck 4.413 s; CLI typecheck
  4.187 s; custom lint tests 2.788 s; imports 0.275 s; duplication 0.651 s.
  These overlap and must not be added to infer wall time.
- Remaining gate findings: 30 over-limit source files, existing Knip dead-code
  findings, 117 CCCC violations, 45 Oxlint warnings, 152 MI violations. CRAP
  analyzer passed. Touched JavaScript lint/typechecking and runner tests passed.

### Native launcher and data

- `runlocal.sh all` built and started the model-enabled native server on 38124
  and Next.js on 33124 against new database `thesis_rust_only_20261020`.
- Frontend GET returned HTTP 200 and 84,498 bytes; backend live/readiness returned
  HTTP 200 and ready=true. WebSocket closed with code1000, reason launcher-smoke,
  wasClean=true. killall stopped both owned services; their ports closed.
- Backend-only launcher with ingestion enabled populated 7,634 articles across
  197 working sources from 261 configured sources in a 20.144 s probe window.
  Live internet time is separate from offline tests. Source warnings:62.
- Created a shelf, saved a real ingested article to the permanent queue, and read
  both back through HTTP. Evidence: `/tmp/thesis-native-write-read.json`.
- Job ledger records successful ingestion, embeddings, alias linking, publication
  entities, cluster snapshots, source ratings, QID discovery and wiki jobs.
  One funding run failed because Wikidata rate-limited it for49 seconds; this is
  a recorded live-provider limitation, not a passing funding-provider claim.
- Stopped the second launcher using its owned-process killall records. Existing
  PostgreSQL remains available on58463. No host service changed; existing
  application data was preserved and only scratch test databases were used.

### Final native evidence command

- `./scripts/scoop evidence replay --help` reached the Rust executable.
- The actual CLI development replay passed all20 cases and22 captures through
  production adapters, review, materialization, six measurements and the dossier
  API. Report: `/tmp/thesis-native-proof-development.json`;
  `aggregate_assertions_passed=true`, `all_expected_claims_materialized=true`,
  `release_eligible=false`. Its disposable database was removed.
- Default release mode exited2 and reported all20 missing independent reviewer
  approvals before database access. No approval was created or bypassed.

### Benchmarks and limits

- Both optimized Criterion benchmark executables ran successfully after29.70 s
  compilation. Fixture sizes were retained. Per-operation estimates: funding
  table20k pairs2.94 ms; Cramer's V645 ns; MinHash signature672 us;64-article pairs
  37.20 ms;64-article groups43.45 ms. These are observations, not speedup claims.
- Defaults changed from Criterion's multi-second windows to30 ms warm-up and
  300 ms measurement,10 samples. Actual collection ranged300–433 ms because
  Criterion extends the window to collect the minimum samples; this is a target,
  not a hard process deadline. Statistical analysis and compilation are separate.
- Independent review of20 corpus cases and authenticated optional providers
  remain release/feature verification work. Docker is unavailable, so the native
  container source was checked but no container build is claimed.
- Older migration checklists remain historical intent. Python tests were retired
  with the old application under explicit owner authorization, not counted as
  new native coverage. Broader browser journeys and every retired assertion have
  not been re-proved in this task.

Rollback: the private source archive preserves dirty Python/bridge work; Git
history preserves committed implementations. Never reset unrelated native/UI WIP.
