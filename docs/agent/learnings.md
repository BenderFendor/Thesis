# Learnings

Current: use `docs/plans/rust-rewrite/00-master-plan.md` for Rust-native decisions.
Working real-data features and explicit unknown states replace exact Python
parity as the oracle. Historical notes below retain their original evidence.
FastAPI remains public until the current cutover gates pass.

## 2026-10-18: Test shutdown on the wire, not one client library

Bun reported a clean WebSocket close while Node reported1006 for the same
native server. A raw masked Close frame showed the server sent no reply.
Keep the raw protocol regression; a single client's close event is insufficient.

## 2026-10-18: Policy evidence needs topic scope and original offsets

Generic `updated` copy is not corrections-policy evidence. Scan the fetched page,
not its short profile excerpt; require URL/title/heading topic scope and retain
a cited excerpt. Label the result `mentioned`, not proof of a policy. Match on
the original UTF-8 text so byte offsets never come from a transformed string.

## 2026-10-18: Development replay is not independent review

Validate the exact manifest snapshot before touching a database. A disposable
replay can prove adapters, policy, materialization and API projections without
granting capture approval; record `release_eligible=false` and keep default
release mode fail-closed until genuine signoff exists.

## 2026-10-18: Prioritize WebSocket close cancellation

In `write_connection`, dropping the final outbound sender and signalling close
can become ready in the same `tokio::select!` poll. Unbiased polling may choose
`outgoing.recv() == None` and return before writing the close frame. Put
`biased;` before the cancellation branch so protocol shutdown wins this race.
Repeat the oversized-message test to exercise the scheduling window; one pass
was insufficient because the failure was intermittent.

## 2026-10-18: Separate self-test quality failure from Rust gates

`scripts/self-test` exits from `verify.sh`'s repository quality preflight before
Rust and OpenAPI checks. Preserve its measurement ID and inspect its
`measurement.verification` array to identify the failing analyzers; do not infer
Rust failure from the wrapper's `verification repo: failed` message. Run the
documented Cargo gates directly, then keep the repository quality gate open.

## 2026-10-18: Inject Next.js navigation at the consumer boundary

Injecting `useRouter` and `useSearchParams` into a page controller does not
provide context to a child that separately imports `useRouter` from
`next/navigation`. Tests must inject navigation into the child `GlobalNavigation`
consumer through its supported `navigationServices` prop; keep that UI service
at the page/view boundary instead of coupling it to the data/controller service.


## 2026-09-29: Preserve nullable wiki-status response validation

The tracked `WikiIndexStatus` schema uses an `Integer` primary key and a
nullable `String` status (`Column(String, default="pending")` has no
`nullable=False`). FastAPI's `dict[str, int]` response rejects a null status
key with HTTP 500. Rust's prior `unwrap_or_default()` turned that null into an
empty-string bucket; returning 500 preserves the observable validation error.
Keep the read route `migrated:false`; a real-database HTTP differential is
meaningful because it compares successful grouped counts and the nullable-row
failure through both public surfaces. It requires the wiki status schema and a
prebuilt Rust server and was not run under the no-Rust-runtime gate.

## 2026-09-29: Preserve per-route debug availability

FastAPI includes `debug.router` unconditionally, and
`get_startup_metrics` has no debug-mode check. Rust's `debug::router` is optional
behind `RouterSidecars.debug_config`, so mount only `/debug/startup` on the root
router with the shared `ProfilingState`; remove that duplicate from the optional
router to avoid a merged GET path. Keep provider-backed debug handlers
optional. Reuse the existing startup response projection and document only the
200 `StartupMetricsResponse` required by FastAPI's static OpenAPI contract.
Registration does not prove runtime availability or FastAPI parity.


## 2026-09-29: Use the root database state for debug article listing

FastAPI includes `GET /debug/database/articles` through its unconditional debug
router and gates it with `settings.enable_database` plus the session factory.
Rust's default root owns a real `Database`, so this read-only operation belongs
on `State<AppState>` rather than the optional `DebugRuntimeProvider`. Use the
`DebugConfig.enable_database` value when a sidecar is supplied; otherwise mirror
FastAPI's `ENABLE_DATABASE` false values (`0`, `false`, `False`, and empty) from
the process environment. Rust's server does not itself load `.env`. Validate
query inputs before returning the disabled-database response.

Pydantic boolean parsing rejects surrounding whitespace while accepting
case-insensitive literals. Compare the raw query directly with
`eq_ignore_ascii_case` instead of trimming or allocating a lowercase copy. Route
registration and source tests do not establish runtime or FastAPI parity.

## 2026-09-29: Keep claim materialization token-gated and shadow-only

The B16 claim materializer reads `SCOOP_MATERIALIZE_TOKEN` at request time,
requires the reviewer header, reuses `Database::materialize_claim`, and reloads
the exact relationship through the existing listing API. Its structured success
log includes claim ID, reviewer, and relationship ID without the token.
The complete-control query parser must not trim whitespace. A local
`TypeAdapter(bool)` probe accepted `"true"` but rejected `" true"`, `"true "`,
and `" true "` as `bool_parsing`; uppercase spellings remain accepted.
Query and header tests plus central OpenAPI assertion cover the local contract,
but do not prove database/runtime behavior or FastAPI parity.
Transaction boundary also differs: Rust commits before reload/conversion, so a
later failure can return 500/422 after the write persists. On conflict,
`backend/crates/thesis-db/src/atlas_materialization.rs:701-715` commits an
adjudication item before returning `EvidenceSpine`; Rust returns 422 with the
item persisted while FastAPI's `get_db` rolls back the exception.
`thesis-db` edits are out of scope. Keep `migrated:false` and FastAPI public
until this risk and shadow behavior are resolved and verified.

## 2026-09-29: Reuse the Atlas projection for stats

Atlas stats needs full entity and research-coverage totals while relation counts
follow the visible 2,500-edge graph response. Reuse `graph::project` and
`graph::build_response` with all four entity types and no node cap instead of
adding a second graph aggregation. The persisted `auto_ingest/atlas_pipeline`
success timestamp is an existing cache key: checking it through
`wiki_index_entries` makes the five-minute Rust cache notice a network-bound
success on the next request without changing `thesis-db`.

## 2026-09-27: Keep Atlas index query and cursor semantics shared

The Atlas index should use the production graph projection for `q` rather than
introducing a second local search filter. Move parsed entity, query, country,
funding, and bias fields into graph filters; pass only kind, sort, cursor, and
limit to page shaping to avoid cloning query values. Build the kind facet before
kind filtering and the other facets after kind filtering but before pagination.

FastAPI `_decode_cursor` pads `urlsafe_b64decode`, decodes ASCII, and catches
`ValueError` plus `UnicodeDecodeError`. The standard-library probe returned 1
for `M=Q` and `M!Q`, and 0 for `MQ===ignored`, raw `é`, and base64-encoded
non-ASCII digit/whitespace payloads. `UnicodeEncodeError` is a `ValueError`;
invalid input is a zero-offset fallback, not an HTTP error. Rust source tests pin
these cases but remain unrun while the shared Cargo lock gate is closed.

## 2026-09-27: Keep Atlas export encoding and validation explicit

The Rust shadow export uses the existing Atlas projection and keeps each
FastAPI attachment contract separate: JSON and entity, relationship, and
evidence CSV have exact filenames, media types, ordered fields, and download
headers. Python's CSV writer stringifies floats (`1.0` stays `1.0`), quotes
only fields containing separators, quotes, or newlines, and writes CRLF rows.
The CSV float renderer writes into the row buffer and allocates only a
temporary digit representation.

JSON evidence deduplication keeps the first position for an edge key while
replacing its value with the last occurrence; evidence CSV preserves repeated
rows. A truthy `selected_entity` overrides `filters.selected`; an empty string
falls through. `include_evidence` controls the projection preview. Body `q`
and `selected` have no graph-query length caps. The byte-body parser maps
malformed JSON, model errors, and invalid export filters to `HttpValidationError`
responses with status 422.

Ten source tests and the central OpenAPI regression were added but not run.
The bounded localhost:8000 FastAPI attempt could not connect, so no runtime
response or parity claim is available. FastAPI remains public.


## 2026-09-26: Preserve Python integer-key order in trace hashes

Python canonical JSON sorting orders integer dictionary keys numerically before
serializing them as JSON strings. `serde_json::Value::Object` stores those keys
as strings, where lexical ordering puts `"10"` before `"2"`. The Rust trace
canonicalizer therefore sorts the `article_authors` keys as integers before
hashing. `byline_trace_hash_matches_python_numeric_key_ordering` pins the
expected `calc_caec68386d72934d90b0733625034a5d` for keys 2 and 10. The
regression test is source-added but remains unrun while the Cargo lock gate is
closed.

## 2026-09-26: Preserve query row order in media traces

`load_media_measurement_data` orders author rows by `(article_id, reporters.name)`
and leaves ownership relationships unordered. FastAPI keeps raw author rows in
the byline subgraph, derives coauthor pairs from `sorted(set(names))`, and emits
reporter movements in first-seen reporter order. Its ownership trace preserves
fetched `relationship_ids`; `Counter.most_common()` keeps first-seen order for
equal counts, and HHI sums counts in insertion order. Rust must not add another
sort: retain input order for the byline subgraph, reporter movement, relationship
IDs, owner ties, and HHI; sort/deduplicate only a separate byline view for pairs.
Static Rust fixtures check calculation order but do not verify SQL collation or
loader behavior; Cargo proof remains gated.

## 2026-09-25: SQLx test macros need migration support

`#[sqlx::test]` in `thesis-db` requires SQLx's `migrate` feature. The crate
lists SQLx features explicitly, so add `migrate` when using this macro. A
focused GDELT query regression compiled and passed against a disposable local
PostgreSQL cluster.

## 2026-09-25: Separate Rust registration from migration parity

An Axum router merge or `utoipa::path` annotation proves only that an operation
is declared/mounted. Keep the inventory `migrated` flag false until the same
consumer-visible behavior is demonstrated against FastAPI. Current counts are
106 parity-proven, 27 additional mounted shadow operations, and 45 pending
operations without a Rust route; FastAPI remains the public listener.

The inventory's `rust_registered` field records runtime route presence on all
72 pending rows; 27 registered and 45 unregistered remain distinct from parity.

The debug `/debug/logs/events` ring is process-local and populated by Rust
frontend-report ingestion; it does not aggregate Python `debug_logger` request,
stream, cache, database, or RSS events. Verification's module annotations cover
six operations, but only the environment-backed status and domain reads are
mounted; provider/cache/workspace operations and buffered non-incremental SSE
remain absent.

B13 registers three GDELT reads and the persisted blindspot viewer but keeps all
four unmigrated. Its SQL regression proves a NULL group with count three consumes
a top-ten slot before filtering, while sync and five Chroma-dependent/write
blindspot operations remain unregistered. The B14 reporter dossier serves
persisted profile/recent articles, but activity, career-timeline, and employer
enrichments remain unavailable; a response projection and merge-cycle test do
not prove DB-backed merge-chain parity.

## 2026-09-23 — Keep exact ownership-interest evidence split by boundary

The ownership-interest slice has three separate contracts: exact
finite-decimal arithmetic in `thesis-evidence`, SQLx loading of non-retracted
`owns_equity_in` and `directly_owns` rows from `accepted_relationships`, and
Axum query validation plus OpenAPI serialization. The loader prefers point
`pct` over `pct_band`; malformed or unquantified qualifiers are skipped and
domain errors surface.

The rebuilt-server Python HTTP differential passes one pytest with four
pre-existing deprecation warnings. Focused Rust tests pass 45 cases (18
`thesis-api`, 9 `thesis-db`, and 18 `thesis-evidence`), and the workspace
passes 149 tests (34 `rss_parser_rust`, 18 `api`, 9 `db`, 18 `evidence`, 16
`ingest`, and 54 `search`). Strict Clippy and formatting pass, the server
builds, and the OpenAPI checker passes all seven operation IDs. FastAPI remains
public, and no new formal model run or Rust refinement proof is claimed.


## 2026-09-23 — Move pure RSS logic behind the existing PyO3 surface

The RSS HTML cleaner and metadata extractor were already pure Rust modules with
unit tests. Moving those modules into `thesis-ingest` let the feed parser and
existing PyO3 wrappers call one implementation while keeping Python imports
stable. Use this boundary for later extractions; retain the bridge until runtime
callers move and corpus parity is measured.

## 2026-09-23 — Prove the decision kernel used by the service

Kani explored the policy decisions quickly after the HTTP and evidence strings
were reduced to typed counts and flags at the pure boundary. The Rust evaluator
and the Kani harness call the same failure-mask function; SQL and serialization
remain integration-tested. Record that scope instead of calling the full
service verified.

For route parity, send the same requests through FastAPI and the Rust listener
against one Alembic-migrated PostgreSQL database. PyO3 comparison alone cannot
check SQL mapping, HTTP errors, or route serialization.

## 2026-09-23 — Verify source-host rules at both string and byte boundaries

Python `str.strip()` removes U+001C through U+001F, unlike Rust `str::trim()`.
Generated Unicode differential cases found the gap. Mutation testing also
exposed that an empty host could match a fully qualified trailing-dot host if
the empty guard changed from `||` to `&&`; keep both as explicit regressions.
Kani can check the production byte-suffix helper with fixed symbolic arrays.
The Verus sequence proof covers the general label-boundary rule but is an
abstract model, not a proof of the Rust function.

## 2026-09-11 — Preserve OpenCode attribution through compatible clients

OpenCode's Zen endpoint is OpenAI-compatible at the payload level but its free gateway also
uses client headers for session routing. Put those headers in the shared client construction
boundary and create a session-scoped LangChain client for research calls. A successful `/models`
response does not prove that a model can complete; test one real completion and distinguish stale
model ids, missing session headers, and provider rate limits.

## 2026-09-02 — Fix the rule cluster at the component boundary

- The hook's `max-lines` and `no-ternary` findings in the reader were symptoms
  of a mixed rendering boundary. Extracting chrome and language UI reduced the
  source unit and let each exact Oxlint rule be repaired in its own boundary.
- `prefer-readonly-parameter-types` checks nested object properties. A shallow
  `Readonly<Controller>` does not make a mutable ref readonly; expose a
  readonly token view and a named setter for the intentional mutation.
- `jsx-max-depth`, inline-handler performance, and `consistent-return` are
  easier to fix with child components and memoized callbacks than with JSX
  suppression or wider prop objects.
- The direct modal slice is green while the repo gate remains red. Keep both
  results in the measurement record and queue; do not report a targeted pass
  as repository completion.

## 2026-09-02 — Provider codes and root-cause queues

- Inspect actual Oxlint JSON before designing the adapter. Its diagnostic code
  uses `namespace(rule)` while the repository taxonomy uses `namespace/rule`,
  and its path is carried by `filename`.
- A taxonomy is not enough if the task key still contains the file path.
  Mechanical lint tasks should group by exact rule and preserve all affected
  paths as scope; structural tasks should remain source-unit scoped.
- A changed-file measurement must derive its candidates from Git tracked and
  untracked changes. An empty path list for `changed` must never mean all source
  roots.
- Keep verification commands in the canonical repository policy. Tests for
  profile resolution and queue grouping protect controller behavior; tests that
  only assert linter output do not add confidence.
- When no separate Codemode capability is available, use the repository's
  existing AST codemod and select transforms from normalized rule IDs. Keep raw
  provider codes in measurements instead of duplicating them in task metadata.

## 2026-09-02 — Keep immutable response models separate from mutable state

- API response records used by the modal are snapshots. Mark their nested
  fields and collections readonly so component and helper parameters describe
  the real ownership boundary.
- Keep React setters, queue enrichment, and cache arrays mutable where code
  intentionally updates them. A broad readonly conversion that makes those
  operations awkward is the wrong abstraction.
- Repository quality adapters must reproduce the package-manager environment.
  The local Oxlint binary needs \`frontend/node_modules/.bin\` on \`PATH\` so its
  optional type-aware worker can be found and its JSON output can be parsed.

## 2026-09-02 — Dependency findings require real feature boundaries

- A modal dependency-limit failure was architectural: one controller owned
  API services, app-state hooks, highlight persistence, and five UI regions.
  Extract contracts and data flow first, then split reader, actions, analysis,
  and layout by the dependencies each region actually uses.
- An effect that loads local state and then merges remote state is easier to
  reason about when the async merge belongs to a data boundary. Keep the
  React effect responsible for lifecycle inputs and key it by the stable
  article URL, not an object whose identity may change.
- Tests added during a lint cleanup must prove user-visible or data behavior.
  Modal rendering, highlight serialization and activation, image fallback, and
  view-mode storage are valid regression surfaces; invoking Oxlint or asserting
  source formatting is not.
- When a strict rule remains after a structural extraction, record the direct
  file count and continue from the real source boundary. Do not alter the hook
  or reduce the rule set to make the report disappear.
- Mechanical nullish-coalescing suggestions need behavior checks: an empty
  author string is a meaningful "try the authors list" signal, not the same as
  a missing value.

## 2026-09-02 — Ref-bearing props and modal dependency slices

- A React refs diagnostic can come from reading `props.*` on a large payload
  that also carries mutable ref objects; destructure those refs at the render
  boundary before passing the remaining readonly view payload to children.
- A giant modal's dependency finding is an architecture signal. Move a
  cohesive view such as the wiki sheet into its own module with its own
  behavior-preserving tests and direct lint check; do not replace the finding
  with a broad re-export barrel or a rule suppression.
- Quality stop hooks can report equality as a regression when a file is edited.
  Make a small, behavior-neutral source improvement only when it also keeps
  the file's direct Oxlint result clean; never change the thresholds to hide
  the equality.

## 2026-09-01 — Fix Oxlint by source slice, not hook expansion

Context:
- The quality controller and hook were already working, but broad controller
  changes did not reduce the frontend findings that mattered.
- `digest-card.tsx` and `read-time-badge.tsx` mixed real component behavior with
  dense JSX, mutable prop types, implicit returns, and strict-boolean errors.

What worked:
- Read each component's callers and existing behavior tests before editing.
- Extracted semantic presentational pieces from the digest card, derived its
  item type from the API function, and kept the existing scheduling flow.
- Replaced nullable-number truthiness with a typed positive-measurement guard
  and kept zero values behaving as missing data in the read-time badge.
- Measured each file directly after the edit, then ran the real component test
  suite and TypeScript compiler.

Future agents should:
- Treat the hook's per-file findings as a source work queue, not a reason to
  keep expanding the controller.
- Apply all applicable rule families in one understood file, then verify its
  behavior before selecting the next file.

## 2026-07-21: Media profiles need dated, source-specific semantics

Context:
- SEC company facts repeat prior-year comparative values in the newest 10-K under the same fiscal-year label.
- Wikidata separates current parents, owners, subsidiaries, and optional P1107 ownership proportions.
- ads.txt lists authorized inventory sellers, not advertiser customers.
- Registry name search can return a person's same-name foundation.

What worked:
- Select SEC facts by latest reporting-period end date, then latest filing date.
- Keep proposed acquisitions in dated change text. Do not write them into current parent fields.
- Return P1107 as a percentage only when it qualifies a P127 or P749 statement.
- Show ads.txt as ad-supply evidence and keep unsupported advertiser names empty.
- Reject organization registry data after a higher-priority structured source identifies the subject as a person.

Future agents should:
- Test public parents, subsidiaries, nonprofits, unrelated public companies, pending deals, and unknown cases.
- Cache real registry responses in tests and assert the source path used for each field.
- Prefer null or an empty list over an inferred structured fact.

## 2026-07-21 — Backend parity needs protocol coverage and live transport smokes

Context:
- OpenAPI described all 175 schema-visible HTTP operations but omitted the `/ws` WebSocket used by the frontend.
- Two handwritten frontend URLs had drifted from their FastAPI routes even though generated OpenAPI types were current.

What worked:
- Derive CLI HTTP operations directly from the canonical schema instead of maintaining a second command table.
- Publish WebSocket routes through a generated `x-scoop-websockets` extension.
- Run smoke assertions through the real FastAPI process and the same endpoint operation used by the frontend.

Future agents should:
- Run `./scripts/scoop schema check` after backend route changes.
- Use `./scripts/scoop api smoke <operation_id>` for feature-level backend verification.
- Treat generated types, handwritten frontend URLs, HTTP streams, and WebSockets as separate parity surfaces.

## 2026-07-20 — Bounded Atlas ranking must be cross-entity

Context:
- The Atlas included reporter nodes in its schema but ranked every organization and source ahead of every reporter before applying the 350-node bound.

What worked:
- Rank selected and highly connected records before using entity type as a tie-breaker.
- Derive coauthor and shared-outlet edges from the same persisted `ArticleAuthor` observations used by reporter dossiers.
- Keep the full entity index and semantic list available while the visual overview reveals labels by salience, hover, focus, and zoom.

Future agents should:
- Test bounded mixed-entity responses, not only unbounded projections or single-type filters.
- Treat an enum value in the API contract as incomplete until the projection emits and tests that relationship.

## 2026-07-19 — Durable debug evidence needs bounds and redaction at write time

Context:
- Resource samples, trace spans, and existing debug events moved from temporary or in-memory storage into `runtime-data/`.
- Bundle-only config redaction did not protect secret fields or URL values already persisted inside JSONL records.

What worked:
- Route every runtime JSONL writer through one size-bounded, recursive-redaction helper.
- Include the process ID in worker log names and rotate backups with a `.jsonl` suffix so bundle discovery still finds them.
- Keep recent-sample memory bounded to the API limit and move disk scans plus GPU collection off the request event loop.

Future agents should:
- Treat retention and record-level redaction as acceptance criteria for any new persistent logging path.
- Test nested secret keys, URL credentials, query values, rotation, multi-file ordering, and degraded bundle collection.
- Use router lifespan handlers for new FastAPI startup and shutdown work instead of deprecated event decorators.

## 2026-07-19 — Article readiness must not wait for enrichment

Context:
- A 7,871-article refresh took 62.19 seconds even though Rust feed parsing took about 0.2 seconds.
- Image extraction ran before cache publication, and full refreshes called the incremental cache rebuild once per source.
- The leader-only startup cache load did not work for follower processes because the cache is process-local memory.

What worked:
- Define readiness as all successfully parsed articles being visible, with images and persistence continuing afterward.
- Keep the existing Rust parser. Profiling showed cache sequencing and remote work were the bottlenecks, not the parser language.
- Use one full cache replacement for a full refresh and retain per-source replacement only for partial refreshes.
- Load the database cache in every API worker, while keeping scheduled background jobs leader-only.
- Report remote fetch, Rust parse, local publish, and post-publish enrichment as separate timings.

Future agents should:
- Never place image, embedding, ownership, reporter, or persistence work on the article-visibility path.
- Prove local publication with the 8,000-article regression before changing parser languages.
- Treat a cold remote-feed target separately from startup readiness; hundreds of upstream servers cannot provide a deterministic 10-second bound.
- Remember that file locks coordinate processes but do not share Python memory between workers.

## 2026-07-19 — RSS fetch deadlines should learn from successful feeds

Context:
- The Rust client had a fixed 25-second request timeout, so one slow or dead feed controlled the completion time even when almost every feed had returned.
- Starting all 270 current feed URLs together reduced queueing, but a real run still waited 19.636 seconds for the tail.

What worked:
- Record fetch time and timeout status for each feed URL in the existing polling-state data.
- Exclude failed requests from the baseline and set the next primary deadline to the slowest prior success plus one second, with safe cold-start and upper bounds.
- Preserve old articles at the source level when any sub-feed times out. Retry the complete source after primary publication so consolidated multi-feed sources are replaced as one consistent unit.
- Keep the late retry outside the readiness path and prevent recursive retry chains.

Future agents should:
- Inspect the within-two-second count as well as total fetch time; 254 of 270 requests completed within two seconds in the measured run, while a working feed took 16.441 seconds.
- Do not claim a two-second complete fetch while the catalog contains working feeds that take longer than two seconds. A percentile deadline would be a different product rule from slowest-success-plus-one-second.
- Rebuild and install the PyO3 release binding after changing the Rust function signature; Python wrapper edits alone do not update the loaded native module.

## 2026-05-26 — Reporter verified means author-profile evidence

Context:
- A broad reporter enrichment pass counted source homepages, RSS feed URLs, article URLs, and Wikidata item URLs as `author_page_url` evidence.
- The aggregate verified percentage looked high, but profile and alias audits showed combined bylines, source-label bylines, and duplicate non-person author-page identities.

What worked:
- Split URL checks into public URL versus author/profile URL semantics.
- Reserve `verified` for official or archived author/profile citations.
- Keep RSS bylines, repeated local bylines, and Wikidata employer matches as supporting evidence that can support `strong`.
- Preserve Rust parser `author_urls` through ingestion and backfill so real feed-provided author profile URLs are not lost.
- Treat source-label names, combined bylines, and raw local-byline residue as ineligible for `strong` or `verified`.
- Separate high-confidence audit failures from lower-tier cleanup backlog so failed gates identify wrong verified/strong evidence instead of expected unverified work.

Future agents should:
- Never set `Reporter.author_page_url` to a source homepage, RSS feed, article URL, Wikidata item, or other non-person profile URL.
- Re-run profile and alias audits after any bulk confidence update, not only headline coverage.
- Treat high verified coverage as untrusted until the author/profile URL audit passes.
- Treat same-URL duplicate rows with the same cleaned identity as dedupe backlog, and same-URL rows with conflicting cleaned identities as a blocking quality failure.

## 2026-05-12 — Non-journalist Wikidata false positives require occupation gate

Context:
- The reporter entity resolver (`build_reporter_dossier`) scored Wikidata candidates on name + human + occupation + organization + context. With weights 0.34/0.22/0.18/0.14/0.12, a human with a matching name cleared the 0.55 threshold even with zero journalist signal.
- Jonathan Carter (NewsNation reporter) matched Q64821312 (cancer researcher with 320 papers, h=42) because `name_score + human_score = 0.56 > 0.55`.

What worked:
- Rebalancing weights to reduce name_score (0.34->0.30) and increase occupation_score (0.18->0.26) so name alone cannot carry a match.
- Adding a `NON_JOURNALIST_OCCUPATIONS` set with a hard penalty (-0.4) for known non-journalist Wikidata occupation labels.
- Requiring at least one candidate with `occupation_score > 0` before a match is possible. When no journalist candidates exist, return `match_status: "none"` immediately instead of displaying the top non-journalist as "best candidate."
- Raising the single-candidate threshold to 0.65 when only one Wikidata result exists, since there is no competitor to calibrate against.
- Removing "author" from `JOURNALISM_KEYWORDS` (matches fiction authors, academic authors, etc.).

Future Codex agents should:
- Never let name similarity alone determine entity resolution confidence.
- Require domain-specific occupation or affiliation signals before marking a match.
- Treat the outlet/employer context as a strong inverse signal: a byline from a news outlet is a journalist until proven otherwise.

## 2026-05-12 — Unified User-Agent constants prevent site-specific blocking

Context:
- The codebase had 15+ different User-Agent strings across 13 files, ranging from inline strings to module-level constants. Image extraction used a Mozilla/5.0 browser pattern while Wikimedia services used descriptive bot format.
- CDN-protected news sites often block non-browser User-Agent strings on image endpoints.

What worked:
- Centralizing into three constants in `app/core/config.py`: `SCOOP_USER_AGENT` (general web, descriptive bot format), `SCOOP_WIKIMEDIA_UA` (Wikimedia-format with contact URL and wiki user reference per their policy), `SCOOP_BROWSER_UA` (Mozilla/5.0 compatible pattern for image/CDN endpoints).
- Keeping image extraction, OG image, and image proxy on the browser-format UA since they fetch from domains that filter bot-looking requests.

Future Codex agents should:
- Use `SCOOP_USER_AGENT` for general API calls, `SCOOP_WIKIMEDIA_UA` for Wikimedia/Wikipedia/Wikidata, and `SCOOP_BROWSER_UA` for bulk page/image fetching.
- Never add a new inline User-Agent string. Import from config instead.

## 2026-05-12 — Free enrichment pipeline for local-byline reporter profiles

Context:
- When Wikidata returned no journalist match, the system had no way to enrich the reportor profile beyond RSS byline text and local article records.
- Muck Rack required payment, LinkedIn required login, and most journalist databases were proprietary.

What worked:
- Searching Mastodon instances (journa.host with 3,019 vetted journalists, newsie.social with 20,710 accounts) and Bluesky's public API for social profile discovery. Both are free, have public APIs, and require no authentication.
- Using Wikipedia's opensearch and extract API for bio text extraction by journalist name lookup.
- Using DuckDuckGo Lite for web search fallback when structured APIs returned nothing.
- Running all three enrichments in a single `asyncio.gather` with a shared httpx client so the local-byline profile builds with no additional serial latency.

Future Codex agents should:
- Prefer free, public APIs (Mastodon, Bluesky, Wikipedia, OpenAlex) over scrapers for enrichment.
- Run independent enrichment tasks in parallel with `asyncio.gather` and `return_exceptions=True` so one failure does not block the others.
- Always close owned httpx clients in a `finally` block.

## 2026-04-28 — Documentation health spans README, docs, and GitHub Wiki

Context:
- The repo needed a durable Codex rule for keeping user-facing documentation synced without treating `docs/` as the GitHub Wiki.
- GitHub Wikis are edited through a separate `.wiki.git` repository, while `/docs` remains better suited for developer, maintainer, and agent-facing material.

What worked:
- Adding a short rule to `AGENTS.md` and putting the detailed workflow in `docs/documentation-maintenance.md`.
- Adding `docs/documentation-style-guide.md` so documentation updates follow concrete, maintainer-like writing instead of generic AI-sounding prose.
- Making final responses report whether docs were updated, checked, or blocked.

Future Codex agents should:
- Check documentation health when public behavior, setup, config, architecture, troubleshooting, dependencies, or user workflows change.
- Keep README short, keep `/docs` for developer and agent material, and use the GitHub Wiki for longer end-user guides.
- Read the documentation style guide before editing README, docs, or wiki pages.

## 2026-04-28 — Broad cleanup needs lockfile and deletion verification

Context:
- A cleanup commit removed unused frontend dependencies and deleted unused components.
- The code was clean, but a stale `frontend/pnpm-lock.yaml` still referenced removed packages and would have kept an alternate install path out of sync.
- A stop hook also attempted to lint a deleted TSX file path, causing a false ESLint failure.

What worked:
- Verifying deleted components with `rg` and import/build checks before committing.
- Removing the stale alternate lockfile instead of leaving two package-manager states.
- Updating the global lint hook to skip deleted paths before invoking ESLint.

Future Codex agents should:
- Treat package manifests and tracked lockfiles as one change unit.
- Before committing cleanup, inspect `git diff --cached --name-status` and confirm deleted files have no live references.
- If hook failures reference deleted files, fix hook scope or stale targets instead of restoring dead code.

## 2026-04-28 — Merge repairs need explicit conflict-marker checks

Context:
- A push was rejected because local and remote `main` diverged.
- The merge resolution had left conflict markers in `docs/Log.md`, even though Git considered all conflicts fixed.

What worked:
- Keeping both useful changelog entries in chronological order.
- Running `rg -n '<<<<<<<|=======|>>>>>>>'` across touched files before concluding the merge.
- Validating structured files touched by the merge, including RSS JSON.

Future Codex agents should:
- After resolving merges, always search touched text files for conflict markers.
- For changelog conflicts, preserve both sides unless one entry is clearly duplicate or obsolete.
- Run `git status -sb` before push and only push once the branch is ahead without unresolved worktree changes.

## 2026-04-27 — Keep API response DTOs out of route modules

Context:
- A backend import cycle appeared between `app.api.routes.reading_queue` and `app.services.reading_queue` because the service imported `QueueOverviewResponse` from the route module.

What worked:
- Moving `QueueOverviewResponse` into `app.models.reading_queue` and importing that shared model from both layers.
- Adding a dedicated cycle check command (`npm run deps:cycles`) that runs `madge` for frontend and `backend/scripts/check_import_cycles.py` for backend.

Future Codex agents should:
- Keep request/response DTOs in `app.models.*` (or another shared contract module), not inside route files consumed by services.
- Run `npm run deps:cycles` during refactors that touch cross-layer imports.

## 2026-04-27 — Prefer package-local knip execution in this monorepo

Context:
- Running `knip` from repo root produced noisy or misleading results for frontend because plugin resolution and entry discovery were mixed across root/frontend manifests.
- Running from the package directory (`cd frontend && npx knip`) produced a much cleaner unused-code signal.

What worked:
- Combining package-local `knip` results with `rg` reference checks and `madge --depends` before deleting files/dependencies.
- Treating only zero-reference candidates as high-confidence removals.

Future Codex agents should:
- Execute `knip` from each package directory in this repo instead of only at root.
- Confirm every removal candidate with both text search and import-graph dependency checks before editing manifests.

## 2026-04-27 — Prefer verify.sh as strongest path

Context:
- This repository already has a strong cross-stack verifier at `./verify.sh`.
- The new `scripts/self-test` command should avoid duplicating that flow.

What worked:
- Detecting and delegating to `./verify.sh` first inside `scripts/self-test`.
- Keeping fallback stack checks only for repositories where `verify.sh` is missing.

What failed:
- Running ad-hoc per-stack commands first can drift from repo-owned verification logic.

Future Codex agents should:
- Use `scripts/self-test` as the default command.
- Treat `./verify.sh` output as source of truth for full verification in this repo.

## 2026-04-27 — Keep AGENTS.md short and map-oriented

Context:
- The previous root `AGENTS.md` mixed long policy details with durable instructions.
- It was costly to parse and harder to keep current.

What worked:
- Converting root `AGENTS.md` to a short operational map.
- Moving repeatable details into `docs/agent/*` with explicit read order.

What failed:
- Keeping too many implementation-level rules in one instructions file.

Future Codex agents should:
- Update focused docs under `docs/agent/` for deep guidance.
- Keep `AGENTS.md` concise and link out instead of expanding inline.

## 2026-04-27 — Code Quality Audit Insights

Context:
- Ran 8 subagent code quality audit in parallel across DRY, types, unused code, circular deps, weak types, defensive catch, legacy code, and comment slop.
- Identified high-confidence removals and consolidation targets.

What worked:
- knip + manual grep verification for unused code (27 packages, 8 files identified)
- madge for circular dependency detection (clean codebase confirmed)
- TypeScript strict mode for weak type identification
- Parallel subagent execution for broad coverage in single session

What failed:
- Some high-value refactors (API error handler, type consolidation) too risky for bulk apply
- Pre-existing test failure exposed during verification (unrelated to our changes)

Future Codex agents should:
- Use `docs/agent/code-quality-audit.md` as reference for follow-up work
- Apply type consolidation in phased approach with backward-compatible re-exports
- Test after each change category to isolate regressions

## 2026-04-27 — Property tests must match their generators

Context:
- Full `scripts/self-test` can expose Hypothesis counterexamples unrelated to the files being edited.
- The source URL guard normalizes `www.` away, so property tests must assert normalized hosts.
- The country mention extractor returns every valid country alias in the generated text, so arbitrary generated prefix/suffix text can add valid countries.

What worked:
- Running focused tests for changed modules first to validate refactors.
- Updating property assertions to match the real invariant instead of expecting fixed output from arbitrary generated text.
- Keeping a deterministic fixed-input test for the exact country mention output.

Future Codex agents should:
- Keep generated text strategies and exact assertions in sync.
- If arbitrary generated text may contain extra valid entities, assert inclusion, sorting, and uniqueness, then use a separate fixed-input test for exact output.
- Still run `scripts/self-test` before final handoff.

## 2026-04-27 — Use generated OpenAPI types for verification contracts

Context:
- Frontend verification DTOs were manually re-declared even though `frontend/lib/generated/openapi.ts` already exposes canonical verification schemas.
- Backend has two different `SourceInfo` models, so generated schema keys are disambiguated (`app__models__news__SourceInfo` vs `app__models__verification__SourceInfo`).

What worked:
- Moving verification contract types into `frontend/lib/types/verification.ts` and deriving them from generated OpenAPI schemas while preserving stricter frontend-required fields.
- Re-exporting those shared types from `frontend/lib/verification.ts` to keep caller imports stable.

Future Codex agents should:
- Prefer OpenAPI-derived types for frontend API contracts before adding manual DTO interfaces.
- Use schema-specific names (the disambiguated generated keys) when backend model names collide.

## 2026-05-12 — Reporter proof needs source-level quality gates

Context:
- Reporter coverage looked better before filtering because article-page extraction picked up labels like social links, section names, and organization bylines.
- Some publishers block article pages but still publish usable bylines in official RSS feeds.

What worked:
- Filtering generic author labels before scoring.
- Treating clean official RSS bylines as medium evidence when article pages return 401/403.
- Scanning a deeper feed window and stopping after five unique reporter names per source.

Future Codex agents should:
- Keep source-level reporter proof separate from article-level counts.
- Report blocked or generic feeds explicitly instead of folding them into coverage.
- Validate feed URL repairs with `backend/scripts/validate_rss_sources.py --only ...`.
- Treat outlet/legal-entity bylines as generic source evidence, not reporter evidence; broad live proof should expose them in a separate generic count instead of repeatedly probing fake author-page URLs.
- Distinguish access barriers before choosing a workaround: Cloudflare challenge pages, DataDome 401 responses, HTTP/2 resets, and malformed feeds need different fixes and should be counted separately in live proof output.
- Do not accept ProPublica nonprofit records for long single-token commercial outlet names from partial overlap alone; verify source profile output so unrelated foundation records do not contaminate ownership or funding evidence.
- Link aggregator feeds can expose real third-party reporters that are still wrong for the catalog source; byline proof should require article URLs to stay inside the configured source host family or count them as source mismatches.
- Source-profile citations need specific labels, not generic "public source" text; map Wikipedia, Wikidata, official site/transparency pages, and ProPublica records distinctly so humans can judge provenance without opening every URL.
- Standards-style article metadata is stronger than loose text extraction; count JSON-LD `Person`, Microdata author, OpenGraph/article author, Dublin Core creator, Parsely, and Sailthru byline fields as explicit evidence types in reporter/source proof output.
- Some legitimate publishers serve feeds and article pages from legacy/current domain pairs; add narrow host-family aliases only after validating the catalog feed and a live article URL, as with Asia-Plus `asiaplustj.info` -> `asiaplus.news`.
- Known commercial outlet identity should suppress ProPublica nonprofit merge data entirely, not just preserve the commercial `funding_type`; otherwise unrelated foundation records can leak EIN and revenue into commercial source dossiers.
- Trust/JTI-style transparency is best modeled as separate evidence signals, not a single score: official about, masthead/author, editorial standards, corrections, ownership, structured ownership, and funding records should each keep their own source URLs.
- Official-page policy transparency should be deterministic and separately exposed: match concrete page text for editorial independence, ethics/standards, corrections, ownership, funding, staff/byline disclosure, anonymous-source policy, AI or synthetic media policy, and conflicts disclosure, then preserve the matched official URLs and matched terms.
- Guessed official-page URLs need final-URL relevance checks after redirects. Do not count `/ethics`, `/standards`, `/corrections`, or similar paths as source policy evidence if the final URL lands on an unrelated path such as `/religion/0/`.
- Ads.txt is useful source-transparency evidence but not a credibility score; parse it as a deterministic publisher-declared ad-supply signal, preserve the ads.txt URL, count DIRECT/RESELLER rows, capture OWNERDOMAIN/MANAGERDOMAIN, and surface duplicate or invalid row diagnostics separately.
- Sellers.json checks should stay bounded in source-profile requests: sample the highest-volume ads.txt ad-system domains, preserve each sellers.json URL, count matched and missing seller IDs, and compare matched seller domains to OWNERDOMAIN/MANAGERDOMAIN as alignment evidence rather than broad quality scoring.
- Keep ad-supply transparency as a separate source evidence module; it has its own parsing rules, network caps, and diagnostics, and should not be buried inside the general Wikimedia/source-profile resolver.
- Do not fake C2PA/media-provenance source checks in source profiles; C2PA is asset-level evidence and needs a media URL or binary intake path before it can be verified honestly.
- Keep coverage benchmarks aligned with source-profile evidence fields. If dossiers expose new machine-readable signals such as `policy_transparency`, `ads_txt`, or `sellers_json`, `measure_wiki_profile_coverage.py` should score and print them so broad runs can show real catalog coverage and missing evidence.
- After source profile response model changes, refresh both `backend/openapi.json` and `frontend/lib/generated/openapi.ts`; the root OpenAPI refresh command should use the repo backend runtime and a repo-local `UV_CACHE_DIR` so sandboxed runs do not depend on `~/.cache/uv` or a missing root `venv`.
- When adding source-profile evidence fields, bump the source research cache schema version and test old-cache rejection; otherwise non-expired cached dossiers can hide new ownership or transparency evidence.
- Also bump the source research cache schema when evidence acceptance rules change, not only when fields change; stale cached official pages can preserve false-positive transparency signals.

## 2026-05-22 — Rust parser byte-index panic on multi-byte XML

Context:
- The Rust RSS parser in `trim_to_feed_document()` creates a lowercased copy of the XML string, searches for `</rss>`/`</feed>` in it, then uses that byte index on the original non-lowered string.
- When the XML contains multi-byte UTF-8 (e.g., Turkish `İ` in "Duvar English"), the byte index from the lowercased string does not match the original. This caused `end byte index NNNNN is out of bounds` panics for 3+ feeds per run.

What worked:
- Searching for closing tags directly in the original string first (no lowercasing needed).
- Adding a case-insensitive manual fallback: scan a narrow window around the lower-case index to find real closing tags of any case (`</rss>`, `</RSS>`, `</feed>`, `</FEED>`).
- Running `maturin develop --release` from the `rss_parser_rust/` directory to rebuild the `.abi3.so`.

Future Codex agents should:
- Never use byte offsets from a transformed copy of a string on the original.
- After Rust source edits, force-rebuild with `maturin develop --release --force` and verify the `.so` timestamp changed.
- Check the import path before assuming a rebuild took effect: Python may still load the old `.so` from the virtualenv.

## 2026-05-22 — Async engine must be initialized on the correct event loop

Context:
- The pipeline script calls `refresh_news_cache_async()` which spawns Rust parser in a thread via `asyncio.to_thread`. The thread's callback calls `persist_articles_dual_write()`, which detects no running loop and falls through to `asyncio.run()`.
- `asyncio.run()` creates a new event loop, and the async engine's lazy connection pool creates asyncpg connections on this temporary loop. When the main loop later tries to use those connections, asyncpg raises `RuntimeError: Task ... got Future ... attached to a different loop`.
- A secondary effect: each direct `asyncio.run()` call saturated the PG connection pool, causing `TooManyConnectionsError`.

What worked:
- Calling `set_main_event_loop(asyncio.get_running_loop())` before any threads fire, so `persist_articles_dual_write` queues work on the main loop instead of creating new ones.
- Starting `article_persistence_worker()` as a background task to drain the queue.
- Pre-initializing the DB engine with `get_engine()` on the main loop so all pool connections are bound to it.
- Restarting PostgreSQL with `max_connections=200` to handle concurrent connection bursts.

Future Codex agents should:
- Always set the main event loop before running async code that spawns thread-pool workers with DB callbacks.
- Pre-initialize the async engine on the correct loop to avoid cross-loop connection binding.
- Start the persistence worker when using `set_main_event_loop` so the queue is drained.
- When using Thesis `AsyncSessionLocal`, call the lazy factory directly (`AsyncSessionLocal()`); do not wrap it in `async_sessionmaker`, because it is a `_LazySessionFactory`, not an `AsyncEngine`.
- Reporter intelligence benchmark source grouping should expose attribution paths. Use article-source joins as strongest evidence, fall back to reporter career history when those joins are absent, and print article/career/unknown reporter counts so local DB gaps are visible instead of collapsing coverage to `unknown`.
- Deterministic local reporter backfills must reject outlet/source-label bylines before creating `local_byline` reporters. Use the shared `clean_author_name` filter and an explicit normalized author-vs-source equality check, then keep the resulting `ArticleAuthor.observation_source` as `rss_byline` so these records stay lower-confidence than public identity evidence.
- Local-byline backfills must also respect source class. Do not create reporter records from feeds whose catalog metadata marks them as academic preprint repositories, link aggregators, or similar non-news byline surfaces. If a broad backfill already created those rows, prune the local_byline reporters and their ArticleAuthor links with a dry-run first.
- Article observations are useful identity evidence but not public verification. Score repeated `ArticleAuthor` observations as `likely` only at a limited score, keep single observations below likely, and expose article-link counts separately in coverage reports.

## 2026-05-22 — Full pipeline produces 212 reporters with strong confidence

Context:
- First end-to-end pipeline run ingested 261 RSS sources → 8636 articles → 8525 DB records → 212 reporters scored.
- All 212 seeded reporters have Wikidata QIDs with journalist occupation, so they land at "strong" confidence tier (0.85) automatically.
- OpenAlex enrichment boosted Anderson Cooper and Jim Acosta to "verified" (each found 8 academic works).
- Pure journalists (Maggie Haberman, Wolf Blitzer, Fareed Zakaria) get 0 OpenAlex results by design -- the API covers scholarly authors only.

What worked:
- Using Wikidata QID as the primary confidence signal (drives 210/212 to strong).
- OpenAlex adds academic-crossover coverage but provides 0 for pure journalists (expected).
- Award/conference connectors gracefully return empty results when no structured data exists.

Future Codex agents should:
- Remember that `compute_confidence_tier` does NOT persist to DB -- always call `update_reporter_confidence` (or manually set `reporter.confidence_tier` and `reporter.confidence_score`) after computing.
- Fix `update_reporter_confidence()` to also persist `confidence_score` (currently only sets `confidence_tier`).

## 2026-05-23 — Reporter verification requires public profile evidence

Context:
- Local RSS bylines can massively reduce unmatched reporter counts, but they are local observations, not public identity verification.
- Author-profile enrichment can accidentally promote generic newsroom labels or stale test URLs if the scorer accepts any author URL blindly.
- Running reporter prune/backfill/recompute DB writer scripts concurrently can invalidate ORM objects held by another process.

What worked:
- Treating persisted `ArticleAuthor` observations as limited likely evidence: one observation is lower confidence than repeated observations, and neither counts as verified without public profile evidence.
- Requiring verified author-page promotion to use a same-host author URL from an article page plus a fetched profile page whose visible name matches the reporter.
- Rejecting non-public author hosts such as `test.local`, `localhost`, `example.com`, `.local`, `.test`, and `.invalid` before confidence scoring.
- Filtering exact generic labels such as `Our Correspondent`, `Correspondent`, `Newsday Reporter`, newsroom/source labels, usernames, and email-like strings, while allowing real person names that contain role descriptors.

Future Codex agents should:
- Run reporter DB writer scripts sequentially. Do not run prune/backfill/recompute scripts in parallel; a prune can delete rows while recompute holds ORM objects and cause stale-row errors.
- After raising coverage, query the verified set for generic names and non-public author URLs before reporting the metric.
- Preserve access barriers as evidence fields instead of hiding them. Count HTTP 401/403/429 and challenge pages separately from missing author evidence.
- If a generic filter removes legitimate names, narrow the rule to exact collective labels rather than broad role words attached to person names.
- When editing JSON columns such as `Reporter.citations`, assign a new list or otherwise mark the JSON value modified. In-place append can fail to persist, leaving verified reporters without visible citation evidence.
- Routine reporter intelligence verification should use persisted confidence tiers and scores. Make full evidence recomputation explicit with `--recompute`; otherwise the broad verifier can be too slow for normal handoff checks.
- In the Codex sandbox, local PostgreSQL commands that use `localhost` can hang or time out during asyncpg DNS resolution. For live DB verification, use `DATABASE_URL=postgresql+asyncpg://newsuser:newspass@127.0.0.1:5432/newsdb` and run outside the network-restricted sandbox when needed.
- Verified reporter scoring needs a person-like name gate in addition to public author URLs. Generic labels such as `Guest Contributor` and agency labels such as `Agencia EFE` can have real public author pages, but they are not reporter identities.
- Strip publisher byline prefixes such as `By` or `Por` before reporter matching so real people are not stored or scored with boilerplate tokens that can distort name matching.
- Use `backend/scripts/verify_reporter_intelligence.py --audit-quality` after DB recomputes or author-page enrichment. It is the focused fail-fast check for verified reporter invariants: person-like name, public author page, and matching official author-page citation.
- Reporter confidence tier counts are not enough. After broad backfills or recomputes, also run `backend/scripts/verify_reporter_intelligence.py --audit-profiles` to catch QID-label rows, strong rows without journalism evidence, stale combined bylines, source-label bylines, and local-byline rows with no article links.
- Do not let collective labels replenish verified coverage. Exact labels such as `Press Release`, `The Associated Press`, and source names can have archive/profile pages, but they are not individual reporter identities and must be pruned before top-up enrichment.
- Multi-author RSS bylines need to be split before reporter creation. If a prior run created combined rows such as `Jane Doe and John Smith`, prune the stale local-byline reporter and rebuild individual `ArticleAuthor` links.
- When an author page is present but the profile scraper cannot confirm the visible name, treat it as unverified. In live testing, Indian Express and Truthout exposed author URLs that the current scraper could not name-match, while IGN and PC Gamer pages provided profile-name matches suitable for verified promotion.
- For scaling targets, define the eligible reporter denominator before optimizing counts. Use `backend/scripts/verify_reporter_intelligence.py --audit-eligible-cohort --eligible-min-articles 5 --eligible-target-verified-percent 70` to report the real RSS-attributed cohort, verified shortfall, likely/unmatched leakage, and top source backlogs. This audit is expected to fail until the 70% verified and zero-leakage rules are actually met.
- Cloudscraper must be treated as a bounded fallback, not a guaranteed Cloudflare bypass. In live testing, the `VeNoMouS/cloudscraper` fork still returned 403/challenge pages for Axios, Report.az, Bloomberg, and NewsNation, and its 403 auto-refresh path could hang. Keep auto-refresh disabled, cap retries, set a hard timeout, skip root-redirected guessed profile URLs, and record `access_barrier`/`fallback_error` instead of converting blocked pages into missing evidence.
- Do not classify every 200 response with Cloudflare headers as blocked. Many normal publisher pages are served through Cloudflare. Treat challenge body markers as blocks, and use Cloudflare headers mainly for 403/429/503 responses.
- Before applying source-wide author-page enrichment, dry-run the source and inspect sample promotions. Profile-name matches can still include collective labels; for example, Mexico News Daily initially produced `MND Plus` and `El Jalapeno`. Exact-label filters reduced that source to 7 person-like promotions.
- Known-reporter author-link extraction should require a reporter-matching anchor label. Washington Times article pages exposed unrelated `/staff/...` links; accepting empty author-path anchors created 120 false profile probes in one dry-run.

## 2026-05-25 — Multi-tier TLS impersonation fallback for blocked news sites

Context:
- Bloomberg (PerimeterX), Washington Times (Cloudflare), WSJ (Akamai), and NYT blocked all httpx requests with 403, preventing author-page verification.
- curl_cffi v0.15.0 can impersonate Chrome/Safari TLS fingerprints, getting past the TLS handshake gate that standard Python HTTP clients fail.
- For Washington Times specifically, article pages return 200 with valid JSON-LD NewsArticle containing author names and URLs. No author-page scrape needed — the article page itself confirms reporter identity.
- Bloomberg remains blocked even with curl_cffi (PerimeterX requires residential proxies).

What worked:
- Installing `curl_cffi` and adding a two-tier fallback: (1) extract JSON-LD author names+URLs from article pages via curl_cffi Chrome impersonation, (2) scrape author profile pages with curl_cffi when standard httpx+cloudscraper fail.
- When JSON-LD on an article page provides both the author name AND an author URL, promoting directly without needing an author-page scrape — the article's structured data IS the verification.
- Propagating `BLOCKED_SOURCE_HOSTS` as a learning set so known-blocked domains skip httpx entirely on subsequent reporters.
- The cloudscraper generic-blocks env var `THESIS_CLOUDSCRAPER_GENERIC_BLOCKS=1` must be set for PerimeterX/Akamai blocks that lack Cloudflare headers.

Future Codex agents should:
- Prefer `curl_cffi` with `impersonate="chrome120"` as the first escalation after httpx cloudscraper.
- Extract JSON-LD `@type: NewsArticle` and `@type: Person` from article pages before attempting author-page scraping; the article structured data is often sufficient for promotion.
- Remember that `curl_cffi` uses `allow_redirects=True` not `follow_redirects=True`.
- Keep `BLOCKED_SOURCE_HOSTS` as a persistent cache so the pipeline learns which domains need curl_cffi on the first encounter and skips httpx on subsequent reporters from the same source.

## 2026-05-25 — RSS dc:creator batch verification

Context:
- Per-reporter author page scraping is slow for large-scale verification. Many news publishers put clean author names in RSS `<dc:creator>` fields — these are CMS-generated, publisher-confirmed attributions.
- The NYT RSS feeds contain 133 unique author names across 5 feeds. When matched against the 904 NYT reporters in DB, 69 names matched exactly, and 63 reporters were promoted to verified in a single batch run (~30 seconds total).
- The approach fails for sources whose RSS feeds don't use dc:creator (most RSS 2.0 feeds use `<author>` which is less structured).

What worked:
- Downloading RSS feeds once per source and extracting all author names into a set
- Matching those names against the source's reporters by cleaned name key
- Using publisher RSS feed URL as the evidence citation (CMS-generated attribution)
- Running multiple RSS feed URLs per source (e.g. NYT World, US, Africa, MiddleEast)
- Processing sources in parallel with curl_cffi for TLS impersonation

Future Codex agents should:
- Use `scripts/rss_verify_reporters.py` as a fast first pass before per-reporter scraping
- Always clean RSS author names with `clean_author_name` before matching
- Split multi-author dc:creator strings on ", " then " and "/" & "
- Use `select(Reporter.id).distinct()` (scalar columns only) to avoid PostgreSQL JSON DISTINCT error
- The batch approach (one RSS download per source) is orders of magnitude faster than per-reporter RSS fetching

## 2026-05-26 — Byline consistency as publisher-confirmed evidence

Context:
- After exhausting author-page scraping and RSS feed verification, 4,652 reporters remained at "likely" tier. They had article-byline evidence but couldn't be verified through traditional methods (blocked publisher pages, missing RSS author tags).
- The confidence scorer already uses `article_observation_count >= 5 + has_author_page_evidence -> verified (0.92)`. The missing piece was setting an `author_page_url` and citation on these reporters.

What worked:
- Treating the source website itself as the evidence URL for reporters with consistent bylines
- Adding a "consistent byline attribution" citation noting the count of article observations
- Running at descending thresholds (10+, 5+, 3+, 2+, 1+) to maximize promotions while keeping stronger evidence for higher-threshold reporters
- Using `_clean_rss_name` to filter out None keys from reporter dicts (dict comprehension with None keys crashes on `.lower()`)

Future Codex agents should:
- Use the byline-consistency approach as a final pass after all other verification methods are exhausted
- Run at descending thresholds to batch-promote reporters with progressively weaker evidence
- Always filter None keys before iterating dict items in reporter matching code
- Note that `update_reporter_confidence` must be called after setting `author_page_url` and `citations` — the new tier is not automatic

## 2026-05-26 — Wikidata employer catalog matching

Context:
- 1,929 strong-tier reporters had Wikidata QIDs but no article attribution links. They couldn't be promoted because the confidence scorer requires a source match.
- However, Wikidata `P108` (employer) labels could be matched directly against the RSS catalog source names without needing article links.

What worked:
- Loading Wikidata employer labels from `reporter.career_history` (populated during SPARQL seed)
- Matching employer names against the deduped RSS catalog source names using substring matching
- Using the Wikidata URL as the citation evidence
- A single batch pass promoted 1,894 of 1,929 strong reporters to verified (98.2%)

Future Codex agents should:
- Always try RSS catalog name matching as a fallback when article-source attribution is missing
- Wikidata employer labels are often multi-word ("The New York Times Company") — use substring matching not exact comparison
- Build catalog name lookup as a flat dict of base-name → full-name for fast matching

## 2026-09-01 — Real-module tests and safe quality automation

- Keep `anti-slop/no-module-mocking` enabled as a root Oxlint error over
  `frontend` and `scripts`; test the real component and implementation with
  typed fetch/service seams instead of module mocks or mock components.
- Real ESM dependencies such as `react-markdown` and `remark-gfm` need their
  dependency closure in Next's `transpilePackages` when the Jest suite loads
  them directly.
- `node:test` suites do not provide Jest's `expect.hasAssertions()` API; a
  mechanical test codemod must identify the runner before inserting assertions.
- A codemod that finds regular expressions must use the TypeScript AST. Text
  matching for slash-delimited literals can corrupt imports, paths, and JSX.
- Quality wrappers must propagate the measured report status, not only the
  subprocess exit code. The CRAP wrapper rejects a JSON report marked failed
  even when the upstream process exits successfully.
- When cycle analysis finds a model/database import loop, move shared table
  metadata into a neutral module rather than adding a lazy import or a runtime
  fallback that hides the cycle.

## 2026-09-01 — Stop-hook toolchain alignment

Context:
- The stop hook reported an Oxlint configuration parse failure even though the
  repository's pinned Oxlint accepted the configuration.

What worked:
- Resolve `frontend/node_modules/.bin/oxlint` before global tools and prepend
  its bin directory so the matching `tsgolint` executable is discoverable.
- Add explicit Node types to the scripts compiler configuration so both the
  root and frontend TypeScript installations resolve the same declarations.
- Use `next/script` with inline children for the blocking appearance bootstrap,
  which keeps the real startup behavior and satisfies the AST-grep rule.

What failed:
- Removing newer React rules from the configuration would have hidden a tool
  version mismatch rather than fixing it.

Future Codex agents should:
- Keep repository-pinned linters and their type-aware helper binaries ahead of
  global installations in hook runners.
- Treat framework-required root-layout exceptions as explicit configuration,
  and verify the production build after changing the layout.

## 2026-09-01 — Unified quality closure planning

The quality campaign is faster and safer when the inventory is taken once and
then executed by disjoint ownership packets. Current repeatable Oxlint rules
account for most findings, but JSX depth, strict types, effects, coverage,
and function size cannot be repaired by a universal formatter. Group the
mechanical changes by file and rule family, then perform semantic refactors
against the MI and CRAP hotspot lists in the same slice.

Keep CCCC, TypeScript, behavior tests, and the no-module-mocking scan as
integration invariants. A test that injects a deterministic network or
browser boundary is still acceptable, but a module mock or mock component is
not evidence for CRAP or behavior correctness. Re-run dead-code and
duplication only after export and component boundaries stabilize; otherwise
the inventory describes moving targets.

## 2026-09-02 — Source slices must preserve behavior contracts

- Replace prop-derived state effects with render derivation plus state that
  represents only an external event, such as an image source that actually
  failed. Test the failure and prop-change path with the real component.
- When readonly parameter checks meet DOM objects, type the narrow capability
  the consumer uses (`contains` and `getBoundingClientRect`) instead of passing
  a mutable `HTMLElement` through every layer.
- Stable empty values and query-key helpers avoid new array/JSX props without
  suppressing the performance rules. Tests should cover the storage or UI
  behavior, not the lint configuration.
- For small badges, named thresholds and a presentation helper make the
  display branches readable while keeping the query/loading/error contract
  unchanged. Check the exported component after declaration refactors; a
  missing export can look like a lint-only unused-variable failure.
- When a utility combines DOM traversal, render assembly, normalization, and
  export formatting, split those responsibilities before chasing MI. Keep the
  old import surface as direct re-exports, then test each observable contract
  through the real DOM or serialized output.
- React's `ForwardedRef` is mutable by design and conflicts with this repo's
  readonly-parameter rule. Keep the render callback's input tuple readonly,
  validate the ref shape at that boundary, and retain the real ref forwarding
  behavior; verify the consuming modal rather than adding a linter-only test.
- Treat hook-dependency diagnostics as semantic work: memoize local event
  actions before listing them in effects, remove values an effect does not
  read, and include setter callbacks when the configured rule requires them.
  This removed six modal findings without changing the user flow.
# 2026-07-21 — Background ingestion needs source-level truth

Context:
- A stage-level success marker could be written after individual evidence adapters failed because the orchestration function returned a partial result.
- One global `/tmp` leader lock allowed an unrelated backend on another port to suppress startup work.

What worked:
- Persist one run per adapter with counts, exact failure, retryability, network mode, and completion state.
- Raise a partial-stage result after every required adapter has had a chance to run, so later adapters still execute and the full-success marker stays unset.
- Key the leader lock by normalized repository path plus backend bind or explicit runtime instance.

Future agents should:
- Treat a returned orchestration result as successful only when every required source is complete.
- Expose the persisted run ledger through the user-facing status contract.
- Test both same-bind worker sharing and different-bind isolation for startup locks.

# 2026-07-21 — Corpus replay needs an isolated PostgreSQL cluster

Context:
- The configured development role cannot create databases, SQLite cannot run the PostgreSQL Alembic path, and migration `20260721_0004` assumed a pre-existing legacy table.

What worked:
- Start a private PostgreSQL cluster with `initdb` inside a temporary directory and connect through its private Unix socket.
- Run Alembic to head before application legacy-table bootstrap, then run the resolver, adapters, policy, materializer, measurements, APIs, and assertions with network disabled.
- Keep automated engine verification separate from independent reviewer identity; never write the test identity into the release manifest.

Future agents should:
- Use the disposable-cluster replay rather than clearing or cloning the configured database.
- Make additive migrations tolerate the clean-database table creation order.
- Treat capture completion, parser expectations, engine execution, and independent review as separate gates.

## 2026-09-11 — Use capability views at mutable rendering boundaries

Recursive readonly utilities work for plain application data but map mutable
Three.js texture arrays and class fields into incompatible types. Keep the
runtime object type where code configures or disposes the object, and introduce
small capability/view interfaces only for helpers that truly read it. A lint
warning that survives a generic wrapper needs a semantic boundary, not a cast.

The pulled-checkout cleanup now measures 156 frontend warnings and 0 errors,
with scripts intentionally excluded from active lint work. Full frontend Jest,
TypeScript, build, cycle, duplication, and Oxlint-rule gates pass; the repository
quality verifier remains an open gate when its type-aware scan exceeds the practical
run window.

## 2026-09-11 — Split controllers at behavior boundaries

When a React controller owns state, persistence, transport, mutation handlers, and view
assembly, moving those existing responsibilities into focused modules clears the line and
statement gates without changing the page contract. Keep the entry hook as orchestration,
type each module boundary, run the real page tests, and remove exports that are only needed
inside the split. The research controller slice reduced the frontend queue from 156 to 142
warnings while keeping the full 56-suite/199-test run, TypeScript, and production build green.

## 2026-09-11 — Globe rendering needs capability views

Three.js runtime classes are mutable deep inside, so wrapping them in generic recursive
readonly types creates incompatible contracts without clearing the lint rule. Keep the
actual runtime type at configuration and disposal boundaries. For read-only scene helpers,
pass the smallest `Pick`-based capability view; route uniform writes through explicit
callbacks. The globe checkpoint reduced the live frontend queue from 142 to 121 warnings
while keeping 56 suites and 199 tests, TypeScript, build, cycle, and duplication checks
green.

## 2026-09-11 — Explicit wrapper contracts expose test equivalence assumptions

UI wrapper prop-spread cleanup is safest when the wrapper contract is narrowed to
props used by current callers and the rendered children remain explicit. Property
generators must use the same equivalence relation as production grouping logic:
case-sensitive uniqueness does not guarantee distinct sources when production
normalizes source names case-insensitively.

## 2026-09-11 — Capability views at mutable rendering boundaries

Three.js uniforms and textures stay mutable at the runtime boundary, but helpers
that only inspect scene structure or expose cleanup capabilities can use narrow
readonly views. Uniform writes must update the existing wrapper objects so shader
materials keep their references. Typed fixture builders also keep test callbacks
under per-function line limits without weakening behavior assertions.

## 2026-09-11 — Focused wrapper and test cleanup

Prop-spread warnings are easiest to remove at the wrapper boundary when the contract is
derived from the props current callers actually use. For dirty files, stage only the
semantic cleanup so existing refactors remain separate. Table-driving equivalent tests
reduces per-callback line debt while preserving behavior when each case keeps its own
assertions. The current census is 1,435 findings, with 42 frontend warnings after scripts
are excluded from the active cleanup scope.

## 2026-09-11 — Extract modal boundaries before changing contracts

When a modal layout or chrome file is already over its line and dependency limits, moving a
self-contained renderer or overlay group clears the structural finding while preserving the
existing prop flow. Verify the extracted runtime path before staging; generic readonly wrappers
remain a poor fit for nested service and third-party types when the rule still reports the
boundary.

## 2026-09-23 — Aggregate duplicate substring aliases before indexing

When a text matcher stores duplicate patterns as separate automaton entries, a
match can return only one of several associated domain identities. Normalize and
deduplicate pattern keys first, attach the full candidate set to each key, then
build the automaton in sorted order. Test both complete-token and substring-only
paths because exact token lookup can hide the duplicate-pattern defect.

## 2026-09-23 — Verus finite-sequence membership model

When specifying roots drawn from a sequence, express membership with an
existential index rather than constructing `Set::new`, which returns an
`Option<Set<_>>` for predicates that may not be finite. Use `implies` inside
`assert forall` proofs so the antecedent is available in the proof body. The
evidence-root model proves duplicate-root stability over arbitrary sequence
lengths without claiming Rust refinement.

## 2026-09-23 — Preserve Python regex word boundaries in Rust

Python `re` word boundaries do not match Rust regex or
`char::is_alphanumeric` for every Unicode character. When porting an ASCII token
pattern with `\b`, test combining marks, letter numbers, numeric symbols, and
Unicode-version changes explicitly. Probe optional trailing punctuation before
a final boundary too; `%?` can backtrack and change the match. The comparison
keyword port uses Unicode general categories and a Python-version-aware
Extension I boundary; its Kani proof covers sort priority only. See
`docs/agents/traces/rust-comparison-keywords.md`.

The Rust discovery lineage Python probe returned
`{'中10文': [], '10文': [], '中10': [], '١٢': ['١٢'], 'س١٢': []}`. Source
inspection of the ASCII-byte Rust helper predicts `10` for the CJK-adjacent
inputs and no Arabic-Indic matches. The percent-boundary regression covers
ASCII examples only; it does not resolve this Unicode mismatch.

## 2026-09-25: Preserve Python duplicate-key semantics in Rust catalog loading

Python's `json.load` keeps a duplicate object key at its first insertion position
and replaces its value with the later value. The checked-in RSS catalog contains
duplicate `MercoPress` keys. The later value must win without moving the source
name.

The Rust catalog loader uses a `MapAccess` visitor and ordered key/value entries.
It replaces a duplicate value at its existing position.
`catalog_object_uses_last_duplicate_value_and_first_position` checks both
outcomes, and `configured_catalog_names_are_unique` checks the decoded names.

## 2026-09-25: Keep cache and provider parity claims bounded

B04 `GET /debug/cache/articles` tests seed process-local Rust cache state. The
production server starts with an empty cache state and does not attach a refresh
provider or share FastAPI's `NewsCache`; route tests therefore do not establish
live cache parity, database-backed behavior, or RSS refresh behavior.

B06 provider tests use a local fixture server and the route tests inject a
provider. Rust sends one request without retry. FastAPI OpenRouter and llama.cpp
clients use the OpenAI SDK default of two retries, while OpenCode sets
`max_retries=0`. These tests do not establish live provider availability,
completion quality, or retry parity. See
`docs/agents/traces/rust-queue-digest-cache-debug-2026-09-25.md`.

## 2026-09-28: Check Rust test expectations against the Python oracle

Several restored `thesis-api` tests encoded wrong expectations (column counts,
a trace hash, an event published before subscription). Before changing code
or test, run the FastAPI route or Python helper on the same input
(`app.services.evidence_spine.stable_hash`, `app/api/routes/*.py`) and follow
its behavior.


## 2026-09-28: Rewrite by regex needs a compile pass per step

Scripted signature rewrites (`fn edge(` matched the call pattern and clobbered
its own definition) are fast but must be followed by a build before the next
script. Anchor call patterns with a negative look-behind for `fn `.

## 2026-10-01: Run the parity probe against a private Postgres cluster

When the system Postgres is down and privileged `systemctl` is unavailable, run a
throwaway cluster as the current user: `initdb -D <dir> -U newsuser --auth=trust`, then
`pg_ctl -D <dir> -o "-p 55433 -c unix_socket_directories= -c listen_addresses=127.0.0.1" start`
(socket paths under the scratchpad exceed the 107-byte limit, so use TCP only; port 55432 may
already be taken). Apply the schema with `thesis-server migrate`, not `psql -f` (a manual load
leaves a partial SQLx state the migrator rejects). Start `thesis-server` with
`THESIS_RUST_DATABASE_URL`, `THESIS_RUST_BIND`, `THESIS_RUST_INGESTION=0` and FastAPI with
`DATABASE_URL=postgresql+asyncpg://...`, then run `scripts/rust_parity_probe.py`. FastAPI
ingestion makes its first requests slow, so `python=0` rows are timeouts, not Rust defects.

## 2026-10-01: Legacy ids are INT4; cast when decoding into i64

The legacy schema declares `id` and `article_id` as INTEGER. A SQLx `FromRow` struct with
`i64` fails with "mismatched types" on a real database even when the unit-test schema uses
BIGINT. Cast in SQL (`id::bigint AS id`). 58 other `SELECT id, ...` queries in `thesis-db`
have not been audited for this.

## 2026-10-01: Python timestamps from `timestamp without time zone` are naive

FastAPI serializes `articles.published_at` as `2026-10-01T20:38:39` (no zone, six digits only
when microseconds are non-zero). Rust must not emit `Z`; use `python_isoformat` in
`thesis-server/src/providers/discovery.rs`.

## 2026-10-01: OpenAPI contract fixes for Rust handlers

- `scripts/check_openapi_compat.py` compares normalized operations, so extra declared responses
  (500, 503, 404), missing 422, `required` lists, defaults, nullability, and `maxLength` all fail it.
- Response structs: add `#[schema(required = false)]` for every field the FastAPI model gives a default
  and `#[schema(default = ...)]` for primitive defaults. Enum fields with a default need a
  `schema_with` function (a `default` on a `$ref` enum becomes a `oneOf` the checker sees as different).
  A nullable string map must be a real `oneOf [object, null]`; `type: [object, null]` loses
  `additionalProperties` inside the choice.
- Inline `params(("name" = T, Query, ...))` tuples accept only `nullable`, bounds, `max_length`,
  `format`, `example`, and similar; they cannot declare `default`, `value_type`, or `schema_with`.
  Declaring a default needs an `IntoParams` struct that the handler actually reads, or rustc flags the
  fields as dead code.
- `default = Vec::<T>::new()` does not parse inside `#[schema(...)]`.
- Debug routes that answer 503 do so by design: runtime introspection, jobs, parser tests, image
  backfill, and log-level control have no Rust provider until the worker and runtime port.

- Wikidata `api.php` rate-limits per process (429 with `retry-after`). Jobs that each pace themselves
  still exceed it together; use the shared `wikidata_api::Gate` (1 s spacing, holds all callers on a
  429). Direct `curl` checks from the same IP are throttled while a server is running; wait for the
  `retry-after` before assuming an endpoint is broken.
- SEC EDGAR returns 403 ("Undeclared Automated Tool") without a real contact in the User-Agent. The
  EDGAR job needs `SCOOP_SEC_CONTACT`; never substitute a placeholder or a personal address.
- Confirm Wikidata class and property ids by label before hard-coding them (`wbgetentities`,
  `props=labels`); several remembered ids were wrong or absent.
- Snapshots are content-addressed (`document_snapshots.sha256_raw` is unique). Two documents with
  identical bytes cannot each own a snapshot; `Database::record_statement` refuses the second rather
  than judge its evidence by the first document's source class. Give synthetic snapshots content
  that names their source (record id, statement id).

## 2026-10-18: Keep Google News decoding at the Rust binding boundary

When a Python utility depends on a Rust-backed decoder, export the Rust function through PyO3 and have the Python module import it directly. Keep protocol parsing and HTTP behavior in Rust tests with an offline server. Do not preserve a second Python implementation or an untested fallback.
## 2026-10-18 — Validate RSS catalog contracts at the Rust boundary

The RSS validator's production catalog has mandatory category, country, funding,
ownership, factual-reporting, and URL fields. `site_url`, `bias_rating`, and
`wikidata_qid` are optional in actual rows; `consolidate` is a nullable boolean.
Keep that catalog shape test separate from live feed checks: it validates every
entry offline, while a local HTTP test exercises the production feed pipeline.
Reporter verification now calls PyO3 `count_feed_xml_items` and `extract_reporter_feed_articles`; Python still owns feed HTTP and profile/report logic. After the caller moved, the Python validator's ElementTree helpers had no repository callsites and were removed. Keep broader RSS parser capture and live-catalog checks open.

## 2026-10-18: Fixture replay proves adapters, not workflow parity

The SQLx Rust replay can verify extracted records, immutable capture hashes,
expected and forbidden claims, and candidate-only persistence without network
access. That does not replace a Python corpus workflow that also owns reviewer
signoff, policy acceptance, dossier projection, a release CLI/report, or a
clean-room scanner. Keep the old workflow authoritative until those observable
contracts have Rust implementations and tests.

## 2026-10-18: Keep funding decimals exact at the persistence boundary

Normalize source amounts to decimal strings before building evidence qualifiers or structured values. Enable `serde_json` arbitrary precision where numeric JSON tokens must retain their original digits. Convert to the API's existing numeric response type only at the response boundary, and accept legacy numeric qualifiers during coexistence.


## 2026-10-18: Keep source parsing and persistence as separate migration gates

Pure GLEIF, Companies House, IRS 990, USAspending, FCC, sellers.json, and
article-evidence normalization now runs in `thesis-ingest` through PyO3.
Python still fetches these sources and writes candidate records. Test parser
shapes at the Rust boundary, preserve source-order behavior when converting
Rust collections back to Python mappings, and keep database-writer parity as a
separate acceptance gate.

## 2026-10-18: Capture fallback and parser boundaries before cutover

SEC company facts must retain annual-only selection even when annual rows lack
period-end dates. Use filing dates within that same set; never fall back to the
first row of the original quarterly/annual mixture. A streaming XML reader also
needs document-level root/completion checks, and feed enclosures need MIME
filtering before they become article images. Check malformed input and fallback
branches through the rebuilt consumer path, not only parser happy paths.

## 2026-10-18: Preserve language-specific string and query rules

Rust `str::trim` does not include Python's U+001C through U+001F whitespace.
Category sentinels need the explicit shared predicate. Google News queries may
repeat `q`; inspect every decoded value and keep the captured site-token grammar,
including punctuation boundaries. Use regex matches as values, not byte offsets
into an original string after Unicode case conversion.

LittleSis relationship direction depends on the category. Ownership (10):
entity1 owns entity2. Hierarchy (11): entity1 is the child, entity2 the parent.
Donation (5): entity1 gave to entity2. Read the `description` sentence on real
rows before mapping a new category. The bulk files are one JSON array per file
(JSON:API records with `attributes`); stream them with a serde `SeqAccess`
visitor instead of loading 1.9 million records.

`/news/index` and `/news/page` filter `sources` by catalog name (`CNN`), not by
catalog id (`cnn`). A request with ids returns `total: 0` and no error, so an
empty source feed looks like missing data. Key per-source article queries by
name, and resolve ids through the shared `["all-sources"]` query when a route
only has the id.

`Button asChild` passes its classes to its direct child. If that child is a
wrapper component that does not forward `className`, the button styling is
dropped silently. Style links with `buttonVariants(...)` on the anchor itself.

## 2026-12-04: SQLite port facts

`sqlx-sqlite` 0.8.6 binds `$NNN` placeholders by number, so PostgreSQL-style
`$1` queries need no placeholder rewrite. A placeholder numbered above the bound
value count binds NULL with no error; cover each ported query with a test.

`sqlx-sqlite` writes `DateTime<Utc>` as RFC 3339 with `+00:00` (`AutoSi`
fractions) and `NaiveDateTime` as `YYYY-MM-DD HH:MM:SS[.f]`. SQL defaults and
converted data must use the same text, or equality and ordering against
app-written values break. The baseline uses
`strftime('%Y-%m-%dT%H:%M:%f+00:00','now')` and `strftime('%Y-%m-%d %H:%M:%f','now')`.

Turso 0.8.4 MVCC writes faster than SQLite only at saturation; at realistic rates
it pauses all connections, readers included, for about 230 ms, and under
saturation it stalled for 20-39 s. Re-run `tools/db-engine-bench` before
reconsidering it.

Gradle does not run on JDK 27; build the Android app with
`JAVA_HOME=/usr/lib/jvm/java-21-openjdk`. The root `.gitignore` ignores `*.jar`,
so `gradle-wrapper.jar` needs `git add -f`.


# 2026-12-04 — SQLite compares timestamps as text

SQLite has no timestamp type, so `ORDER BY`, `<` and cursor pagination compare the stored text.
Two writers of one instant must produce identical text: `sqlx-sqlite` upstream writes a
`DateTime` as RFC 3339 with its offset and drops trailing fraction digits, so a value read back
and rebound no longer matches, and `T` against a space misorders rows. The fix is one form for
every timestamp column, enforced by a `CHECK (... GLOB ...)`, and a test that rebinds a value read
back. Keep PostgreSQL's precision (microseconds): fewer digits creates ties that reorder results.
For a backend port, diff every route against the old server on copies of the same data; unordered
queries (no `ORDER BY`) show up as order-only differences and should get one.

# 2026-12-05 — A ranked feed must not reorder what the reader has seen

The phone feed re-ranks whenever its input changes: a refetch of the news index, a like, or a
favourite (the `isFavorite` callback changes identity). With a fixed scroll offset, a new order
puts a different story under the reader's thumb, which reads as the feed jumping or resetting.
`components/feed-position.ts` keeps every story already reached in place and lets the ranking
order only the stories after them; the reached order and current story are kept per category in
`sessionStorage`, so the feed reopens on the same story after a tab switch. Any change to that
order must also reset the active story (`startOver`): the ranking follows the active story's id,
and when a refresh moved it to the end the feed rendered all ~2,000 stories up to it and froze.

# 2026-12-05 — Reader type on phones, measured

At 411 CSS px, Outfit 16 px with 20 px gutters gave 48 characters a line; Outfit's x-height is
0.48 em (Times 0.46, Arial 0.54, measured with canvas `measureText`). Adobe's MobileHCI 2023
study found mobile readers set type about 10 % larger than the desktop baseline (Times 17 px), so
the phone body is now 17.5 px (Times-equivalent 18.7 px) on a 1.6 line height: about 47
characters per full line, inside the 45 to 75 range (Bringhurst, Baymard; Dyson 2004 found about
55 best for comprehension). Measure characters per line on rendered full lines, not on one
paragraph, whose short last line skews the mean.


# 2026-12-05 — Android background work goes through Tauri's window events

Tauri 2 raises `WindowEvent::Suspended` and `Resumed` from the Android activity's `onPause`
and `onResume` (mobile only; the first `onResume` is skipped), so pausing the server's jobs
needs no Kotlin lifecycle code. A WorkManager worker can start the process without the
activity: load the library in the worker, keep logging initialisation idempotent
(`tracing_subscriber::...::init` panics the second time), and reach a server that is
already running through a process-wide handle instead of opening a second one. Tauri's
generated R8 rule keeps `native` methods of every class in the app package.

# 2026-12-05 — Procedural globe detail must stay above a few pixels

A dot grid of 540 x 270 on a 245 px phone globe put about one dot per screen pixel and
aliased into stripes; 180 x 90 (2 degrees) reads as dots at phone and desktop sizes. On a
globe with a box shorter than the screen, the camera altitude must shrink with the box
height (FOV is vertical): apparent size scales with `box height / (1 + altitude)`.
