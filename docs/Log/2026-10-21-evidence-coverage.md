# 2026-10-21: Byline reparse, funding job split, ownership fixes and LittleSis import

## Review findings 8 and 10

Article upserts now reset `bylines_parsed_version` when the source, `authors` or
`author` changes. `persist.rs` rewrites byline observations only for articles
that `Database::bylines_needing_parse_among` reports as pending. Before this, a
cache persist rewrote byline observations for every stored article on each run.

`funding_job.rs` (1894 lines) is now `funding_job/` with `mod.rs`, `http_cache.rs`,
`wikidata.rs`, `usaspending.rs`, `irs.rs` and `fara.rs`. The source line limit
check reports 29 files over the limit, down from 30.

## Ownership and funding fixes

- Wikidata P169 (chief executive officer) is no longer read as `controls`.
  A chief executive runs a company but does not control it, and `controls`
  feeds ownership chains and media measurement. Migration
  `202610210001_retract_chief_executive_control.sql` retracts the existing
  Wikidata `controls` claims (71 in the local database), and the accepted
  relationships they alone support (19). It sets `retracted_at` and deletes
  nothing. This reverses the P169 line in plan 05 section 4.1.
- The media-measurement ownership query in `thesis-db/src/atlas.rs` skips
  retracted relationships.
- `GET /api/wiki/sources/{source_name}` returns `outlet_entity_id`, resolved
  through the outlet's `rss_catalog_key`. The source page uses it instead of
  matching the source name exactly against Atlas search labels. That match
  missed feed variants and hid the funders and ownership the database held.
- The funding job runs every 30 minutes instead of daily. Each run still reads a
  capped batch of identifiers not checked in the last 7 days. A run with
  unconfigured IRS or FARA feeds now reports `Partial` when Wikidata or
  USAspending read something. It reports `Blocked` only when nothing was read.

## LittleSis import

`thesis_ingest::littlesis` streams the bulk files with serde, one record at a
time. `littlesis_job` (`littlesis_import`, every 6 hours) runs whether or not
ingestion is on. It reads `backend/data/littlesis/` first, then
`$SCOOP_DATA_DIR/littlesis/`. It downloads the files from
`https://littlesis.org/database/public_data` only when ingestion is on and
neither directory has them. The files are gitignored and never committed,
because the licence is CC BY-SA 4.0 (as stated in the LittleSis API metadata).

- A LittleSis entity is linked to a known entity only when its website host,
  SEC CIK or IRS EIN alias identifies exactly one entity, and no other LittleSis
  entity links to that entity too. Names are never matched. A link is stored as
  a `littlesis_id` identifier.
- Ownership (category 10) and hierarchy (category 11) relationships are followed
  upward from linked entities for up to 6 levels and recorded as `directly_owns`.
  Donations (category 5) to a linked entity are recorded as `funded_by`. Plan 05
  listed categories 10 and 11 only. Donations were added for funding coverage,
  and they stay out of the funder disclosure: its evidence-class gate excludes
  `third_party_assessment`.
- Every claim is an unreviewed `third_party_assessment` candidate with
  `label: reported` and the licence in the observation and document title.
  The retrieval time is the bulk file's modification time.
- A run is skipped when the file timestamps and the number of known identifiers
  match the last import (`source_checks`, source `littlesis`).

Measured with a one-off probe against the local database (242 outlet domains):
27 outlet domains match a LittleSis website, and 21 of those outlets have at
least one ownership, hierarchy or donation relationship. LittleSis coverage of
news outlets is thin. Wikidata and primary filings remain the main sources.

## Verification

- Unit tests: `littlesis::tests` (3), `littlesis_job::tests` (3),
  `funding_job` (11), and the thesis-db suite (90, including the new
  `bridge_identifiers_are_listed_by_scheme_and_checks_are_remembered`).
- `littlesis_job::tests::bundled_files_link_an_outlet_and_record_only_candidates`
  (ignored by default) imported the real bundled files into a disposable
  database in 124 s with a debug build. NPR donors became candidates, no claim
  was accepted, the funder disclosure stayed empty and the second run was
  skipped. Run it with
  `scripts/with-test-postgres bash -c 'cd backend && cargo test -p thesis-server --bin thesis-server littlesis -- --include-ignored'`.
- A server run against a disposable database returned `outlet_entity_id` for
  NPR once the publication job had created 253 outlet entities.
- Clippy with `-D warnings` passed, with and without `local-embeddings`, and
  rustfmt passed. In `scripts/self-test`, the Rust, OpenAPI, frontend and CLI
  checks passed. The source line limit and frontend dead-code checks failed
  on the base commit and still fail.
