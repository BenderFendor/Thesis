# pg-to-sqlite

Copies a Thesis PostgreSQL database into a new SQLite file with the schema in
`backend/crates/thesis-db/migrations`. The source is only read.

```bash
cd tools/pg-to-sqlite && cargo build --release && cd ../..
tools/pg-to-sqlite/target/release/pg-to-sqlite \
  --from "postgresql://$(id -un)@localhost/newsdb?host=$HOME/.local/share/scoop/postgres/socket" \
  --to ~/scoop.sqlite
```

`./runlocal.sh` runs this once by itself (`scripts/runlocal-database`) when
`SCOOP_DATA_DIR/thesis.sqlite` is missing and an earlier cluster is present.

- Applies the SQLite migrations with SQLx's migrator, so the server sees the file
  as migrated.
- Reads each table as `to_jsonb` rows in UTC and converts each value by its
  PostgreSQL type. Timestamps are written in the one fixed-width form the patched
  `sqlx-sqlite` writes chrono values in (`backend/vendor/README.md`), with
  PostgreSQL's microseconds; `jsonb` and arrays become JSON text, numbers copied
  digit for digit; `bytea` becomes BLOB.
- Replaces rows the migrations seed with the source's rows, and skips tables the
  SQLite schema retired (`thesis_schema_authority`).
- Loads with foreign keys off, then reports per-table row counts and
  `PRAGMA foreign_key_check`. Exits non-zero on any count mismatch or orphan row.

`--migrations DIR` selects another migration directory. The target must not exist.
