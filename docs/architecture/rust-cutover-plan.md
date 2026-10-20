# Rust cutover state

The owner approved deleting Python on 2026-10-20 while existing lint, complexity
and maintainability debt remains. Rust is the only backend implementation.

Removed: Python application, tests, scripts, Alembic runtime, type stubs,
requirements, PyO3 crate and obsolete Python CI workflows. Preserved: static
assets, SQLx migrations, frozen captures, runtime data and unrelated dirty work.

`runlocal.sh` and the container build the native server. `scripts/scoop evidence
replay` calls the native disposable-database replay command. The gate retains
its quality thresholds; fast feedback and port completion are separate from
paying down that debt.

Remaining release checks include independent corpus review, live optional
provider behavior and a container build on a machine with Docker. No mandatory
soak duration applies. See the active trace for actual tests and launcher results:
`docs/agents/traces/rust-only-removal-and-fast-verification.md`.

Rollback uses Git history or the private working-source backup recorded in the
trace. Do not reset unrelated work or restore a parallel compatibility backend.
