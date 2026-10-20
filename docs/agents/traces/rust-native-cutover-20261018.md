# Rust native backend cutover

Goal: complete the backend migration under plans 00 through 09.
Status: implementation and real-data verification in progress; no cutover claim.
Risk tier: high, including evidence writes, identity, ingestion and client contracts.
Acceptance: working native features, captured intent, runtime smoke and passing gates.
Rollback: use the committed Python reference; delete the parallel backend after native verification.

## Live state

- Started with 175 unstaged tracked paths and 132 untracked paths; no staged changes.
- Read the current rewrite plans and the previous completion trace. Exact Python parity is not the current acceptance oracle.
- PostgreSQL on port 58463 responds. Created isolated database `thesis_rust_cold_20261018_native`; no existing database was removed or altered.
- Started the existing native binary on port 8124, ingestion enabled, from a private cache directory without loading repository environment files. It migrated to schema 202610160106 and loaded zero articles. This is baseline-binary evidence until rebuilt.
- Parent owns runtime/quality checks and shared crate roots. NativeReporterTransport owns reporter transports and enrichment. NativeProofRelease owns offline proof replay production workflow. Neither worker runs verification mid-flight.

## Commands run

- `scripts/agent-summary`
- Initial `git status --short`, unstaged and staged diff inspection.
- `memo recall 'Thesis.*Rust|Rust.*Thesis'`
- `pg_isready` and read-only PostgreSQL version query.
- `createdb` for the isolated cold-start database.
- Native server startup with explicit database, bind, ingestion, CORS and logging settings.

## Tests added

- Raw WebSocket close handshake: preserve code/reason, flush reply before TCP EOF,
  and unsubscribe the connection.
- Official policy scan: reject generic/hidden text; scope by path, title and
  heading; scan beyond the profile excerpt; preserve Unicode-safe excerpts.
- Organization identity: require a unique exact label or published alias rather
  than the first fuzzy hit; reject unrelated Wikipedia search results.
- Disposable frozen-corpus replay: run production review/materialization and
  require six measurements and current-versus-proposed CNN dossier separation.

## Assumptions and remaining gates

- Keep independent evidence-review requirements fail-closed; do not manufacture signoff.
- Missing optional provider credentials must produce blocked/unavailable states.
- Keep public launch defaults and Python unchanged until capture, client, real-data and quality requirements are satisfied. The owner removed the mandatory soak duration on 2026-10-19.
- Existing self-test quality failures are recorded evidence. Inspect diagnostics before deciding repairs; do not weaken policy.

## WebSocket debug trace

- Failure: live `scoop ws listen /ws --count 1` received the real `cache_updated`
  event (7,785 articles, 261 sources), then returned exit 1 with a connection error.
- Reduced input: connect to port 8124, send a masked Close with status 1000 and
  reason `smoke-complete`. Raw TCP response was empty, with no Close frame.
- Node runtime trace: `open`, `error` (`TypeError`), `close` code 1006, empty
  reason and `wasClean=false`. Bun reported a clean close for the same scenario,
  so the raw protocol trace is the transport oracle.
- First invalid transition: `websocket.rs::handle_incoming` grouped a peer Close
  with binary input and returned false. Dropping `ConnectionGuard` signalled Stop;
  `close_sink` handled only server-initiated Close and never flushed the queued
  peer-close response before the socket halves were dropped.
- Fix in source: a separate `FlushPeerClose` action flushes the protocol response
  under the existing one-second close-write deadline. No client error is ignored.
- Regression added: the raw protocol test requires Close opcode, original code
  and reason, then TCP EOF and hub unsubscription after a broadcast.
- Verification: all seven raw WebSocket protocol tests pass, including the new
  peer-close regression. Rebuilt Node/CLI live smoke remains pending.

## Source identity and policy debug traces

- Live organization research for BBC with `https://www.bbc.com` resolved the
  wrong QID, Q191472, and BBC World Service. Direct Wikidata search returned
  Q9531 with the published alias BBC. The old resolver ignored aliases and
  accepted a partial token match; Wikipedia also accepted the first search hit.
- Source now requires an unambiguous exact label or published alias, validates
  official host consistency, prefers the matched entity's enwiki sitelink, and
  never chooses an unrelated first Wikipedia result. Live rebuilt verification
  remains pending.
- Failing-before policy regression produced `corrections_process` from
  `matched_terms=[\"updated\"]` and staff disclosure from `staff`/`contact` on a
  generic about page. This reproduced the defect called out in plan07 section3.5.
- Added the pure native `policy_pages` scanner. It excludes hidden/navigation
  markup and requires URL-path, document-title or heading topic scope. Matches
  retain their original-text excerpt and are labelled `mentioned`, not proof
  that a policy exists or is followed. Source cache schema5 invalidates the old
  loose-word output; the frontend contract now requires cited excerpts.
- `cargo test --locked --manifest-path backend/Cargo.toml -p thesis-ingest policy_pages`:
  three passed. The original server regression now passes. That compile reported
  an OpenAlex private-interface warning; narrowing the helper visibility removed
  it. The six organization and six OpenAlex tests subsequently passed.

## Proof replay runtime

- Ran `thesis-proof-replay --development-replay` against PostgreSQL on58463.
  The command created and removed its own disposable database and wrote
  `~/.cache/thesis-rust-cold-20261018-native/proof-development.json`.
- Result: `development_passed`, `release_eligible=false`; 20 cases,22 captures,
  22 documents/snapshots/observations/claims/evidence links/accepted relationships,
  all expected claims materialized. The production API returned six distinct
  versioned media measurements and the CNN dossier invariant passed.
- The SQLx API replay regression also passed with real migrations and catalog
  seeding. This is development pipeline proof, not independent capture review.
- Ran default release mode without database configuration: it exited2 and named
  all20 missing independent reviewer signoffs before requesting a connection.
  Genuine independent review remains an external release prerequisite.

## Organization research provenance and UTF-8

- Live CNN organization research returned static `known_data` as high-confidence
  research and copied its bias/factual labels and owner into the result.
  Removed the runtime curated override; the original table remains captured in
  `docs/plans/rust-rewrite/assets/known_orgs.json`. Catalog assessments remain a
  separately labelled UI input, not researched facts.
- After removing the application, `cargo check -p thesis-server` identified the
  unused `KnownOrganization`, `KNOWN_ORGANIZATIONS` and `known_organization`.
  Deleted those verified obsolete definitions and the test that copied their
  literal entries. Nonprofit matching behavior tests remain.
- Wiki indexing now uses catalog funding type only when research has no funding
  type, recording `rss_config` provenance instead of overwriting researched data.
- A failing-before regression proved `extract_parent` returned `ews Trust` from
  `İstanbul News is owned by News Trust.`: lowercasing changed the byte length.
  Matching now compares ASCII phrases on original bytes and slices original
  offsets, without allocating a transformed copy. Passing-after check pending.
- Split organization source merges into source-specific helpers to reduce the
  touched orchestrator's branch complexity; no new abstraction or dependency.

## Owner decision: no mandatory soak

- On 2026-10-19 the owner removed the 24-hour soak requirement.
- Stopped `ThesisNativeFinalSoak` (PID1171608) by SIGTERM. This was an intentional
  cancellation, not an observed readiness failure.
- The model-enabled native server remains running as `ThesisNativeFinalCold`,
  PID1170181, against `thesis_rust_cold_20261019_final` on8124.
- Updated active rewrite/cutover plans and the optional observer: no duration
  gate or default day-long run. Other feature, review and quality gates remain.

## Owner clarification: direct E2E and Rust-only backend

- The owner prohibited further subagent use. All remaining checks, fixes and
  cleanup are performed directly by the main agent.
- Final acceptance is Rust-only: remove all Python backend application code,
  bridges, obsolete tests/scripts and dependencies, then update launchers,
  containers and CI. The owner confirmed the Python reference is committed.
  Do not leave a parallel compatibility backend.
- The second native empty-database run populated 8,293 current articles across
  201 working sources by11:57 UTC. The optional one-second observer recorded two
  ready samples and zero failures; it contains no duration gate.
- Full native workspace check: 976 tests passed across26 suites, two ignored
  (`artifact://122`). Model-enabled offline build passed.
- Restarted the rebuilt server as `ThesisRustOnlyE2E`, PID1570483, on8124 with
  the same isolated DB. Startup migrated schema202610160106 and loaded10,000
  retained articles. The previous native process shut down with exit0.
- Real semantic search for `climate` returned three publisher articles; top
  result similarity0.5123818517, distance0.4876181483, not a placeholder.
- Live Node WebSocket smoke: `open`, real `cache_updated`, then close1000,
  reason`smoke-complete`, `wasClean=true`. The original wire failure is resolved.
- BBC research falsely linked EIN581577719 (`Bbc Foundation`, Georgia).
  ProPublica's actual search returned multiple unrelated BBC-prefixed charities.
  A generic acronym regression failed before the fix. Lookup now requires a
  unique exact normalized legal name/EIN, with duplicate same-EIN rows allowed.
  Six nonprofit tests pass; schema6 invalidates the earlier profile output.
  CLI HTTP smoke for BBC now confirms `fields.nonprofit_filings=[]`.
- That smoke also exposed ads.txt being counted as a funding record. Removed
  its duplicate insertion into funding; ads.txt remains in the explicit supply-
  chain/transparency fields. Rebuilt live verification is pending for this edit.
- Direct browser article opening exposed a permanent loader after native
  extraction had already returned HTTP200, `success=false` and a publisher
  verification-page reason in216ms. The cluster view conflated completed-null
  with pending-undefined. The production view now distinguishes these states;
  its failing-before/passing-after UI regression passes.
- Interrupted worker edits left a stray brace in the reporter view. The actual
  Next.js error overlay identified it; removed it and TypeScript passed.
- Frontend lint remains open: latest broad run has170 diagnostics in17 files
  (`artifact://149`). Main is repairing review hooks/contracts directly.
- No Python files have been deleted yet. Remaining: complete client checks and
  direct write/read workflows, native launcher/container/CI cutover, verified
  Python removal, full self-test and documentation consistency.

## Direct workflow sweep and cutover wiring

- Queue POST returned 500, request `ef8db1c3-37eb-4524-a36f-21a9a9437351`:
  SQLx decoded `added_at` TIMESTAMP as `DateTime<Utc>`/TIMESTAMPTZ.
  Private queue/shelf rows now use `NaiveDateTime`, converting explicitly to UTC.
  Migration-backed archive timestamp/idempotence regression failed before and
  passes after; live POST and GET now persist and return article917739.
- Rebuilt model-enabled server is `ThesisQueueFixedE2E`, PID1779160, on8124.
  Previous server shut down gracefully. The Bloomberg unavailable-text state is
  verified in `/tmp/omp-sshots-15ac53baf1663bec.webp`.
- Swept83 parameter-free GET routes against the populated native runtime.
  Results: `~/.cache/thesis-rust-cold-20261019-final/native-get-sweep.json`.
  `/api/bookmarks` failed on article `published_at` TIMESTAMP decoding; migrated
  bookmark/like regression also exposed non-null saved `created_at`. Fixed both
  private row types. Regression passed after failing before; rebuilt live check pending.
- `/news/sources/stats` rejected consolidated URL arrays and unchecked null
  timestamps. Replaced untyped fields and artificial string-only rejection with
  `SourceUrlValue` and `Option<String>`. Consolidated/pending regressions failed
  before, pass after. Updated client wire/schema/status handling; TypeScript passes.
- Debug Chroma article/drift routes and dynamic log level remain unwired in the
  actual runtime. `/updates/stream` returned200 but the sweep tried reading the
  deliberately unending SSE body; its timeout is a probe limitation, not a server failure.
- Moved Google News decoding into native async ingestion and wired extraction;
  no nested Tokio runtime. Fixed RSS fallback path segments, bounded HTTP reads/
  timeouts and disabled automatic decoder redirects. Five focused tests pass,
  including the offline real HTTP RPC exchange.
- Replaced `runlocal.sh` with Rust-only build/run and owned process groups.
  No package installs, privileged service mutations, global process kills, Python,
  Chroma or embedding worker. Shell syntax, help and PostgreSQL readiness pass;
  actual launcher lifecycle smoke pending.
- Converted quality profiles and both remaining workflows to native Cargo/SQLx
  checks and frozen-corpus replay. Independent release review remains required.
  No Python files deleted yet; deletion still follows feature verification.
- Host has no Docker/Podman, ShellCheck or shfmt commands on PATH. Container
  build cannot be exercised here without an approved external runtime.
