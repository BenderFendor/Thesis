# Thesis News Platform

Thesis is a local news research workstation with a Rust/Axum backend, a Next.js
frontend, SQLite, and native CPU embeddings. Remote LLM research is optional.
The Python backend and PyO3 bridges have been removed. Historical specifications
remain under `docs/plans/rust-rewrite/`; Python source lives in Git history.

## Run locally

Install a Rust toolchain and Node.js/npm. Install locked JavaScript
dependencies with `npm ci` and `npm --prefix frontend ci`. Check tools with
`./runlocal.sh setup`; this command installs nothing and changes no host services.

Start the application with no database configuration:

```bash
./runlocal.sh
```

The database is one SQLite file, `~/.local/share/scoop/thesis.sqlite` (or
`SCOOP_DATA_DIR/thesis.sqlite`). The server creates it on first use and reuses it
on later starts. If that file does not exist and an earlier PostgreSQL database is
in `SCOOP_DATA_DIR/postgres`, the launcher copies it into the SQLite file once
with `tools/pg-to-sqlite` (this needs the PostgreSQL tools); the PostgreSQL data
stays on disk. A `THESIS_RUST_DATABASE_URL`, `THESIS_DATABASE_URL` or
`DATABASE_URL`, exported or set in `backend/.env`, selects another SQLite file
path or `sqlite:` URL instead.

The launcher builds `thesis-server` with native embeddings, applies SQLx
migrations, and starts the backend on port 8000 and frontend on port 3000.
The first embedding-model use may download model files; a failed download is
retried. `THESIS_RUST_INGESTION=0` starts the server without RSS refresh or any
job that fetches outside data. The LittleSis import reads bundled files in
`backend/data/littlesis/` and downloads them only when ingestion is on. Use `backend`,
`frontend`, `release`, or `frontend-release` to run individual targets.
`RUST_PROFILE=release` selects the optimized backend. `THESIS_PROFILE=phone` runs one
background job at a time with fewer fetches and parser threads (the Android app's setting);
the default `desktop` profile lets every job run when it is due. `THESIS_JOB_SLOTS=N` caps
concurrent job runs under either profile. The server's `llm` Cargo feature (on by default)
enables the remote LLM features; a build without it never makes LLM calls. Export configuration
before launching to override settings. The native server also reads `backend/.env` for optional API keys.

`./runlocal.sh killall` stops only processes recorded by this launcher.
The backend needs no external services. The database, local embeddings and
vector search run inside the Rust process. Chroma diagnostics are legacy optional routes.
Docker Compose uses the same Rust server; container verification needs Docker.

## CLI and contracts

The CLI reads `backend/openapi.json`. Use `SCOOP_API_URL` or `--base-url` to
select the native backend.

```bash
./scripts/scoop api list
./scripts/scoop investigate organization "Warner Bros. Discovery" --refresh
./scripts/scoop investigate ownership CNN --max-depth 10
./scripts/scoop ws list
./scripts/scoop schema refresh
```

Evidence replay is native Rust. It validates captures before creating a private
in-memory SQLite database that exists only for the run.
`./scripts/scoop evidence replay` requires independent reviewer approval.
`--development-replay` exercises the pipeline without that approval and always
reports `release_eligible=false`. Neither mode replays into the supplied database.

## Verification

```bash
scripts/self-test
scripts/check-rust
npm run cli:test
```

The full gate retains strict quality thresholds. Existing quality debt does not
block port completion. Checks and quality measurement overlap; Cargo checks use
one queue to avoid build-lock contention. Database tests create temporary SQLite
files through `sqlx::test`; no database service is needed.

Targets: logic tests under 10 seconds, warm gate under one minute. Compilation,
model download and live network waits are recorded separately. Criterion defaults
to 30 ms warm-up and 300 ms measurement per benchmark; longer precision runs remain
available through Criterion command options. Timing targets do not hide failed checks.

## Layout and configuration

- `backend/crates/thesis-server`: native entry point, provider wiring and jobs.
- `backend/crates/thesis-api`: HTTP/SSE/WebSocket routes and OpenAPI.
- `backend/crates/thesis-db`: repositories and authoritative SQLx migrations.
- Other workspace crates: ingestion, search, evidence, reporters and runtime logic.
- `backend/data`: catalog and geography assets.
- `backend/tests`: preserved evidence captures and native regression inputs.
- `frontend`: Next.js application and client tests.

`backend/.env.example` lists native settings. `SCOOP_DATA_DIR` selects model/data
storage; `SCOOP_OPERATOR` names the loopback review operator. Missing optional
credentials return unavailable or blocked states. Never substitute invented data.

See [testing](docs/agent/testing.md), [repository map](docs/agent/repo-map.md),
and [native architecture](docs/architecture/rust-backend-migration.md).
Repository checks may still report quality debt and unverified provider paths.
Independent corpus review remains required for an evidence release.

The project uses the [MIT licence](LICENSE).
