# Plan 02: News ingestion, cache, persistence, extraction, GDELT, feed ordering

Parent: `00-master-plan.md`. Priority: high; every page needs articles. Depends on plan 01.

## 1. Intent

Pull articles from about 260 curated RSS sources and from GDELT, store them, show a fair and fresh
feed with category, country and source views, extract full text on demand for the reader and queue,
and keep the system polite to publishers. A reader should see new stories within minutes and never
see a feed dominated by one outlet.

## 2. State

Rust already implements the RSS refresh pipeline (parsing in `rss_parser_rust` and `thesis-ingest`,
scheduler in `thesis-server/src/ingest.rs`, cache in `thesis-api::news_cache`), the news routes,
country grouping, ranking, image proxy, jobs, and article extraction (`/article/extract`). These were
compared with FastAPI and match. This plan therefore records the rules (so the Python can be deleted)
and lists changes for correctness.
Google News wrapper URL decoding is implemented in the `rss_parser_rust` PyO3
module and exercised with an offline local HTTP server. The RSS validator also
runs through Rust: it checks catalog entry metadata and URLs, fetches/parses feeds,
and emits source-domain guard results. The production catalog schema is covered
offline; the BBC feed was smoke-tested live. The full live catalog sweep has not
been run.
Reporter/source verification also uses the Rust feed parser through PyO3 for feed-entry counts and
bounded RSS/Atom article/byline extraction. Python still fetches feeds and owns profile-evidence,
source-matching, and report logic; this is not a full reporter-service cutover.

Real-data defects found in this effort: the live GDELT export has 61 columns but the parser expects 58
(`POST /gdelt/sync` fails); the Python never noticed because its `fetch` caught every error and returned
an empty list.

## 3. Feed and cache rules

- Article identity is its normalized URL. An upsert keeps one row per URL (`ON CONFLICT` on URL), and
  within a batch duplicates by URL collapse to the first.
- The cache holds articles in memory for fast reads and is rebuilt from the database at startup (up to
  10,000 articles, `STARTUP_CACHE_ARTICLE_LIMIT`). Optional caps: `NEWS_CACHE_MAX_ARTICLES` and
  `NEWS_CACHE_MAX_PER_SOURCE` (0 means unbounded).
- Feed ordering is a fair round robin. Sort all articles by published time, newest first; group by
  source; trim each group to the per-source cap; order sources by the freshness of their newest
  article; then take one article per source per round until the cap is reached. This is a product rule
  worth keeping and testing: no source may take two slots in a round while another has articles left.
- A partial refresh (some sources timed out) must not delete articles from sources that did not
  finish. Articles of timed-out or failed sources are preserved and only replaced when a source
  completed successfully. The cache publishes after the main pass, then retries timed-out sources in
  a late pass and publishes again.

## 4. Polling rules

| Rule | Value |
| --- | --- |
| Default interval | 600 s; minimum 300 s; maximum 14,400 s |
| Error backoff | base interval times 2 raised to min(failures, 2), clamped |
| Not modified or empty (idle) | consecutive idle checks 5 or more: 1,800 s; 10 or more: 3,600 s; 20 or more: 14,400 s |
| High activity | 8 or more articles in 24 h, or newest article 2 h old or less: 300 s |
| Steady activity | 3 or more in 24 h, or newest 6 h old or less: base interval |
| Low activity | otherwise: twice the base interval, clamped |
| Per-source state | `poll_interval_seconds`, `next_check_at`, `adaptive_reason`, `consecutive_failures`, `consecutive_idle_checks`, `recent_publication_count_24h`, `freshest_article_age_hours`, `latest_article_published_at` |
| Fetch deadline (main pass) | slowest prior successful fetch plus 1,000 ms; default 5,000 ms, minimum 2,000, maximum 25,000 |
| Late retry | sources that timed out retry once after publication with the maximum deadline |
| Persistence of polling state | saved to disk (`feed_polling_state.json`) and restored at start; store it in the database instead |

Use conditional requests (ETag, Last-Modified). Respect the file descriptor limit by capping concurrent
fetches. A source that fails repeatedly shows an "unhealthy" flag on the source page (RSS health is a
ledger field in plan 07).

## 5. Persistence and embeddings

- Article row fields: title, url, source, source id, summary, image URL, published time, category,
  full content when known, author string, parsed authors (plan 06), tags, credibility label, mentioned
  countries, embedding-generated flag, `paywall_status` with its `paywall_source` (section 6), and
  the head metadata fetch state.
- Today nothing writes `articles.paywall_status` (the column default is `unknown`) and no catalog
  entry has a paywall field, so every paywall statistic is empty (audit F5). Section 6 fixes this.
- Persistence is a worker fed from the refresh result through a bounded queue. Each batch upserts
  articles, assigns ids, plans embedding work, and updates the embedding flag after embeddings are
  stored.
- Embedding queue: bounded (2,000), batch 64, at most 240 per minute. This protects the CPU on the
  target machine. Drift recovery: if the vector store has far fewer documents than the database (for
  example after a wipe of a temporary directory), the sync worker walks articles newest first and
  re-embeds only missing ids instead of resetting flags in bulk.
- Lesson: the vector data lived under `/tmp` by default. Store durable state in a data directory
  configured by `Config`, never in the temp directory (see plan 03).

## 6. Images and article head metadata

- Candidates from the feed entry, in this order of preference: `media:content`, thumbnails,
  enclosures, images inside the entry HTML, links with image types; dedupe; validate as http or https
  URLs; skip placeholder images (hide placeholders in the UI).
- Owner decision (2026-10-02): the Open Graph image lookup becomes the article head metadata job and
  runs for every new article, not only those missing an image. Limits stay the same: timeout 4 s, at
  most 5 concurrent per domain and 48 in total (`OG_IMAGE_TOTAL_CONCURRENCY`), read at most 100,000
  bytes, only HTML responses, every fetch through `safe_http`, results cached for 7 days (including
  "none" markers so failures are not retried every pass). Articles missing an image are fetched
  first. One fetch records:
  - `og:image` (as before);
  - JSON-LD `author` entries (Person or Organization with `name`, `url`, `sameAs`), `meta
    name="author"`, `link rel="author"`, `article:author` (consumed by plan 06);
  - `isAccessibleForFree` from paywalled-content markup, stored as observed paywall status;
  - JSON-LD `publisher` name and URL (an identity hint for plan 05, never an ownership claim).
- Paywall status precedence: observed on the article (markup from this job, or an access barrier
  from section 7 written back to the article), then the reviewed catalog field `paywall_model`
  (`hard`, `metered`, `freemium`, `free`), then `unknown`. `paywall_source` records which one
  decided it.
- A site that returns challenges or blocks for the head fetch is marked per source after repeated
  failures, and the job stops fetching it until the next weekly retry. The debug page shows the
  count.
- Structured error types for image failures are shown on the debug page (invalid URL, fetch timeout,
  not HTML, no candidates).
- The image proxy (`/image/proxy`) fetches and caches remote images with a disk cache; stats and clear
  routes exist.

## 7. Full-text extraction (reader, queue)

- Fetch with a 12 s timeout and a desktop browser user agent. Detect access barriers before trusting the
  text. Challenge phrases include "please enable js and disable any ad blocker", "security
  verification", "verify you are human", "attention required", "captcha", "cf-challenge". Paywall
  phrases include "subscribe to continue", "subscription required", "sign in to continue reading",
  "subscribe for full access", "log in to continue reading". Status codes 401, 402, 403 and 429 count
  as blocked. A blocked or paywalled result is reported as such, never as an article. A paywall
  result is also written back to the article's `paywall_status` (source `extraction`).
- Special case: RebelMouse sites expose a bootstrap payload with the article text, authors, title, top
  image and publish date; use it when present.
- Word count from the text; read time is word count divided by 230 words per minute, rounded up.
- Never fetch private or non-routable addresses (`safe_http` already blocks local and private targets;
  keep that for every outbound fetch).

## 8. Country tagging

Mentioned countries come from alias matching against `countries.json` (about 60 entries with
coordinates) and `country_aliases.json`, using an Aho-Corasick style multi-pattern matcher that retains
every matching country code per pattern (implemented in `thesis-search`). The source country comes
from the catalog. The globe view uses article counts per country; the country page shows local and
global views.

## 9. GDELT

Intent: attach external-media context to topic clusters ("external count" adds 5 percent per event to
trending scores) and provide a stream of current events for the research agent.

Python behaviour: read `https://data.gdeltproject.org/gdeltv2/lastupdate.txt`, take the latest export
file URLs ending `.export.CSV.zip` (two of the last three), parse up to 250 events, match events to
articles, and store them. Event fields kept: `gdelt_id`, `url`, `title`, `source` domain (without `www.`),
`published_at` (from the 8 digit SQLDATE), `event_code`, `event_root_code`, `actor1_name`,
`actor1_country`, `actor2_name`, `actor2_country`, `tone` (AvgTone), `goldstein_scale`, and the raw row.
Matching: exact URL match to an article, else embedding similarity at least 0.75 (cosine) on the event
text.

Defects to fix, not copy:

1. The parser must follow the official GDELT 2.0 Event record layout (61 tab-separated columns). Build
   it from the official codebook with named columns and test against a captured real export file
   stored in fixtures. Reject rows with a clear counter instead of failing the whole file.
2. The Python stored the document identifier (a URL) as the title, then ran the embedding match on
   that URL string, which is meaningless. Titles come from the matched article, or from the GDELT
   mentions or GKG data if title text is needed.
3. The similarity score was always stored as 0.0. Store the real value.
4. Errors were swallowed and returned as empty results. Return typed errors and record them in the
   job ledger.
5. `/gdelt/stats` returned 500 on empty data in Python (naive versus aware datetime in its window
   filter). Use UTC-aware time throughout.

CAMEO root codes used by material-interest context: 1 to 6 cooperation, 7 to 13 conflict, 14 to 20
economic (plan 05 decides whether this feature continues).

DOC and Context APIs (research tools, plan 04): GDELT DOC 2.0 and Context 2.0 with a default time
span; keep a small query service with a polite rate limit and caching.

## 10. Story lineage and corrections (used by cluster pages)

From topic clusters, build a durable graph: article edges (original, syndicated or variant, with
wire sources `ap`, `associated press`, `reuters`, `afp`, `agence france-presse` treated as wires),
extracted claim candidates (sentences with numbers, quotes, or reporting verbs, normalized and
hashed), claim edges (supports, conflicts when numeric evidence conflicts), and matched corrections.
Present origin, downstream variants, claim candidates and correction matches with links. Present
insufficient evidence explicitly.

## 11. Milestones

1. Fix GDELT parsing against a real export; typed errors; ledger entries.
2. Move polling state to the database; add the supervisor job (plan 01).
3. Fair feed ordering test (property test: no source gets a second slot before others get one).
4. Durable data directory for embeddings and caches; remove temp directory defaults.
5. Article observation hook for bylines (plan 06).
6. Article head metadata job (section 6): structured authors, observed paywall status, extraction
   write-back, and the reviewed catalog `paywall_model` field. Report the share of articles with a
   known paywall status and with a structured author before and after.
7. Idiomatic cleanup of `thesis-api::news_cache` and `ingest.rs` (typed article struct end to end).

## 12. Capture checklist

- [x] Polling, deadline and cache rules (sections 3 to 5).
- [x] Image, extraction, and GDELT behaviours and defects (6, 7, 9).
- [x] RSS projection tests cover RFC 822 publication dates, Atom published/updated precedence,
      image and audio/video enclosures, and unchanged "Name - Section" source names. The parser
      keeps all valid feed entries rather than imposing a per-feed article cap; a 137-entry fixture
      pins that behavior. Tests: `thesis-ingest/src/feed/parser_contract_tests.rs`.
- [x] Category rules are shared in `thesis-search::category_filter`: trim Python-compatible
      whitespace, treat empty/All as no filter, preserve other values. Native news, stream,
      blindspots and Python call the same function. Catalog categories: business, entertainment,
      general, politics, technology. See `test-triage.md`; query normalization does not enforce
      that catalog vocabulary.
- [x] `google_news_decoder` now runs through Rust; its offline RPC test is in `rss_parser_rust::google_news`.
- [x] `cloudflare_fetcher`: dropped (decision 2). Port only the barrier markers and statuses to
      the extraction barrier detection in section 7.
- [x] `source_url_guard` host diagnostics are captured in `test-triage.md`. Native indexing,
      catalog validation and Python share Google News site-query extraction in `thesis-ingest`,
      including repeated `q` parameters, punctuation, and UTF-8 prefixes. This identity guard
      does not replace the native DNS-pinned HTTP transport's SSRF checks.
- [x] `rss_sources.json` is in `backend/data`, and the Rust validator checks each entry's object shape,
      URL string/list, required category/country/funding/ownership/reporting fields, and optional
      `site_url`, `bias_rating`, `wikidata_qid`, and boolean `consolidate`. The production catalog
      schema is covered offline. These optional fields remain optional because existing catalog rows
      omit them. Feed parsing and source-domain guard checks run in Rust; a live full-catalog sweep
      remains unverified. Adding `paywall_model` and writing reviewed QIDs from the plan 05 discovery
      job remain pending. `funding_type` and `ownership_label` become fallback assessments (plan 05
      4.4 and 4.8).
- [x] The eleven listed Python ingestion/cache files are reviewed in `test-triage.md`:
      readiness, resource cleanup, extraction/images, country mentions/querying, startup/live
      cache, persistence/embedding, author backfill, and the retired article-contract assertions.
      The ten retained files passed 57 tests. This is behavior capture, not native completion:
      full image-candidate priority, cold start, populated-data migrations and worker health still need proof.

## 13. Decisions (resolved 2026-10-02, owner delegated to best judgement)

1. Keep GDELT with the fixed 61-column parser, typed errors and honest empty states. Reason: it is
   free, feeds the trending bonus, the research tools, and the `country_context` disclosure signal
   (plan 05 4.5).
2. Drop the Cloudflare fallback fetcher. `cloudflare_fetcher.py` retries blocked pages through
   `cloudscraper`, which solves anti-bot challenges. Keep only the barrier detection (marker list,
   statuses 403, 429, 503) so a blocked page is reported as `blocked`. Reason: bypassing a
   publisher's bot check conflicts with the politeness rules in section 4 and the product rule that a
   blocked result is reported as blocked.
3. Retention: keep every article row in Postgres (no deletion; 156,000 rows is small). Keep the
   startup cache at 10,000 articles and the cache caps at 0 (unbounded) by default. Revisit when the
   table passes 1,000,000 rows or startup takes longer than 10 seconds.
