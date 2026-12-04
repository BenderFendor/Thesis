# 2026-10-21: Cache age, cache persistence and 990-PF parsing fixes

Fixed three findings from the Rust cutover code review.

News stream freshness and the `cache_age_seconds` value in stream frames and the
debug overview are now computed from `last_updated` and the clock, as
`/cache/status` already was. Each committed snapshot stores an age of 0, so a
cache loaded from Postgres after a restart had been served as fresh indefinitely.

`persist_cache` now writes the stored row ids into the current cache snapshot
through `CacheStreamState::assign_article_ids`. It used to replace the cache
with the snapshot it read before its database writes. That discarded any refresh
or image backfill committed while it was writing.

Form 990-PF filings are parsed with `quick_xml` through
`thesis_ingest::irs_990pf`, which shares an element reader with
`thesis_ingest::irs_990`. The hand-written tokenizer in `funding_job.rs` cut
CDATA sections at the first `>`. That rejected filings with one CDATA field and
merged markup into fields when there were several. The shared reader now rejects
document type declarations for both IRS parsers. `funding_job.rs` went from
2166 to 1894 lines.

Verification: new regression tests for each fix. Clippy with `-D warnings` and
rustfmt are clean on the touched crates. The `scripts/self-test` Rust workspace,
native build, OpenAPI, frontend and CLI checks passed. The source line limit and
frontend dead-code checks fail on the base commit too and remain reported.
