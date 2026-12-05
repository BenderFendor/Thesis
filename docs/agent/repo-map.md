# Repository map

The backend is Rust-only. Python and PyO3 were removed on 2026-10-20; their
specifications and previous implementations remain in Git history.

- `backend/Cargo.toml`: workspace and shared lockfile.
- `backend/crates/thesis-server/src/main.rs`: startup, native model, jobs and listener.
- `backend/crates/thesis-api`: HTTP, SSE, WebSocket and OpenAPI contracts.
- `backend/crates/thesis-db`: SQLx repositories and authoritative migrations.
- `backend/crates/thesis-ingest`: parsers, fetchers and source normalization.
- `backend/crates/thesis-search`: search, ranking, clustering and benchmarks.
- Evidence, reporters, funding-bias, runtime and observe crates own their domains.
- `backend/data`: committed static assets.
- `backend/tests/evidence_corpus`: frozen captures, expectations and reviewer state.
- `frontend`: Next.js pages, components, contracts and tests.
- `runlocal.sh`: native backend/frontend launch and owned process cleanup.
- `scripts/scoop`: OpenAPI CLI and native evidence replay.
- `scripts/runlocal-database`: local SQLite path; one-time import of an earlier PostgreSQL database.
- `tools/sql-check.py`: compiles literal SQL against the SQLite schema.
- `tools/pg-to-sqlite`, `tools/pg-schema-to-sqlite.py`: PostgreSQL to SQLite data and schema converters.
- `scripts/check-rust`: one serialized Cargo verification queue.
- `scripts/self-test` and `verify.sh`: concurrent full-repository checks.

Active state: `docs/agents/traces/rust-only-removal-and-fast-verification.md`.
Older migration plans record intent; old parity counts and Python launch commands
are historical and must not be used as current setup instructions.
