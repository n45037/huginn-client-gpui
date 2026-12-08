# PROGRESS.md — Huginn Client

Updated: 2026-12-08 by OpenCode (C02 identity and onboarding)

## Hand-off

- **Last session:** 2026-12-08 — completed C02 (Ed25519 identity, BIP39 recovery
  phrase, keychain and encrypted-file storage, session storage, well-known
  discovery, version negotiation, auth/token client, editable text input,
  onboarding view, and the Tokio/GPUI bridge).
- **Current chunk:** C02 — Identity and onboarding. Status: **complete**.
- **Next chunk:** C03 — Shell and navigation. `plans/03-shell-navigation.md`
  does not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C03 code.
- **Exact next task:** create `plans/03-shell-navigation.md`, then C03 task 1.
  Do not start C03 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  152 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. CI history: macOS has passed. The first Linux run failed installing the
  nonexistent `libwayland-protocols` package; Windows failed `result_large_err`
  in `config.rs`. The next run got further: Linux clippy hit the broken upstream
  `xattr` 0.2.x crate pulled in by GPUI, and Windows tests asserted a Unix-only
  `IsADirectory` error kind. With the shim and the cross-platform test fix, the
  Linux job is green. Windows then failed only on an unused import in the shim;
  that is fixed in the next commit. macOS was queued. The next run should be
  fully green.
- **Git:** main has the C01 history plus these C02 commits:
  - `docs: add C02 identity and onboarding chunk plan`
  - `feat(identity): add Ed25519 keys, BIP39 phrase, and auth signing`
  - `feat(identity): add keychain and encrypted-file secret storage`
  - `feat(api): add nest discovery, version negotiation, and auth client`
  - `feat(ui): add editable text input and onboarding view`
  - `feat: wire onboarding, identity storage, and nest authentication`
  - `fix(ci): correct Linux packages and box the TOML parse error`
  - `fix(identity): bind stored sessions to the owning identity`
  - `fix(api): reject cross-origin discovery URLs`
  - `fix(ci): patch xattr for Linux and fix the Windows crash test`
  - `fix(vendor): gate the CString import for Windows`

### What works

- `huginn-identity`:
  - 32-byte seed generation, Ed25519 keypair, RFC 8032 vector, unpadded
    base64url public keys and signatures.
  - 24-word BIP39 English phrase, normalized parsing, checksum validation,
    phrase-to-seed recovery, sealed zeroizing storage, redacted `Debug`.
  - Canonical `HUGINN-AUTH-V1\n<nest_id>\n<challenge>` signing.
  - Keychain store and Argon2id + XChaCha20-Poly1305 encrypted-file store.
  - Identity and last-session vaults; sessions include nest name, user summary,
    the owning public key, token pair, and expiries. A session for a different
    key is cleared on startup.
- `huginn-api`:
  - HTTPS/loopback-only URL validation, no redirects, bounded response bodies.
  - `/.well-known/huginn` parsing/validation, highest-common REST/gateway
    version negotiation, and `api.base_url` handling. The entered origin is the
    trust anchor: cross-origin `public_url`, API, or gateway URLs are rejected.
  - Challenge, verify, register, refresh, and logout calls with typed error
    envelopes, request IDs, and `Retry-After`.
  - Login-or-register flow: verify first, fresh challenge for register, expired
    challenge retry once, already-registered race fallback to verify.
- `huginn-ui`:
  - Editable `TextInput` (insert, backspace/delete, cursor movement, paste,
    masking, max length, ASCII lowercase) with a testable `TextBuffer`.
  - `OnboardingView` phases: welcome, phrase display, three-word confirmation,
    recovery phrase import, vault unlock/create, nest URL, registration,
    working, and signed-in.
- `huginn-client`:
  - Tokio runtime and `AppServices`, late-bound `SecretStoreSlot`, onboarding
    intent handler, startup resume, and background storage/network work.
  - Keychain mode loads identity/session on startup; file mode shows unlock or
    create-passphrase first.
  - `security.key_store = "keychain" | "file"` in TOML and
    `HUGINN_KEY_STORE` override; `security.key_store = "file"` uses
    `<data_dir>/vault.huginn`.
- App process starts and stays alive on macOS in both keychain and file modes.
  No panic was observed during the C02 smoke test.

### What is broken or stubbed

- Everything after authentication: no gateway, SQLite cache, chat, members,
  discovery UI, attachments, GIFs, voice, or video.
- `OnboardingView` signed-in screen is a placeholder. C03 replaces the window
  root with the shell and navigation.
- Automatic token refresh is not scheduled. `AuthSession::refresh` exists and is
  tested at the API level, but startup restores a session even if its access
  token has expired. C04 should refresh before the gateway connect.
- Keychain failure at save time does not automatically switch to the encrypted
  file. The user must set `security.key_store = "file"` and restart. Automatic
  fallback is a settings/polish decision.
- Switching `security.key_store` does not migrate an existing identity between
  backends. The new backend starts empty; keep using the old setting or recover
  from the phrase.
- The TXT input has no IME composition, selection, mouse-position caret
  placement, horizontal scrolling, or Enter-submit callback. It is sufficient
  for ASCII onboarding fields; the shell/chat chunks need the full editor.
- The real OS-keychain round-trip test is `#[ignore]`d. It was not run in this
  session, so macOS Keychain prompts and Linux Secret Service behavior remain
  unverified.
- Onboarding was not exercised interactively through the window; only process
  startup and the non-GPUI state machine/API tests ran. Window-close behavior is
  still not automated.
- CI is one small Windows warning away from green. Fixed so far: Linux package
  names, `libdbus-1-dev`, Windows clippy size lint, the broken `xattr`
  dependency, the Unix-only crash-test assertion, and the shim import gating.
  The Linux job is green; the next run must confirm Windows and macOS.
- `RootView` is still the static C01 view and is no longer used by the app.

### Traps and environment quirks

- **GPUI is pinned to `=0.2.2`.** Do not upgrade without an ADR.
- **Metal Toolchain is missing on this machine.** The workspace enables GPUI's
  `runtime_shaders` feature. Do not remove it without installing the toolchain
  or changing ADR 0001.
- **GPUI pulls `zed-async-tar` -> `xattr` 0.2.x, which does not compile on
  Linux with current `libc` (it references macOS-only `ENOATTR`).** `vendor/xattr`
  is a tiny `set`-only shim patched through `[patch.crates-io]`. It carries the
  AGPL header and deliberately allows `unsafe` for the FFI call. Do not remove it
  without verifying a GPUI upgrade.
- **`api.base_url` already includes `/api/v1`.** The golden fixture uses
  `https://nest.example.test/api/v1`. Join relative `auth/...` paths against it;
  do not append `/api/v1` twice. The client defaults to `<origin>/api/v1/`
  before discovery.
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor. A deployment that intentionally serves the API or gateway from
  another host needs an explicit trusted-origin setting and an ADR.
- **User IDs are not derived from public keys.** `usr_` is a per-nest ULID
  assigned by the server. The old PLAN/security wording was corrected in C02.
- **Discovery is `/.well-known/huginn`.** The old `huginn-nest.json` wording was
  stale and was corrected.
- **Never update the onboarding view synchronously from an intent handler.**
  Intent handlers run inside a `Context<OnboardingView>` borrow. Spawn work and
  update through the weak entity later. See ADR 0002.
- **`SharedString::as_deref()` is not `&str`;** it returns part of an `ArcCow`.
  Use `.clone()` or `.as_ref()` when building UI text.
- **`Button` element IDs are derived from label + variant.** Two visible buttons
  with the same label in one frame can collide. Keep labels unique per screen.
- **`SecretStoreSlot` must be installed before any vault call.** Keychain mode
  installs it at startup; file mode installs it after unlock/create.
- **Encrypted vault defaults:** Argon2id 64 MiB, t=3, p=1; tests use 8 MiB, t=1.
  Minimum passphrase length is 8 characters. File mode writes `vault.huginn`
  with `0600` permissions on Unix.
- **Keyring features are enabled for all platforms** in the workspace
  (`apple-native`, `windows-native`, `sync-secret-service`, `crypto-rust`).
  Linux may need `dbus`/Secret Service packages in CI.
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
HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
cargo test -p huginn-identity
cargo test -p huginn-api
cargo test -p huginn-ui
cargo test -p huginn-client
```

### Open questions and gaps

- Should the client fall back to the encrypted file automatically when the
  keychain is unavailable, or require an explicit setting? C02 requires the
  setting; the startup error explains it.
- Should a future settings screen allow an explicitly trusted cross-origin API
  or gateway host? C02 rejects them for security; a nest that serves its API on
  a separate subdomain will not authenticate until this is addressed.
- Should the encrypted vault rekey its Argon2 parameters on unlock? Not in C02.
- Token refresh timing belongs with the gateway chunk. The session record has
  both expiries, but no refresh scheduler exists yet.
- Does the Linux CI image need more than `libdbus-1-dev` for keyring/Secret
  Service? The next run will show build-time needs; runtime availability is
  irrelevant because unit tests use the memory store and the real-keychain test
  is ignored.
- Does Windows GPUI compile and test once clippy passes? The first run never
  reached tests.
- No unresolved protocol gaps. The `api.base_url` semantics were confirmed by
  the golden fixture and are implemented accordingly.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01 + C02 commits, origin configured |
| Cargo workspace | complete, 10 crates |
| App window | opens to the onboarding view and stays alive on macOS |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Discovery / version negotiation | implemented and tested |
| Auth / tokens / refresh method | implemented and tested |
| Onboarding UI | implemented; interactive flow not automated |
| Runtime bridge | Tokio + GPUI weak-entity pattern, ADR 0002 |
| Gateway / SQLite / chat | not started |
| CI | macOS green; Linux/Windows fixes pushed, fresh run pending |
| Next chunk | C03 — shell and navigation |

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

### 2026-12-08 — C02 identity and onboarding
- Created the C02 chunk file with five tasks.
- Added Ed25519 identities, BIP39 recovery phrase, canonical auth signing,
  keychain storage, Argon2id + XChaCha20-Poly1305 fallback, identity/session
  vaults, well-known discovery, version negotiation, and the auth client.
- Added the editable text input, onboarding view, app services, Tokio/GPUI
  bridge, startup resume, and docs/guide updates.
- Corrected stale `usr_` and well-known-path statements; implemented the
  `/api/v1`-prefixed `api.base_url` from the golden fixture.
- Inspected CI runs: fixed the Linux Wayland package name, added `libdbus-1-dev`,
  boxed the TOML parse error for the Windows clippy size lint, patched the
  broken `xattr` transitive dependency with `vendor/xattr`, and made the crash
  error-kind test cross-platform.
- Bound stored sessions to the owning public key and rejected cross-origin
  discovery URLs, so a nest document cannot relay credentials to another nest.
- `make check` green; 152 tests, 1 ignored.
