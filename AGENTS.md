# AGENTS.md

## Purpose

This repository is intended for Codex agents.

Target loop:

```txt
orient -> inspect -> edit -> self-test -> diagnose -> fix -> verify -> record learning
```

Codex-only conventions:
- Use `AGENTS.md` for durable instructions.
- Do not create `CLAUDE.md`.
- Do not create `.claude/`.

## Read First

Before editing code, read:
1. `docs/agent/repo-map.md`
2. `docs/agent/testing.md`
3. `docs/agent/workflows.md`
4. `docs/agent/known-errors.md`
5. `docs/agent/learnings.md`

## Orientation

Run:

```bash
scripts/agent-summary
```

If the script fails, inspect `README.md`, `verify.sh`, and stack manifests manually.

## Core Rules

- No emojis in logs, UI, docs, or notes.
- Keep writing concise and concrete.
- Never create markdown summary files (`*_SUMMARY.md`, `*-summary.md`, similar variants).
- Log meaningful process or behavior changes in `docs/Log.md`.
- Do not write standalone session logs to `./log/` for normal code changes.
- Before committing broad cleanup, check staged deletions against live references and keep package manifests aligned with tracked lockfiles.
- Before ending a merge or push-repair task, run `rg -n '<<<<<<<|=======|>>>>>>>'` on touched text files.
- Pre-existing lint/type errors discovered during verification must be fixed in the same session. Do not push blame or leave them for later.
- Rust domain crates are authoritative. Do not restore Python adapters or fallback implementations.

## Rust backend

- `backend/Cargo.toml` is the workspace root; `thesis-server` is the only backend.
- Python application code, PyO3, requirements and legacy workflows were removed.
  Historical source and specifications remain in Git history and migration plans.
- `runlocal.sh` builds the native server with local embeddings. The database is
  SQLite (`SCOOP_DATA_DIR/thesis.sqlite`); SQLx migrations are the sole schema
  authority; preserve existing data and capture fixtures.
- Use `scripts/self-test` for measured parallel checks and `scripts/check-rust`
  for focused native verification.
- Existing quality debt does not block Rust port completion or Python deletion
  (owner decision 2026-10-20). Keep thresholds and findings unchanged.
- Target logic tests under 10 seconds and a warm full gate under one minute.
  Report compile/network time separately. Microbenchmark defaults are 30 ms
  warm-up and 300 ms measurement per case.
- Evidence release review remains fail-closed. Development replay must report
  `release_eligible=false`; never manufacture independent reviewer approval.
- Apply Kani to bounded production kernels and Verus where unbounded proofs add
  coverage. Network/database behavior requires real integration checks.

## Feature Work And Quality Backlog

The active quality backlog is recorded in `docs/agent/lean-codebase-plan.md`. When a new
feature touches a system named in that backlog, the same change must include the applicable
backlog repair, regression coverage, and before/after evidence for its MI, CRAP, CCCC, Oxlint,
typecheck, and behavior-test gates. Keep unrelated backlog items separate, but do not add new
debt to a touched system while deferring its existing repair without recording the reason.

## Documentation Health

Treat `README.md`, `docs/`, and the GitHub Wiki as part of repo health.

Check documentation when a task changes public behavior, setup steps, install commands, config files, environment variables, CLI commands, public APIs, UI workflows, architecture, troubleshooting steps, dependencies, screenshots, or release behavior.

Documentation surfaces:
- `README.md`: short repo front page for what the project is, quick start, core commands, and links to deeper docs.
- `docs/`: developer, maintainer, and agent-facing documentation that should be reviewed with code.
- GitHub Wiki: longer end-user documentation, guides, workflows, troubleshooting, architecture explanations, and release notes. The wiki is a separate Git repository at `OWNER/REPO.wiki.git`; editing `docs/` does not update it.

Before editing documentation, read:
1. `docs/documentation-maintenance.md`
2. `docs/documentation-style-guide.md`

Before finishing a task, include one of:
- `Docs updated:` list changed README/docs/wiki pages and wiki commit hash if pushed.
- `Docs checked, no update needed:` give the concrete reason.
- `Docs update needed but not pushed:` explain the blocker and the exact pages that need changes.

## Self-Test Requirement

Before finishing any coding task, invoke:

```txt
$self-test
```

Or run:

```bash
scripts/self-test
```

In this repo, `scripts/self-test` uses `./verify.sh` as the strongest verification path when available.

## When To Use Websearch or Exa-Code

Use websearch for:
- official docs
- migration guides
- package manager behavior
- framework/test/build tooling updates

Use exa-code for:
- current API examples
- real GitHub usage patterns
- SDK and MCP setup examples
- unfamiliar framework conventions

Do not guess unfamiliar API payload shapes or tool behavior.

## Domain pointers

The RSS catalog is `backend/data/rss_sources.json`. Validate catalog and parser
contracts through `thesis-ingest` and the native server tests. For frontend
dependency changes, keep npm manifests aligned with tracked lockfiles.

## Done Means

A task is done only when:
- requested changes are complete
- strongest available verification ran
- failures are fixed or explicitly marked blocked with reason
- reusable failures are recorded in `docs/agent/known-errors.md`
- reusable lessons are recorded in `docs/agent/learnings.md`
- `docs/Log.md` is updated when behavior/process changed
