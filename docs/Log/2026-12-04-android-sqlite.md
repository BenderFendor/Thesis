# 2026-12-04: Android app and SQLite backend, phases 1 and 2

Plan: `docs/plans/android/00-plan.md`. Branch: `android-sqlite`.

The desktop and Android app will run on SQLite. `tools/db-engine-bench` compared
SQLite through SQLx 0.8 with Turso 0.8.4 on a job-shaped concurrent workload. At
a realistic write rate SQLite had the lower tail latency (write p99 35-63 ms
against about 190 ms for Turso MVCC, which also paused reads for about 230 ms).
Turso led only at saturation, where it stalled for 20-39 s. The backend will use
SQLite in WAL mode with one writer connection.

`backend/crates/thesis-db/migrations-sqlite/202612040001_sqlite_baseline.sql` is
the SQLite schema, generated from the migrated PostgreSQL schema by
`tools/pg-schema-to-sqlite.py`: STRICT tables, AUTOINCREMENT ids, the same
checks and indexes, SQLite triggers for `updated_at` and the embedding text
revision, and an FTS5 table for article search. `thesis-db` does not use it yet.

`tools/pg-to-sqlite` copies an existing database into that schema. On the local
165 MB database it copied all 75 tables in 21 s with matching row counts, no
foreign key violations and a passing integrity check. Article search for
"election" matched 675 articles in both databases.

`app/` is a Tauri v2 shell for desktop and Android. It shows a splash page until
the app server accepts connections, then opens it. A debug arm64 APK builds; it
has not run on a device yet.

The 2026-10-21 work that had stayed uncommitted was committed first as one commit.
