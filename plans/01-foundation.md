# C01 — Foundation

Status: complete
Goal: create a buildable, testable Rust workspace with a pinned GPUI window, repo scaffolding, CI, and the `CLIENT_GUIDE.md` skeleton.
Prerequisites: none. This is the first chunk.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file.

## Tasks (5 max)

- [x] **Task 1 — Cargo workspace and app window.** Created the workspace with the crates listed in `docs/PLAN.md` (`app`, `ui`, `api`, `gateway`, `identity`, `store`, `rtc`, `audio`, `media`, `gif`). Pinned `gpui = "=0.2.2"` with the `runtime_shaders` feature. Added `rust-toolchain.toml`. Opens a minimal window that was smoke-tested on macOS.
- [x] **Task 2 — Runtime plumbing.** Added TOML config with env overrides, `tracing` setup, typed errors with `thiserror`, `anyhow` at the app edge, and a panic hook that appends to `crash.log` without dumping secrets.
- [x] **Task 3 — Theme and base components.** Added theme tokens and the first `huginn-ui` components: button, icon button, input, avatar, badge, tooltip. Components perform no I/O and depend only on GPUI.
- [x] **Task 4 — CI and Makefile.** Added GitHub Actions matrix for macOS, Linux, and Windows running fmt, clippy with `-D warnings`, tests, and build. Added `make dev`, `make test`, `make lint`, `make check`, and `make sync-spec`.
- [x] **Task 5 — Repo skeleton and guide.** Added `README.md`, `docs/architecture.md`, `docs/security.md`, `docs/adr/0001-gpui-version.md`, a vendored `spec/` snapshot with `SPEC_VERSION`, a minimal protocol module in `huginn-api`, and `CLIENT_GUIDE.md` with all required headings.

## Acceptance criteria

- `cargo run -p huginn-client` opens a window and exits cleanly.
- `make check` is green.
- CI is green on all three platforms, or a platform exception is documented in `docs/PROGRESS.md`.
- `CLIENT_GUIDE.md` contains all required section headings and states that the pinned protocol spec is normative.
- No protocol endpoint, opcode, field, or event is invented.
- No secrets, keys, or tokens are committed.

## Verification

- `make check` — green locally on macOS arm64.
- `cargo run -p huginn-client` — started and stayed alive; window close was not automated.
- `git status` is clean after the initial commit.
- CI run link: not available yet; the workflow has not been pushed or executed.

## Stop rule

Do not start C02. Update `docs/PROGRESS.md` with a complete hand-off and stop.
