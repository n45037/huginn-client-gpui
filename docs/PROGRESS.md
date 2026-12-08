# PROGRESS.md — Huginn Client

Updated: 2026-12-08 by OpenCode (bootstrap, license headers, git init)

## Hand-off

- **Last session:** 2026-12-08 — wrote the repository docs, applied the AGPL headers, and initialized git. No application code.
- **Current chunk:** C01 — Foundation. Status: not started.
- **Build/test:** no Cargo workspace, no Makefile, no CI. `make check` does not exist yet.
- **What works:** `AGENTS.md`, `LICENSE`, `docs/PLAN.md`, `plans/01-foundation.md`, and this hand-off define the repo contract and the first chunk. The git repository exists on `main`.
- **What is stubbed/broken:** everything else. No `Cargo.toml`, no `spec/` snapshot, and no `CLIENT_GUIDE.md`.
- **Next task:** C01 task 1 — create the Cargo workspace with the pinned GPUI dependency and an empty app window.
- **Traps:**
  - GPUI is pinned to `=0.2.2`. Do not upgrade without an ADR.
  - Do not invent protocol types before `huginn-protocol` P01 exists. Use a clearly marked placeholder and record the gap.
  - No network, database, audio, or media work on the GPUI foreground thread.
  - `CLIENT_GUIDE.md` is a required deliverable, not optional documentation.
  - Do not hand-edit the vendored `spec/`; use `make sync-spec`.
- **Commands:** none yet. C01 adds `make dev`, `make test`, `make lint`, `make check`, and `make sync-spec`.
- **Open questions:**
  - Does GPUI 0.2.2 build on Windows? If not, choose the pinned Zed revision or community fork by ADR.
  - Do official builds ship a baked-in GIF provider key, or require a user key?

## Current state

| Item | State |
|---|---|
| Git repository | initialized on `main`, local commits only |
| Cargo workspace | missing |
| App window | missing |
| Protocol snapshot | missing |
| `CLIENT_GUIDE.md` | missing |
| CI | missing |
| First chunk file | `plans/01-foundation.md` |

## Session log

### 2026-12-08 — bootstrap docs
- Wrote `AGENTS.md`, `docs/PLAN.md`, `docs/PROGRESS.md`, and `plans/01-foundation.md`.
- No code, tests, or commits.

### 2026-12-08 — license headers
- Removed the AGPL "How to Apply" appendix from `LICENSE`; the file now carries the project notice and the AGPL terms only.
- Documented the required AGPL header for every future source file in `AGENTS.md`.
- No source files exist yet to update.

### 2026-12-08 — git init
- Initialized the repository on `main`.
- Committed the planning docs, `AGENTS.md`, and `LICENSE` as the initial commit.
