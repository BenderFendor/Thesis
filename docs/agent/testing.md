# Testing and verification

Run `scripts/self-test` for the full gate. It reports check durations and failure
output. Thresholds remain unchanged; quality debt can fail the gate while the
Rust port is complete. Use `--json` for machine-readable check results.

Database tests need no service: `sqlx::test` gives each test a temporary SQLite
file with the migrations applied. `tools/sql-check.py` compiles every literal SQL
statement against the schema and flags PostgreSQL-only syntax and short
timestamps; tests must cover statements built with `format!` or `QueryBuilder`.

## Focused checks

```bash
scripts/check-rust
cargo test --offline --locked --manifest-path backend/Cargo.toml --workspace
tools/sql-check.py
npm run cli:test
npm run cli:typecheck
npm --prefix frontend test -- --maxWorkers=4
npm --prefix frontend run lint
npm --prefix frontend run build
node tools/export-openapi.mjs --check
```

`check-rust` runs formatting, the SQL check, strict Clippy (also on the server without its `llm` feature, as the Android app builds it), tests, the model-enabled native build,
and contract validation once. Cargo uses one queue rather than competing builds.
Four test threads bound concurrent test database creation; override
`RUST_TEST_THREADS` to measure another workload.

## Timing targets

Logic tests should finish within 10 seconds. The warm full gate targets one
minute. Cold builds, model downloads and network tests are reported separately.
Measure wall time before changing code; do not remove assertions to meet a budget.
Unavailable-dependency tests should fail deterministically rather than waiting
through production connection deadlines. Database integration tests use actual
SQLx migrations and isolated databases.

Criterion benchmarks in `thesis-search` use a 30 ms warm-up and 300 ms measurement
target with 10 samples. Criterion may extend collection to reach that minimum; the measured 64-article cases used 366–433 ms. Fixture construction stays outside the measured loop.
These short runs detect large regressions; use longer CLI windows for precise
comparisons. Compilation and aggregation are separate costs.

## Evidence and proof checks

`./scripts/scoop evidence replay --development-replay` requires `DATABASE_URL`
and database-creation permission. Release replay without that flag requires
independent review and fails closed. Preserve all committed captures and hashes.
Kani and Verus remain separate proof checks; do not include proof search or mutation
campaigns in the one-minute feedback target.

Tests call production logic. Module mocking is forbidden by the existing lint
policy; use explicit boundary inputs and real local services. Rust test modules
and frontend suites remain authoritative. Retired Python differentials are not
native coverage claims; see the migration test dispositions.
