# ADR 0007 — Packaging, signing, and update strategy

Status: accepted
Date: 2026-12-09
Supersedes: none

## Context

The client is a native Rust/GPUI desktop binary with no webview, no installer
framework, and no central account service. The first public build targets macOS,
Linux, and Windows. Signing certificates, notarization credentials, and update
infrastructure are not available in the repository, and adding them would
introduce release secrets and a new trust boundary. The project ships under
AGPL-3.0-or-later and must include its license and third-party notices with every
binary.

The choices are:

- hand-written shell/PowerShell packaging plus a tag-driven GitHub Actions
  workflow, or an external packager/installer tool;
- raw archives and a macOS `.app` bundle, or native installers;
- manual updates, or an automatic updater/installer;
- unsigned artifacts for 0.1.0, or blocking the release until signing exists.

## Decision

- **Packaging.** A `v*` tag builds the workspace on macOS, Linux, and Windows.
  The Unix script produces a `Huginn.app` zip on macOS and a tar.gz on Linux;
  the PowerShell script produces a zip on Windows. Every package contains the
  binary or bundle plus `README.md`, `LICENSE`, and `THIRD_PARTY_NOTICES.md`.
  The macOS `Info.plist` carries the camera and microphone usage strings.
- **Checksums.** Each platform build writes a SHA-256 file; the release job
  recomputes one combined `SHA256SUMS` from the downloaded archives and
  publishes it with the release.
- **Version gate.** The release workflow refuses a tag that does not match
  `[workspace.package].version` and verifies the pinned spec version before
  packaging. Tags and protocol snapshots are never moved.
- **Signing.** 0.1.0 artifacts are unsigned. There is no Developer ID signature,
  hardened runtime, notarization, Authenticode signature, Linux package
  signing, or repository metadata. Release notes and the documentation must say
  so. Users verify `SHA256SUMS` before running a downloaded build.
- **Updates.** Updates are manual. The client does not check for updates,
  download an installer, or execute a remote update. The About pane links to
  the GitHub releases page. There is no update telemetry.
- **Release source.** A release is built from a clean `main` commit that passed
  `make check`, `make docs-check`, and the platform package smoke test. The
  tag pipeline reruns the workspace tests before packaging.
- **Failure handling.** A bad release gets a new patch version. A published tag
  is never moved or reused; affected assets may be withdrawn or the release
  marked as a pre-release while the fix ships.

## Alternatives considered

- **External packager or installer framework.** Rejected for 0.1.0 because it
  adds a build-time dependency and platform-specific installer behavior before
  the app has a stable release cadence. The scripts are small and auditable.
- **Native installers (`.dmg`, `.deb`, `.rpm`, `.msi`).** Deferred. They need
  signing, upgrade/uninstall semantics, and distribution infrastructure. Raw
  archives are enough for the first public build.
- **Automatic updater.** Rejected for 0.1.0. A secure updater needs a signed
  manifest, key rotation, rollback, platform integration, and a privacy review.
  Shipping an unsigned self-updater would be worse than manual downloads.
- **Blocking the release on signing.** Rejected because it would prevent any
  public build. The unsigned status is explicit, checksums are published, and
  signing gets its own ADR when credentials exist.

## Consequences

- macOS Gatekeeper may block the app; Windows SmartScreen may warn; Linux users
  must trust the archive and checksum. This is documented in
  [`docs/release.md`](../release.md).
- Users install and update manually. There is no delta update, background
  download, or automatic rollback.
- Release automation has no signing secrets, and a leaked CI token cannot sign
  an update. The tradeoff is that users cannot verify the publisher through the
  OS trust store.
- Packaging behavior is platform-specific and must be smoke-tested on the target
  OS. macOS and Linux were exercised locally in C13; Windows packaging is
  defined but requires a Windows runner or local Windows machine.
- A future signing/notarization/updater change requires a new ADR, a documented
  key-custody plan, and reproducible verification. It must never silently
  weaken the current "manual and verifiable" policy.

## References

- [Release process](../release.md)
- [Security policy](../../SECURITY.md)
- [Unix packaging script](../../scripts/package.sh)
- [Windows packaging script](../../scripts/package.ps1)
- [Release workflow](../../.github/workflows/release.yml)
- [Architecture](../architecture.md)
- [Security](../security.md)
