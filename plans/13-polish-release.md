# C13 — Polish and release

Status: complete
Goal: finish the third-party client guide, enforce its links and pinned protocol version in automation, add reproducible desktop packaging and a tag-driven release workflow, record the update/signing policy, and leave the repository ready for a first public build.
Prerequisites: C12 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `CLIENT_GUIDE.md`, `docs/architecture.md`, `docs/security.md`, `docs/adr/0001-gpui-version.md`, `docs/adr/0006-settings-notifications.md`, `spec/docs/versioning.md`, `spec/docs/compatibility.md`, and `spec/docs/conventions.md`.

Normative reminders:

- This chunk changes **no wire behavior**. Do not add an endpoint, opcode, field, event, permission bit, or error code. Packaging and update policy are local concerns.
- The pinned snapshot in `spec/` stays untouched. `SPEC_VERSION`, `spec/SPEC_VERSION`, and `spec/manifest.json` must agree; only `make sync-spec` may change the snapshot.
- Never embed tokens, provider keys, private keys, certificates, or production data in scripts, workflows, packages, docs, or test fixtures.
- Release artifacts are built from a clean tagged commit and include `LICENSE` and `THIRD_PARTY_NOTICES.md`. Unsigned builds are labeled unsigned; do not claim signing, notarization, or auto-update that CI does not perform.
- Automatic updates are out of scope. The update policy is documented and user-visible; the client never downloads or executes a remote update without an explicit future design and ADR.
- Every new source or script file carries the AGPL header. Markdown, TOML, YAML, and JSON are exempt.
- Never publish a tag, create a GitHub release, or push anything from this session. The release workflow is written and reviewed, not executed.
- Do not block the GPUI foreground thread. The CLI path exits before GPUI starts; help/version output is local.
- Do not add a second UI framework, a webview, or an installer framework that is not in the plan.

## Tasks (5 max)

- [x] **Task 1 — Complete the client guide.**
  Fill every pending section of `CLIENT_GUIDE.md`: quickstart, system overview and trust boundaries, final REST conventions, permissions/UI-gating status, version negotiation and feature flags, consolidated security requirements, minimum viable client checklist and common mistakes, local nest/flock testing, validated implementation map, glossary, and AI usage guide. Update the status header, remove stale "pending" and chunk-status wording, and keep protocol requirements separate from reference implementation choices. No section may point to a chunk that will never arrive.

- [x] **Task 2 — Enforce guide integrity in CI.**
  Add a repository-level documentation check, preferably a Rust integration test in `crates/app/tests/docs.rs`, that scans root `*.md`, `docs/**/*.md`, and `plans/*.md` for relative links and anchors, verifies `SPEC_VERSION` against `spec/SPEC_VERSION` and `spec/manifest.json`, requires all 21 `CLIENT_GUIDE.md` sections, and rejects unfinished pending markers. Add a `make docs-check` target and an explicit CI step. Tests cover valid and broken links, anchor slugs, and version mismatch.

- [x] **Task 3 — Packaging and release workflow.**
  Add release-profile settings, a portable Unix packaging script, a PowerShell packaging script, and a tag-driven GitHub release workflow. Packages include the binary, `README.md`, `LICENSE`, and `THIRD_PARTY_NOTICES.md`; the macOS build is assembled as a `Huginn.app` bundle with camera/microphone usage strings; artifacts and `SHA256SUMS` are produced per platform. Do not use signing or notarization secrets. Run the macOS packaging path locally and verify the archive contents.

- [x] **Task 4 — Release hardening and update policy.**
  Add `SECURITY.md`, `CHANGELOG.md`, `docs/release.md`, and ADR 0007 covering artifact layout, signing/notarization gaps, manual update policy, and release rollback. Add a local `--version`/`--help` CLI path that exits before GPUI starts and reports the client and pinned protocol versions; keep GUI startup unchanged for no arguments. Update the About text to describe the documented manual-update policy. Tests cover argument parsing and the version/help output.

- [x] **Task 5 — Final docs and verification.**
  Update `README.md`, `docs/PLAN.md`, `docs/architecture.md`, `docs/security.md`, and `docs/PROGRESS.md` for the final state. Run `make check`, `make docs-check`, the CLI smoke test, and the macOS package smoke test. Record CI status, unsigned/unnotarized artifacts, Windows/Linux packaging verification, and remaining product gaps. Check every new file for the AGPL header.

## Acceptance criteria

- `CLIENT_GUIDE.md` has no pending sections, covers all 21 required headings, separates protocol from implementation, and is sufficient for a new client without reading this repository's source.
- `make docs-check` fails on a broken relative link, a missing anchor, a mismatched `SPEC_VERSION`, a missing guide section, or a pending marker, and passes on the current tree.
- `make check` is green. The CLI prints the client version and pinned protocol version for `--version` and help for `--help`, without starting GPUI, and rejects unknown arguments.
- The release workflow is tag-driven, produces macOS/Linux/Windows artifacts plus checksums, and never runs on a pull request. It contains no secrets or signing claims.
- A local macOS package contains `Huginn.app`, `README.md`, `LICENSE`, and `THIRD_PARTY_NOTICES.md`, and its checksum verifies.
- Security, changelog, release, and ADR 0007 documents exist and state the manual-update, unsigned-artifact, and rollback policies accurately.
- No protocol value was invented; `spec/` is unchanged; every touched source or script file has the AGPL header.

## Verification

- `make check` — green locally on macOS arm64; 488 tests, 1 ignored.
- `make docs-check` — green; 6 documentation tests.
- `cargo test -p huginn-client --test docs` — links, anchors, sections,
  pending markers, and version mismatch tests pass.
- `cargo run -p huginn-client -- --version` — `huginn-client 0.1.0` and
  `huginn-protocol 1.0.0-rc.1`.
- `cargo run -p huginn-client -- --help` — help text lists both flags.
- `./scripts/package.sh` on macOS arm64 — `Huginn.app` built; `plutil` passed;
  `shasum -a 256 -c SHA256SUMS` passed; packaged `--version` passed.
- Debug process smoke test stayed alive for six seconds with no panic.
- `spec/` was not modified by C13. Release tag, signing, notarization, live
  desktop notification, Windows/Linux package runs, and C13 CI remain unverified.

## Stop rule

This is the final planned chunk. Do not publish a release or move the plan beyond C13. Update `docs/PROGRESS.md` with a complete final hand-off.
