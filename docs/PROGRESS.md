# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C12 Settings)

## Hand-off

- **Last session:** 2026-12-09 — completed C12 (settings model and SQLite
  persistence, settings pane, runtime apply, desktop notifications, unread
  title/dock badge, keyboard access, docs/ADR 0006).
- **Current chunk:** C12 — Settings and notifications. Status: **complete**.
- **Next chunk:** C13 — Polish and release. `plans/13-polish-release.md` does
  not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C13 code.
- **Exact next task:** create `plans/13-polish-release.md`, then C13 task 1.
  Do not start C13 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  476 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. CI has not yet run C12 on Linux/Windows; new cross-platform risk is
  `notify-rust` (`mac-notification-sys` on macOS, WinRT toast on Windows, zbus
  on Linux) plus the macOS `objc2` dock-badge dependency.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; no panic in the log.
  No live desktop notification, dock badge, screen reader, or OS permission
  prompt was exercised.
- **Git:** main has the C01–C11 history plus these C12 commits:
  - `feat(settings): persist local settings over config defaults`
  - `feat(settings): add the settings pane and runtime apply`
  - `feat(notifications): add desktop alerts and unread badge`
  - `feat(settings): add keyboard access and shortcut catalog`
  - `fix(settings): redact provider keys and scope shortcut actions`
  - `docs: complete C12 settings hand-off`

### What works

- `huginn-ui::settings`:
  - `SettingsTab` catalog (Account, Audio, Video, Appearance, Notifications,
    GIF, Shortcuts, About), cycling, and indices.
  - `SettingsValues` with serde JSON round trips, defaults, sanitization
    (theme/provider/filter/rating/dimension/bitrate bounds), empty-device
    normalization, and redacted `Debug` for the provider key.
  - `SettingsModel` with open/close, tab selection, dirty tracking,
    Saving/Saved/Error states, reset, device choices, account/about info,
    stepper adjustments, and a shortcut catalog.
- Settings pane:
  - Opened from the sidebar gear or `Cmd/Ctrl+,`; closed by Escape or the Close
    button; members column hides while it is open.
  - Account, audio input/output, video camera/screen and numeric defaults,
    dark/light theme, desktop-notification toggle, GIF provider/key/filter/
    rating/autoplay, shortcut catalog, and About/log/release surfaces.
  - Save/Reset/Close with a safe status line; provider key field is masked and
    synced on open/save/reset.
  - Keyboard access: `Cmd/Ctrl+S` save, `Cmd/Ctrl+Shift+R` reset,
    `Ctrl+Alt+Left/Right` tab movement, `Cmd/Ctrl+Shift+1…8` direct tabs.
- App persistence and apply:
  - One versioned JSON record under `settings.v1` in the SQLite `settings`
    table; config file/environment are startup defaults and a valid persisted
    record overrides them.
  - Corrupt records fall back to config with a redacted warning; saved values
    are sanitized before use.
  - Saving updates services, the GPUI theme global, GIF placeholder/autoplay,
    and the voice worker's next-join audio/video defaults on Tokio.
  - `[notifications] desktop` config plus `HUGINN_NOTIFICATIONS_DESKTOP`.
- Notifications and unread:
  - Testable notification policy (enabled, created, non-self, inactive
    channel), 200-character flattened bodies, and a dedicated `notify-rust`
    queue thread that never blocks the UI or Tokio.
  - Chat worker emits an `Incoming` update only for created messages in
    inactive channels and skips the author's own messages for unread.
  - Total advisory unread appears as `Huginn (N)` in the window title; macOS
    sets the dock badge with safe `objc2-app-kit` calls.
- Retained from C05–C11: cache/outbox, chat, members/presence/typing, unread,
  discovery/invites, attachments, reactions, safe links, GIFs, voice/video,
  Opus/cpal, and WebRTC.

### What is broken or stubbed

- **Account settings are read-only.** Sign-out, password recovery, and
  portable-identity controls are not implemented.
- **There is no automatic update check.** About links to GitHub releases and
  says so; no network check or downloader exists.
- **Windows and Linux have no native badge.** Only the window title shows the
  unread count; the macOS dock badge is the only OS badge.
- **GPUI 0.2.2 has no platform accessibility tree.** Controls have labels,
  tooltips, focus, and keyboard actions, but screen-reader semantics remain
  limited.
- **Notifications do not track window focus.** They fire for messages in
  inactive channels even when the app is focused on another channel. There is
  no "only when unfocused" toggle.
- No live desktop notification, dock badge, or OS permission prompt was
  exercised. Provider/OS behavior may vary by desktop environment and app
  bundling.
- **The GIF provider key is stored in the SQLite settings record** as an app
  key under ADR 0003, not in the keychain. It is redacted from Debug/logs but
  is plaintext on disk; this is a recorded policy choice.
- Numeric video settings use steppers; there are no typed width/height/fps/
  bitrate fields or validation messages.
- Audio/video device changes apply on the next voice join or capture toggle,
  not to a live media session.
- Persisted settings override config/env; there is no "reset to config"
  action yet.
- Retained C11 gaps: no AEC/NS/AGC, no effective SPEAK/STREAM permission
  resolution, no simulcast publishing, server-side STREAM loss does not stop
  local capture immediately, no camera MJPEG fallback, and no live SFU/TURN/
  second-peer test.
- Chat REST calls still do not refresh an access token on `401 token_expired`.
- Channel/room gateway events are still not applied; the sidebar refreshes only
  on a full resync.
- Resume state is still process-local; gateway resume tokens do not survive
  restart.
- `RootView` is still the static C01 view and is unused.

### Traps and environment quirks

- **`settings.v1` is the only settings key.** Bump the key/schema if the shape
  changes incompatibly; do not scatter new keys without a migration story.
- **`SettingsValues::Debug` redacts the provider key.** Do not derive Debug
  again or log the raw struct. The app's settings save path must not log values.
- **Persisted settings win over config and env.** This is intentional for
  user-edited preferences; tests cover the precedence.
- **Sanitize before and after load/save.** A corrupt record must never fail
  startup or reach a service unvalidated.
- **The notifier queue is a dedicated thread.** Never call `notify-rust` on the
  GPUI or Tokio worker.
- **Notification policy is a second guard.** The chat worker filters created,
  inactive-channel, non-self messages; the policy re-checks enabled/created/
  non-self/active-channel. Keep both.
- **`ChatUpdate::Incoming` is not applied to the shell.** The gateway update
  loop consumes it for notifications and the UI match arm is a no-op.
- **The unread title is set during render.** Do not set it from background
  tasks; compare against the cached title to avoid a platform call every frame.
- **The macOS dock badge must run on the main thread.** `MainThreadMarker::new`
  makes the safe path explicit; other platforms are a no-op.
- **`Cmd/Ctrl+S` only saves when settings is open.** The action handler checks
  the pane; the same applies to tab actions.
- **Escape order is settings, lightbox, GIF picker, reaction picker.**
- **The provider key input is an entity.** Sync it after configure/save/reset;
  do not read it from a stale model.
- **`notify-rust` platform risk.** macOS uses `mac-notification-sys`, Windows
  uses WinRT toast, Linux uses zbus/D-Bus. CI has not run C12 yet.
- **GPUI is pinned to `=0.2.2`.** Keep `runtime_shaders`.
- **The workspace forbids unsafe code.** Use safe `objc2` bindings; no raw
  `msg_send!`.
- **`cargo fmt --all -- --check` must pass**; the Makefile runs it before
  clippy.
- macOS terminal runs report future-incompat warnings from `block`,
  `proc-macro-error2`, and older ecosystem crates; they do not fail the build.

### Commands

```bash
make dev
make test
make lint
make check
make sync-spec
HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
HUGINN_NOTIFICATIONS_DESKTOP=false cargo run -p huginn-client
cargo test -p huginn-ui settings
cargo test -p huginn-ui settings_pane_opens_navigates_and_saves
cargo test -p huginn-ui settings_shortcut_opens_and_escape_closes
cargo test -p huginn-client settings::
cargo test -p huginn-client notifications::
cargo test -p huginn-client chat::tests::unread
```

### Open questions and gaps

- Should account sign-out/recovery land in C13 or a later security chunk?
- Should Windows/Linux native unread badges use a tray icon, a taskbar adapter,
  or only the title?
- Should notifications add an "only when unfocused" policy? GPUI 0.2.2 has no
  window-activation observer; a foreground polling task would be needed.
- Should the GIF provider key move to the keychain despite ADR 0003 calling it
  an app key?
- Should numeric video settings become text fields with validation?
- Should live audio/video device changes restart the media path immediately?
- Should persisted settings have a "reset to config" action?
- How should automatic updates and signing work across the three platforms?
- Which audio-processing stack should provide AEC/NS/AGC?
- How should the client learn `SPEAK`/`STREAM` permission?
- Should C13 or a later chunk add simulcast publishing?
- Should voice auto-rejoin after gateway reconnect?
- Should self mute/deafen roll back on a failed REST update?
- Should the jitter buffer prefill and run Opus PLC on gaps?
- Where should channel/room gateway events be applied?
- Where should cross-restart gateway resume state live?
- CI has not yet run C11 or C12 on Linux/Windows; xcap/nokhwa/PipeWire and
  notify-rust are the main build risks.
- No unresolved protocol gaps. Settings and notifications are local-only and
  do not add wire behavior.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C12 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → discovery → shell → chat + members + voice + video + settings |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Nest discovery / version negotiation | implemented and tested |
| Flock discovery / multi-flock search | implemented; first page per flock |
| Invite-code join | implemented; no invite URL format in v1 |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; channel IDs and live room/channel lists |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | schema v2 plus local settings JSON |
| Chat UI | virtualized timeline, grouping, composer, edit/delete, unread divider |
| Outbox / optimistic sends | implemented; retries while gateway is online |
| Gateway application | message/room/member/reaction/prune/voice events, presence, typing; ack after application |
| Members / presence / typing | implemented: grouped list, role colors, profile card, typing expiry, unread badges |
| Attachments | uploads with progress/cancel, drop/paste, previews, lightbox, file cards/save |
| Reactions | pills, quick picker, REST toggles, gateway events |
| Links | https-only external open |
| GIFs | Klipy default, Giphy fallback, picker search/trending, embeds, autoplay setting |
| Voice | REST lifecycle, VOICE_SIGNAL, roster/self-state UI, cpal+Opus, webrtc 0.21 peer; AEC/listen-only gaps |
| Video / screen share | camera/screen capture, pure-Rust VP8, tracks, tiles, source picker, per-source failure; no simulcast/live test |
| Settings | persisted pane for account/audio/video/appearance/notifications/GIF/shortcuts/about; account read-only |
| Notifications | native desktop queue + policy, unread title, macOS dock badge; no Windows/Linux badge |
| Accessibility | keyboard actions and labels; no GPUI accessibility tree |
| CI | C05–C12 runs pending |
| Next chunk | C13 — Polish and release |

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
- Fixed Linux/Wayland packages, `libdbus-1-dev`, the Windows clippy size lint,
  and the `xattr` build; made the crash test cross-platform.
- Bound stored sessions to the owning public key and rejected cross-origin
  discovery URLs.
- `make check` green; 152 tests, 1 ignored. CI green on all three platforms
  (run `48127749829`).

### 2026-12-09 — C03 shell and navigation
- Added the pure shell model, connection banner, channel row, theme layers,
  responsive shell layout, keyboard shortcuts, and onboarding-to-shell hand-off.
- Enabled GPUI window tests.
- `make check` green; 184 tests, 1 ignored. CI green on all three platforms
  (run `48130289478`).

### 2026-12-09 — C04 gateway client
- Added gateway frame types, redacted tokens, jittered backoff, sequence gate,
  heartbeat watchdog, close policy, session store, and the Tokio WebSocket loop.
- Added loopback handshake/resume/heartbeat-timeout tests.
- Wired app bootstrap, token refresh, and shell connection states.
- `make check` green; 228 tests, 1 ignored. CI green on all three platforms
  (run `48302744880`).

### 2026-12-09 — C05 text chat
- Created `plans/05-text-chat.md`.
- Added the SQLite cache with rooms, channels, messages, read states, outbox,
  drafts, settings, migrations, prune, and retry state.
- Added room/channel/message REST types and authenticated cursor routes.
- Added the chat timeline model, virtualized list, composer, message actions,
  unread divider, and shell protocol IDs.
- Added the Tokio chat worker: hydration, cached-first history, optimistic
  sends, outbox retry, edit/delete rollback, gateway message/prune application,
  `resumed: false` refetch, and ack-after-commit.
- `make check` green; 270 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — C06 members, presence, typing
- Created `plans/06-members-presence.md`.
- Added member/role/presence/typing wire types, validation, and authenticated
  member/role cursor routes.
- Bumped the local cache to schema v2 with members, roles, and advisory unread
  counts plus a verified v1→v2 migration.
- Added the pure member model, grouped member column with role colors and
  presence dots, profile card, typing indicator, and sidebar unread badges.
- Extended the chat worker to hydrate members/roles cache-first, apply
  member/role/presence/typing events before acknowledgement, expire typing, and
  reset ephemeral state on a full resync.
- `make check` green; 304 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — C07 discovery and invites
- Created `plans/07-discovery-invites.md`.
- Added flock well-known/listing/search types and a validated `FlockClient`
  with origin pinning and `v1` negotiation.
- Added `[discovery] flocks`/`HUGINN_FLOCKS`, settings-backed runtime flock
  persistence, and a pure merged discovery model.
- Added the onboarding discovery page: parallel multi-flock search, filters,
  sort, result cards, add/remove flock controls, and per-flock health.
- Carried invite codes from connect into registration and mapped closed,
  invalid, banned, incompatible, and unreachable errors.
- `make check` green; 331 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — composer send crash fix
- Fixed the GPUI "cannot update TextInput while it is already being updated"
  abort triggered by Enter or Send: the submit callback cleared the composer
  entity from inside the input's key handler. `TextInput::on_submit` now returns
  whether the value was accepted and the input clears itself; the Send button
  clears after `submit_composer` returns.
- Added component tests for accepted and rejected submits and a shell test that
  drives the real focus/type/Enter path.
- `make check` green; 349 tests, 1 ignored. No protocol-visible change.

### 2026-12-09 — C08 attachments and reactions
- Created `plans/08-attachments-reactions.md`.
- Added multipart upload, authenticated same-origin downloads, reaction
  add/remove routes, reaction event validation, and wiremock coverage.
- Added the chat attachment/reaction/upload/link model and composer state.
- Added image previews, lightbox, file cards, reaction pills/picker, upload
  chips with progress/cancel, drag-and-drop, paste-image, and https link
  rendering.
- Added app upload tasks, private preview/download writes, attachment IDs in
  the outbox, reaction event application, and OS link opening.
- `make check` green; 347 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — C09 GIF picker and provider integration
- Created `plans/09-gif-picker.md`.
- Added `huginn-gif` with a provider-neutral client, Klipy native and Giphy
  native adapters, safe error typing, HTTPS/field validation, response caps,
  and 19 wiremock tests.
- Added `[gif]` config and `HUGINN_GIF_*` env overrides with provider/autoplay
  validation.
- Added `ChatEmbed`, selected-GIF picker state, message embeds, composer GIF
  button/picker, attribution, selected-GIF chip, autoplay placeholder/reveal,
  and Escape/× dismissal.
- Added app provider tasks, shell autoplay/placeholder wiring, and embed
  propagation through `ChatCommand::Send`, `MessageCreateRequest.embeds`, the
  outbox, cache, and message rendering.
- Added ADR 0003 (GIF provider default and key policy), filled
  `CLIENT_GUIDE.md` §11 and the embed parts of §10, and updated README, PLAN,
  architecture, and security docs.
- `make check` green; 380 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic or key. No live provider request was made; CI result pending.

### 2026-12-09 — C10 Voice
- Created `plans/10-voice.md`.
- Added the voice protocol module with session/roster/ICE/media/signal types,
  validation, redacted debug output, and the authenticated voice REST routes.
- Added `VOICE_SIGNAL` to both gateway directions, unsequenced routing, and the
  `media.v1` capability; loopback tests prove no sequence consumption.
- Added the pure voice roster/speaking/self-state model, voice channel rows,
  join/leave/mute/deafen panel, per-user volume, feature gating, and tests.
- Added `huginn-audio` (cpal, Opus, capture/playback mixer) and `huginn-rtc`
  (webrtc 0.21 peer, local Opus track, SDP validation, polite rollback, remote
  track decode) with unit tests.
- Added `[voice]` config/env, the voice worker, REST lifecycle, media bridge,
  gateway signal routing, `voice.state`/`voice.speaking` application, speaking
  expiry, and docs/ADR 0004.
- `make check` green; 418 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. No live microphone/SFU/TURN/second peer was available;
  AEC/NS/AGC and listen-only permission gating remain gaps; CI result pending.

### 2026-12-09 — C11 Video and screen share
- Created `plans/11-video.md` from the chunk index.
- Added `huginn-media` camera/screen capture, frame validation/letterboxing,
  RGBA/I420 conversion, pure-Rust VP8 encode/decode, previews, and errors.
- Added camera/screen VP8 tracks to `huginn-rtc`, dynamic track renegotiation,
  remote video depacketization/decode, PLI requests, and per-m-line SDP checks.
- Added the pure `huginn-ui::video` model, source picker, video stage, local
  preview, remote tiles, and GPUI `RenderImage` conversion.
- Added `[video]` config/env, join-time device enumeration, REST self-flag
  updates, capture lifecycle, remote frame forwarding, and per-source failure
  isolation in the voice worker.
- Added ADR 0005, third-party VP8 notices, guide/architecture/security/README
  updates, and Linux CI PipeWire/SPA packages.
- `make check` green; 453 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. No live camera, screen, SFU, TURN, or second peer was
  available; simulcast publishing, AEC/NS/AGC, and effective permission gating
  remain gaps; CI result pending.

### 2026-12-09 — C12 Settings and notifications
- Created `plans/12-settings-notifications.md` from the chunk index.
- Added the pure settings model, `SettingsValues` serde/sanitization/redacted
  debug, tab catalog, dirty/saving states, device/account/about data, and
  shortcut catalog.
- Added versioned SQLite settings persistence over config/env defaults, service
  and voice-worker apply, theme switching, GIF provider/autoplay updates, and
  audio/video next-join defaults.
- Added the settings pane with Account, Audio, Video, Appearance,
  Notifications, GIF, Shortcuts, and About; Save/Reset/Close; device choices;
  theme/GIF controls; and read-only build/path info.
- Added native desktop notifications with a non-blocking queue and a testable
  created/non-self/inactive-channel policy, total unread in the window title,
  and a macOS dock badge via safe `objc2` calls.
- Added settings and notification keybinds, Escape close, save/reset/tab
  shortcuts, a shortcut catalog, API-key focus, and the GPUI accessibility
  limitation note.
- Added ADR 0006, guide/architecture/security/README/PLAN updates.
- `make check` green; 476 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. No live desktop notification, dock badge, screen reader, or
  OS permission prompt was exercised; Windows/Linux native badges and account
  sign-out remain gaps; CI result pending.
