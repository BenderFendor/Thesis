# Master plan: Rust-native backend

Current decision (2026-10-20): the owner authorized Python removal despite existing quality debt and incomplete historical capture checkboxes. Python is retired; native verification and independent release review remain required. Older deletion/parity instructions below are historical specifications. See `docs/agents/traces/rust-only-removal-and-fast-verification.md`.

Status: written 2026-10-01, decisions resolved 2026-10-02 (section 1). Ready for wave 0.
Companion: `docs/architecture/backend-audit.md` (measurements). Sub-plans: files `01` to `09` in this folder.
Feature gap audit (2026-10-02): `10-feature-gap-audit.md` lists ownership, funding, reporter and
paywall features that cannot work as planned, with prior art and the plan edits it proposes.

## 1. Decisions

These come from the project owner and override earlier migration documents.

1. Parity with the Python backend is not a goal. The Python code is a specification written in a
   high-level language. It records intent, rules and edge cases. It is not an oracle.
2. Where the Python behavior is wrong, buggy, or low quality, the Rust implementation fixes it
   rather than copying it. The owner states that much of the Python was written quickly and some
   features do not work.
3. What matters is that features work and that their small details work.
4. The existing Rust code stays as the base. It is a literal port in many places (see the audit and
   section 4), so it will be cleaned toward idiomatic Rust as areas are touched. It is not thrown
   away.
5. This plan, together with the area sub-plans, must be detailed enough that the Python code can be
   deleted and nobody needs to read it again. Deletion happens on a separate branch after the
   capture checklist in section 8 is complete.
6. LLM and provider client code is out of date (OpenRouter, Gemini). It is rewritten against current
   provider documentation at implementation time. Prompts and agent flows are kept as intent. LLM
   features have lower priority than data features and may be tested later with real keys.
7. API keys will be missing in many environments. Features must degrade to an honest "unavailable"
   state and never fabricate data (see section 3).
8. (2026-10-02, from `10-feature-gap-audit.md`) Candidate claims are reviewed in an in-app queue.
   The operator is identified by configuration and allowed from loopback only; the queue can attach
   new evidence to a claim (plan 05 4.7, plan 01 4.8).
9. (2026-10-02) External data is allowed when it requires attribution at most and does not conflict
   with the repository's MIT licence. Only CC0, public domain, CC BY and ODC-By data is committed;
   share-alike and unlicensed sources stay out of the repository (plan 05 4.9).
10. (2026-10-02) Funding is modelled as revenue streams plus `funded_by` links with amounts and
    periods (plan 05 4.4). Ownership category is derived from evidence with the catalog label as a
    marked fallback (plan 05 4.8).
11. (2026-10-02) Every new article's page head is fetched once for structured authors and paywall
    markup (plan 02 section 6, plan 06 section 4).
12. (2026-10-02) The UI shows the `cited` and `reported` tiers, always labelled. Keyed sources such
    as Companies House are optional: they run when their API key is set and record a `blocked` run
    otherwise.
13. (2026-10-02) The owner delegated the remaining open decisions to best judgement. They are
    resolved, with reasons, at the end of each sub-plan and summarized in plan 09 section 8.

## 2. Where things stand

Measured in the audit (details in `backend-audit.md`):

- 118 of 178 HTTP operations match FastAPI exactly. That figure stops mattering once parity is
  dropped. What matters is whether each feature works for a user.
- About 22,800 lines of provider code exist in `thesis-server/src/providers` (news research,
  verification, entity research, wiki indexing, GDELT sync). None of it has run against a real
  service. Probing found two real defects immediately: `POST /gdelt/sync` fails on the live GDELT
  export (61 columns, parser expects 58) and `POST /api/news/research` returns a bare 500.
- The funding and ownership pipeline produced 27 accepted relationships for 242 publications. The
  causes are structural, not parity problems (see plan 05).
- The reporter pipeline linked 0 of 5,252 authored articles to reporters until a worker ran, and
  carries five band-aid repair stages in its startup sequence (see plan 06).
- Rust code shape: 58,829 lines in `thesis-api`, 24,629 in `thesis-server`. Counted patterns:
  33 unit error types (`Result<_, ()>`), 29 hand-parsed `Query<HashMap<String, String>>`, 2,222
  `serde_json::Value` mentions, 235 free-form JSON schema escapes, 215 comments about Python or
  FastAPI, and zero uses of `thiserror`.

## 3. Product rules every area must respect

Taken from `docs/flagship-demo-plan.md`, `docs/intelligence-atlas.md`, and `docs/scoop-evidence-spine.md`.

- Scoop is a local-first news research workstation. It runs on one machine (6 cores, 31 GB, one
  12 GB GPU) with CPU embeddings by default. No persistent local generative model is part of the
  product. Remote LLMs are opt-in.
- Never substitute generated text or mock data for missing data. Show an explicit state:
  `unknown`, `not researched`, `source unavailable`, `chain incomplete`, `insufficient evidence`.
- Separate candidate information from accepted facts. Ownership, control and funding claims show
  where they come from and how strong the evidence is. Catalog and third-party ratings are labelled
  as assessments, never as verified facts.
- A displayed conclusion traces back to articles, sources, or a recorded measurement with its
  denominator and method version.
- Interactions work with keyboard only, and view state that a user may share lives in the URL.
  These are frontend rules, but API shapes must make them possible (stable ids, cursor paging).

## 4. Engineering principles (idiomatic Rust)

Rules for all new and touched code. Each names the anti-pattern found in the current code.

1. Typed domain models, not JSON passthrough. Domain code works on structs and enums. `serde_json::Value`
   appears at the edges (database JSON columns, external responses) and is parsed into types
   immediately. Remove `Value`-typed fields from domain structs. Replace `free_form_object_schema`
   escapes with real types so the OpenAPI document describes the real shape.
2. Make invalid states unrepresentable. Statuses, kinds, predicates, evidence classes, lifecycle
   states are enums with `serde` and `sqlx` derives. Identifiers are newtypes (`OutletId`,
   `ClaimId`, `ReporterId`), not bare `String`/`i64`. This also removes the INT4/INT8 class of bug,
   because id types decode in one place.
3. One error model. Each crate has a `thiserror` enum. The HTTP layer has one `ApiError` that
   implements `IntoResponse` and logs the cause once. No `Result<_, ()>`, no bare 500 without a log
   line, no `format!("{error:?}")` in user-visible text.
4. Typed request parsing. Handlers use `Query<T>`, `Path<T>`, `Json<T>` with `serde` defaults and
   validation in the type (a `Limit` newtype with a clamp). Replace the 29 hand-parsed
   `HashMap<String, String>` extractors.
5. Errors for users are plain and stable. The error body is `{ "detail": <string or list> }` only
   because the frontend reads it. Do not imitate pydantic wording.
6. Time is UTC and typed. Use `DateTime<Utc>` in domain code and RFC 3339 on the wire. The Python
   quirk of naive timestamps without a zone ends. The frontend is updated where it assumed naive
   strings (plan 08 lists the places).
7. Async structure. Long-lived work is a task owned by a `JoinSet` with a `CancellationToken` for
   shutdown. Channels are bounded. Every external call has a timeout and a retry policy defined in
   one place. No `block_on` inside async code.
8. Providers are traits with small surfaces, injected at startup. Missing configuration produces a
   typed `Unavailable { reason }`, which the API turns into a clear response. Fake providers in
   tests are real implementations of the trait, not mocks of internals.
9. SQL stays in repository modules that return domain types. One query per function, named for what
   it answers. Avoid dynamic SQL strings built by concatenation except through `QueryBuilder`.
   Prefer `sqlx::query_as!` with offline metadata for new queries so schema drift fails at build
   time.
10. Observability. `tracing` spans per request and per background job, with an id carried through. A
    job run ledger table records start, end, counts, and failure. Errors are logged where they are
    handled, once.
11. Remove Python-isms as areas are touched. Known ones: `python_isoformat`, `python_str_repr`,
    Python `json.dumps` layout in the proof bundle, `Query<HashMap>` parsing, `Result<_, ()>`,
    comments that say "mirrors Python". If a Python behavior is worth keeping, state it in the area
    spec and implement it directly.
12. No speculative abstraction. Extract a crate only when a boundary is stable and has two users.

## 5. Target architecture

Keep the existing nine crates and move toward this dependency direction (no cycles):

```text
thesis-server (binary: config, wiring, lifecycle, job supervisor)
  -> thesis-api (HTTP layer only: routes, extractors, ApiError, OpenAPI)
       -> domain crates: thesis-evidence, thesis-search, thesis-ingest, thesis-funding-bias,
          thesis-reporters (new, plan 06), thesis-llm (new, plan 04)
       -> thesis-db (repositories, migrations)
       -> thesis-runtime (job model, protocol reducers), thesis-observe
```

Notes:

- `thesis-api` shrinks. It currently holds domain logic (Atlas projection, dossier, ownership
  context, proof bundles). That logic moves into domain crates as each area is reworked, leaving
  routes that call a service and map errors.
- `thesis-server/src/providers` (about 22,800 lines) is split by domain into those crates, behind
  traits. The provider code stays until the replacing area plan lands.
- New crate `thesis-llm`: provider trait, current-API clients, prompt assets, structured output,
  tool-calling loop, budgeting and logging. New crate `thesis-reporters`: byline parsing, identity
  resolution, enrichment. Create them when plans 04 and 06 start, not before.
- Static data (`rss_sources.json`, country aliases, taxonomies, MBFC caches) moves from
  `backend/app/data` to `backend/data` before Python is deleted, because Rust currently includes
  `backend/app/data/country_aliases.json` by relative path.
- Allowed non-Rust components (owner decision, 2026-10-01): machine-learning and vector-database pieces
  where Rust would be second class or much more work. In practice that is a minimal embedding
  sidecar (a short Python script serving the embedding model) and, if kept, the Chroma server. Chroma
  does not require Python: it runs from the standalone `chroma` binary (owner decision: no Docker, plan 03). Keep any Python
  to a few dozen lines with no business logic, and put it behind the `Embedder` trait so it can be
  swapped. Everything else is Rust.

## 6. Work streams and order

| Plan | Area | Depends on | Priority |
| --- | --- | --- | --- |
| 01 | Platform, lifecycle, jobs, config, observability | none | first |
| 02 | News ingestion, cache, persistence, GDELT, ranking | 01 | high |
| 03 | Embeddings, search, clustering, blindspots, trending | 01, 02 | high |
| 05 | Evidence, ownership, funding, proofs, Atlas | 01 | high (owner pain point) |
| 06 | Reporters and entity identity | 01, 02, 05 | high (owner pain point) |
| 07 | Wiki, source profiles, credibility, source analysis | 05, 06 | medium |
| 04 | LLM layer: research, verification, definitions, analysis | 01 | medium, last for live testing |
| 08 | Frontend contract and CLI | all | continuous |
| 09 | Quality, tests, cutover, deletion | all | continuous, gates deletion |

Waves:

- Wave 0 (before any rewrite): capture frontend request ground truth (section 7), move data assets,
  write the intent-capture specs (section 8), cut the `rust-only` branch.
- Wave 1: plan 01 foundations (ApiError, typed config, job supervisor with run ledger, request
  tracing). Everything else builds on them.
- Wave 2: plans 02 and 03 (data flow and search), because every page needs articles.
- Wave 3: plans 05 and 06 (the owner's priority features), redesigned from the specs.
- Wave 4: plan 07, then plan 04.
- Throughout: plan 08 keeps the contract stable and plan 09 holds the gates.

## 7. Verification without an oracle

The oracle is the written plan plus real data. Each area plan defines:

1. Behavior statements, written as testable sentences ("a byline of `A and B` yields two reporters").
2. Fixture corpora captured from real sources (RSS bodies, Wikidata JSON, GDELT export rows, MBFC
   rows, EDGAR filings, ads.txt files) stored under `backend/tests/fixtures` with their hashes. The
   existing evidence replay corpus (`docs/scoop-evidence-spine.md`) already does this for ownership.
3. Property and invariant tests where a rule is mathematical (ownership interest, acceptance policy,
   clustering stability). The workspace already uses proptest and Kani for some kernels.
4. Real-data smoke runs: start the server against a database populated by the new pipelines and
   check counts and shapes (for example, accepted relationships per outlet, reporters per
   article). Each plan lists the numbers to beat.
5. Frontend contract: the Next.js test suite and the `scoop` CLI run against the Rust server.
   Ground truth for which endpoints the UI really calls comes from a request log captured while
   exercising every page (static search of the frontend is unreliable; it misses URLs built from
   constants).
6. Runtime smoke: inspect readiness, worker ledger health, shutdown, and error logs. Extended
   observation is optional, not a cutover gate (owner decision, 2026-10-19).

## 8. Python deletion protocol

Do not delete anything until the capture checklist is complete and the owner approves.

Preconditions, all required:

1. Each area plan's "Capture checklist" is fully ticked, meaning every rule, constant, prompt, query,
   endpoint, edge case, and test expectation in the relevant Python modules is written into the plan
   or turned into a Rust test or asset.
2. Prompts are copied verbatim into `backend/prompts/*.md` (or the plan), with the model and
   parameters used. They are loaded by Rust code as assets.
3. Static data files are moved to `backend/data` and Rust `include_str!` paths updated.
4. The Python test files (157) are triaged: each one is ported to a Rust test, summarized as a
   behavior statement in a plan, or dropped with a reason.
5. The frontend and CLI suites pass against the Rust server.
6. A database dump and the current `main` are tagged for reference.

Procedure:

1. Create branch `rust-only` from `main`.
2. Move assets, then delete `backend/app`, Python tests, requirements, and Python-only scripts and
   docs in one commit. Keep the SQLx migrations and the embedding sidecar if plan 03 retains it.
3. Update `AGENTS.md` and docs so no instruction points at Python. Add a note that Python lives only
   in git history on `main`, so tools and agents are not tempted to port it line by line.
4. Run the gates in plan 09. Merge when they pass.

## 9. Risks and open decisions

- Intent capture is large. About 63,000 lines of Python; about 30,000 are not clearly ported.
  Mitigation: capture per area, in the order of section 6, and delete only when complete.
- Real-provider behavior is unknown for LLM features until keys are available. Mitigation: define
  the trait and the honest unavailable state first; test the logic against recorded transcripts.
- Frontend assumes some Python response quirks (naive timestamps, error shapes). Mitigation: plan 08
  lists them and changes them deliberately.
- Owner decisions: all resolved as of 2026-10-02; see the end of each sub-plan and plan 09 section 8.
