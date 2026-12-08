# ADR 0001 — GPUI version and platform support

- Status: Accepted
- Date: 2026-12-08
- Decision owners: Huginn client maintainers

## Context

GPUI is pre-1.0 and its API changes between releases. The client needs a stable
UI foundation while the text, voice, and video chunks are built. The pinned
version is `=0.2.2`, as required by `docs/PLAN.md` and `AGENTS.md`.

Two platform issues affect the build:

1. GPUI compiles Metal shaders at build time on macOS by default. That requires
   the standalone Metal Toolchain inside Xcode. The local development machine
   (Xcode 27.2, macOS 26.7) does not have that component installed, so the
   default build fails before any client code is compiled.
2. GPUI's Windows support is unverified for this repository. CI now builds on
   Windows, but the first green run is the verification.

## Decision

- Pin `gpui = "=0.2.2"` in the workspace dependency table.
- Enable the `runtime_shaders` feature for every platform. On macOS this
  compiles the stitched shader source at runtime through the Metal framework
  instead of invoking `xcrun metal` during the build. Linux and Windows builds
  are unaffected.
- Keep all GPUI-specific widget code inside `huginn-ui`. The app crate may use
  GPUI for application and window lifecycle, but no other crate may depend on
  `gpui`.
- Do not upgrade GPUI without a new ADR and a smoke test on macOS, Linux, and
  Windows.
- If GPUI 0.2.2 cannot build or run on Windows, the fallback is a pinned Zed
  git revision or the community fork, chosen by a follow-up ADR. Until then the
  CI result is the source of truth.

## Consequences

- Builds do not depend on the Metal Toolchain being installed.
- Shader compilation moves to startup on macOS. This is a small one-time cost
  and does not change the public API or the protocol.
- CI and local builds use the same feature set, so a shader problem is visible
  in both.
- Upgrading GPUI remains deliberately expensive: one ADR, one version bump, and
  a three-platform smoke test.
- Windows support is provisional until CI is green there; the exception must be
  recorded in `docs/PROGRESS.md` if it is not.
