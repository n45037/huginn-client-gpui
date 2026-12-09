# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C10 Voice)

## Hand-off

- **Last session:** 2026-12-09 — completed C10 (voice REST/session lifecycle,
  `VOICE_SIGNAL` gateway transport, roster/self-state UI, cpal + Opus audio,
  webrtc 0.21 peer, app voice worker, and docs).
- **Current chunk:** C10 — Voice. Status: **complete**.
- **Next chunk:** C11 — Video and screen share. `plans/11-video.md` does not
  exist yet; create it from the chunk index in `docs/PLAN.md` before writing C11
  code.
- **Exact next task:** create `plans/11-video.md`, then C11 task 1. Do not start
  C11 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  418 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. CI for C05–C10 has not reported yet at hand-off time; run CI before
  assuming Linux/Windows are green. New cross-platform risk: `webrtc` 0.21,
  `cpal` 0.18, and the bundled `opus` build (cmake) on all three platforms.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; no panic in the log.
  No real microphone, TURN server, SFU, or second peer was available.
- **Git:** main has the C01–C09 history plus these C10 commits:
  - `feat(api): add voice session and signaling types`
  - `feat(gateway): carry unsequenced voice signals`
  - `feat(ui): add voice roster and channel controls`
  - `feat(audio): add Opus, cpal, and WebRTC voice media`
  - `feat: wire voice sessions into the app`
  - `docs: complete C10 voice hand-off`

### What works

- `huginn-api` voice protocol:
  - `VoiceSession`, `VoiceState`, `VoiceRoster`, `VoiceSpeakingEvent`,
    `VoiceJoinRequest`, `VoiceUpdateRequest`, `VoiceModerationRequest`,
    `VoiceMediaPolicy`, `OpusPolicy`, `IceServer`, `VoiceSignal`, and
    `VoiceCandidate`, all validated against the pinned schemas.
  - `IceServer` and `VoiceSignal`/`VoiceCandidate` redact TURN credentials, SDP,
    and candidate strings from `Debug`.
  - `VoiceSignal.candidate` distinguishes an absent field from
    `candidate: null` (end-of-candidates) with `Option<Option<VoiceCandidate>>`.
  - `NestClient` methods: `voice_roster`, `join_voice`, `update_voice`,
    `leave_voice`, `moderate_voice`, with bearer auth and response validation.
  - `WellKnown::voice_enabled()`/`video_enabled()` implement the
    `voice`/`video` → `media` inheritance rule.
- `huginn-gateway`:
  - `GatewayMessage::VoiceSignal`, `GatewayClientMessage::VoiceSignal`,
    `GatewayEvent::VoiceSignal`, and `GatewayHandle::send_voice_signal`.
  - Signaling consumes no sequence and is never replayed; malformed frames are
    rejected before emission.
  - The default `IDENTIFY` capabilities include `media.v1`.
  - Loopback tests prove offer/answer round trips and unsequenced dispatch.
- `huginn-ui`:
  - Pure `VoiceModel` with per-channel rosters, upsert/remove by user, moves,
    self mute/deafen, server mute/deafen, speaking expiry, per-user volume, and
    feature gating.
  - Voice channel rows show participants and speaking/mute/deafen state; the
    main pane shows join/leave, self mute/deafen, the authoritative roster,
    per-user volume controls, and connecting/error/unsupported states.
  - Display names resolve from the member list and refresh when members load.
- `huginn-audio`:
  - cpal 0.18 device enumeration, input/output stream setup on a dedicated
    audio thread, 48 kHz f32/i16 conversion, downmix, and a bounded per-user
    playback mixer.
  - Opus 0.4 encode/decode with the session's channel count, bitrate, FEC, and
    DTX; packet-loss concealment helper; mixer volume and buffer bounds tested.
- `huginn-rtc`:
  - webrtc 0.21 PeerConnection with the Tokio runtime, ICE server mapping, one
    local Opus track, `create_offer`, remote answer/offer application, trickle
    ICE, polite-offer rollback and fresh re-offer, remote-track polling by
    `audio-<user_id>`, and clean shutdown.
  - SDP profile validation requires `v=0`, `m=audio`, `UDP/TLS/RTP/SAVPF`,
    `a=rtcp-mux`, `a=group:BUNDLE`, `a=fingerprint:`, and `a=setup:` before an
    offer or answer is applied.
- App orchestration:
  - `[voice]` config with input/output device IDs and join mute/deafen defaults,
    plus `HUGINN_VOICE_*` overrides.
  - One voice worker per process: REST join/leave/update, audio start/stop,
    RTC start/stop, media bridge, gateway signal routing, fatal-signal cleanup,
    and gateway-disconnect handling. Sessions are not resumed.
  - `voice.state` and `voice.speaking` are applied by the chat worker (ack after
    emission) and rendered by the shell; `VOICE_SIGNAL` bypasses the chat worker
    and goes to the voice worker.
  - Self mute/deafen and per-user volume reach the audio/RTC layers; speaking
    indicators expire through a foreground timer.
- Retained from C05–C09: cache/outbox, chat, members/presence/typing, unread,
  multi-flock discovery/invite flows, attachments, reactions, safe links, GIFs.

### What is broken or stubbed

- **AEC/NS/AGC are not implemented.** Capture has no acoustic echo canceller,
  noise suppressor, or automatic gain control. CRM/headset use is the expected
  v1 setup; ADR 0004 records the deferral and the follow-up choice.
- **Listen-only gating is missing.** The client does not compute effective
  permissions, so it cannot know whether the user has `SPEAK`; it publishes an
  audio track even though the nest may ignore it. This violates the protocol's
  "must not publish without SPEAK" rule and needs permission resolution or a
  server-provided hint. Do not claim voice is permission-complete.
- No live nest/SFU/two-peer test was performed. Coverage is unit tests plus the
  offer-creation and signaling loopback tests; Opus RTP through a real SFU,
  real TURN, and real devices remain manual.
- No moderation action controls. Server mute/deafen state is displayed, but a
  moderator cannot issue `PATCH .../voice/{user_id}` from the UI yet.
- No device hot-plug or default-device switching. A stream error ends the
  session with an error; the user rejoins manually.
- No jitter-buffer prefill or RTP loss detection; the mixer absorbs PCM but
  Opus PLC is not invoked for missing RTP sequences.
- No ICE restart or TURN credential refresh. A long session with expired TURN
  credentials requires leaving and rejoining.
- Self update failures are logged but do not roll back the optimistic mute/
  deafen UI.
- Voice sessions end on gateway reconnect and do not auto-rejoin; this matches
  the protocol but is a UX choice to revisit.
- Unjoined voice channels have no initial REST roster fetch; their sidebar
  rosters fill only from `voice.state` events or a local join.
- No voice settings UI; configuration is file/env only.
- Video, camera, screen share, and media rendering are C11.
- Channel/room gateway events are still not applied; the sidebar refreshes only
  on a full resync.
- Chat REST calls still do not refresh an access token on `401 token_expired`.
- Resume state is still process-local; gateway resume tokens do not survive
  restart.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **`VOICE_SIGNAL` is not a dispatch.** It consumes no sequence, is never
  acknowledged, and must not enter the resume buffer. Route it directly to the
  voice worker.
- **Never log SDP, ICE candidates, TURN credentials, or `voice_session_id`.**
  `VoiceSignal`/`IceServer`/`VoiceCandidate` redact them; do not add them to
  diagnostics or user messages.
- **Never send the bearer token to a STUN/TURN server.** ICE credentials are
  ephemeral and come only from the join response.
- **Clients send only `offer`, `answer`, and `ice`.** Only the server sends
  `error`; `fatal` is authoritative.
- **`candidate: null` is meaningful.** Keep the `Option<Option<...>>` shape so
  end-of-candidates is serialized, not omitted.
- **The `media.v1` capability is required** for the gateway to accept
  `VOICE_SIGNAL`. The default gateway config advertises it.
- **Voice inherits `media`.** An absent `voice` flag means the value of
  `features.media`; an explicit false disables voice.
- **Polite negotiation.** On a server offer while a local offer is outstanding,
  roll back, answer, then send a fresh offer with a new negotiation ID.
- **SDP profile validation is a precondition.** Do not apply an answer or offer
  missing BUNDLE, rtcp-mux, DTLS fingerprint, setup, or the RTP profile.
- **The initial offer is created by the media bridge,** after the RTC handle
  exists. Do not call `create_offer` before the bridge is spawned.
- **Audio devices must support 48 kHz f32 or i16.** The engine fails with a
  typed error rather than resampling today; record the device if this is
  reported.
- **Capture frames are 960 mono samples at 48 kHz (20 ms).** Stereo is produced
  by duplicating the mono channel before Opus; do not change the frame duration
  without changing the RTP timestamp duration.
- **Audio starts on a dedicated thread.** Never call `huginn_audio::start` on
  the GPUI foreground thread; the voice worker uses `spawn_blocking`.
- **Device loss ends the media path.** Do not silently keep a dead stream.
- **`voice.state` is a full replacement per user.** A null `channel_id` means
  the member left; do not merge flags with a stale record.
- **Speaking is advisory.** Expire the local indicator even if a `false` event
  is lost.
- **Member names arrive separately.** Voice participants carry user IDs; the
  shell resolves and refreshes display names from `MembersState`.
- **The chat worker owns voice-event acknowledgement.** `voice.state` and
  `voice.speaking` are acknowledged after the update is emitted.
- **GPUI `debug_bounds` accumulates in 0.2.2.** Assert state or use a fresh
  window; do not assert a selector disappeared.
- **GPUI is pinned to `=0.2.2`.** Keep `runtime_shaders`.
- **The workspace forbids unsafe code.** Do not add raw cpal/webrtc shims that
  need `unsafe`; use the safe APIs.
- **CI needs cmake and ALSA.** The Linux job installs cmake and
  `libasound2-dev`; macOS/Windows runners provide cmake. `opusic-sys` builds
  bundled libopus.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
- macOS terminal runs report future-incompat warnings from `block` and
  `proc-macro-error2`; they do not fail the build.

### Commands

```bash
make dev
make test
make lint
make check
make sync-spec
HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
HUGINN_VOICE_INPUT=<device-id> HUGINN_VOICE_OUTPUT=<device-id> cargo run -p huginn-client
cargo test -p huginn-api
cargo test -p huginn-gateway
cargo test -p huginn-rtc
cargo test -p huginn-audio
cargo test -p huginn-ui
cargo test -p huginn-client
cargo test -p huginn-api protocol::voice
cargo test -p huginn-gateway --test connection
cargo test -p huginn-audio codec::tests
cargo test -p huginn-rtc peer_creates_a_profile_offer
```

### Open questions and gaps

- Which audio-processing stack should provide AEC/NS/AGC: `webrtc-audio-processing`,
  `sonora`, or a custom pipeline? This needs real-device measurement and an ADR.
- How should the client learn `SPEAK`/`STREAM` permission? Add effective
  permission resolution or a session hint before claiming listen-only support.
- Should the client fetch `GET /voice` for every visible voice channel so
  unjoined rosters show counts? Current rosters only update from events/joins.
- Should voice auto-rejoin after gateway reconnect, or always require a user
  click? The protocol says sessions do not resume; the UX is unset.
- Should self mute/deafen roll back on a failed REST update, or leave the
  optimistic state until the next event/resync?
- Should device hot-plug/default switching be handled in C11 or C12?
- Should the jitter buffer prefill 2–3 frames and run Opus PLC on sequence gaps?
- Should ICE restart or TURN credential refresh be exposed before release?
- Should moderation controls ship only after permission resolution?
- Where should channel/room gateway events be applied? The sidebar sync still
  has no owner.
- Should chat REST calls refresh an access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth?
- Where should cross-restart gateway resume state live?
- CI has not yet run cpal/webrtc/opus on Linux and Windows.
- No unresolved protocol gaps. The voice REST, `VOICE_SIGNAL`, ICE, media, and
  event contracts follow the pinned spec; AEC/NS/AGC are implementation choices.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C10 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → discovery → shell → chat + members + voice |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Nest discovery / version negotiation | implemented and tested |
| Flock discovery / multi-flock search | implemented; first page per flock |
| Invite-code join | implemented; no invite URL format in v1 |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; channel IDs and live room/channel lists |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | schema v2: rooms, channels, messages, members, roles, read states, unread counts, outbox, drafts, settings |
| Chat UI | virtualized timeline, grouping, composer, edit/delete, unread divider |
| Outbox / optimistic sends | implemented; retries while gateway is online |
| Gateway application | message/room/member/reaction/prune/voice events, presence, typing; ack after application |
| Members / presence / typing | implemented: grouped list, role colors, profile card, typing expiry, unread badges |
| Attachments | uploads with progress/cancel, drop/paste, previews, lightbox, file cards/save |
| Reactions | pills, quick picker, REST toggles, gateway events |
| Links | https-only external open |
| GIFs | Klipy default, Giphy fallback, picker search/trending, embeds, autoplay setting |
| Voice | REST lifecycle, VOICE_SIGNAL, roster/self-state UI, cpal+Opus, webrtc 0.21 peer; AEC/listen-only gaps |
| Video / screen share | not started |
| Settings UI | not started |
| CI | C05–C10 runs pending |
| Next chunk | C11 — Video and screen share |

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
