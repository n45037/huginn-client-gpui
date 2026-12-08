# C01 — Foundation

Status: not started
Goal: create a buildable, testable Rust workspace with a pinned GPUI window, repo scaffolding, CI, and the `CLIENT_GUIDE.md` skeleton.
Prerequisites: none. This is the first chunk.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file.

## Tasks (5 max)

- [ ] **Task 1 — Cargo workspace and app window.** Create the workspace with the crates listed in `docs/PLAN.md` (`app`, `ui`, `api`, `gateway`, `identity`, `store`, `rtc`, `audio`, `media`, `gif`). Pin `gpui = "=0.2.2"`. Add `rust-toolchain.toml`. Open a minimal window that closes cleanly on macOS, Linux, and Windows where supported.
- [ ] **Task 2 — Runtime plumbing.** Add TOML config with env overrides, `tracing` setup, typed errors with `thiserror`, `anyhow` at the app edge, and a panic hook that writes a crash log without secrets.
- [ ] **Task 3 — Theme and base components.** Add theme tokens and the first `huginn-ui` components: button, icon button, input, avatar, badge, tooltip. Components must not perform I/O or depend on `huginn-api`, `huginn-gateway`, or `huginn-store`.
- [ ] **Task 4 — CI and Makefile.** Add GitHub Actions matrix for macOS, Linux, and Windows running fmt, clippy with `-D warnings`, tests, and build. Add `make dev`, `make test`, `make lint`, `make check`, and `make sync-spec`.
- [ ] **Task 5 — Repo skeleton and guide.** Add `README.md`, `docs/architecture.md`, `docs/security.md`, `docs/adr/0001-gpui-version.md`, a `spec/` placeholder with `SPEC_VERSION`, a minimal protocol type module skeleton in `huginn-api`, and `CLIENT_GUIDE.md` with the full table of contents from `docs/PLAN.md` §12. Initialize git and make the initial commit.

## Acceptance criteria

- `cargo run -p huginn-client` opens a window and exits cleanly.
- `make check` is green.
- CI is green on all three platforms, or a platform exception is documented in `docs/PROGRESS.md`.
- `CLIENT_GUIDE.md` contains all required section headings and states that the pinned protocol spec is normative.
- No protocol endpoint, opcode, field, or event is invented.
- No secrets, keys, or tokens are committed.

## Verification

- `make check`
- `cargo run -p huginn-client`
- `git status` is clean after the initial commit
- CI run link recorded in `docs/PROGRESS.md`

## Stop rule

Do not start C02. Update `docs/PROGRESS.md` with a complete hand-off and stop.
