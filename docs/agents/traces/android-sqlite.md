# Android app and SQLite backend

Plan: `docs/plans/android/00-plan.md`. Branch: `android-sqlite`.

## Done criteria

The desktop and Android apps run the in-process server on SQLite with the
static frontend; `scripts/self-test` passes without PostgreSQL.

## Status

- Phase 1 (engine decision) done. SQLite through SQLx 0.8, WAL, one writer
  connection.
- Next: phase 2, SQLite baseline schema and `tools/pg-to-sqlite`.

## Working-tree constraint

On 2026-12-04 the tree held 285 uncommitted changes from 2026-10-21 work
(entity profiles, LittleSis, IRS 990-PF, UI audit), including 12 staged
deletions. Commits on this branch name their paths (`git commit -- <paths>`) so
that work stays out of them. Files the port must edit that carry this earlier
work: `backend/crates/thesis-db/src/lib.rs`,
`backend/crates/thesis-server/src/main.rs`, `backend/Cargo.lock`, `runlocal.sh`,
`docs/Log.md`.

## Commands and evidence

```bash
cd tools/db-engine-bench
cargo run --release -- --seconds 10 --dir ~/.cache/claude-scratch/db-engine-bench
cargo run --release -- --seconds 20 --dir ... turso-mvcc turso-mvcc-passive sqlite-single-writer
cargo run --release -- --seconds 30 --pace-ms 100 --dir ... sqlite-pool sqlite-single-writer turso-mvcc sqlx-turso-mvcc
```

Results are summarized in the plan. Every run passed the stored-row check.

## Findings

- `sqlx-turso-core` 0.1.0-alpha.1 builds against turso 0.8.4 after mapping two
  new error variants; its suite passed 73/73. Kept only under the benchmark.
- Turso MVCC default checkpoint threshold is about 4 MB of logical log
  (`DEFAULT_LOG_CHECKPOINT_THRESHOLD`), so the 20-39 s stalls are not explained by
  checkpoint size. Passive checkpoint mode made reads collapse.
- `sqlx-sqlite` 0.8.6 binds `$NNN` placeholders by number
  (`sqlx-sqlite/src/arguments.rs`), so placeholders need no rewrite. An index above
  the bound-value count binds NULL without an error.
- Host Android tooling: SDK `~/Android/Sdk`, NDK 27.2.12479018, JDK 21 and 27,
  Rust targets `aarch64-linux-android` and others installed; Tauri CLI absent.

## Failed approaches

- First workload version re-sent keys that did not exist yet, so the upsert path
  was barely exercised. Fixed before the recorded runs; counts are now verified.
- `git mv -k` on an untracked directory exits 0 without moving it.
