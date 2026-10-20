# Plan 07: Media wiki, source profiles, observed ledger, credibility

Parent: `00-master-plan.md`. Priority: medium. Depends on plans 05 (ownership and funding evidence)
and 06 (reporters).

## 1. Intent

The "Media Accountability Wiki" gives every outlet a page: who it is, who owns and funds it, how third
parties rate it, what it publishes about its own policies, and what Scoop observes about it from its
own corpus (paywalls, original reporting, wire dependency, corrections, feed health). Pages list
reporters and organizations. The flagship plan sets the rule: show observed facts and clear unknowns,
and do not collapse them into one invented trust score.

## 2. State

Rust serves source cards, source detail, source reporters, reporter list and dossier, organization list,
index status, and the Atlas pages. Wiki indexing (`providers/wiki/indexer.rs`, 1,673 lines),
enrichment and scorer exist but were never run end to end. The index trigger routes
(`POST /api/wiki/index/{source}` and `/index/reporters`) are absent in the Rust router. The scratch
database showed `source_metadata` empty, 78 organizations all with a catalog funding type and none
researched, and 146 `wiki_index_status` rows.

## 3. What the Python computed (specification, with verdicts)

### 3.1 Source index (wiki indexer)

- Seeds wiki data for every catalog source (first config per base name), researches organization data,
  scores source-analysis axes, and tracks `wiki_index_status` (entity type, name, status
  `indexing|complete|failed`, last indexed, next index at). Stale after 7 days; failures retry after 6
  hours; 2 seconds between sources; background refresh every 86,400 s.
- An organization row is upserted with fields: funding type, funding sources, EIN, annual revenue, media
  bias rating, factual reporting, Wikipedia URL, research sources, research confidence, parent
  organization (resolved to an id so the graph has edges).
- Verdict: the organization table is legacy. Ownership and funding come from the evidence spine (plan
  05). Keep a thin organization read model derived from evidence and the curated table.

### 3.2 Source analysis axes (five-axis rubric)

Axes: `funding`, `source_network`, `political_bias`, `credibility`, `framing_omission`. Scores 1 to 5,
where 1 is low structural risk and 5 is high. Confidence low, medium or high. Each axis carries prose,
citations, empirical basis, and `scored_by` (`data` or `llm`). When there is no data an axis defaults to
3 with "Insufficient data to score this axis ... rather than guessing."

Deterministic axes:

- `funding` scores transparency and concentration, not the funding model. Base from disclosed
  transparency: transparent 2, partial 3, opaque 4, unknown 3; if transparency is missing use the
  funding type: state-funded or state 4; public or public broadcaster 3; commercial or corporate 3 with
  disclosed advertisers, 4 without; non-profit, nonprofit, independent 2 with disclosed donors, 3
  without; anything else 3. Risks added: exactly one parent or owner "single concentrated owner"; three
  or more "complex multi-owner structure"; both parents and owners "vertical integration detected";
  five or more advertisers "high advertiser diversity"; one or two "heavy reliance on few advertisers".
  Confidence high when transparency is transparent or partial, medium when only a funding type is
  known, else low.
- `credibility`: from a stored credibility score `v`: at least 0.9 gives 1, at least 0.8 gives 2, at
  least 0.65 gives 3, at least 0.5 gives 4, else 5; otherwise from the factual-reporting label (very-high
  1, high 2, mixed 3, low 4, very-low 5, confidence medium); otherwise 3 with low confidence.

LLM axes (`source_network`, `political_bias`, `framing_omission`): prompt in `assets/prompts.md`.

Verdicts: replace the `funding` axis (revised 2026-10-02, audit `10-feature-gap-audit.md` 4.3). It
scores risk from the funding type, which is a catalog label. Rate funding disclosure instead, on the
Transparify scale, which rates only what an organization publishes about its income:

| Stars | Criterion |
| ---: | --- |
| 5 | all donors or funders listed with amounts for, and sources of, particular projects |
| 4 | all donors above USD 5,000 listed in 4 or more brackets; anonymous donors at most 15 percent |
| 3 | all or most donors listed in 2 or 3 broad brackets |
| 2 | all or many donors listed with little or no financial information |
| 1 | some donors listed |
| 0 | no relevant information, or the latest information is 3 or more years old |

Inputs: the outlet's own funding or supporters page found by the policy page fetcher (3.5), its 990
when it is a nonprofit, and its annual report when the reviewer attaches one (plan 05 4.7). A
for-profit outlet whose owner is listed and files annual accounts is rated on what those accounts
disclose. Store the stars, the inputs with URLs, and the rating date; show "not rated" when no input
was fetched. Present owner counts and the revenue mix (plan 05 4.4) as facts next to the rating, with
no risk wording such as "single concentrated owner". The LLM
axes asked the model to use its own knowledge, which the product rules forbid. In the rewrite the model
scores only from supplied corpus statistics (source diversity in articles, quoted source types, tone
and framing statistics) and returns citations to the articles used. Without a model, the axes show
"not scored".

### 3.3 Six-dimension credibility profile (verification weighting)

Dimensions: funding transparency, source network diversity, political orientation disclosure,
correction record, methodology transparency, cross-verification alignment. Each has a 0 to 100 score,
confidence, signals available and missing, provenance, and status (`data_available`, `partial_data`,
`insufficient_data`). MBFC data enters at weight 0.15 with provenance `mbfc_dataset_v1`.

Formulas in the Python (for the record): funding transparency is a weighted mean of five funding
signals; network diversity uses GDELT counts (distinct actors over 50, distinct actor countries over
20, event volume over 1,000, weights 0.40, 0.35, 0.25); political orientation gives fixed points for
having a bias label (70) or an MBFC rating (60) at weight 0.40 each; correction record weighs analysis
score 0.55 and a published corrections policy 0.45 (85 points); methodology transparency weighs analysis
0.45 and policy signals 0.55 (35 plus 12.5 per signal); cross-verification is 100 minus 15 times the
absolute deviation of a source's average GDELT tone from the global mean in standard deviations.

Verdict: drop the composite and these formulas. They reward having metadata (a bias label adds 70
points regardless of what it says) and treat a source's tone deviating from the global average as lower
credibility, which is not evidence of anything. Keep the idea of provenance and signal counts. For the
verification feature (plan 04) a simple documented weight per source tier is enough: for example
established wire and public broadcasters, curated catalog sources with high factual rating, other
catalog sources, unknown. State the table in configuration and show it.

### 3.4 Observed ledger (keep; this is the good part)

Per source, counted from the corpus: articles, paywalled, free, unknown paywall (locked statuses:
`hard_paywall`, `paywalled`, `metered`, `subscription_required`; free: `free`, `open`, `available`),
articles with a named author, paywall rate, lineage counts (corrections, originals, downstream edges,
wire edges), whether the catalog flags the source as paywalled, and policy signal count. Show each with
its denominator and the corpus window. Add feed health (last success, failures in the last 7 days,
adaptive poll interval) from plan 02.

Paywall and author counts read the observed article fields from plan 02 section 6. The paywall rate
uses articles with a known status as its denominator and shows the known share next to it. Add the
share of articles with a structured author and with an author profile URL (plan 06).

### 3.5 Policy transparency from official pages

Fetch a small set of official pages and record which exist and what they say, with the URL as
evidence. Candidate paths: about (`/about`, `/about-us`), masthead (`/masthead`, `/staff`, `/team`,
`/authors`), editorial standards (`/editorial`, `/editorial-policy`, `/editorial-guidelines`,
`/standards`, `/ethics`, `/principles`), corrections (`/corrections`, `/corrections-policy`,
`/corrections-and-clarifications`, `/clarifications`), ownership (`/ownership`, `/company`,
`/about/ownership`). Signal ids and example patterns: `editorial_independence`, `ethics_standards`,
`corrections_process`, `ownership_disclosure`, `funding_disclosure`, `staff_or_bylines`,
`anonymous_sources_policy`, `ai_or_synthetic_media_policy`, `conflicts_policy`.

Verdict: the Python matched loose words anywhere in a page ("updated" counted as a corrections
process, "standards" and "contact" as signals), so false positives were common. New rule: a signal is
recorded only when it appears on a page whose URL or title matches the signal's topic, or under a
matching heading, and the evidence is the page URL with a short excerpt. Present as "page found" or
"mentioned", not as "has a policy".

### 3.6 Ads.txt and sellers.json transparency

From `ads.txt` (publisher domain root): count DIRECT and RESELLER seller entries, list seller account
domains, flag parse issues; from `sellers.json` of listed sellers: whether sellers are named and
whether they align with the publisher's entries. Candidate evidence only (plan 05). Show as an
"advertising supply chain" section with the capture time.

### 3.7 Source profile and claims

A source profile merges: catalog record (site URL, category, country, funding type, bias rating,
factual reporting, ownership label), evidence (plan 05), official pages (3.5), the observed ledger
(3.4), and optional LLM-written notes (only from supplied documents, with citations). Claims sync
(`source-claims/v1`): identity claims (domain, legal entity name), organization claims (funding type,
parent, legal), catalog rating claims (marked `third_party_opinion`), and behaviour claims computed from
the corpus (`top_topics_30d`, article counts). Each claim has a kind (`factual`, `computed`,
`third_party_opinion`), confidence, validity period, evidence, and a current flag. In the rewrite these
become evidence claims with the right class (plan 05) rather than a separate claim table.

### 3.8 Source research pipeline (LLM)

Planner generates 6 to 8 search queries; searches run; an extractor pulls structured fields from
documents (`funding`, `ownership`, `political_bias`, `factual_reporting`, `editorial_stance`,
`corrections_history`, `major_controversies`, `reach_traffic`, `affiliations`, `founded`, `headquarters`,
`official_website`, `nonprofit_filings`); a synthesizer writes grounded notes. Cached 168 hours
(cache schema version 4). Verdict: keep only as an optional, clearly labelled assistant that proposes
candidate claims with source URLs for review. Never write its output as accepted fact.

## 4. Target design

- Crate placement: source ledger and profile assembly in a new module `thesis-wiki` only if it has
  two users; otherwise inside `thesis-api` services calling repositories. Avoid a new crate until needed.
- Read models are typed structs: `SourceCard`, `SourceProfile`, `LedgerSummary`, `PolicySignal`,
  `AxisScore`, `ReporterCard`, `OrganizationCard`. Each has a stable JSON shape for the frontend and
  an `unavailable` reason where data is missing.
- Jobs (plan 01): `wiki_refresh` (daily; re-index sources older than 7 days, 2 s apart), `ledger_update`
  (hourly, local only), `policy_pages` (weekly, polite fetch with caching and robots respect),
  `ads_supply` (weekly).
- Both legacy index triggers have been ported: `POST /api/wiki/index/{source_name}` and
  `POST /api/wiki/index/reporters` durably enqueue typed jobs and return their job IDs; the
  supervised `wiki_index_queue` worker invokes the Rust source/reporter providers, and
  `GET /api/wiki/index/status` reads job outcomes. The older synchronous completion response is
  intentionally replaced by queue admission plus ledger status.

## 5. Milestones

1. Observed ledger service and source profile read model with unknown states (no model needed).
2. Policy page fetcher with the stricter signal rule and fixtures from several real sites.
3. Axis scoring: funding disclosure rating (3.2), deterministic credibility axis; LLM axes optional
   and corpus-grounded.
4. [x] Index trigger routes and job wiring. PostgreSQL tests for admission, duplicate requests,
   restart recovery and capacity remain to be run in the migration environment.
5. Remove legacy organization writes; route funding and ownership through evidence.
6. Frontend: show tiers, denominators, and unknown states (plan 08).

## 6. Capture checklist

- [x] Axes and deterministic scoring rules (3.2); credibility dimensions and verdict (3.3).
- [x] Ledger fields (3.4); policy signals and official page paths (3.5).
- [x] Official page candidate paths and URL terms; policy mention scope and evidence (3.5).
- [x] Source extraction schema, append order, duplicate handling, and cache versions.
- [x] `ad_supply_transparency` comment, variable, record, relationship, and byte-limit rules.
- [x] `source_claims` builders, funding normalization, evidence, and current-claim sync.
- [x] Wiki source/reporter response fields, filters, sorting, and pagination.
- [x] Python test triage for all named files, with missing `source_claims` tests recorded.

### Official page candidates and policy mentions

`backend/app/services/entity_wiki_service.py` tries candidates in order and stops at the first
accepted page for each label:

- `about`: `/about`, `/about-us`, `/about/`, `/about-us/`.
- `masthead`: `/masthead`, `/staff`, `/team`, `/authors`.
- `editorial_standards`: `/editorial`, `/editorial-policy`, `/editorial-policies`,
  `/editorial-guidelines`, `/editorial-standards`, `/standards`, `/standards-and-practices`,
  `/ethics`, `/principles`.
- `corrections`: `/corrections`, `/corrections-policy`, `/corrections-and-clarifications`,
  `/clarifications`.
- `ownership`: `/ownership`, `/company`, `/about/ownership`.

The final URL path is lowercased, stripped of outer slashes, and punctuation is normalized to
hyphens. Python accepts these substring terms by label: `about` = `about`, `about-us`, `mission`;
`masthead` = `masthead`, `staff`, `team`, `author`, `people`; `editorial_standards` = `editorial`,
`policy`, `policies`, `guidelines`, `standards`, `ethics`, `principles`; `corrections` =
`correction`, `corrections`, `clarification`, `clarifications`; `ownership` = `ownership`,
`company`, `corporate`, `who-we-are`. See `OFFICIAL_PAGE_CANDIDATES`,
`OFFICIAL_PAGE_URL_TERMS`, `_fetch_official_page`, and `_official_page_url_matches_label` in
`backend/app/services/entity_wiki_service.py`.

Python accepts status 200 HTML pages with at least 80 stripped characters and a matching final-path
term, skips duplicate final URLs, and stores at most 420 characters of summary. The fetch helper does
not check that the redirected host is still the publisher's host. Rust's
`backend/crates/thesis-server/src/providers/entity_research/source.rs::fetch_official_pages` also
requires `is_official_host`, checks the final path, scans at least 80 visible characters, and keeps
the first accepted page per label. Its candidate paths and URL terms match Python; Rust's
`correction` and `clarification` terms match plural paths by substring.

The Rust scanner in `backend/crates/thesis-ingest/src/policy_pages.rs` records a mention only when a
signal phrase is present in visible text and the URL path, document title, or active heading
hierarchy supplies matching topic scope. It excludes navigation, header/footer, script/style,
template, hidden, and `aria-hidden` text. Signal IDs and phrase families are: `editorial_independence`
(editorial independence; independent journalism/newsroom), `ethics_standards` (ethics, code of
conduct, editorial or journalistic standards/guidelines), `corrections_process` (correction,
correct errors, clarification), `ownership_disclosure` (ownership, owned by, parent company or
organization, subsidiary), `funding_disclosure` (funded by, funding, donors, grants, advertising
revenue), `staff_or_bylines` (masthead, staff, author, reporter, byline), `anonymous_sources_policy`
(anonymous, unnamed, or confidential sources; on background), `ai_or_synthetic_media_policy`
(artificial intelligence, generative AI, AI-generated, synthetic media), and `conflicts_policy`
(conflicts of interest, recusal). Each mention carries `matched_term` and a short excerpt.
`build_policy_summary` in `source.rs` emits `status: "mentioned"`, source URLs, matched terms, and
`evidence: [{url, excerpt}]`; its count is the number of distinct signals on pages with nonempty
summaries. Do not use the Python legacy statuses as the target: `source_policy_transparency.py`
currently says `available` and includes loose `updated` and `contact` patterns. Rust tests
`generic_about_copy_and_hidden_topics_are_not_policy_evidence`,
`heading_scope_survives_long_pages_but_not_a_sibling_heading`, and
`path_and_title_scope_require_visible_mentions_with_unicode_safe_excerpts` cover the stricter rule.

### Source extraction schema and merge order

The legacy document extractor's `FIELD_KEYS` in
`backend/app/services/source_profile_extractor.py` are `funding`, `ownership`, `political_bias`,
`factual_reporting`, `editorial_stance`, `corrections_history`, `major_controversies`, `reach_traffic`,
`affiliations`, `founded`, `headquarters`, `official_website`, and `nonprofit_filings`.
`source_field_extractor.py` asks for `{field, value, source, evidence}` entries, normalizes them to
`{field, value, sources: [source], notes: evidence}`, and accepts the aliases `field_name`, `info`,
`url`, `notes`, and `quote`. It accepts a JSON array, a `fields` array, or a JSON array embedded in
text; unsupported fields and empty field/value entries are dropped. Each document is truncated to
3,000 characters before extraction.

In `source_research.py::_build_with_llm_extraction`, extracted LLM entries append first; if the
extractor returns no entries, regex fields from those documents append instead. Synthesized fields
append last. `_build_with_regex_only` uses three fixed search queries and at most six documents.
`_append_field` ignores empty values and deduplicates by lowercased value, retaining the first
entry's sources and notes without merging later evidence. This is append order, not a confidence
ranking. The public `get_source_profile` path currently calls `_build_source_profile`, which calls
the deterministic `entity_wiki_service.build_source_profile`; it does not call the LLM extractor,
regex-only helper, or synthesizer.

The active deterministic profile uses different buckets:
`overview`, `about`, `funding`, `ownership`, `affiliations`, `founded`, `headquarters`,
`official_website`, `nonprofit_filings`, `public_records`, and `transparency`. In
`entity_wiki_service.py::_build_source_profile_fields`, fields append in this order: Wikipedia
overview; official about and other pages; website; funding and ad-supply facts; catalog ratings and
organization type; ownership; affiliations; founded/headquarters; nonprofit records; broadcast
classification; transparency items; hydrated source claims. `_add_profile_field` appends without
deduplicating. The Rust fresh-profile builder in
`backend/crates/thesis-server/src/providers/entity_research/source.rs::build_fields` uses the same
11 buckets and deterministic ordering; it does not implement the legacy document extractor or
synthesizer.

Python writes source research cache schema 4 (`SOURCE_PROFILE_CACHE_SCHEMA_VERSION` in
`source_research.py`) with a default 168-hour TTL. Rust's
`backend/crates/thesis-server/src/providers/entity_research/source_cache.rs::SourceProfileFileCache`
writes schema 5 and defaults to the same TTL. Its provider loader rejects versions below 5. The
separate raw-cache reader in `backend/crates/thesis-api/src/wiki.rs::cached_source_profile` still
accepts versions 4 and newer, so the wiki detail route can read a schema-4 cache that the provider
loader rejects. `source_cache.rs` has slug, round-trip, version-rejection, and expiry unit tests;
the round-trip test's expectation string still says “schema-4 cache” although the code writes 5.

### Ads.txt parsing rules

`backend/app/services/ad_supply_transparency.py::parse_ads_txt` removes BOM characters, skips blank
and full-comment lines, and strips inline text after `#`. A line is a variable when it has `=` and
the part before `=` contains no comma. Variable keys are trimmed and uppercased; nonempty values
append to the key's value list. The summary exposes unique `OWNERDOMAIN`, `MANAGERDOMAIN`, and
`CONTACT`, `CONTACT-EMAIL`, or `CONTACTEMAIL` values. A malformed variable counts as invalid;
unknown well-formed variables are parsed but are not included in those summary fields.

Other lines split on commas and need at least three fields: ad-system domain, publisher account ID,
and relationship. Domain is lowercased, relationship uppercased, and only `DIRECT` or `RESELLER` is
accepted. The fourth field is optional `certification_authority_id`; further fields are ignored.
Empty domain/ID, fewer than three fields, and unsupported relationships count as invalid lines.
Duplicates are identified by `(domain, account_id, relationship)`, counted, and still retained, so
authorized/direct/reseller totals include duplicate rows. The parser itself has no size cap.
`ADS_TXT_MAX_BYTES = 200_000` is applied by the fetchers in `ad_supply_transparency.py` and
`evidence_ingest.py`: they slice response bytes before decoding with replacement. The fetcher rejects
HTML content types and HTML-like content in the first 500 decoded characters.

Rust uses `TEXT_MAX_BYTES = 200_000` in
`backend/crates/thesis-server/src/providers/entity_research/http.rs::get_text`; its
`SafeHttpFetcher::fetch` rejects over-limit responses rather than truncating them. The Rust parser
also limits input to 200,000 lines (`ADS_TXT_MAX_RECORDS`) and counts duplicates while retaining
rows. Its internal `AdsRecord` keeps domain, account ID, and relationship, not the optional fourth
certification field. The located Python parser fixture is
`backend/tests/test_entity_wiki_service.py::test_parse_ads_txt_counts_relationships_and_domain_variables`;
it covers variables, duplicate counting, invalid lines, and relationship counts, not byte limits or
extra fields.

### Source claim builders and funding normalization

`backend/app/services/source_claims.py::build_source_claim_inputs` emits:

- `domain` (factual, 0.95), from site URL, feed URL, then researched website; and
  `source_url_guard` (computed, 0.7), always, including an unknown-source result.
- `country` (factual, 0.9) when catalog country is nonempty.
- `funding_type` and `nonprofit_status` (factual, 0.9) when funding type exists. Research
  `org_data.funding_type` wins over the catalog. Normalize by trimming/lowercasing and changing
  only `non-profit` to `nonprofit`; the boolean is true only for `nonprofit`.
- `legal_entity_name` (factual, 0.85), from organization name or source name, with optional Wikipedia
  evidence; `parent_company` (factual, 0.9), when present, with optional Wikidata evidence.
- Catalog `bias_label_catalog` (third-party opinion, 0.6) and
  `factual_reporting_catalog` (third-party opinion, 0.65), lowercased and marked with provider
  `rss_catalog`.
- `article_count_30d` (computed, 0.8) and `top_topics_30d` (computed, 0.75), each citing an
  `internal://articles` query.

Base evidence carries catalog feed URL(s) and site URL. Matching claims retain their ID while
confidence/parser version and evidence are synchronized; changed values close the old current claim
with `valid_to` and create a new one. Python's builder/sync are in `source_claims.py`; Rust's matching
builder is `backend/crates/thesis-server/src/providers/wiki/indexer.rs::source_claim_inputs`, and
`backend/crates/thesis-db/src/wiki.rs::wiki_sync_source_claims` performs transactional current-claim
sync. The located Rust construction tests are `source_claims_keep_catalog_research_and_behavior_evidence`
and `unknown_sources_use_fastapi_general_metadata_and_no_catalog_claims`. Runtime known-organization
lookup is not an input to Rust research; catalog funding is a fallback only when researched funding
is absent.

### Wiki route response shapes and query rules

`GET /api/wiki/sources` returns cards with `name`, `country`, `funding_type`, `bias_rating`,
`category`, `parent_company`, `credibility_score`, `analysis_scores`, `index_status`, and
`last_indexed_at`. Python deduplicates catalog names at the first `" - "`; `country`, `bias`,
`funding`, and `search` are optional. Country/bias/funding comparisons are case-insensitive and
search is a case-insensitive name substring. `sort` is `name` by default, `country`, or `bias`;
unknown sort values use name. Country sorting puts missing countries at `ZZ`. Bias order is
left, left-center, center, center-right/right-center, right, then unknown. Pagination defaults to
limit 200 (range 1–500) and offset 0 (minimum 0). Rust `SourceCardResponse`, `SourceListParameters`,
and `source_cards` in `backend/crates/thesis-api/src/wiki.rs` implement the same card fields,
filters, sort keys, canonical dedupe, and bounds; missing status is `unindexed`.

`GET /api/wiki/reporters` returns cards with `id`, `name`, `normalized_name`, `bio`, `topics`,
`political_leaning`, `leaning_confidence`, `article_count`, `current_outlet`, `wikipedia_url`,
`canonical_name`, `match_status`, and `research_confidence`. `search` is a name substring; `source`
matches article outlet or serialized career history (with `%`, `_`, and backslash escaped);
`leaning` is an exact value. Results sort by name. Python pagination defaults to 100 and caps at
500. Rust `ReporterListParameters` and `thesis-db::wiki_reporters` carry the same filters and
ordering. Source detail (`GET /api/wiki/sources/{source_name}`) returns metadata plus overview,
citations, official pages, policy/ad-supply summaries, claims, ledger, analysis axes, reporters,
organization, coverage fields, and index status; unknown source names return 404.

### Python test triage

These are located Python tests, not a claim that they are ported or passing in Rust:

- `backend/tests/test_wiki_sources.py`: source dedupe, country/bias/funding/search filters,
  card metadata/status/pagination, source detail, ad-supply payload, axes, reporters, and 404;
  it does not assert sort order.
- `backend/tests/test_wiki_organizations.py`: organization list, selected fields, and limit.
- `backend/tests/test_wiki_reporters.py`: name search, leaning, pagination, card, dossier, and
  reporter articles; it does not exercise `source` filtering.
- `backend/tests/test_wiki_indexer.py`: index status success/failure, five scores, organization
  update precedence, stale-source refresh. It contains no source-claim builder assertions.
- `backend/tests/test_wiki_index.py`: status counts and legacy synchronous trigger success/failure,
  including unknown-source fallback.
- `backend/tests/test_source_ledger.py`: one seeded end-to-end ledger covering paywall, story
  lineage, correction, author, policy signal count, RSS health, and metric IDs.
- `backend/tests/test_source_profile_completeness.py`: commercial, nonprofit, and generic-source
  profile completeness, including funding and ad-supply fields.
- `backend/tests/test_source_research_cache.py`: schema-4 cache rejection and round-trip.
- `backend/tests/test_measure_wiki_profile_coverage.py`: source transparency/policy/ad-supply
  coverage contribution and reporter coverage with a lazy session factory.
- No `backend/tests/test_source_claims.py` or Python source-claim builder test was located. The Rust
  indexer tests above cover construction examples only; no Rust DB sync integration test is named
  here.

### Current Rust implementation gaps

- Policy scanning now uses topic-scoped visible-text mentions and `mentioned` status with excerpt
  evidence. Python's legacy summary still uses `available` plus loose `updated`/`contact` terms.
- Rust page fetches enforce publisher-host matching; the Python official-page helper only validates
  the topic path after redirect.
- Both source-cache readers and the writer now use the shared schema-5 epoch in
  `thesis-api::entity_research`; schema-4 loose policy output is rejected.
- Rust source research has no fresh document extractor/synthesizer for the 13 legacy `FIELD_KEYS`;
  it builds its own deterministic profile. Keep the LLM extractor optional and review-gated per 3.8.
- Rust has located unit coverage for policy scanning, cache schema behavior, source-claim construction,
  and canonical source-card deduplication. No located Rust wiki test exercises the complete
  source-card filter/sort matrix or reporter `search`/`source`/`leaning` filters. No runtime or
  PostgreSQL verification is claimed by this capture.

## 7. Decisions

Decided (2026-10-02, audit `10-feature-gap-audit.md`): the source profile shows the revenue mix
and funders from plan 05 4.4 and the derived ownership category from plan 05 4.8; the funding axis
becomes the disclosure rating in 3.2.

Resolved (2026-10-02, owner delegated to best judgement):

1. Drop the composite credibility score and its formulas (3.3). Verification uses the documented
   source-tier weight table instead. Reason: the formulas rewarded having metadata.
2. Use the stricter policy-signal rule ("page found" or "mentioned", not "has a policy"). Reason:
   the loose word match produced false positives.
3. An LLM may propose source claims only as review queue items (plan 05 4.7) with the source URL and
   excerpt it used. It never writes accepted or displayed facts. Reason: same rule as
   `suggested_entailment`; the reviewer stays the gate.
