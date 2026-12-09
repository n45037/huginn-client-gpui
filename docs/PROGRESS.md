# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C04 gateway client)

## Hand-off

- **Last session:** 2026-12-09 — completed C04 (gateway v1 frame types,
  redacted tokens, jittered backoff, sequenced dispatches, heartbeat watchdog,
  close-code policy, the Tokio WebSocket loop with resume, loopback integration
  tests, and app bootstrap with token refresh and shell status updates).
- **Current chunk:** C04 — Gateway client. Status: **complete**.
- **Next chunk:** C05 — Text chat. `plans/05-text-chat.md` does not exist yet;
  create it from the chunk index in `docs/PLAN.md` before writing C05 code.
- **Exact next task:** create `plans/05-text-chat.md`, then C05 task 1. Do not
  start C05 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  228 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. C04 CI has not reported yet at hand-off time; run it before assuming
  Linux/Windows are green. The new gateway stack adds `tokio-tungstenite`,
  `tungstenite`, `webpki-roots`, and an integration test that binds a loopback
  TCP listener.
- **Git:** main has the C01–C03 history plus these C04 commits:
  - `feat(api): add gateway v1 frame types`
  - `feat(gateway): add backoff, sequencing, heartbeat, and session state`
  - `feat(gateway): connect, heartbeat, resume, and dispatch loop`
  - `feat: connect the gateway after shell hand-off and refresh tokens`
  - `docs: complete C04 gateway hand-off`

### What works

- `huginn-api::protocol::gateway`:
  - Typed `HELLO`, `IDENTIFY`, `READY`, `HEARTBEAT`, and `DISPATCH` frames,
    plus client `IDENTIFY`/`HEARTBEAT` serialization.
  - `GatewayToken` wraps access and resume tokens, redacts `Debug`, and zeroizes
    on drop. `IdentifyPayload` Debug is safe.
  - Validation for versions, session IDs, token lengths, heartbeat policy,
    capabilities, event names, and object payloads.
  - Unknown server opcodes map to `GatewayMessage::Unknown`; unknown fields are
    ignored. Malformed known frames are rejected.
- `huginn-gateway` core:
  - `Backoff` starts at 1 s, doubles, caps at 60 s, and applies ±20% jitter.
  - `SequenceGate` applies dispatches in order, ignores duplicates, and reports
    gaps without advancing. Fresh and resumed `READY` start points differ.
  - `HeartbeatWatchdog` expires after one interval plus one timeout of silence.
  - `classify_close` covers `1000`, `1001`, `1009`, `1011`, every documented
    `400x`/`401x` code, unknown `4xxx`, and abnormal transport closes.
  - `GatewaySessionStore` keeps the resume token, safe session snapshot, and a
    monotonic acknowledgement point. Invalid `READY` does not replace state.
- WebSocket controller:
  - `start`/`start_with_session` spawn a Tokio task and return
    `GatewayHandle` plus `GatewayEvents`.
  - Handshake: HELLO (5 s), version check, IDENTIFY (10 s to READY), valid
    READY, then online.
  - Answers server heartbeats with the highest acknowledged sequence and
    rate-limits unsolicited acknowledgements to one per second.
  - Emits dispatches only in sequence order; a gap emits `SequenceGap`, closes,
    and reconnects with resume.
  - Reconnects with backoff and the latest resume token. `4009` waits at least
    10 s. Auth/version/unknown-`4xxx` closes stop the controller.
  - Unsupported HELLO version closes with `1000`, reports `Incompatible`, and
    does not retry.
- App wiring:
  - After **Open shell**, the app loads the stored session off-thread,
    rediscovers the gateway URL and version, refreshes an access token expiring
    within 60 s, persists the rotated pair, and starts the controller.
  - Gateway events update the shell connection banner/status. Ready clears a
    previous error. Terminal closes show a safe error message.
  - Dispatch names and sequence numbers are logged at debug level; payloads are
    never logged. Each dispatch is acknowledged immediately in C04 because the
    event is ignored; C05 must move this after the SQLite commit.
- Tests:
  - 10 new `huginn-api` gateway tests.
  - 25 `huginn-gateway` unit tests and 5 loopback WebSocket tests: handshake,
    heartbeat acks, resume with duplicate replay, heartbeat timeout, invalid
    token, and unsupported version.
  - App tests for refresh-window decisions, status mapping, fatal messages, and
    the existing root-replacement test.

### What is broken or stubbed

- The shell still has no channels or members. Gateway `DISPATCH` data is
  acknowledged and discarded; C05 adds the cache and chat hydration.
- Acknowledgements happen when the event is delivered to the app, not after a
  database commit. C05 must move the acknowledgement to the cache boundary.
- Resume state lives only in memory. A process restart starts a fresh gateway
  session; persisting the resume token belongs with the cache chunk.
- `READY.resumed == false` is reported but the app does not refetch REST state
  yet. C05 must trigger a full channel/message resync.
- Terminal authentication/version closes show an error, but there is no
  re-authentication or return-to-onboarding flow. C12 owns settings/auth UX.
- The app sends no gateway capabilities yet (`media.v1` waits for the voice
  chunks).
- The gateway starts only after the user clicks **Open shell**. Restored
  sessions still stop on the signed-in screen first.
- App bootstrap has unit tests for decisions but no end-to-end app test against
  a fake nest/gateway. The gateway library itself has loopback coverage.
- No real-nest interactive gateway test was performed.
- `RootView` is still the static C01 view and is unused.
- No SQLite, chat, attachments, GIFs, voice, or video.

### Traps and environment quirks

- **Gateway v1 has no `RESUME`, `RESUMED`, `HEARTBEAT_ACK`, or
  `INVALID_SESSION` opcode.** Resume is `IDENTIFY.d.resume_token`; acceptance is
  `READY.d.resumed`. A rejected resume is a normal fresh `READY`, not an error.
- **Acknowledge after processing or persisting, not on receipt.** The gateway
  uses `ack_seq` as the resume point. C04 acknowledges after handing the event
  to the app because there is no cache; C05 must not keep that shortcut.
- **`tokio-tungstenite` needs the `url` feature** for `&Url` to implement
  `IntoClientRequest`. The workspace also uses `connect` and
  `rustls-tls-webpki-roots`; never disable TLS verification.
- **The controller rate-limits unsolicited heartbeat acknowledgements to one
  per second.** A server `HEARTBEAT` is always answered. Integration tests that
  expect an immediate ack must arrange for no heartbeat in the preceding second.
- **Loopback tests use real TCP and real WebSocket frames.** They bind
  `127.0.0.1:0`; do not replace them with a mock transport that skips the
  handshake.
- **Heartbeat timeout integration test takes about two seconds** because the
  schema minimum is 1000 ms interval plus 1000 ms timeout. Keep it; it proves
  the watchdog is wired to reconnect.
- **`GatewaySessionStore` clamps a preserved ack to the new `last_seq`.** A fresh
  `READY` keeps the highest processed sequence but never acknowledges beyond the
  server's current point.
- **`GatewayConfig::validate` rejects userinfo, query strings, and fragments in
  the gateway URL.** Tokens must stay out of URLs. It also rejects non-WS/WSS
  schemes and unsupported versions.
- **`GatewayToken` must stay opaque.** Use `.as_str()` only to build
  `IDENTIFY`; never put it in `tracing` fields, errors, or URLs.
- **Token refresh window is 60 seconds.** `access_needs_refresh` refreshes when
  the expiry is within one minute or unparseable. Save the rotated pair before
  connecting; the old refresh token is invalid after rotation.
- **The app bootstrap runs on Tokio and applies results through a weak shell
  entity.** Do not load the session or call discovery on the GPUI thread.
- **Resume events can replay from the last acknowledged point.** A resumed
  `READY` starts the `SequenceGate` at `last_ack + 1`; a fresh `READY` starts at
  `last_seq + 1`. Do not use `READY.last_seq` for resumed sessions.
- **Discovery re-runs on gateway start.** The stored session has no gateway URL;
  the app fetches `/.well-known/huginn` again. This also re-checks the trusted
  origin and negotiated version.
- **GPUI is pinned to `=0.2.2`.** Do not upgrade without an ADR.
- **GPUI test support needs the `test-support` feature.** It is set in the
  `huginn-ui` and `huginn-client` dev-dependencies.
- **`debug_bounds` is an accumulating map in GPUI 0.2.2.** Do not assert that a
  selector disappeared after it has appeared; check visible widths or use a
  fresh window.
- **Actions need focus.** The shell root is focused after `replace_root`.
- **`SharedString::as_deref()` is not `&str`.** Use `.as_str()` or `.as_ref()`.
- **`api.base_url` already includes `/api/v1`.**
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor.
- **User IDs are not derived from public keys.** `usr_` is a per-nest ULID.
- **`SecretStoreSlot` must be installed before any vault call.**
- **Encrypted vault defaults:** Argon2id 64 MiB, t=3, p=1; tests use 8 MiB, t=1.
  Minimum passphrase length is 8 characters.
- **Keyring features are enabled for all platforms.** Linux CI needs the
  Wayland/X11/fontconfig/dbus packages already in the workflow.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
- On macOS, current terminal runs report future-incompat warnings from
  dependency crates (`block`, `proc-macro-error2`). They do not fail the build.
- The Metal Toolchain is missing on this machine; keep GPUI's
  `runtime_shaders` feature unless ADR 0001 changes.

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
cargo test -p huginn-gateway
cargo test -p huginn-gateway --test connection
cargo test -p huginn-ui
cargo test -p huginn-client
cargo test -p huginn-client gateway
```

### Open questions and gaps

- Where should the resume token and gateway session snapshot be persisted?
  C05's SQLite cache is the natural place, but the exact table and retention
  need to be decided then.
- How should `READY.resumed == false` trigger a REST resync without losing the
  local outbox? C05 owns channel/message hydration and should define the
  ordering.
- Should the shell auto-enter and auto-connect on a restored session instead of
  requiring **Open shell**? C04 keeps the confirmation screen.
- Should a terminal `4002`/`4010` route the user back to onboarding immediately,
  or wait for a settings/auth flow in C12?
- Should `media.v1` be advertised only after the voice chunk lands? C04 sends
  no capabilities.
- CI has not yet run the new gateway stack on Linux/Windows; check the first C04
  run before assuming it is green.
- No unresolved protocol gaps. The implementation follows the pinned gateway
  docs and schemas; no opcodes or fields were invented.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C04 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding; **Open shell** opens the shell and starts the gateway |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Discovery / version negotiation | implemented and tested |
| Auth / token refresh | login/register/refresh tested; app refreshes near expiry |
| Onboarding UI | implemented; interactive flow not automated |
| Shell navigation | implemented; no live channels yet |
| Gateway frame types | implemented, redacted, and tested |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| Gateway event bridge | status and dispatch events update the app/shell |
| SQLite / chat | not started |
| CI | C04 run pending |
| Next chunk | C05 — text chat |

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
- Added Ed25519 identities, BIP39 recovery phrase, canonical auth signing,
  keychain storage, Argon2id + XChaCha20-Poly1305 fallback, identity/session
  vaults, well-known discovery, version negotiation, and the auth client.
- Added the editable text input, onboarding view, app services, Tokio/GPUI
  bridge, startup resume, and docs/guide updates.
- Corrected stale `usr_` and well-known-path statements; implemented the
  `/api/v1`-prefixed `api.base_url` from the golden fixture.
- Fixed Linux/Wayland packages, `libdbus-1-dev`, the Windows clippy size lint,
  and the `xattr` build; made the crash test cross-platform.
- Bound stored sessions to the owning public key and rejected cross-origin
  discovery URLs.
- `make check` green; 152 tests, 1 ignored. CI green on all three platforms
  (run `48127749829`).

### 2026-12-09 — C03 shell and navigation
- Created `plans/03-shell-navigation.md`.
- Added `huginn-ui::shell`: session profile, connection/status states, open
  channel-kind parsing, nest/room/channel entries, responsive layout, and
  index-based selection with wrapping navigation.
- Added `ConnectionBanner`, `ChannelItem`, and `rail`/`content` theme tokens.
- Built `ShellView`: rail, sidebar, main pane, user panel, optional member
  column, banner, and empty/loading/error states.
- Added GPUI actions, bindings, root focus, and the onboarding profile payload.
- Wired app root replacement and enabled GPUI window tests.
- `make check` green; 184 tests, 1 ignored. CI green on all three platforms
  (run `48130289478`).

### 2026-12-09 — C04 gateway client
- Created `plans/04-gateway.md`.
- Added gateway v1 frame types and validated/redacted tokens in `huginn-api`.
- Added backoff, sequence gate, heartbeat watchdog, close policy, and session
  store to `huginn-gateway`.
- Built the Tokio WebSocket controller with HELLO/IDENTIFY/READY, heartbeat
  acks, ordered dispatches, resume, and jittered reconnect.
- Added five loopback WebSocket tests covering handshake, heartbeat, resume
  duplicate replay, heartbeat timeout, invalid token, and unsupported version.
- Wired app bootstrap: stored session, 60-second refresh window, rediscovery,
  gateway start after **Open shell**, and shell banner updates.
- `make check` green; 228 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.
