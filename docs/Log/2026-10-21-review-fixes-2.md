# 2026-10-21: Launcher database URL, refresh persistence, model retry and ingestion flag

Fixed findings 4 to 7 from the Rust cutover code review.

`./runlocal.sh` no longer overrides a database URL configured in `backend/.env`.
`scripts/runlocal-postgres` starts the local cluster only when none of
`THESIS_RUST_DATABASE_URL`, `THESIS_DATABASE_URL` or `DATABASE_URL` is exported
or set in `backend/.env`. It prints a URL only for that local cluster. Otherwise
the server resolves the URL itself, with exported values taking precedence.
`THESIS_DATABASE_URL` in the shell is now honored as well.

The `rss_refresh` job joins a refresh a client already started instead of
recording it as skipped. It waits for that refresh, stores the result and
reports `joined_running_refresh`. A client refresh that runs between job runs
is still stored by the next run.

A failed embedding-model load is retried in the background. The first retry
comes after 30 s, and the wait doubles to at most 30 minutes. The unavailable
reason says when the next attempt is due. A transient download failure at boot
no longer disables semantic search until the server restarts.

`THESIS_RUST_INGESTION=0` now stops RSS refresh and every job that fetches
outside data: HEAD metadata, Wikidata, QID discovery, ownership walk, GLEIF,
EDGAR, nonprofit, funding and wiki index. Database-only and local-model jobs
still run.

Verification: new launcher tests for a URL in `backend/.env` and for an exported
`THESIS_DATABASE_URL`, and both fail against the old script. New tests cover
joining a running refresh and retrying a failed model load. Clippy with
`-D warnings` passes with and without `local-embeddings`. A 40 s run of the real
server with `THESIS_RUST_INGESTION=0` against a disposable database recorded only
byline backfill, clusters, embeddings and ratings. RSS, wiki index and HEAD
metadata, which start within 30 s, did not run. `scripts/self-test`: the same
results as the previous entry, with line limits and frontend dead code still
failing on the base commit.
