# 2026-12-04: Android app and SQLite backend, phases 1 to 7

Plan: `docs/plans/android/00-plan.md`. Branch: `android-sqlite`.

The desktop and Android app will run on SQLite. `tools/db-engine-bench` compared
SQLite through SQLx 0.8 with Turso 0.8.4 on a job-shaped concurrent workload. At
a realistic write rate SQLite had the lower tail latency (write p99 35-63 ms
against about 190 ms for Turso MVCC, which also paused reads for about 230 ms).
Turso led only at saturation, where it stalled for 20-39 s. The backend will use
SQLite in WAL mode with one writer connection.

`backend/crates/thesis-db/migrations/202612040001_sqlite_baseline.sql` is
the SQLite schema, generated from the migrated PostgreSQL schema by
`tools/pg-schema-to-sqlite.py`: STRICT tables, AUTOINCREMENT ids, the same
checks and indexes, SQLite triggers for `updated_at` and the embedding text
revision, and an FTS5 table for article search.

`tools/pg-to-sqlite` copies an existing database into that schema. On the local
165 MB database it copied all 75 tables in 21 s with matching row counts, no
foreign key violations and a passing integrity check. Article search for
"election" matched 675 articles in both databases.

`app/` is a Tauri v2 shell for desktop and Android. It shows a splash page until
the app server accepts connections, then opens it. A debug arm64 APK builds; it
has not run on a device yet.

The 2026-10-21 work that had stayed uncommitted was committed first as one commit.

Phase 3: the backend runs on SQLite. `thesis-db` uses one writer connection and
eight read-only reader connections; database tests use temporary files, so the
test gate needs no PostgreSQL. Every timestamp is stored as
`YYYY-MM-DD HH:MM:SS.ffffff` in UTC, through a small patch to the vendored
`sqlx-sqlite` (`backend/vendor/README.md`). Article search uses FTS5.

`./runlocal.sh` now uses `~/.local/share/scoop/thesis.sqlite`. On the first start
without that file it copies the earlier PostgreSQL database from
`~/.local/share/scoop/postgres` once; the PostgreSQL data is left on disk.
`THESIS_RUST_DATABASE_URL` and the other database variables now take a SQLite path
or `sqlite:` URL; a PostgreSQL URL is refused at start-up.
`scripts/with-test-postgres` and `scripts/runlocal-postgres` are removed.

Compared with the PostgreSQL server on the same data, 87 routes return identical
responses and the rest differ only in volatile fields or in order among ties that
had no defined order. `/news/country/US` returned 500 on PostgreSQL and works on
SQLite.

Phase 4: the server is a library (`thesis_server::run`) that the binary and the
apps call. `THESIS_PROFILE=phone` runs one background job at a time with fewer
fetches and threads; `THESIS_JOB_SLOTS` caps concurrent job runs on any profile.
Building `thesis-server` without its default `llm` feature removes every LLM call.

Phase 5: the frontend builds as a static site for the apps (`npm run build:app`).
Source, organization, person and reporter pages, the source redirect and the
source debug page now take their entity from a query parameter, for example
`/wiki/source?name=Reuters`; the web build redirects the earlier path-style URLs.
The globe view has a Globe/Map switch. The map is a flat SVG world map with the
globe's coverage colours and a country picker; it needs no WebGL.

Phase 6 (desktop): the app runs the server inside its own process on a free
loopback port and shows the bundled static frontend; nothing else needs to run.
The database and model live in the app data directory, caches in the app cache
directory. Closing the window stops the server and its jobs. The Android build no
longer needs OpenSSL: local semantic search downloads its model over rustls.
The Android background refresh is not written yet.

Phase 7: `thesis-server snapshot share` serves a compact copy of the desktop
database on the local network under a one-time code for up to 30 minutes, and
`thesis-server snapshot export <file>` writes it to a file. On first run the app
asks for the address the share prints, or starts empty. It checks the download
before installing it and never replaces an existing database.
