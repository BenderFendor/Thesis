# Plan 09: Quality, tests, idiomatic cleanup, cutover, deletion

Current decision (2026-10-20): the owner authorized Python removal despite existing quality debt and incomplete historical capture checkboxes. Python is retired; native verification and independent release review remain required. Older deletion/parity instructions below are historical specifications. See `docs/agents/traces/rust-only-removal-and-fast-verification.md`.

Parent: `00-master-plan.md`. Priority: continuous; gates the deletion of the Python backend.

## 1. Definition of done (replaces "parity")

The Rust backend is done when all of these hold:

1. Every feature in plans 01 to 08 marked "keep" works against real data, with its behaviour
   statements covered by Rust tests and its unknown and unavailable states exercised.
2. The frontend (typecheck, lint, 74 test files, build) and the `scoop` CLI smoke checks pass against
   the Rust server, and the endpoint crawl (plan 08) shows no UI call that fails.
3. A cold start with an empty database populates the app with no manual steps and every job has a
   success row in `job_runs`.
4. The capture checklists in every plan are ticked, the Python tests are triaged (section 3), and the
   deletion protocol (master plan section 8) is complete.

## 2. Verification layers

| Layer | Tool | Scope |
| --- | --- | --- |
| Unit and property | `cargo test`, proptest | pure logic: byline parsing, policy, ownership math, clustering, lane classification, fair feed ordering |
| Integration | `sqlx::test` with real migrations | repositories and jobs against a real Postgres, seeded from fixtures (the INT4 and `GROUP BY` bugs found in this effort would have failed here) |
| Fixture replay | captured real responses under `backend/tests/fixtures` | Wikidata (including P856 domain matches), GLEIF, EDGAR (Exhibit 21, 13D/13G XML, DEF 14A), IRS 990 and 990-PF XML, FARA supplemental statements, `Medias_francais` TSV, EurOMo public records, GDELT, MBFC, ads.txt, RSS, article heads with JSON-LD authors and paywall markup, author pages, policy pages |
| Contract | OpenAPI regeneration check, frontend typecheck | shapes |
| End to end | `scoop api smoke`, browser crawl | critical operations and every page |
| Proofs | Kani (bounded kernels), Verus (unbounded where useful) | acceptance policy, interest math, queue accounting; keep existing harnesses; run selected ones on pull requests |
| Runtime smoke | readiness, worker ledger, shutdown and error-log checks | stability; extended observation is optional, with no duration gate |

The clean-room scanner and frozen-corpus release-gate validation have Rust implementations in
`thesis-evidence`, with the scanner wired into `.github/workflows/evidence-spine.yml`.
`thesis-db::proof_corpus_replay::replay_corpus_on_pool` runs the corpus through the production
corporate, article, FCC, and sponsorship adapters, claim review queue, acceptance policy, and
materialization path. Release mode validates capture hashes and independent reviewer signoff before
database access. Development mode is explicit, uses a development-only reviewer identity in the
disposable test database, and always reports `release_eligible=false`.

The `thesis-proof-replay` command owns the disposable SQLx database and checks aggregate counts,
the six production media measurements, and the CNN dossier API. Release remains blocked because the
checked-in 20-case manifest has pending reviewer status. The Python replay workflows were removed on 2026-10-20. Native release replay keeps the same independent-review gate and must pass before an evidence release.

Rules:

- A feature without a real-data run is not done. The audit found bugs in registered, tested-looking
  code that only appeared with data.
- Every handler error path logs once with a cause; a test asserts no `500` without a log line for the
  main error injections.
- Tests call production code paths, not reimplementations. Fakes implement the same traits as real
  providers.
- Honesty tests: for each feature that can lack data, a test asserts the unknown state is returned and
  no value is invented (for example article analysis without a provider, material interest without
  trade data, reporter profile without identity evidence, paywall share with no known statuses,
  revenue mix with no funding evidence, ownership category with an incomplete chain).
- Fixture licences (plan 05 4.9): commit only CC0, public domain, CC BY or ODC-By data, with a
  metadata file naming source, retrieval date and licence. Share-alike data (for example LittleSis)
  and sources without a published licence are never committed; tests for them use hand-written
  minimal records that copy the shape, not the content.
- Review queue tests: a judged item is not asked again after re-ingest; a rejected claim stays
  suppressed until new evidence arrives; a non-loopback request without the token is refused; attach
  evidence with an allowed source class makes the claim pass the policy gate.

## 3. Python test triage (152 files in `backend/tests`)

Approximate grouping by name (some files overlap areas). Disposition: **port** the behaviour into a
Rust test, **summarize** it as a behaviour statement in the plan, or **drop** with a reason.

| Area | Files | Disposition |
| --- | ---: | --- |
| Parity with Rust or an oracle (`test_rust_*`, `openapi_*`, `testcontainers_parity`, differential) | 30 | Drop with the Python. Their input cases that describe behaviour are mined once into Rust tests while writing each area |
| Evidence, ownership, Atlas, proofs, ingestion adapters | 36 | Port: policy, ownership math, claim comparison, adapters (fixtures), entity resolution, proof bundle shape, funding bias, measurements |
| Reporters and bylines | 22 | Port the rules in plan 06 (splitter, cleanup, agency list, confidence, merge as migration test) |
| Wiki, sources, credibility, ledger | 14 | Port ledger and profile tests; drop credibility score formulas |
| News, RSS, extraction, images, countries | 16 | Port: category normalization, country mentions, image candidates, extraction barriers |
| Search, embeddings, clusters, blindspots | 13 | Port lane and lens rules, cluster rules, drift recovery; drop Chroma specific tests if Chroma is replaced |
| LLM and research | 10 | Port agent policy tests with scripted transcripts; drop provider client tests (client rewritten) |
| Platform, logging, debug | 9 | Port debug pagination and log reading; drop process-specific tests |
| Other | 2 | Port auto-ingest ordering rules as job tests |

Procedure per file: read it once while writing the area spec, add the cases to the area's "behaviour
statements", write the Rust test, then mark the Python file "triaged" in a table
(`docs/plans/rust-rewrite/test-triage.md`). Do not delete Python tests until the whole table is done.

## 4. Idiomatic Rust cleanup (measured)

Baseline counts (2026-10-01, `backend/crates`):

| Pattern | Count | Target |
| --- | ---: | --- |
| `Result<_, ()>` unit error types | 33 | 0; typed errors via `thiserror` |
| `Query<HashMap<String, String>>` hand parsing | 29 | 0; typed `Query<T>` |
| `serde_json::Value` mentions | 2,222 | domain code typed; `Value` only at edges |
| `free_form_object_schema` / free-form schema escapes | 235 | 0 where a real type exists |
| Comments mentioning Python or FastAPI | 215 | remove as areas are rewritten |
| `unwrap` or `expect` (mostly tests; production share unmeasured) | 1,545 | measure production-only count; target 0 in request paths |
| Debug formatting `{x:?}` in user messages | 20 | 0 |
| `thiserror` derives | 0 | per crate |
| Files over 1,000 lines | 28 | decompose when touched |
| Files over 3,000 lines | 2 (`thesis-api/src/blindspots.rs` 3,246; `thesis-db/src/wiki.rs` 2,992 is near) | split; do not grow |

Largest files to decompose as their areas are rewritten: `blindspots.rs` 3,246, `thesis-db/src/wiki.rs`
2,992, `providers/discovery.rs` 2,949, `jobs_image.rs` 2,713, `entity_research.rs` 2,630, `lib.rs` 2,522
(`thesis-api`), `cache_stream.rs` 2,484, `providers/news_research.rs` 2,436, `wiki.rs` 2,213,
`profiling.rs` 1,974.

Approach:

1. Do cleanup inside the area plans, not as a separate sweep (touch, test, clean). A sweep without
   behaviour tests risks regressions.
2. Introduce shared building blocks first (plan 01): `ApiError`, typed `Query`, newtype ids,
   `Timestamp` wrapper. Then convert call sites as each area is rewritten.
3. Track the table above in `docs/Log.md` at the end of each plan.
4. Quality hooks stay on: complexity under 10, cognitive under 15, maintainability index at least 60,
   Clippy with `-D warnings`, `cargo fmt --check`. Never suppress with `allow`.

## 5. Quality gates (every pull request)

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
(database tests need `DATABASE_URL`), OpenAPI regeneration check, frontend lint, typecheck, tests,
build, selected Kani and Verus runs, and `scripts/self-test` (`./verify.sh`). Run heavy jobs one at a
time under the memory cap recorded in the owner's notes (`systemd-run --user --scope -p
MemoryMax=8G`). Keep scratch databases and logs under `~/.cache`, not `/tmp` (the temp filesystem
filled during this effort and blinded the tools).

## 6. Cutover and deletion

Sequence (details in master plan section 8):

1. Wave 0: capture specs; move data assets (`backend/app/data` to `backend/data`, update
   `include_str!` paths); extract prompts to `backend/prompts`; save `KNOWN_ORGS` and other assets
   (`assets/`); crawl the UI; tag `main` and take a database dump.
2. Build waves 1 to 4 on `main` or short branches, with Python still present for reference.
3. When the checklists are complete, cut `rust-only` from `main`, delete Python in one commit, and merge
   after the gates pass. The owner removed the mandatory soak on 2026-10-19.
4. Rollback: keep the pre-deletion tag; the database schema is SQLx-owned and unchanged by the deletion.

Things that change when Python is removed:

- `AGENTS.md`, `docs/agent/*`, `docs/architecture/*`: remove instructions about FastAPI, PyO3 fallback
  rules, Alembic, `uv` Python workflows for the backend, and parity gates. Add the plan index.
- `runlocal.sh`, `Dockerfile`, `Dockerfile.dev`, CI: start the Rust server; keep Postgres; keep the
  embedding sidecar only if plan 03 retains it.
- `rss_parser_rust` is a PyO3 crate (`pyproject.toml`). Once Python is gone, remove the PyO3 bindings
  and keep the algorithms as plain library crates (`thesis-ingest`, `thesis-search`).
- Scripts under `backend/scripts`: either rewritten as Rust CLI subcommands (`thesis-server`
  subcommands or a small `thesis-cli`) when still useful, or deleted. One-off research scripts are
  deleted.
- Keep the SQLx migrations; keep `backend/openapi.json` (now generated).

## 7. Risks

| Risk | Mitigation |
| --- | --- |
| Capture misses a behaviour only Python knows | per-plan checklists; read each module once for the spec; keep `main` tagged; ask the owner before dropping a feature |
| LLM features regress unnoticed without keys | scripted transcripts; honest unavailable states; later live test pass |
| Real-data bugs hidden by tests | integration tests with real migrations and seeded fixtures; real-data smoke runs per plan |
| Scope growth | plans mark features keep, redesign, or drop; owner decides open items before work starts |
| Frontend breakage from shape changes | OpenAPI regeneration check and typecheck gate |
| Tool output lost when `/tmp` fills | scratch under `~/.cache` |

## 8. Consolidated decisions

All decisions are resolved as of 2026-10-02. Each area plan's last section gives the detail and the
reason. Items the owner decided directly are marked (owner); the owner delegated the rest to best
judgement on 2026-10-02.

- 01: plain tokio supervisor, `thesis-runtime` kept for verified reducers; JSON logs only in
  production; debug routes only in development and only to loopback clients.
- 02: keep GDELT with the fixed parser; drop the Cloudflare fallback fetcher (`cloudscraper`
  challenge solving), keep barrier detection; keep all article rows, startup cache 10,000.
- 03: keep Chroma and the embedding sidecar behind traits until the Rust replacement passes
  measurement; keep and redesign the per-source blindspot view, drop the other topic routes if
  uncalled; SemAxis ships with any embedder.
- 04: OpenAI-compatible providers only; web search optional behind a keyed provider, DuckDuckGo
  scraping removed; verification ships as source cross-reference; drop Gemini grounding.
- 05: show `cited` and `reported` tiers (owner); Companies House and other keyed sources optional,
  `blocked` run without a key (owner); material interest fully featured (owner, 2026-10-01); review
  queue, licence rule, funding model, derived ownership category (owner, audit section 8); no
  reporter leaning from outlet labels; proof suite as a CI replay test, reviewer gate as method
  documentation.
- 06: drop person-characterising sections; outlet-scoped identity; keep four display tiers;
  Wikidata seeding as a lookup index only; page head fetch for every new article (owner).
- 07: drop the composite credibility score; stricter policy-signal rule; LLM source claims only as
  review queue items; funding disclosure rating (owner, via audit).
- 08: port 8000 after cutover (8120 while both run); proof replay in Rust, TypeScript command
  removed; remove never-called operations after two agreeing crawls.
- 09: cut `rust-only` when waves 1 to 3 are merged and every capture checklist, including plan 04's,
  is ticked. Live LLM testing with real keys may continue after deletion, because the plan 04 spec
  and recorded transcripts carry the behaviour. Reason: deletion depends on captured intent, not on
  having API keys.

## 9. Capture checklist

- [ ] `test-triage.md` created and complete.
- [ ] Python scripts under `backend/scripts` classified: rewrite as Rust CLI, or delete.
- [ ] Docs and agent instructions rewritten for a Rust-only repository.
- [ ] CI and launcher updated.
