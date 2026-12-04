# db-engine-bench

Measures the Thesis job workload on candidate embedded databases. Five tasks run
at once: an RSS upsert writer (200 rows per transaction), two bulk-import writers
(500 rows each), a one-row progress writer every 5 ms, and a UI reader. After the
window, stored row counts are checked against what every writer reported.

Standalone crate with its own lockfile; it is not a backend workspace member.

```bash
cd tools/db-engine-bench
cargo run --release -- --seconds 20 --dir ~/.cache/db-engine-bench
cargo run --release -- --seconds 30 --pace-ms 100 sqlite-single-writer turso-mvcc
```

Engines: `sqlite-pool`, `sqlite-single-writer`, `turso-wal`, `turso-mvcc`,
`turso-mvcc-passive`, `sqlx-turso-mvcc`. `--pace-ms` makes batch writers sleep
between transactions; `0` (the default) saturates the database.

Results and the decision they support: `docs/plans/android/00-plan.md`.
`vendor/sqlx-turso-core` is a patched adapter; see its `VENDOR.md`.
