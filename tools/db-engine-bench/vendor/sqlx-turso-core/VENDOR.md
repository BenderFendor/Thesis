# Vendored: sqlx-turso-core

- Upstream: crates.io `sqlx-turso-core` 0.1.0-alpha.1 (2026-05-26), source
  `crates/sqlx-turso-core` in https://github.com/avencera/sqlx-turso at commit
  `039d11615822b706817c9f4168209acf5c7fff71`.
- License: MIT OR Apache-2.0 (upstream `Cargo.toml`). The published crate ships
  no license text; see the upstream repository.
- Why vendored: only `tools/db-engine-bench` uses it, to measure Turso 0.8.4
  MVCC through SQLx. Upstream pins `turso = "=0.7.0-pre.3"`.

## Patches

1. `Cargo.toml`: `turso` `=0.7.0-pre.3` -> `=0.8.4`.
2. `src/error.rs`: map turso 0.8's `BatchStatementFailed` and
   `BatchRollbackFailed` to the SQLite code of the wrapped error.

Verification after patching: the crate's own suite,
`cargo test --features chrono,json,migrate,runtime-tokio`, passed 73 of 73.

Drop this copy when upstream releases a version on turso >= 0.8.4.
