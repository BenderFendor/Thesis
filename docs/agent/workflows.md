# Development workflows

Read `repo-map.md`, `testing.md`, `known-errors.md` and `learnings.md` before
editing. Use `scripts/agent-summary` for the native workspace overview.

Run `./runlocal.sh` with no arguments. It uses the SQLite file `SCOOP_DATA_DIR/thesis.sqlite` (copying an earlier PostgreSQL database into it once) and starts the Rust backend and frontend. Database URLs are optional overrides. No Python environment or parser bridge is required.
`./runlocal.sh setup` checks tools; it installs nothing. Stop the launcher with
SIGTERM/Ctrl-C or `./runlocal.sh killall`; it only signals its recorded processes.

Trace real callers and failure paths before editing. Preserve dirty work and
runtime data. Use targeted tests, then `scripts/self-test`. Quality debt stays
visible with unchanged thresholds and does not block Python removal.

`npm --prefix frontend run build:app` builds the static frontend the desktop and
Android apps bundle (`frontend/out/`). Entity pages take query parameters, so link
to them through `frontend/lib/routes.ts` or `components/entity-links.tsx`.

Refresh `backend/openapi.json` and frontend generated types with
`./scripts/scoop schema refresh` after changing response or request types.
Update active docs and `docs/Log.md` when behavior or setup changes. Keep substantial
engineering state under `docs/agents/traces/`. Historical migration plans remain
intent references; Python implementations can be retrieved from Git history.
