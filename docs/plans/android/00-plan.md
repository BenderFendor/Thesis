# Android app and SQLite backend plan

Status: started 2026-12-04 on branch `android-sqlite`. Trace:
`docs/agents/traces/android-sqlite.md`.

## Goal

One codebase runs as a desktop app (Linux, Windows) and an Android app on a
Samsung Galaxy S22 Ultra, fully on the device. The Rust server runs inside the
app process and the Next.js frontend loads in the app's WebView. LLM features are
not part of the Android build.

## Owner decisions (2026-12-04)

- Shell: Tauri v2 (2.13 at writing) for desktop and Android.
- Database: move everything to SQLite, desktop included, to keep one code path.
  The engine choice was left to measurement (below).
- Data: Android starts from a snapshot built on desktop, then refreshes news
  itself. Bulk imports (EDGAR, GLEIF, LittleSis, IRS 990, Wikidata) stay on desktop.
- Map: keep the 3D globe on Android (existing low and medium quality tiers) and
  add a 2D map view that works on both platforms.
- Jobs: a performance profile sets how many jobs run at once (desktop: all,
  phone: 2 to 3) and parser threads.
- Keep local semantic search (all-MiniLM-L6-v2) on both platforms; drop the LLM
  providers from the Android build.

## Engine measurement

`tools/db-engine-bench` runs one RSS upsert writer (200 rows per transaction), two
bulk-import writers (500 rows), a one-row progress writer every 5 ms and a UI
reader at once, then checks stored row counts. Every run below passed the count
check. Host: the development workstation, database on the `/home` SSD.

Paced to a realistic rate (`--pace-ms 100`, about 11,000 rows/s, 30 s):

| Engine | Write p99 | Worst write | Read p50 | Worst read |
|---|---|---|---|---|
| SQLite, single writer | 35-63 ms | 87 ms | 0.11 ms | 3.6 ms |
| SQLite, pooled writers | 24-37 ms | 118 ms | 0.11 ms | 6.1 ms |
| Turso 0.8.4 MVCC | 185-188 ms | 236 ms | 0.16 ms | 229 ms |
| Turso MVCC via SQLx adapter | 187-201 ms | 239 ms | 0.19 ms | 229 ms |

Saturated (no pacing, 10 to 20 s, three or more runs each):

| Engine | Rows/s written | Write p99 | Worst write |
|---|---|---|---|
| SQLite, pooled writers | 40,700-43,600 | up to 2,731 ms | 2,836 ms |
| SQLite, single writer | 36,000-45,100 | 55-99 ms | 201 ms |
| Turso 0.8.4 MVCC | 93,700-102,800 | 11-206 ms | 39,098 ms (one stall) |
| Turso MVCC, passive checkpoint | 69,200 | up to 330 ms; reads fall to ~1,000 rows/s | 11,091 ms |

Decision: SQLite through SQLx 0.8 in WAL mode with one writer connection.

- At realistic rates SQLite has a lower write and read tail than Turso, which
  pauses every connection, readers included, for about 230 ms.
- Turso's throughput lead appears only at saturation, where it also stalled for
  20 to 39 s. Its SQLx adapter is an alpha pinned to turso 0.7.0-pre.3.
- Bulk imports do saturate. With pooled writers SQLite let one writer starve the
  others (p99 2.7 s); a single writer connection keeps every writer under 201 ms.
- The SQL stays in SQLite's dialect, which Turso also accepts. Re-run the
  benchmark when Turso reaches 1.0 before revisiting.

## Target architecture

- `thesis-db` uses `sqlx` with the `sqlite` feature. `Database` holds a writer pool
  with one connection and a read-only reader pool. A write routed to the reader
  pool fails with `SQLITE_READONLY`, so tests catch misrouted writes.
- Pragmas: `journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`,
  `busy_timeout` 30 s.
- One SQLite migration set replaces the PostgreSQL set. A new baseline equals the
  current PostgreSQL schema; existing data moves with a one-shot converter.
- `try_advisory_lease` (PostgreSQL advisory locks) becomes an in-process keyed
  lock. One process owns the database file.
- The server becomes a library (`thesis_server::run`) that the existing binary and
  the Tauri app both call.
- Frontend builds as a static export for the app. The six dynamic routes move to
  query parameters (for example `/wiki/person?id=`).

### Dialect rules for the port

| PostgreSQL | SQLite |
|---|---|
| `$1` | unchanged: `sqlx-sqlite` 0.8.6 binds `$NNN` by number. A number above the bound-value count binds NULL silently, so tests must cover each query |
| `= ANY($1)` with an array | `IN (SELECT value FROM json_each(?1))` with a JSON array |
| `jsonb`, `text[]` | `TEXT` holding JSON; query with `json_extract`, `json_each` |
| `timestamp`, `timestamptz` | `TEXT` `YYYY-MM-DD HH:MM:SS.ffffff` in UTC, checked by `GLOB`; the vendored `sqlx-sqlite` writes chrono values that way, SQL writes `strftime('%Y-%m-%d %H:%M:%f000', 'now')` (`backend/vendor/README.md`) |
| `bytea` | `BLOB` (embeddings already decode in Rust) |
| `boolean` | `INTEGER` 0/1 (SQLx maps `bool`) |
| `serial`, `bigserial` | `INTEGER PRIMARY KEY` |
| `to_tsvector`, `ts_rank`, GIN | FTS5 virtual table kept in step by triggers; `bm25()` |
| `DISTINCT ON` | `ROW_NUMBER() OVER (PARTITION BY ...)` |
| `ILIKE` | `LIKE` (ASCII case-insensitive) or `lower()` |
| `pg_try_advisory_xact_lock` | in-process keyed lock |

### Scale of the port

- Queries: 501 in `thesis-db`, 5 in `thesis-api`, 1 in `thesis-server`. 184
  `FromRow` structs. No compile-time checked macros.
- PostgreSQL-only constructs in Rust: 57 `ANY($n)`, 46 array or `jsonb` casts, 16
  full-text calls, 8 `jsonb_*`, 14 `unnest`/`array_agg`/`DISTINCT ON`, 2 `ILIKE`.
  134 SQL `NOW()` or `CURRENT_TIMESTAMP` uses. 58 explicit transactions.
- Schema: 30 migrations, 76 tables, 274 indexes, 7 triggers, 2 functions, 3 GIN
  indexes.

## Phases

Each phase ends with `scripts/self-test` green for what it touches.

1. Engine decision. Done: `tools/db-engine-bench`, results above.
2. SQLite schema and converter. Done: `thesis-db/migrations/202612040001_sqlite_baseline.sql`
   from `tools/pg-schema-to-sqlite.py`, and `tools/pg-to-sqlite`.
   - Generate the SQLite baseline from the migrated PostgreSQL schema with a
     deterministic translator, review it by hand, and commit it as the new
     migration set.
   - `tools/pg-to-sqlite`: copy an existing database table by table; verify row
     counts and spot-check values.
3. `thesis-db` port. Done: SQLite pools (one writer, eight read-only readers),
   queries by the dialect rules, in-process lease locks, FTS5 search
   (`thesis-db/src/fts.rs`), temporary-file test databases, `tools/sql-check.py`.
   `scripts/runlocal-database` replaces the PostgreSQL launchers and imports an
   earlier PostgreSQL database once. Every route was compared with the PostgreSQL
   server on copies of the same data (`docs/agents/traces/android-sqlite.md`).
4. Server library, LLM feature gate and performance profile. Done.
   - `thesis_server::run(config, log_level, shutdown)`; `RuntimeConfig::from_lookup`
     lets the app pass settings without the process environment. `main.rs` is a
     thin binary.
   - Cargo feature `llm` (default on): without it `ProviderClients` never builds
     the chat or queue-digest client, so LLM routes report no LLM configured.
     The client code still compiles (no stub API to keep in step); `check-rust`
     runs Clippy on that build.
   - `Profile` (`THESIS_PROFILE=desktop|phone`, `THESIS_JOB_SLOTS`): job runs at
     once (supervisor semaphore; the timeout starts once a run has a slot), feed
     fetches per RSS refresh, rayon parser threads and HEAD fetches. Desktop keeps
     the earlier behaviour; phone runs 1 job, 8 feed fetches, 2 threads, 8 HEAD
     fetches.
5. Frontend for the app. Done.
   - `npm run build:app` (`NEXT_OUTPUT=export`) writes the static site to
     `frontend/out/`; the web build stays `standalone` and redirects the earlier
     path-style entity URLs.
   - The six dynamic pages take their entity from a query parameter
     (`/wiki/source?name=`, `/wiki/organization?id=`, `/wiki/person?id=`,
     `/wiki/reporter?id=`, `/source?id=`, `/sources/debug?source=`). Links come
     from `frontend/lib/routes.ts` and `components/entity-links.tsx`; the backend
     writes the same `profile_path` values through `thesis-api/src/profile_path.rs`.
   - The API address is `window.thesisApiUrl` when the app sets it, otherwise
     `NEXT_PUBLIC_API_URL`.
   - The globe view has a Globe/Map switch, kept per device. The map
     (`components/country-map.tsx`, d3-geo Natural Earth projection) draws the
     same counts and colours as the globe, needs no WebGL, and has a country
     picker for keyboards and small countries.
6. Tauri app: desktop done, Android in progress.
   - `app/src-tauri/src/server.rs` starts `thesis_server::run` in-process on a free
     `127.0.0.1` port with the `embeddings` feature and without `llm`; the phone
     profile on Android. Data in the app data directory, caches in the app cache
     directory, `CORS_ORIGINS` set to the app origins.
   - Every page gets `window.thesisApiUrl`. The window opens on the bundled splash
     page and moves to the frontend once the server accepts connections. On exit
     the app stops the server and waits up to 10 s for its jobs.
   - `app/scripts/build-frontend` builds the static export into `app/dist` and
     leaves out `frontend/public/3dmodel/*.blend` and `*.glb` (38 MB, unreferenced).
   - The Android library builds for `aarch64-linux-android` (NDK 27.2); `fastembed`
     uses rustls so no OpenSSL is cross-built.
   - Open: WorkManager for scheduled RSS refresh (a one-shot refresh entry point
     called over JNI from a Kotlin worker; opening the app takes the database over
     from a running worker) and a foreground service while a refresh runs. Needs
     the phone attached over `adb` to test.
7. Snapshot export on desktop and first-run download and import. Done.
   - `thesis-server snapshot export <file>` writes `VACUUM INTO` a new file.
     `thesis-server snapshot share [--bind <addr>]` serves one such copy on port
     8765 under a random 12-hex-digit code, refuses all requests after 20 wrong
     codes, stops after 30 minutes or Ctrl-C and deletes the copy.
   - First run (`app/src-tauri/src/first_run.rs`, `app/splash/`): with no database
     the splash page asks for the share address or starts empty. The download goes
     to a `.download` file, must pass `quick_check` and have a schema no newer than
     the app's, and is then renamed into place; an existing database is never
     replaced.
   - The MiniLM model is not in the snapshot; the server downloads it (87 MB) into
     the data directory in the background on its first start.

## Risks

- Benchmarks ran on an x86 workstation. Repeat `tools/db-engine-bench` on the
  phone once the app builds for Android.
- Android may stop the in-process server in the background; refresh must run from
  WorkManager rather than a long-lived loop.
