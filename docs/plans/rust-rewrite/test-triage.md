# Rust migration Python test triage

Status: historical capture inventory. All Python tests were retired with the Python implementation on 2026-10-20, under explicit owner authorization. This is not a claim that every Python assertion was ported.
Parent: `09-quality-testing-cutover.md`, section 3.
Capture does not establish native implementation or production-data parity.
Unlisted behavior remains retrievable from Git history and the private source backup. Native Rust and frontend tests are the active verification suites. Coverage gaps below remain engineering work, without retaining a parallel Python backend.

## Ingestion and cache references

Paths below are relative to `backend/tests/`. Port means retain the behavior in
Rust; summarize means retain the stated outcome without Python-specific wiring.
The ten retained files passed 57 tests through the rebuilt PyO3 extension.

| File | Disposition and behavior | Limits or remaining native coverage |
| --- | --- | --- |
| `test_rss_readiness.py` | Port publication-before-images, failed-source retention, full-budget late retry, no recursive retry, and post-publication merge. Summarize deadline as slowest success plus 1,000 ms, default 5,000, maximum 25,000. | Mocked task layout and synthetic 8,000-article timing are not production performance proof. |
| `test_rss_resource_limits.py` | Port failure cleanup and update-state release. Drop Python exception-chain classification at cutover. | Does not measure OS file descriptors or native retry/backoff. |
| `test_extraction_image_flow.py` | Port successful text/title extraction, fetch/challenge/paywall failures, image cache hits, missing-image handling, concurrency bounds, and proxy bytes/cache status. | Mocked Rust extraction is not a parser oracle. Internal extractor labels and cache sentinel strings are incidental; the length-header test does not assert that header. |
| `test_image_extraction.py` | Port candidate priority: media, thumbnails, enclosures, entry HTML, typed links; relative and protocol-relative URLs; src/data-srcset/srcset; deduplication; no-image result. | RSS projection tests cover enclosures, not every helper priority. |
| `test_country_mentions.py` | Port sorted unique country codes, aliases, ambiguity, longest matching, uppercase short codes, and alias reload. | Reload test adds an alias but does not assert that old aliases disappear. |
| `test_news_by_country.py` | Port stored-mention geography, internal self-coverage before origin fallback, source country, and geographic labels. | Fixed 720-hour fixture does not cover validation or paging. |
| `test_startup_cache_readiness.py` | Summarize startup warmup without arbitrary truncation. Drop mocked limit forwarding and empty-list wiring at cutover. | Full native cold-start population remains a separate gate. |
| `test_live_cache_index.py` | Port unlimited retention, explicit caps, and null IDs/false persistence for unpersisted articles. | Mocked cache contents do not establish runtime freshness. |
| `test_persistence_embedding.py` | Port stable article/vector association, unembedded or stale work, preserved completion across ID migration, and no queue work without a store. | Chroma ID spelling and captured SQL strings are obsolete under native revision/generation fencing; use native behavioral tests. |
| `test_backfill_article_author_links.py` | Port outlet-local identity, combined-name splitting, indexed name/URL pairing, agency/outlet exclusions, dry-run safety, existing-link reuse, and invalid-link pruning. | SQLite fixtures do not prove representative PostgreSQL migration outcomes. |
| `test_article_contract.py` | Dropped two obsolete implementation assertions in this continuation. They required identical serializer key sets without legacy aliases and a model object where the semantic service returns dictionaries. | No public serializer changed. `news.py` keeps browse/cache projections; `search.py::_semantic_result_payloads` returns dictionaries. Existing frontend browse/mapping tests cover absent full text and persistence identity. This scoped retirement is not approval for blanket Python-test deletion. |

## Shared category and source guard

- `test_category_normalization.py`: port empty/whitespace/All sentinels and
  preserve non-sentinel spelling. `thesis-search::category_filter` now owns the
  rule, including Python's U+001C through U+001F whitespace. Native news, stream,
  blindspot queries and the Python wrapper share it. The catalog lists business,
  entertainment, general, politics, and technology; normalization does not reject
  other category strings.
- `test_source_url_guard.py`: preserve diagnostic host comparison, aggregator
  scope, and missing/mismatched inputs. `thesis-ingest::source_url_guard` now owns
  Google News site-query extraction, including repeated `q` parameters and
  punctuation. Native indexing and catalog validation share it with Python.
  URL identity diagnostics do not replace `SafeHttpFetcher` SSRF protection.
- A rebuilt-extension smoke matched 500 category and 500 site-query cases against
  the captured Python rules. Those probes are verification, not permanent tests.

## Reporter and funding references

The 14-file category/source/funding/reporter run passed 200 tests. Reporter files:
`test_reporter_name_splitter.py`, `test_reporter_name_cleanup.py`,
`test_reporter_merge.py`, `test_reporter_agency_flag.py`,
`test_reporter_confidence_scorer.py`, `test_reporter_indexer.py`,
`test_reporter_career_timeline.py`, `test_reporter_byline_bridge.py`,
`test_reporter_author_page_scraper.py`, `test_reporter_retirement.py`, and
`test_reporter_composite_byline_split.py`.

Their behavior is captured in plan 06 sections 5.1 through 5.9: split and clean
names, exclude collectives, choose merge winners deterministically, retire/repoint
without collisions, retain confidence evidence, preserve outlet scope and local
bylines, parse author pages, construct cited timelines, and make bridge retries
stable. Keep the Python tests until native counterparts and representative-data
migration outcomes pass. Capture is not implementation completion.

`test_funding_researcher.py` remains a reference for plan 05 section 5.1: source
order, merge precedence, name matching, source-field parsing, SEC annual fact
selection, commercial/person exclusions, and missing-field prompts. Shared Rust
SEC selection is tested; the full legacy funding-research workflow is not thereby
replaced.

## Verification and exclusions

- Locked Rust workspace: 935 passed, 2 ignored across 25 suites.
- Rebuilt PyO3 category/source/funding/reporter references: 200 passed.
- Retained ingestion references: 57 passed, 8 deprecation warnings.
- Existing frontend `browse-index.test.tsx` and `api-mapping.property.test.ts`:
  8 passed across 2 suites after retiring the obsolete article-contract assertions.
- No live-provider, production-data, cold-start, full-job soak, or reviewer approval
  is established by these runs. Repository-wide self-test remains a separate gate.
