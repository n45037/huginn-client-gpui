# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C11 Video)

## Hand-off

- **Last session:** 2026-12-09 — completed C11 (camera and screen capture,
  pure-Rust VP8, video tracks on the existing voice peer, video-stage UI,
  `[video]` config, REST self-flag orchestration, and docs/ADR 0005).
- **Current chunk:** C11 — Video and screen share. Status: **complete**.
- **Next chunk:** C12 — Settings and notifications. `plans/12-settings-notifications.md`
  does not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C12 code.
- **Exact next task:** create `plans/12-settings-notifications.md`, then C12
  task 1. Do not start C12 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  453 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. CI has not yet run C11 on Linux/Windows; new cross-platform risk is the
  `nokhwa`/`xcap` capture backends plus PipeWire/SPA headers on Linux.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; no panic in the log.
  No real camera, screen, TURN server, SFU, or second peer was available.
- **Git:** main has the C01–C10 history plus these C11 commits:
  - `feat(media): add camera, screen, and VP8 capture`
  - `feat(rtc): negotiate camera and screen video tracks`
  - `feat: add video stage and camera/screen orchestration`
  - `fix(media): treat an empty camera device as the default`
  - `docs: complete C11 video hand-off`
  - `ci: install video capture system dependencies`
  - `fix(video): drop stale previews and sync self flags`
  - `fix(media): cap the remote VP8 decoder at 4K`
  - `fix(video): keep audio when the video config is invalid`
  - `docs: record the final C11 commits`
  - `fix(media): accept YUYV or packed RGB camera frames`

### What works

- `huginn-media`:
  - Validated RGBA frames, black-frame and letterbox helpers, fit-within
    downscaling for previews, and tightly packed I420 conversion.
  - Camera enumeration/capture through `nokhwa` with the native AVFoundation,
    Media Foundation, or V4L2 backend and a YUYV/RAWRGB format request.
  - Screen enumeration and polling capture through `xcap`.
  - Dedicated named capture thread, target frame rate throttling, local
    preview frames, and VP8 encode-on-thread with safe cancellation.
  - Pure-Rust VP8 encoder/decoder wrappers, keyframe requests, rate changes,
    and `NeedKeyframe` reporting.
  - Typed `MediaError` with permission/device/invalid-frame/config/encode/
    decode/capture variants and safe user messages.
- `huginn-rtc`:
  - Optional `RtcVideoConfig` with camera and screen bitrates, dimensions,
    frame rate, and initial flags.
  - Local camera and screen `TrackLocalStaticSample` VP8 tracks, dynamic
    add/remove by `set_video_tracks`, and a fresh offer after each change.
  - Remote `video-<user_id>-<mid>` track parsing, VP8 RTP depacketization,
    decode to RGBA, 640×360 downscaling for the UI, and rate-limited PLI
    requests on decode gaps.
  - `RemoteVideoFrame`, `VideoTrackEnded`, and non-fatal `VideoError` events.
  - Per-m-line video SDP validation: RTP profile, `a=rtcp-mux`, `a=mid`, and
    `VP8/90000`; audio-only offers still validate.
- `huginn-ui`:
  - Pure `VideoModel` with support gating, camera/screen flags, camera and
    screen choices, primary-screen selection, source picker, local preview,
    per-track tiles, frame generations, name refresh, and per-source failure.
  - `render_image` RGBA→BGRA conversion to GPUI `RenderImage` off the
    foreground thread.
  - Video stage in the voice panel with camera/screen toggles, source picker,
    local preview tile, remote tiles, and explicit idle/starting/live/error
    states.
  - Video state is hidden when unsupported and cleared on leave/end.
- App orchestration:
  - `[video]` config: camera device, screen source, width, height, fps,
    camera/screen bitrates, and start-camera/start-screen defaults, with
    `HUGINN_VIDEO_*` overrides and validation.
  - Voice worker video lifecycle: device enumeration on join, REST
    `self_video`/`self_stream` updates before capture, camera/screen capture
    start/stop, RTC track renegotiation, encoded frame forwarding, local
    preview and remote frame conversion, and per-source failure isolation.
  - Video is gated by the discovery `video`/`media` flag and a VP8 entry in
    `VoiceSession.media.video_codecs`.
  - A camera or screen failure stops only that source, clears its REST flag,
    and keeps audio, roster, and the other source alive.
- Retained from C05–C10: cache/outbox, chat, members/presence/typing, unread,
  multi-flock discovery/invite flows, attachments, reactions, safe links, GIFs,
  voice, Opus/cpal, and WebRTC audio.

### What is broken or stubbed

- **AEC/NS/AGC are still not implemented.** Capture has no acoustic echo
  canceller, noise suppressor, or automatic gain control. ADR 0004 records the
  deferral.
- **Listen-only gating is still missing.** The client cannot compute effective
  permissions. For video it relies on the nest returning `403` for
  `self_video`/`self_stream` without `STREAM`; it cannot pre-emptively hide or
  disable the action. AV `SPEAK`/`STREAM` permission resolution remains a gap.
- **Server-side STREAM loss does not stop local capture immediately.** The shell
  applies the cleared `self_video`/`self_stream` flags from `voice.state`, but
  the worker keeps the capture thread until the next camera/screen toggle,
  leave, or rejoin. The nest stops forwarding, so this is wasted local work,
  not a forwarding bug.
- **Simulcast publishing is not implemented.** C11 sends one RID-less VP8 layer
  per source. The SFU treats it as full quality and still selects layers and
  applies REMB for subscribers, but the client does not send the `q`/`h`/`f`
  encodings. No client subscription message or layer hint exists in v1.
- No live camera, screen, SFU, TURN, or two-peer test was performed. Coverage is
  unit tests, codec round trips, SDP/offer tests, config tests, model tests, and
  a process smoke test.
- No device hot-plug or mid-session default-device switching. A capture error
  stops that source; the user retries.
- Camera capture requests YUYV/RAWRGB. A camera or backend that only exposes
  MJPEG will fail with a device error rather than falling back to a JPEG
  decoder.
- Screen capture polls the monitor at the configured frame rate; a 4K screen at
  30 fps is CPU-heavy even after letterboxing.
- No camera/screen settings UI beyond the in-call source picker. Size, fps,
  bitrates, and start defaults are file/env only.
- v1 has no camera/screen label per remote track. Tiles show the publisher name
  only; `self_video`/`self_stream` are declared state, not a track label.
- Voice self update failures are logged but do not roll back the optimistic
  mute/deafen UI (video failures do send an authoritative failure update).
- Voice sessions still end on gateway reconnect and do not auto-rejoin.
- Unjoined voice channels still have no initial REST roster fetch.
- Channel/room gateway events are still not applied; the sidebar refreshes only
  on a full resync.
- Chat REST calls still do not refresh an access token on `401 token_expired`.
- Resume state is still process-local; gateway resume tokens do not survive
  restart.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **Video is gated twice.** The effective discovery `video` flag (absent means
  inherit `media`) and a VP8 entry in `VoiceSession.media.video_codecs` must
  both be true. Do not add tracks or set `self_video`/`self_stream` otherwise.
- **REST before tracks.** Set `self_video`/`self_stream` through `PATCH /voice`
  before starting capture or adding a track. A `403` means `STREAM` is missing;
  stop that source and keep audio.
- **`RtcEvent::VideoError` is non-fatal.** It means track add/remove or
  renegotiation failed; do not route it through the fatal peer-error path.
- **Camera and screen are separate m-lines.** A second video m-line is a second
  SFU source. Do not merge them.
- **No source metadata in v1.** Track IDs are `video-<user_id>-<mid>`. The mid
  is opaque; do not infer camera vs screen from it.
- **RID-less is valid.** Do not synthesize simulcast RIDs or fake layers. One
  track without a RID is full quality to the SFU.
- **VP8 frame boundaries use the RTP marker bit.** The depacketizer strips the
  VP8 payload descriptor; append payloads until marker, then decode. A new
  frame start flushes a partial buffer.
- **PLI requests are rate-limited to one per second per track.** Decode gaps
  and corrupt frames request a keyframe; do not flood the publisher.
- **Capture runs on a std thread.** Never call `huginn_media::start_capture`,
  enumerate devices, or encode on the GPUI foreground thread.
- **`VideoCapture::stop` waits up to two seconds** for the device thread, then
  detaches. A stuck driver must not block the worker forever.
- **`RenderImage` is BGRA.** `huginn_ui::video::render_image` swaps RGBA before
  constructing the image. Remote frames are converted on the worker, not the
  foreground.
- **Remote frames are downscaled to 640×360** before they reach the UI. Do not
  send full decoded frames through the update channel.
- **Camera failure must not end audio.** `fail_camera`/`fail_screen` stop one
  source; `fail` is for a generic video failure.
- **The first offer may be audio-only.** Join creates an audio offer; a default
  camera/screen start then adds tracks and creates a second offer. Do not
  assume one offer per join.
- **`nokhwa` needs a native backend feature.** The crate is built with
  `input-native`; Linux CI needs the V4L2 headers/toolchain, and macOS may
  prompt for camera permission during enumeration.
- **`xcap` on Linux needs PipeWire/SPA headers** (`libpipewire-0.3-dev`,
  `libspa-0.2-dev`); the CI workflow installs them. Wayland capture needs a
  portal/PipeWire session.
- **VP8 codec crates ship a BSD notice.** Do not drop `THIRD_PARTY_NOTICES.md`
  or the dependency `NOTICE` from release artifacts.
- **GPUI `debug_bounds` accumulates in 0.2.2.** Assert state or use a fresh
  window; do not assert a selector disappeared.
- **GPUI is pinned to `=0.2.2`.** Keep `runtime_shaders`.
- **The workspace forbids unsafe code.** Do not add raw capture/codec shims that
  need `unsafe`; use the safe APIs.
- **CI needs cmake and ALSA.** The Linux job installs cmake,
  `libasound2-dev`, PipeWire/SPA, and (for codec builds) clang.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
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
HUGINN_VIDEO_CAMERA=<device-id> HUGINN_VIDEO_START_CAMERA=true cargo run -p huginn-client
HUGINN_VIDEO_SCREEN=<source-id> HUGINN_VIDEO_START_SCREEN=true cargo run -p huginn-client
cargo test -p huginn-media
cargo test -p huginn-rtc
cargo test -p huginn-ui video
cargo test -p huginn-client
cargo test -p huginn-media codec::tests
cargo test -p huginn-rtc peer_offers_camera_and_screen_video_tracks
cargo test -p huginn-ui video_stage_renders_tiles_and_emits_video_intents
```

### Open questions and gaps

- Which audio-processing stack should provide AEC/NS/AGC:
  `webrtc-audio-processing`, `sonora`, or a custom pipeline? Needs real-device
  measurement and an ADR.
- How should the client learn `SPEAK`/`STREAM` permission? Add effective
  permission resolution or a session hint before claiming listen-only support.
- Should C12 or a later chunk add simulcast publishing with `q`/`h`/`f`, or is
  single-layer enough for release? The SFU already selects subscriber layers.
- Should camera/screen device switching be exposed in C12 settings, or remain
  in the in-call source picker?
- Should device hot-plug/default switching be handled before release?
- Should screen capture use platform frame callbacks instead of polling?
- Should the camera fall back to MJPEG when YUYV is unavailable?
- Should voice auto-rejoin after gateway reconnect?
- Should self mute/deafen roll back on a failed REST update?
- Should the jitter buffer prefill 2–3 frames and run Opus PLC on sequence gaps?
- Should ICE restart or TURN credential refresh be exposed before release?
- Where should channel/room gateway events be applied? The sidebar sync still
  has no owner.
- Should chat REST calls refresh an access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth?
- Where should cross-restart gateway resume state live?
- CI has not yet run C11 on Linux and Windows; xcap/nokhwa/PipeWire are the
  main build risks.
- No unresolved protocol gaps. Video uses the pinned media policy, separate
  m-lines, `VOICE_SIGNAL`, and the declared self flags; no source metadata,
  simulcast requirement, or new opcode was invented.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C11 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → discovery → shell → chat + members + voice + video |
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
| Video / screen share | camera/screen capture, pure-Rust VP8, tracks, tiles, source picker, per-source failure; no simulcast/live test |
| Settings UI | not started |
| CI | C05–C11 runs pending |
| Next chunk | C12 — Settings and notifications |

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
