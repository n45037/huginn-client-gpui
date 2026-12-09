# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (interface refresh after C13)

## Hand-off

- **Last session:** 2026-12-09 — post-C13 interface polish: new palette and
  layered surfaces, branded onboarding, shell chrome, composer, member cards,
  settings tabs, wrapping chat text, and hover-revealed reaction actions.
- **Current chunk:** C13 — Polish and release. Status: **complete**. The
  interface refresh is a bounded follow-up, not a new chunk.
- **Next chunk:** none planned. Do not create a C14 file from this hand-off.
- **Exact next task:** review the refreshed interface and cut `v0.1.0` following
  [`release.md`](release.md), or plan follow-up work explicitly. No release tag
  or GitHub release was published in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  489 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip); doc tests are
  0. `make docs-check` passes with 6 integration tests. CI has not yet run
  C05–C13 on Linux/Windows; the main cross-platform risks remain `notify-rust`,
  `objc2`, `xcap`, `nokhwa`, and the release PowerShell path.
- **Smoke tests:** the debug client stayed alive on the onboarding screen and
  was captured with `screencapture`; a temporary local preview window (since
  deleted) was used to inspect the shell in dark and light modes with messages,
  members, roles, unread badges, and settings open. No panic was seen. The
  refreshed UI was not exercised against a live gateway in this session.
- **Git:** main has the C01–C13 history plus the interface-refresh commit(s)
  from this session. No release tag was cut.

### What works

- **Interface refresh (post-C13).** The theme now has layered depth and an
  indigo/violet accent with `elevated`, `accent_alt`, and `accent_soft` tokens.
  Onboarding is a branded 600 px card with a gradient mark, primary/secondary
  action hierarchy, and version/AGPL footer. The shell refresh covers the nest
  rail accent bar, sidebar identity header and user card, channel-header glyph
  tile, raised composer, member/profile cards, settings tabs, empty-state
  ornaments, and a 1180×760 default window. Chat text is 16 px, wraps correctly,
  and reaction-add controls appear only on message hover. Both palettes pass the
  existing WCAG contrast tests.
- **C13 guide and checks.** `CLIENT_GUIDE.md` is complete for the pinned
  `1.0.0-rc.1` snapshot: all 21 sections are filled, including quickstart,
  system/trust boundaries, REST, permissions, version negotiation, security,
  MVP walkthrough, local nest/flock testing, map, glossary, and AI usage.
  `crates/app/tests/docs.rs` checks relative links, heading anchors, the 21
  sections, pending markers, `SPEC_VERSION`, `spec/SPEC_VERSION`, and
  `spec/manifest.json`. `make docs-check` and CI run it.
- **C13 packaging.** `[profile.release]` enables thin LTO, one codegen unit, and
  stripped symbols. `scripts/package.sh` builds `Huginn.app` + zip on macOS and
  a tar.gz on Linux; `scripts/package.ps1` builds a Windows zip. Every package
  carries `README.md`, `LICENSE`, and `THIRD_PARTY_NOTICES.md`; the scripts
  write a local `SHA256SUMS`. `.github/workflows/release.yml` is tag-driven,
  verifies the tag/version and spec version, runs the workspace tests,
  packages on all three platforms, and publishes one combined `SHA256SUMS`.
- **C13 CLI and policy.** `--version` prints the client and protocol versions;
  `--help` prints usage; both exit before configuration, keychain, SQLite, or
  GPUI. Unknown or repeated arguments fail with a safe message. `SECURITY.md`,
  `CHANGELOG.md`, `docs/release.md`, and ADR 0007 record unsigned artifacts,
  manual updates, checksum verification, and rollback.
- **Retained C01–C12:** identity/recovery/keychain/vault, discovery and
  multi-flock search, invite joins, auth/refresh, gateway handshake/heartbeat/
  resume/backoff, SQLite cache and outbox, text chat, members/roles/presence/
  typing, unread, attachments, reactions, safe links, GIFs, voice/video,
  Opus/cpal, WebRTC, persisted settings, notifications, and the unread
  title/macOS dock badge.
- Local macOS verification: release package built, `plutil` passed,
  `shasum -a 256 -c SHA256SUMS` passed, packaged `--version` printed the
  expected client and protocol versions, and the debug app stayed alive for six
  seconds with no panic.

### What is broken or stubbed

- **No release has been tagged or published.** The tree is release-ready, but
  `v0.1.0` still needs a human review and tag push. `CHANGELOG.md` has an
  `Unreleased` section, not a versioned release section.
- **CI has not run C05–C13 on Linux/Windows.** Only local macOS arm64 is
  verified; Windows/Linux packaging scripts are defined but were not executed
  locally. The new `notify-rust`, `xcap`, `nokhwa`, `objc2`, and PowerShell
  paths are the main build risks.
- **Artifacts are unsigned and not notarized.** macOS Gatekeeper and Windows
  SmartScreen may warn. There is no Developer ID, hardened runtime,
  Authenticode, Linux package signature, installer, or app-store build.
- **There is no automatic updater.** This is a deliberate policy: About links
  to GitHub releases and says updates are manual. No network check, download,
  or remote execution path exists.
- **Windows and Linux have no native badge.** Only the window title shows the
  unread count; the macOS dock badge is the only OS badge.
- **Account settings are read-only.** Sign-out, password recovery, and
  portable-identity controls are not implemented.
- **GPUI 0.2.2 has no platform accessibility tree.** Controls have labels,
  tooltips, focus, and keyboard actions, but screen-reader semantics remain
  limited.
- **The interface refresh has no visual regression tests.** It was verified with
  local screenshots of onboarding, the dark/light shell, and settings. Animations
  and CSS-style group-hover transitions are unavailable in GPUI 0.2.2, so hover
  states are immediate. The macOS titlebar keeps the system appearance in light
  mode; the window content switches to the light palette. Settings content is
  still mostly plain field rows, and channel/voice empty states use the new
  ornament but no illustrations.
- **Notifications do not track window focus.** They fire for messages in
  inactive channels even when the app is focused on another channel. There is
  no "only when unfocused" toggle.
- No live desktop notification, dock badge, screen reader, signing, or OS
  permission prompt was exercised. Provider/OS behavior may vary by desktop
  environment and app bundling.
- **The GIF provider key is stored in the SQLite settings record** as an app
  key under ADR 0003, not in the keychain. It is redacted from Debug/logs but
  is plaintext on disk; this is a recorded policy choice.
- Numeric video settings use steppers; there are no typed width/height/fps/
  bitrate fields or validation messages.
- Audio/video device changes apply on the next voice join or capture toggle,
  not to a live media session.
- Persisted settings override config/env; there is no "reset to config"
  action yet.
- The docs check validates relative files, local anchors, guide sections, and
  the pinned version. It does not make network requests or check external URL
  liveness; it deliberately skips `spec/` and the workspace `target/`.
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

- **Theme tokens are part of the contract of every component.** If you add a
  color/token, update both `Theme::dark()` and `Theme::light()`, and keep the
  contrast tests green. `accent_soft` is translucent by design; do not replace
  it with a solid color or selected rows lose the layered look.
- **GPUI gradients need `linear_color_stop`.** `linear_gradient(angle, a, b)`
  accepts `LinearColorStop`, not raw `Rgba`; wrap both colors with
  `linear_color_stop(color, 0.0/1.0)`. The brand mark and onboarding background
  use this.
- **Chat message segments are full-width flex items.** Text and link segments
  use `w_full().min_w_0()` so long messages wrap inside the virtual list; a
  link therefore starts on its own line. Do not remove the `w_full()` from the
  row element or the list will measure max-content and clip messages.
- **Reaction-add visibility is view state.** `ShellView::hovered_message` is set
  by `on_hover` on each message row and cleared on channel switch; the add
  control reserves space and fades in with `opacity`. GPUI 0.2.2 has no
  `group_hover`, so do not try to express this with CSS-style selectors.
- **The default window is 1180×760 with a 720×520 minimum.** The onboarding card
  is 600 px wide. Shell layout breakpoints are unchanged; tests still assert the
  56/64/72 px rail and 190/220/240 px sidebar widths.
- **`make check` is the gate.** Visual-only edits still need fmt, clippy, tests,
  and the build; `cargo fmt --all` first.
- **A release tag must match `[workspace.package].version`.** The workflow
  refuses `v0.1.0` when `Cargo.toml` says another version. Do not rewrite the
  tag or force-push a published tag.
- **Pushing a `v*` tag publishes.** The release workflow creates a GitHub
  release. Do not push a tag until the final review is done; this session did
  not tag or publish.
- **`spec/` is untouched by C13.** `SPEC_VERSION`, `spec/SPEC_VERSION`, and
  `spec/manifest.json` must agree. Use `make sync-spec`; never hand-edit the
  vendored snapshot.
- **The docs check is a Rust test.** It scans root `*.md`, `docs/**/*.md`, and
  `plans/*.md`; it skips `spec/` and `target/`. New relative links and heading
  anchors must resolve. It checks GitHub-style slugs; punctuation in a heading
  changes the TOC anchor (this is why §10 was fixed).
- **External URL liveness is not checked.** The docs test makes no network
  requests. Do not turn CI into a flaky web crawler.
- **`--version`/`--help` must stay before `run_app`.** They deliberately do not
  load config, open SQLite, touch the keychain, or start GPUI. Moving them into
  the app path breaks the pre-GPUI smoke test.
- **The package scripts and workflow duplicate the version readers.** The
  shell `awk`, PowerShell parser, and workflow `awk` all read
  `[workspace.package].version`; keep them in sync if the manifest layout
  changes.
- **`dist/` is ignored.** Local archives and checksums are not committed.
  The mac `.app` is assembled locally; the zip is the artifact.
- **Packages are unsigned.** Do not add signing secrets, certificates, or
  notarization claims without a new ADR and protected CI configuration.
- **`docs/adr/0005-video.md` links to the published nest documentation.** Do
  not restore a sibling-checkout path like `../../../nest/docs/video.md`; CI
  does not have the other repository.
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
  uses WinRT toast, Linux uses zbus/D-Bus. CI has not run C12/C13 yet.
- **GPUI is pinned to `=0.2.2`.** Keep `runtime_shaders`.
- **The workspace forbids unsafe code.** Use safe `objc2` bindings; no raw
  `msg_send!`.
- **`cargo fmt --all -- --check` must pass**; the Makefile runs it before
  clippy.
- macOS terminal runs report future-incompat warnings from `block`,
  `proc-macro-error2`, and older ecosystem crates; they do not fail the build.
- The local `make package` release build takes a few minutes from cold and
  writes ~9.5 MB mac zip (`~21 MB` binary stripped inside). Leave `dist/` out
  of commits.

### Commands

```bash
make dev
make test
make lint
make check
make docs-check
make package
make sync-spec

cargo run -p huginn-client -- --version
cargo run -p huginn-client -- --help
cargo test -p huginn-client --test docs
cargo test -p huginn-client cli::
cargo test -p huginn-ui settings
cargo test -p huginn-client settings::
cargo test -p huginn-client notifications::
cargo test -p huginn-client chat::tests::unread

HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
HUGINN_NOTIFICATIONS_DESKTOP=false cargo run -p huginn-client

# Local macOS package smoke test
./scripts/package.sh
(cd dist && shasum -a 256 -c SHA256SUMS)
dist/Huginn.app/Contents/MacOS/huginn-client --version

# Release (only after final review; do not run casually)
git tag -a v0.1.0 -m "Huginn Client 0.1.0"
git push origin main
git push origin v0.1.0
```

### Open questions and gaps

- When should the first `v0.1.0` tag be cut, and who reviews the final tree?
- Should code signing/notarization be funded before the first public release,
  or is an unsigned build with published checksums acceptable?
- Should an updater ever exist? It needs a new ADR, signature verification,
  rollback, and a trust model; it is deliberately absent now.
- Should Windows/Linux native unread badges use a tray icon, a taskbar adapter,
  or only the title?
- Should notifications add an "only when unfocused" policy? GPUI 0.2.2 has no
  window-activation observer; a foreground polling task would be needed.
- Should account sign-out/recovery land in a later security chunk?
- Should the GIF provider key move to the keychain despite ADR 0003 calling it
  an app key?
- Should numeric video settings become text fields with validation?
- Should live audio/video device changes restart the media path immediately?
- Should persisted settings have a "reset to config" action?
- Which audio-processing stack should provide AEC/NS/AGC?
- How should the client learn `SPEAK`/`STREAM` permission?
- Should a later chunk add simulcast publishing?
- Should voice auto-rejoin after gateway reconnect?
- Should self mute/deafen roll back on a failed REST update?
- Should the jitter buffer prefill and run Opus PLC on gaps?
- Where should channel/room gateway events be applied?
- Where should cross-restart gateway resume state live?
- CI has not yet run C05–C13 on Linux/Windows; xcap/nokhwa/PipeWire,
  notify-rust, objc2, and the PowerShell packaging path are the main build
  risks.
- No unresolved protocol gaps. C13 changes are local-only and add no wire
  behavior.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C13 commits, origin configured; no release tag |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | 1180×760 default, 720×520 minimum; onboarding → shell |
| Interface polish | layered palette, branded onboarding, shell/composer/member/settings refresh; light + dark |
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
| CLI | `--version`/`--help` exit before GPUI; unknown args fail safely |
| Documentation | 21-section guide complete; docs check covers links, anchors, sections, pending markers, and spec version |
| Packaging | release profile; macOS `.app` zip, Linux tar.gz, Windows zip scripts; local SHA-256 |
| Release workflow | tag-driven; tag/version + spec checks, workspace tests, cross-platform packages, combined checksums |
| Signing / updates | unsigned and not notarized; manual GitHub downloads only, no updater |
| CI | C05–C13 runs pending |
| Next work | review and cut `v0.1.0`; no next chunk planned |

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

### 2026-12-09 — C13 Polish and release
- Created `plans/13-polish-release.md` from the chunk index.
- Filled every pending `CLIENT_GUIDE.md` section (quickstart, system/trust
  boundaries, REST, permissions, version negotiation, security, MVP walkthrough,
  local nest/flock testing, implementation map, glossary, and AI usage) and
  removed stale chunk-pending wording.
- Added `crates/app/tests/docs.rs`: relative links, heading anchors, the 21
  guide sections, pending markers, and the root/spec/manifest version match. It
  caught and fixed the §10 TOC anchor and a sibling-checkout link in ADR 0005.
- Added `make docs-check` and an explicit CI documentation step.
- Added release-profile settings, `scripts/package.sh` (macOS `Huginn.app` zip,
  Linux tar.gz), `scripts/package.ps1` (Windows zip), a tag-driven
  `.github/workflows/release.yml`, and `/dist/` to `.gitignore`.
- Added `--version`/`--help` before GPUI, safe unknown-argument errors, and the
  manual-update About text.
- Added `SECURITY.md`, `CHANGELOG.md`, `docs/release.md`, and ADR 0007
  (unsigned artifacts, checksums, manual updates, rollback).
- `make check` green; 488 tests, 1 ignored; docs check 6 tests. Debug process
  smoke stayed alive for six seconds with no panic. Release package built on
  macOS arm64; `plutil` passed, `SHA256SUMS` verified, and the packaged
  `--version` printed `huginn-client 0.1.0` / `huginn-protocol 1.0.0-rc.1`.
  No release tag, signing, notarization, Windows/Linux package run, or C13 CI
  run was performed; CI result pending.

### 2026-12-09 — interface refresh (post-C13)

- Refreshed both themes: layered `background`/`rail`/`surface`/`elevated`/
  `content` colors, indigo-violet accent with `accent_alt` and translucent
  `accent_soft`, and softer danger/success/warning tones. Added a theme test for
  `elevated` and `accent_soft`.
- Rebuilt onboarding around a 600 px branded card: gradient "H" mark, SELF-HOSTED
  chip, descriptive eyebrow, primary/secondary button hierarchy, richer error
  banner, bordered recovery-word tiles, and a version/AGPL footer.
- Polished the shell: nest rail accent bar, sidebar avatar header, rounded user
  card with connection dot, channel-header glyph tile and room badge, raised
  composer, member/profile cards, member count pill, settings tab background and
  accent selection, empty-state ornament, and lightbox shadow.
- Increased chat text to 16 px, fixed long-message wrapping by constraining list
  rows and full-width segments, and made the reaction-add control hover-only
  through `ShellView::hovered_message`.
- Raised the default window to 1180×760 (minimum 720×520).
- `make check` green; 489 tests, 1 ignored. Verified onboarding, dark/light shell,
  and settings screenshots locally with a temporary preview example (removed
  before the commit). No live gateway/voice session was exercised.

