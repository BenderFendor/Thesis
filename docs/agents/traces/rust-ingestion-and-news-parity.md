# Rust ingestion and news parity

Goal: Rust owns the RSS refresh and the news read routes match FastAPI on the
same database. Branch `rust/cutover`.

Done:
- `thesis-ingest::refresh` (7 tests), `thesis-server::ingest` (4 tests), scheduler, `/ws`.
- News payload parity (`/news/page|recent|index|sources|categories`, by-country).
- Workspace Clippy clean; 650 tests pass; probe: 37 identical, 19 same shape.

Evidence: probe run against database `cutover` (port 55432), FastAPI on 8122, Rust on 8121.

Failed approaches: none kept. Parsing raw JSON catalog entries in the server gave
`country: US` where FastAPI reports `""`; the typed `configured_catalog()` matches.

Remaining: article persistence with id assignment and embedding queue (cache
articles have `id: null`), debug providers, blind spots, `/api/wiki/organizations`,
catalog loader dedupe, `/gdelt/stats` (Python 500, Rust 200).

Next step: port `persistence.py` (`_build_article_values`, upsert on `url`,
`_assign_persisted_ids`) into `thesis-db` + `thesis-server::ingest`.
