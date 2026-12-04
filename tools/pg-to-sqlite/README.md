# pg-to-sqlite

Copies a Thesis PostgreSQL database into a new SQLite file with the schema in
`backend/crates/thesis-db/migrations-sqlite`. The source is only read.

```bash
cd tools/pg-to-sqlite && cargo build --release && cd ../..
tools/pg-to-sqlite/target/release/pg-to-sqlite \
  --from "$(scripts/runlocal-postgres | tail -1)" --to ~/scoop.sqlite
```

- Applies the SQLite migrations with SQLx's migrator, so the server sees the file
  as migrated.
- Reads each table as `to_jsonb` rows in UTC and converts each value by its
  PostgreSQL type. Timestamps are re-encoded exactly as `sqlx-sqlite` 0.8.6 writes
  chrono values; `jsonb` and arrays become JSON text; `bytea` becomes BLOB.
- Loads with foreign keys off, then reports per-table row counts and
  `PRAGMA foreign_key_check`. Exits non-zero on any count mismatch or orphan row.

`--migrations DIR` selects another migration directory. The target must not exist.
