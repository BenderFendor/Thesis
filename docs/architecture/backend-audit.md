# Backend audit: Python versus Rust

Date: 2026-10-01. Purpose: decide what the Rust backend keeps, rewrites, or drops before the
Python backend is removed. Nothing in this document deletes code.

## How this was measured

- Operation status comes from `docs/agents/rust-openapi-operation-inventory.json`, the Rust
  OpenAPI document (`thesis-server --openapi`), and a live probe of the Rust server against a
  database that FastAPI had backfilled (878 evidence entities, 8,751 articles, 27 accepted
  relationships, 17 reporters).
- "Proven" means a same-request comparison with FastAPI on that database matched. Under the
  proposed Rust-only direction this is a floor, not a requirement.
- GET routes were probed directly. POST and DELETE routes were not probed; their status comes from
  the migration notes and handler code.
- The Python module table uses a filename heuristic (does the module name appear in Rust source).
  It undercounts ports that were renamed. Areas are classified by hand below.

## Summary

| Bucket | Operations | Meaning |
| --- | ---: | --- |
| A. Proven | 118 | Compared with FastAPI and matching |
| B. Mounted, unproven | 43 | Real handler exists; no comparison, or contract differs |
| C. No runtime provider (503) | 15 | Route exists, no backing runtime |
| C2. Implemented, never run against real services | about 12 POST and stream routes | Provider code exists; needs keys and live validation |
| D. Absent | 2 | Not in the Rust router |

Python: 176 modules, about 63,000 lines in `backend/app`. About 88 modules (30,900 lines) have no Rust
reference by name; several of those are renamed ports (see the area table).

## A. Proven (118)

Batches B01 core catalog, B02 cached news, B03 and B05 news and sources, B06 queue, bookmarks,
liked, highlights, B08 to B11 library, jobs, image proxy, similarity, trending, comparison, search
aggregates, B12 verification status and domains, B13 GDELT recent and per-article, B14 wiki
organizations and reporter articles, B15 Atlas search, connections, entity detail and ingestion
status, B16 evidence policies, claims, relationships, interest, proof download and claim
materialization. See the inventory for the full list.

## B. Mounted but unproven (43)

Real handlers exist. They differ from the contract (parameter defaults, response `required`
lists) or have not been compared.

- Atlas: graph, stats, index, funding bias, media measurements, export. Index references a schema
  (`AtlasIndexSort`) that Rust never declares.
- Wiki: sources, source detail, source reporters, reporters list, reporter dossier, index status.
- Debug: startup, system status, chroma articles, database articles, cache delta, storage drift,
  frontend logs (GET and POST), log files (GET, DELETE, one file), LLM call logs, set log level,
  parser tests, image backfill, mentioned-country backfill, source debug data.
- Other: `GET /gdelt/stats` (FastAPI returns 500 on it), `GET /blindspots/viewer`,
  `GET /api/search/semantic`.

## C. Not backed by a runtime provider

Rust answers 503 because no provider is wired:

- Debug runtime introspection: streams, pipeline metrics, jobs, update subscribers, report, events,
  slow operations, performance, errors, log level read. These need the process-level runtime
  (job registry, request and stream event log) that Python keeps in `debug_logger.py`.
- Blindspots (source, topics, report, dashboard, update stats): need Chroma results.

## C2. Implemented, never run against real services

About 22,800 lines of provider code exist under `thesis-server/src/providers` and are wired in
`wiring.rs`: news research, verification, entity research (organization, reporter, source, material
context), GDELT sync, source catalog, wiki indexer and enrichment, article analysis, queue digest,
and OpenAI-compatible and Gemini chat clients. Probing the POST routes without API keys showed:

| Route | Result without keys | Verdict |
| --- | --- | --- |
| `POST /api/inline/define` | 200 with `error: "OpenRouter API key not configured"` | Wired; needs a key |
| `POST /api/article/analyze` | 200, fetched and parsed a live page | Works |
| `POST /api/verification/verify` | 422 for a missing `query` field | Wired; needs a key to test further |
| `POST /api/news/research` | bare 500 | Defect: configuration failure is not reported |
| `POST /gdelt/sync` | 500, "GDELT row 1 has 61 fields; expected 58" | Defect: parser expects an older export layout |

No route in this group was ever exercised end to end with a real provider, so none is proven.

## D. Absent (2)

`POST /api/wiki/index/{source_name}` and `POST /api/wiki/index/reporters` (wiki indexing triggers).

## Python areas and their Rust status

| Area | Python | Rust status |
| --- | --- | --- |
| Evidence policy, ownership math, interest | `evidence_policy`, `ownership_math`, `material_interest` | Ported (`thesis-evidence`, `thesis-db`) |
| Atlas graph, entity, projection, export | `atlas_*` | Ported (`thesis-api::wiki_atlas`); contract differences remain |
| RSS and GDELT parsing, topics, ranking, comparison | `rss_*`, `gdelt_*` (parsing), `article_comparison`, `feed_rank` | Ported (`thesis-ingest`, `thesis-search`) |
| Cache, queue, library, trending, similarity | `cache`, `reading_queue`, `highlights`, `story_lineage` | Ported |
| Debug logging and metrics | `debug_logger`, `metrics`, `resource_monitor` | Partly (`thesis-observe`); introspection routes stubbed |
| Evidence ingestion adapters | `evidence_ingest`, `primary_source_adapters`, `source_document_collector`, `mbfc`, `littlesis`, `ad_supply_transparency` | Not ported (about 4,600 lines); Rust has only the GDELT and RSS ingestors |
| Research and verification agents | `verification_agent`, `verification_sandbox`, `source_research`, `funding_researcher`, `news_research*` | Ported as provider code (about 6,000 lines); never run against a real model |
| Reporter and entity enrichment | `reporter_*`, `entity_wiki_service`, `wiki_indexer` | Mostly not ported; byline and ownership timeline exist |
| Chroma topics, blindspots, hybrid search, BM25 | `chroma_topics`, `blindspot_viewer`, `hybrid_search`, `chroma_sync` | Not ported (about 3,800 lines) |
| Embeddings | `embedding_service` | Python sidecar by design |
| Scheduler, workers, startup, shutdown | `scheduler`, `main` | RSS ingestion scheduler exists; leader election and other workers do not |
| Operator scripts | `app/scripts/*` | One-off tools; not part of the runtime |

Largest unported modules: `entity_wiki_service` (2,002 lines), `funding_researcher` (1,736),
`blindspot_viewer` (1,564), `evidence_ingest` (1,488), `primary_source_adapters` (1,395),
`chroma_topics` (1,393), `reporter_public_records` (1,009).

## Defects found while auditing

These were invisible until Rust code ran against real data. Each is fixed, with a regression test.

- Integer key columns (`INT4`) decoded as `i64` caused 500s on trending, reporters, organizations.
- The reporter dossier returned 500 once a reporter had byline data: the ownership query used a
  `GROUP BY` that PostgreSQL rejects. The loader returned early when empty, so tests never ran it.
- The three debug log routes carried different `operationId`s than the contract.
- `POST /gdelt/sync` fails on the live GDELT export (61 columns, parser expects 58).
- `POST /api/news/research` returns a bare 500 when no provider key is configured.
- Several handlers returned a bare 500 with no log line. The reporter dossier now logs its causes.

The pattern: registered but unexercised Rust code hides bugs. A feature should count as done only
after it runs against real data and its error paths log.

## Capture before deleting Python

These carry knowledge that is not in the Rust code. Extract each into a spec, a Rust constant, or a
test fixture first.

- LLM prompts and agent loops: `verification_agent.py`, `funding_researcher.py`,
  `source_research.py`, `news_research_agent.py`, `entity_wiki_service.py`, `inline_definition.py`.
- Scoring weights and thresholds: `reporter_confidence_scorer.py`, `source_analysis_scorer.py`,
  `blind_spots.py`, `credibility` rules, comparison and ranking constants.
- Data: `app/data/rss_sources.json`, `country_aliases.json`, taxonomy and domain lists.
- Behavior that only Python tests assert: triage `backend/tests` and port or drop each file on purpose.

## Decisions needed

1. Keep, rewrite, or drop each bucket C and D feature. In particular: LLM research, verification and
   inline definitions; blindspots; evidence ingestion adapters; wiki indexing triggers; debug
   introspection.
2. Which LLM provider and model policy the Rust agents use (the Python code targets OpenRouter,
   OpenCode, and llama.cpp).
3. Whether the embedding sidecar stays Python or moves to a Rust embedding crate.
4. Definition of done: proposal is that the frontend and `scoop` CLI suites pass against Rust, the
   OpenAPI document remains the frontend contract, and a soak run replaces parity.
5. Branch name for the Rust-only branch (proposed `rust-only`, cut from `main`).
