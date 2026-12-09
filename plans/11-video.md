# C11 — Video and screen share

Status: complete
Goal: add camera and screen capture, VP8 encode/decode, video tracks over the existing voice PeerConnection, in-app video rendering, a screen-source picker, and self camera/screen controls, all gated by the effective video feature flag.
Prerequisites: C10 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `CLIENT_GUIDE.md` §12, `spec/docs/media.md` §1, §5, §6, §7.2, §8, §11, `spec/docs/errors.md`, the voice/ICE/media schemas, `spec/fixtures/golden/gateway/voice-*`, and `../nest/docs/video.md`.

Normative reminders:

- Video is gated by the effective discovery `video` flag: absent means inherit `media`; an explicit false disables camera and screen tracks. Do not enumerate devices, request capture, add video m-lines, or set `self_video`/`self_stream` unless the effective video flag is true and `VoiceSession.media.video_codecs` contains a supported codec.
- `self_video` and `self_stream` require `STREAM`. A `403` means the member may not publish video; keep the audio session and report a safe error. Do not retry `403` automatically. Losing `STREAM` later clears both flags server-side; the client stops the affected tracks when `voice.state` says so.
- Camera and screen share are separate video m-lines and separate SFU sources. v1 has no per-track source metadata on the wire: `self_video`/`self_stream` are declared member state, not a per-track label. Do not invent a source field, RID meaning, or gateway message.
- VP8 is the baseline video codec. Offer VP8; ignore unsupported codecs. If no video codec is common, keep the audio session and disable video. A RID-less single-layer track is valid and is treated by the SFU as full quality. Simulcast publishing is optional and is not required for the first release; the client relies on the SFU's subscriber-side layer selection and REMB.
- The SDP profile is unchanged: one BUNDLE transport, `a=rtcp-mux` on every m-line, trickle ICE, DTLS-SRTP with a validated fingerprint, `a=setup:actpass` in the client offer, and `UDP/TLS/RTP/SAVPF`. Video adds `m=video` sections; it does not create a second PeerConnection.
- Video is media, not REST or dispatch. SDP, ICE candidates, TURN credentials, encoded frames, and decoded pixels never enter `voice.state`, logs, diagnostics, or error text.
- Capture and codec work must not block the GPUI foreground thread. Device enumeration, capture, scaling, encode, and decode run on background threads or Tokio tasks; results are marshalled back to the UI.
- A camera or screen failure stops only that video source. Audio, the roster, and the voice session stay alive; clear the corresponding self flag through REST and show a safe error.
- Never invent endpoints, opcodes, fields, or events. The pinned spec is normative.

## Tasks (5 max)

- [x] **Task 1 — Media capture and VP8 codec crate.**
  Flesh out `huginn-media` with validated video frames, RGBA→I420 conversion and scaling, camera device and screen source enumeration, a dedicated capture thread for camera and screen polling, typed permission/device errors, and pure-Rust VP8 encode/decode wrappers with keyframe requests and decoded-frame events. Capture work is cancellable and never runs on the foreground thread. Tests cover frame validation/conversion, encoder/decoder round trips, keyframe handling, capture error typing, and device enumeration failure paths without requiring real hardware.

- [x] **Task 2 — WebRTC video tracks and SDP.**
  Extend `huginn-rtc` with optional local camera and screen VP8 tracks, encoded-frame commands, remote video track detection by the SFU track ID (`video-<user_id>-<mid>`), VP8 RTP depacketization, decode to RGBA frames, keyframe requests on decode gaps, and `VideoFrame`/`VideoTrackEnded` events. Validate video m-lines and the VP8 payload in the SDP profile while keeping the audio-only path working. Tests cover local offers with zero, one, and two video m-lines, VP8 SDP validation, track ID parsing, and encode/decode event routing.

- [x] **Task 3 — Video model and rendering in GPUI.**
  Add a pure `huginn-ui::video` model: feature support, local camera/screen enabled flags, source picker state, remote tiles keyed by publisher and track, frame generations, permission/device error text, and self-flag reconciliation. Render a video stage above the voice roster with camera/screen tiles, local preview, participant names, a source picker, camera/screen toggles, and explicit unsupported/permission-denied/device-lost states. Video UI is hidden when unsupported. Tests cover model transitions, tile lifecycle, picker behavior, feature gating, and rendering selectors.

- [x] **Task 4 — App orchestration and configuration.**
  Add `[video]` configuration (camera device, width, height, frame rate, bitrate, screen source, and capture defaults) with `HUGINN_VIDEO_*` overrides. Wire camera/screen intents through the voice worker: start/stop the capture thread, encode and feed the RTC tracks, send REST `self_video`/`self_stream` updates, apply remote frames to the shell, stop video on leave/move/gateway loss, and keep audio alive when video permission or a device fails. Tests cover config precedence, worker state transitions, REST update mapping, failure isolation, and gateway cleanup.

- [x] **Task 5 — Docs and verification.**
  Update `CLIENT_GUIDE.md` §12 (video negotiation, capture, rendering, permissions, error handling, single-layer publishing and the simulcast gap), `docs/PLAN.md`, `docs/architecture.md`, `docs/security.md`, and add ADR 0005 for the video pipeline and capture backends. Record the third-party notices required by the VP8 crates. Run `make check`, a process smoke test, and record any real-camera, real-screen, permission, or live-SFU gaps. Stop before C12.

## Acceptance criteria

- Camera and screen sources enumerate, capture, scale to the configured size, encode VP8, and decode back to RGBA frames without blocking the GPUI thread.
- When the effective video flag is true and the session advertises VP8, the client can add a camera track and/or a screen track to the existing voice PeerConnection, create an offer, and render remote video frames by publisher.
- Camera and screen toggles update the local UI and REST `self_video`/`self_stream`; a permission failure keeps the audio session and roster intact and shows a safe error.
- Video UI and capture are hidden and never started when video is unsupported; no video m-line is offered and no video REST flag is set.
- The SDP profile still rejects missing BUNDLE, rtcp-mux, fingerprint, setup, and RTP profile elements; video adds a valid `m=video` section with VP8.
- Device loss and capture errors stop only the affected source; leave, move, gateway loss, and fatal signaling clean up tracks and frames.
- `make check` is green, every touched source file has the AGPL header, the guide is updated, and no protocol value was invented.

## Verification

- `make check` — green locally on macOS arm64; 453 tests, 1 ignored.
- `cargo test -p huginn-media` — 20 passed: frame validation/letterboxing,
  I420 round trips, VP8 keyframe/interframe round trips, keyframe requests,
  config bounds, permission mapping, and enumeration failure paths.
- `cargo test -p huginn-rtc` — 7 passed: audio-only and camera+screen offers,
  per-m-line video SDP validation, negotiation IDs, and track ID parsing.
- `cargo test -p huginn-ui` — 146 passed: video model transitions, tile
  lifecycle, per-source failures, picker gating, RGBA→BGRA rendering, and the
  shell video stage/intents.
- `cargo test -p huginn-client` — 63 passed: config/env precedence, shell video
  update application, and voice/conversation routing.
- Process smoke test with `HUGINN_KEY_STORE=file` and a temporary data
  directory. The process stayed alive for six seconds and logged no panic.
- No live camera, screen, SFU, TURN server, or second peer was available.
  Simulcast publishing, AEC/NS/AGC, effective permission gating, hot-plug, and
  MJPEG camera fallback remain recorded gaps.
- Linux CI now installs `libpipewire-0.3-dev`, `libspa-0.2-dev`, and
  `libclang-dev` for `xcap`/`nokhwa`; the C11 CI run has not reported yet.

## Stop rule

Do not start C12. Update `docs/PROGRESS.md` with a complete hand-off and stop.
