# Native Rust backend

The Python backend and PyO3 bridges were removed on 2026-10-20. The previous
migration map remains available in Git history. The owner approved removal
without waiting for existing repository quality debt to reach zero.

## Runtime

`thesis-server` loads configuration, connects to PostgreSQL, applies SQLx
migrations, loads persisted articles, supervises jobs, starts the native embedding
model, wires providers and serves the Axum router. It owns HTTP, SSE and WebSocket
connections and bounds shutdown. `runlocal.sh` builds this binary with the
`local-embeddings` feature and owns the launched process groups.

`thesis-api` owns contracts and handlers; `thesis-db` owns repositories and SQLx
migrations. Ingestion, search, evidence, reporters, funding-bias, runtime and
observability logic lives in their workspace crates. Static assets live in
`backend/data`. No Python process, bridge, Chroma server or embedding sidecar is
required for the native application. Legacy Chroma debug endpoints may report
unavailable; they are not the native search backend.

## Verification and remaining limits

`verify.sh` uses a private test PostgreSQL cluster when `DATABASE_URL` is unset.
Checks run alongside quality measurement. Cargo formatting, strict Clippy,
workspace tests, model-enabled build and OpenAPI comparison share one queue.
Quality thresholds remain unchanged; a failing quality gate is reported separately
from port completion. See `docs/agent/testing.md` for timing targets and commands.

The frozen 20-case evidence corpus and fixtures are preserved. Native replay
uses production adapters, acceptance, materialization and API projections.
Development replay always reports `release_eligible=false`; release replay
requires independent approval. Removing Python does not waive that requirement.

Historical migration plans preserve feature intent and coverage gaps. Python
tests were retired with their implementation, not counted as new Rust coverage.
Live providers, representative data and client workflows still require evidence;
source registration alone does not establish a working feature.

Current evidence: `docs/agents/traces/rust-only-removal-and-fast-verification.md`.
