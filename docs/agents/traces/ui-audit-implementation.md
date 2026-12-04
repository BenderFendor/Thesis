# UI audit implementation

Goal: implement `docs/plans/ui-audit-2026-10-21.md` phases 1 to 7 with the owner
decisions recorded there. Done means each phase has tests, live verification,
and a `docs/Log/` entry.

## Status

- Phase 1 (correctness): done 2026-10-21. Log: `docs/Log/2026-10-21-ui-audit-phase1.md`.
- Phase 2 (app shell, type floor, status tokens): done 2026-10-21. Log: `docs/Log/2026-10-21-ui-audit-phase2.md`.
  Codemods: `~/.cache/claude-scratch/type_scale_codemod.py`, `status_token_codemod.py` (one-off).
  Verified: jest 63 suites / 213 tests; tsc clean; lint 0 errors; headless Chrome
  (`~/.cache/claude-scratch/cdp-shot.mjs`) shows the rail at top 0 after scrolling `/settings` 1500 px.
- Phase 3 (dead code, source page merge): done 2026-10-21. Log: `docs/Log/2026-10-21-ui-audit-phase3.md`.
  Verified: knip clean; jest 64 suites / 214 tests; tsc clean; lint 0 errors / 45 warnings;
  headless Chrome: `/source/cnn` lands on `/wiki/source/CNN`, 12 of 224 cards, one `<main>`,
  card click opens the reader, unknown id shows not found. New test fails with id-keyed query.
- `scripts/self-test` after phase 3: all gates pass (Rust workspace/build/OpenAPI 89 s,
  frontend build, tests, dead code, cycles, duplication) except source line limits: 29 files
  over 1000 lines that were already over at HEAD. This work added 15 lines to
  `thesis-api/src/blindspots.rs` (pole labels); the other growth is from the concurrent session.
- Phases 4 to 7: not started.

## Phase 1 verification

- `cargo test -p thesis-ingest -p thesis-db -p thesis-server -p thesis-api` filtered to
  blindspot, ownership_job, google_news, placeholder, spine: all pass (disposable Postgres).
- Google News regression test fails with the fix removed, passes with it.
- Jest: cluster-article-content-state, blindspot-view (new lane placement test),
  novelty-score-contract (typed by generated OpenAPI), reading-queue-queries: 15 pass.
- `node --test scripts/tests/runlocal-restart.test.mjs`: 2 pass, 0.5 s.
- Live, backend on :8100 with `THESIS_RUST_INGESTION=0` and a separate run-state dir
  against the real database: CNN 7,849 chars and NBC10 1,720 chars extracted from
  Google News links; Reuters reports the bot block; blindspot lanes labelled
  "Missed by the left/right"; migration left 0 humans typed legal_entity; funders 200.

## Decisions and findings

- Novelty contract: backend and OpenAPI agree (query `article_id`, body array); the
  frontend was wrong.
- Queue "Loading..." badge removed rather than fixed: auto-preload is disabled, so
  stored items never load, and the badge claimed work that was not happening.
- Blindspot lanes were crossed in the frontend, not only mislabelled.
- Owner kind now comes from P31 classes. CEO/chair stay facts, not control edges.

## Open items

- Frontend lint is at 0 errors / 0 warnings (was 48 before phase 3). Cleared in files the
  codemods touched: funding-bias analysis (DeepReadonly props), reporters search (narrow
  `SearchInputEvent`), organization page (frame and states moved to `organization-wiki-shell.tsx`),
  review keyboard shortcuts (split runners), atlas evidence panels (no ternaries, no spreads,
  shallower JSX).
- Chrome extension was not connected; browser checks use headless Chrome over CDP.

- Two "Rupert Murdoch" entities: resolved in phase 4 as a merge proposal in the review
  queue (same-name people from sources with no shared identifier scheme). Needs a reviewer.
- Google News wrapper URLs are still stored in `articles.url`; resolve at ingest later.
- `shellcheck` is not installed; `bash -n runlocal.sh` passes.

## Phases 4 and 5 (2026-10-21)

Status: done. Logs `docs/Log/2026-10-21-ui-audit-phase4.md` and `-phase5.md`.

Files: migration `202610210003_entity_profiles.sql`; `thesis-db/src/entity_profiles.rs`,
`ingest_runs.rs` (moved out of `wiki.rs`, 3021 -> 2956 lines), `review.rs` (person merge
proposals); `thesis-server/src/profile_job.rs`, `ownership_job.rs` (P1830 inverse),
`wikidata_api.rs` (`get_from`); `thesis-api/src/entity_profiles.rs`,
`wiki_atlas/index.rs` (topic facet, `most_owned`, profiles map),
`wiki_atlas/graph_projection/evidence.rs` (readable Wikidata names). Frontend:
`lib/api/endpoints-profiles.ts`, `features/wiki/ui/entity-profile*.tsx`,
`wiki-primitives.tsx` (`NotYetResearched`), person panels, organization
`organization-wiki-main.tsx` (split from parts), source shell, Atlas
`atlas-entity-row.tsx` (split from list), list state and header.

Verification: thesis-db tests (entity_profiles, ingest_runs, merge), thesis-server
profile_job and ownership_job tests, thesis-api index/profile/source_name tests, clippy
clean; jest entity-profile-header (3) and atlas suites (28); oxlint 0; tsc clean. Live:
profile job stored 50 (23 photos, 48 intros, 0 failures); ingestion status "partial"
with real last success; owners sorted by ownership links; News Corp page renders profile.

Decisions: profiles are reader context, never evidence; images hotlinked with Commons
credit; evidence sentences composed at read time so stored rows need no migration;
merges stay proposals. `funding_evidence` (other session) fails on Wikidata rate limits.
