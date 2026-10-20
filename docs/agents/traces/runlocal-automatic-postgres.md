# One-command native startup

Goal: plain ./runlocal.sh starts PostgreSQL, Rust backend and Next.js without
requiring a database URL. User explicitly requested the old automatic behavior.

History inspected: HEAD:runlocal.sh and commit0db67cc. They supplied newsdb
connection defaults, started PostgreSQL and created missing roles/databases.
The rewrite incorrectly replaced that behavior with an export prerequisite.

Change: scripts/runlocal-postgres initializes/reuses a persistent user-owned
cluster under SCOOP_DATA_DIR/postgres (default ~/.local/share/scoop/postgres),
starts it on a private Unix socket, creates newsdb if missing and returns its URL.
An explicit URL is checked and used unchanged. No privileged operations, package
installation or relaxed durability. A lock serializes initialization.
PostgreSQL stays running after the application stops, like the old host service.

runlocal.sh calls that helper for backend/all/services and starts Rust from
backend/ so dotenvy loads backend/.env. Explicit exported values take precedence.
Frontend-only startup does not start PostgreSQL.

Regression: real initdb/pg_ctl/psql run proves creation, repeated startup, stopped
cluster restart, row persistence, fsync=on and listen_addresses empty. Passed in
1.216 seconds. Bash syntax and targeted JavaScript lint passed.

Status: complete. `env -u THESIS_RUST_DATABASE_URL -u DATABASE_URL ./runlocal.sh`
initialized the default persistent database and started both services. Native
readiness on8000 and frontend on3000 returned200. Default database has7,452
articles after live ingestion; fsync=on and no TCP listener. runlocal killall
stopped the application; persistent PostgreSQL remains available for the next run.

Required self-test completed in40.537 s. Native workspace/build/schema, client
checks, cycles and duplication passed. Existing line/dead-code debt,117 CCCC
violations,45 lint warnings and152 MI violations remain unchanged. Tracked files
were unchanged during verification. Reports: /tmp/thesis-auto-postgres-gate.json
and /tmp/thesis-auto-postgres-gate-time.log. Bash syntax and git diff --check pass.
Rollback: restore the previous launcher and remove the helper; preserve the data
directory. Never delete the managed PostgreSQL cluster as part of rollback.
