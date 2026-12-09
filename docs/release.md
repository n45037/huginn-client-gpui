# Release process

Status: C13. The client ships GitHub release artifacts built from an annotated
`v*` tag. Builds are currently **unsigned** and updates are **manual**. The
decision is recorded in
[ADR 0007](adr/0007-packaging-update.md).

## Versioning

- The client version is `[workspace.package].version` in `Cargo.toml`, currently
  `0.1.0`.
- A release tag is `v<client version>`, for example `v0.1.0`. The release
  workflow refuses a tag that does not match the workspace version.
- The protocol version is independent and lives in [`SPEC_VERSION`](../SPEC_VERSION).
  A client release never changes the pinned protocol version implicitly; use
  `make sync-spec` in a separate, reviewed change.
- `CHANGELOG.md` follows Keep a Changelog. Move the `Unreleased` entries into a
  new version section before tagging.

## Pre-release gate

Run from a clean checkout of `main`:

```bash
make check
make docs-check
cargo test -p huginn-client --test docs
cargo run -p huginn-client -- --version
cargo run -p huginn-client -- --help
./scripts/package.sh   # macOS or Linux
```

For the macOS package, verify:

```bash
cd dist
shasum -a 256 -c SHA256SUMS
plutil -lint Huginn.app/Contents/Info.plist
unzip -l huginn-client-<version>-macos-<arch>.zip
Huginn.app/Contents/MacOS/huginn-client --version
```

On Windows, run `.\scripts\package.ps1` and verify the zip contains
`huginn-client.exe`, `README.md`, `LICENSE`, and `THIRD_PARTY_NOTICES.md`.
Windows and Linux packaging paths are defined by the release workflow and
scripts; run them locally on the target OS before declaring a release ready.
Do not tag from a dirty tree.

Confirm that:

- `SPEC_VERSION`, `spec/SPEC_VERSION`, and `spec/manifest.json` agree;
- `git diff -- spec/` is empty;
- every source and script file has the AGPL header;
- the guide has no pending sections and its links resolve;
- the changelog has a version section for the tag;
- no secret, token, key, certificate, or production data is in the tree.

## Tag and publish

```bash
git tag -a v0.1.0 -m "Huginn Client 0.1.0"
git push origin main
git push origin v0.1.0
```

The tag push runs `.github/workflows/release.yml`. It verifies the tag against
`Cargo.toml`, runs the workspace tests, packages on macOS, Linux, and Windows,
and publishes a GitHub release. The workflow needs the default
`GITHUB_TOKEN` with `contents: write`; it uses no signing or notarization
secrets.

Artifacts:

| Platform | File | Contents |
|---|---|---|
| macOS | `huginn-client-<version>-macos-<arch>.zip` | `Huginn.app` with the binary, `Info.plist`, `README.md`, `LICENSE`, `THIRD_PARTY_NOTICES.md` |
| Linux | `huginn-client-<version>-linux-<arch>.tar.gz` | `huginn-client`, `README.md`, `LICENSE`, `THIRD_PARTY_NOTICES.md` |
| Windows | `huginn-client-<version>-windows-<arch>.zip` | `huginn-client.exe`, `README.md`, `LICENSE`, `THIRD_PARTY_NOTICES.md` |
| All | `SHA256SUMS` | SHA-256 of every published archive |

The release job recomputes the combined `SHA256SUMS` from the downloaded
platform archives. Verify it before running a downloaded build:

```bash
shasum -a 256 -c SHA256SUMS
# or
sha256sum -c SHA256SUMS
```

## Signing and notarization

The 0.1.0 builds are unsigned:

- macOS Gatekeeper may block the app or require an explicit Open. There is no
  Developer ID signature, hardened-runtime entitlement, or notarization.
- Windows SmartScreen may warn. There is no Authenticode certificate.
- Linux has no package signature or repository metadata.

Do not describe these builds as signed, notarized, or verified by the operating
system. A future signing decision needs its own ADR, CI secrets, and a
reproducible signing/notarization step. Never commit a certificate or private
signing key.

## Update policy

Updates are manual:

- The client does not check for updates, download an installer, or execute a
  remote update.
- The About pane links to the GitHub releases page and states that updates are
  manual.
- A user downloads an archive, verifies `SHA256SUMS`, quits the old app, and
  replaces it. Settings and cached data stay in the platform data directory.
- There is no telemetry, update ping, or background version request.

An automatic updater is out of scope for 0.1.0. It would require a new ADR,
signature verification, rollback, and a trust model for the update channel.

## Rollback and bad releases

- Published tags are immutable. Never move, force-update, or delete a tag that
  has been used for a release.
- If an artifact is broken, mark the GitHub release as a pre-release or remove
  the affected asset, publish a patch version immediately, and update the
  release notes. Do not reuse the version number.
- If a security issue is involved, follow [`SECURITY.md`](../SECURITY.md) and
  coordinate disclosure before publishing details.
- If the protocol pin changes, cut a new client version; do not retag an
  existing build.

## Platform notes

- macOS: the `.app` bundle carries camera and microphone usage strings. Screen
  capture may still require the desktop's Screen Recording permission. The
  bundle is unsigned, so quarantine and Gatekeeper behavior must be tested from
  a downloaded zip, not only from `dist/`.
- Linux: the tar.gz contains a dynamically linked binary. Test it on a clean
  distribution matching the build runner and install the runtime libraries for
  GPUI, SQLite, PipeWire, and audio.
- Windows: the zip contains a dynamically linked `.exe`. Test it from a clean
  user profile and confirm the WebView-free GPUI window opens.
- Notifications and dock/taskbar badges are platform-dependent. macOS is the
  only platform with a native unread badge in 0.1.0.
