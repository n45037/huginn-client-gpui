# PROGRESS.md — Huginn Client

Updated: 2026-12-08 by OpenCode (C01 foundation)

## Hand-off

- **Last session:** 2026-12-08 — completed C01 (workspace, GPUI window, runtime
  plumbing, theme/components, CI/Makefile, docs and guide skeleton).
- **Current chunk:** C01 — Foundation. Status: **complete**.
- **Next chunk:** C02 — Identity and onboarding. `plans/02-identity-onboarding.md`
  does not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C02 code.
- **Exact next task:** create `plans/02-identity-onboarding.md`, then C02 task 1.
  Do not start C02 in the C01 session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  53 tests pass (16 app, 4 api, 33 ui, 0 doc tests). CI is configured but has
  not been pushed or executed.
- **Git:** four commits on `main`:
  - `feat: scaffold workspace, window, runtime, and UI components`
  - `chore: add Makefile, CI matrix, and spec sync script`
  - `docs: add repository skeleton and client guide table of contents`
  - the C01 completion commit (this hand-off).

### What works

- `cargo run -p huginn-client` starts the app and keeps the GPUI window alive
  on macOS. Manual window-close testing was not automated.
- `make dev`, `make test`, `make lint`, `make check`, and `make sync-spec`.
- TOML config with `HUGINN_CONFIG`, `HUGINN_DATA_DIR`, `HUGINN_LOG_FILTER`, and
  `HUGINN_THEME` overrides. Unknown TOML keys are ignored.
- `tracing` logs to stderr; panic hook appends to `<data_dir>/crash.log` with
  timestamp, version, location, and bounded panic message only.
- Theme with dark and light palettes, WCAG contrast helpers, and tested
  contrast for body/muted text, accent text, buttons, badges, and avatars.
- Base components: button, icon button, input chrome, avatar, badge, tooltip.
- Vendored `huginn-protocol` snapshot `1.0.0-rc.1` in `spec/` and root
  `SPEC_VERSION`; `huginn-api` embeds the version via `include_str!`.
- `CLIENT_GUIDE.md` has all 21 required headings and states that the pinned
  spec is normative.
- GitHub Actions matrix for macOS, Linux, and Windows runs fmt, clippy with
  `-D warnings`, tests, build, and a spec-version consistency check.

### What is broken or stubbed

- Everything protocol-facing: no REST client, gateway, identity, keychain,
  SQLite store, WebRTC, audio, media, or GIF provider code.
- `huginn-gateway`, `huginn-identity`, `huginn-store`, `huginn-rtc`,
  `huginn-audio`, `huginn-media`, and `huginn-gif` are placeholder crates with
  only `CRATE_READY`.
- The `Input` component is presentational only: it displays a supplied value
  and placeholder but has no editing, selection, or IME handling. Real input
  lands with C03/C05.
- The CI workflow has never run. Linux system packages and Windows GPUI support
  are unverified.
- Window-close behavior was not automated; only process startup was smoke
  tested.

### Traps and environment quirks

- **GPUI is pinned to `=0.2.2`.** Do not upgrade without an ADR.
- **Metal Toolchain is missing on this machine** (Xcode 27.2, macOS 26.7), so
  the default GPUI macOS build fails compiling shaders. The workspace enables
  GPUI's `runtime_shaders` feature, which compiles the stitched shader source
  at runtime instead. Do not remove this feature without installing the Metal
  Toolchain or changing the ADR.
- `huginn-ui` must not depend on `huginn-api`, `huginn-gateway`, or
  `huginn-store`. It currently depends only on GPUI.
- Components need `#[derive(IntoElement)]` in addition to `impl RenderOnce` to
  be usable as children. `Stateful<Div>::tooltip` consumes `self`; chain it
  after `.id(...)`.
- `Theme` is installed as a GPUI global in `huginn_client::run`. Components
  fall back to the dark palette when no global is installed, which keeps unit
  tests simple.
- `spec/` is generated/vendored. Do not hand-edit it; run `make sync-spec`
  (default source `../protocol/dist/spec-snapshot`). Upstream protocol files
  keep their own headers and are exempt from the client AGPL header, per
  `AGENTS.md`.
- The vendored snapshot is 1.6 MB / 318 files. That is expected.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
- On macOS, current terminal runs report future-incompat warnings from
  dependency crates (`block`, `proc-macro-error2`). They do not fail the build.

### Commands

```bash
make dev
make test
make lint
make check
make sync-spec
cargo run -p huginn-client
```

Useful checks:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Open questions and gaps

- Does GPUI 0.2.2 build and run on Windows? The CI matrix is the first test.
  If it fails, record a platform exception and choose the fallback from ADR
  0001 by follow-up ADR.
- Does the Linux CI package list cover everything GPUI needs? Adjust
  `.github/workflows/ci.yml` from the first CI failure.
- Do official builds ship a baked-in GIF provider key, or require a user key?
  This stays open until C09.
- No protocol gaps were discovered in C01.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, four local commits, origin configured |
| Cargo workspace | complete, 10 crates |
| App window | opens and stays alive on macOS |
| Config / logging / crash log | implemented and tested |
| Theme and base components | implemented and tested |
| Protocol snapshot | vendored `1.0.0-rc.1` |
| `CLIENT_GUIDE.md` | skeleton with all 21 headings |
| CI | workflow added, not executed |
| Next chunk | C02 — identity and onboarding |

## Session log

### 2026-12-08 — bootstrap docs
- Wrote `AGENTS.md`, `docs/PLAN.md`, `docs/PROGRESS.md`, and
  `plans/01-foundation.md`.
- No code, tests, or commits.

### 2026-12-08 — license headers
- Removed the AGPL "How to Apply" appendix from `LICENSE`.
- Documented the required AGPL header for every future source file.

### 2026-12-08 — git init
- Initialized the repository on `main` and committed the planning docs.

### 2026-12-08 — C01 foundation
- Added the Cargo workspace, pinned GPUI 0.2.2, and all ten crates.
- Added the app window, config/env loading, logging, crash hook, theme, and six
  base components.
- Vendored the `huginn-protocol` 1.0.0-rc.1 snapshot and added `make sync-spec`.
- Added the Makefile, CI matrix, README, architecture/security docs, ADR 0001,
  and the `CLIENT_GUIDE.md` skeleton.
- `make check` green; 53 tests.
