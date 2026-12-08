# C02 — Identity and onboarding

Status: complete
Goal: a user can create or recover a portable Ed25519 identity, store it safely, add a nest by URL, pass the well-known compatibility check, and register or log in, all from a first-run onboarding screen.
Prerequisites: C01 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/security.md`, `docs/architecture.md`, `docs/adr/0001-gpui-version.md`, and the identity/auth portions of the pinned spec (`spec/docs/conventions.md` §7, `spec/docs/adr/0004-identity-and-tokens.md`, `spec/schemas/nest/auth-*.yaml`, `spec/schemas/nest/token-pair.yaml`, `spec/schemas/nest/well-known.yaml`, `spec/schemas/nest/summary.yaml`, `spec/schemas/common/{features,limits,software}.yaml`).

Normative reminders:

- The wire contract is the pinned `spec/` snapshot. Never invent endpoints, fields, error codes, or events.
- Public keys are raw 32-byte Ed25519 keys encoded as unpadded base64url (43 chars). Signatures are raw 64 bytes encoded the same way (86 chars).
- The canonical auth bytes are `HUGINN-AUTH-V1\n<nest_id>\n<challenge>` with LF separators and no trailing newline.
- User IDs are server-side opaque `usr_` ULIDs. **Do not derive a user ID from the public key.** The missing client-side `usr_` derivation is a stale PLAN statement to correct in this chunk.
- Discovery is `GET /.well-known/huginn`, not `/.well-known/huginn-nest.json`.

## Tasks (5 max)

- [x] **Task 1 — Identity core.**
  Implement `huginn-identity` primitives: 32-byte seed generation, Ed25519 keypair, base64url public key and signature encoding, the 24-word BIP39 recovery phrase (English, 256-bit entropy), normalized phrase parsing with checksum validation, and canonical auth-byte signing. Zeroize secret material and keep phrases, seeds, and signatures out of `Debug`, `Display`, logs, and error strings. Tests: BIP39 256-bit all-zero vector, phrase round-trip, whitespace/case normalization, bad checksum and word count, RFC 8032 Ed25519 vector, canonical byte layout, signature verification, and redacted debug output.

- [x] **Task 2 — Secure storage and sessions.**
  Add a `SecretStore` abstraction with two backends: an OS-keychain store (`keyring`) and an Argon2id + XChaCha20-Poly1305 encrypted-file fallback with an authenticated header, atomic writes, and `0600` permissions on Unix. Add `IdentityVault` (seed, creation time, recovery-confirmed flag) and `SessionVault` (last nest URL, nest ID, user summary, rotating token pair and expiries). Tokens and seeds never appear in plaintext files or logs. Tests: encrypted-file round-trip, wrong passphrase, tamper/truncation detection, file permissions, vault state transitions, and an ignored real-keychain round-trip.

- [x] **Task 3 — Discovery and auth API client.**
  Extend `huginn-api` with typed well-known, challenge, verify, register, refresh, and logout types; a rustls-only `reqwest` client; typed error-envelope handling with `X-Request-Id` and `Retry-After`; strict base-URL validation (HTTPS, loopback HTTP only); no redirect following; highest-common-version negotiation for REST and gateway; and a high-level login-or-register flow that requests a fresh challenge for verify and, on `404 not_registered`, for registration. Tests with `wiremock`: success paths, unknown fields ignored, incompatible versions, invalid base URLs, redirects, malformed/error envelopes, `not_registered` fallback, `already_registered`/`username_taken`, and refresh rotation.

- [x] **Task 4 — Onboarding view and text input.**
  Add a GPUI `TextInput` entity to `huginn-ui` with a testable editing model (insert, backspace, delete, cursor movement, paste, masking, max length) and focus/click/caret rendering. Add an `OnboardingView` covering welcome, recovery-phrase display and three-word confirmation, phrase recovery, vault passphrase setup when the encrypted fallback is selected, nest URL entry, register/login, working/error states, and the signed-in result. The view is presentational: it emits intents and never performs I/O. Tests cover the editing model, confirmation challenge, and state transitions.

- [x] **Task 5 — App wiring, docs, and verification.**
  Add a Tokio runtime and a documented GPUI bridge (ADR 0002). Wire startup to choose keychain or encrypted fallback, resume a confirmed identity/session, and drive the onboarding intents through `huginn-identity` and `huginn-api` without blocking the foreground thread. Update `CLIENT_GUIDE.md` §3 and §5, `docs/security.md`, `docs/PLAN.md`, `docs/architecture.md`, and `docs/PROGRESS.md`. Correct the stale `usr_`/well-known-path statements. Run `make check`, smoke-test the app, and record limitations (keychain on CI, no IME/selection yet).

## Acceptance criteria

- A new identity is generated locally, displayed as 24 BIP39 words once, confirmed, and persisted only in the keychain or the encrypted fallback.
- Recovering from a phrase reproduces the same public key; wrong phrases are rejected without leaking words.
- The client signs exactly the canonical auth byte string from the pinned spec.
- A nest URL is validated, `/.well-known/huginn` is fetched, and the highest common REST/gateway versions are selected; incompatible nests fail with a clear message.
- Register and login use the challenge/sign/verify flow and store the rotating token pair securely.
- The encrypted fallback is usable when the keychain is unavailable; no secret is written in plaintext.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no invented protocol values exist.

## Verification

- `make check` — green locally on macOS arm64; 152 tests, 1 ignored.
- CI — green on macOS, Linux, and Windows (run `48127749829`).
- `cargo test -p huginn-identity` — 35 passed, 1 ignored (real keychain).
- `cargo test -p huginn-api` — 48 passed.
- `cargo test -p huginn-ui` — 45 passed.
- `cargo test -p huginn-client` — 24 passed.
- `cargo run -p huginn-client` — started in keychain mode and in file mode
  (`HUGINN_KEY_STORE=file`), stayed alive, and produced no panic. The
  interactive flow was not automated; see `docs/PROGRESS.md`.
- `git status` clean after the final task commit.

## Stop rule

Do not start C03. Update `docs/PROGRESS.md` with a complete hand-off and stop.
