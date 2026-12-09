# C10 — Voice

Status: not started
Goal: add voice channels end to end: REST session lifecycle, `VOICE_SIGNAL` gateway signaling, a roster/self-state model and UI, a WebRTC peer connection with Opus audio capture/playback, and app orchestration with mute/deafen, speaking indicators, and device handling.
Prerequisites: C09 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `spec/docs/media.md`, `spec/docs/errors.md` §6, `spec/docs/gateway.md`, the voice/ICE/media schemas, `spec/fixtures/golden/gateway/voice-*`, and the nest voice behavior in `../nest/docs/voice.md`.

Normative reminders:

- Voice is gated by the discovery `media` and `voice` flags; an absent `voice` flag inherits `media`. Do not call voice endpoints or send `VOICE_SIGNAL` unless the effective voice flag is true. `video` gates camera/screen tracks and is C11.
- REST is the source of truth for the roster: `GET`/`POST`/`PATCH`/`DELETE /api/v1/channels/{channel_id}/voice` and `PATCH .../voice/{user_id}`. Join returns `201` for a new session and `200` for an idempotent rejoin. A text channel is `400`; missing permission is `403`; hidden is `404`; disabled/capacity is `503 voice_unavailable` with `details.reason`.
- `VOICE_SIGNAL` is a gateway message, not a dispatch. It consumes no sequence number, is never replayed, and is not stored in the resume buffer. Clients send only `offer`, `answer`, and `ice`; only the server sends `error`. A malformed or unknown signal type closes the gateway with `4000`; sustained abuse closes `4009`.
- The client is the polite peer when `VoiceSession.polite` is true. On a server offer while a local offer is outstanding, roll back the local offer, answer the server offer, then re-offer with a fresh `negotiation_id`. Honor `fatal` for signaling errors and unknown codes.
- SDP is UTF-8, one BUNDLE transport, `a=rtcp-mux`, trickle ICE, DTLS-SRTP with a validated fingerprint, `a=setup:actpass` in the client offer, and `UDP/TLS/RTP/SAVPF`. SDP is capped at 256 KiB; a candidate string at 2048 bytes.
- Opus is the only mandatory audio codec: 48 kHz, mono or stereo, 10/20/40/60 ms frames, 64 kbps recommended, FEC on. The SFU does not transcode. Jitter buffering, PLC, AEC, NS, and AGC are client-side.
- One voice session per user per nest. Joining another channel is a move: discard the old `voice_session_id` and PeerConnection immediately. Voice sessions are not resumed; reconnect the gateway and join again.
- `voice.state` events are full roster replacements by user; a null `channel_id` means the member left. `voice.speaking` is advisory and rate-limited. A member without `SPEAK` joins listen-only and must not publish audio; server mute/deafen do not remove them from the roster.
- TURN credentials, SDP, ICE candidates, and `voice_session_id` are sensitive. Never log or display them. The client never sends the bearer token to a TURN/STUN server.
- Audio work must not block the GPUI foreground thread. Device enumeration, capture, encode/decode, and playback run on background tasks or audio callbacks and marshal state to the UI.
- Never invent endpoints, opcodes, fields, or events. The pinned spec is normative.

## Tasks (5 max)

- [x] **Task 1 — Voice wire types and REST API.**
  Add `protocol/voice.rs` with `VoiceSession`, `VoiceState`, `VoiceRoster`, `VoiceJoinRequest`, `VoiceUpdateRequest`, `VoiceModerationRequest`, `VoiceMediaPolicy`, `OpusPolicy`, `IceServer`, `VoiceSignal`, and `VoiceCandidate`, with validation matching the schemas and redacted `Debug` for credentials, SDP, and candidates. Add `NestClient` methods for roster, join, update, leave, and moderator changes with bearer auth and response validation. Add `WellKnown::voice_enabled()`/`video_enabled()` inheritance. Tests cover valid/invalid payloads, TURN credential rules, feature inheritance, routes, auth, status mapping, and redaction.

- [x] **Task 2 — Gateway VOICE_SIGNAL transport.**
  Add `GatewayMessage::VoiceSignal` / `GatewayClientMessage::VoiceSignal`, `GatewayEvent::VoiceSignal`, and `GatewayHandle::send_voice_signal` with client-direction validation. Handle inbound signaling without sequencing or resume state, validate before emitting, and close on malformed frames. Advertise `media.v1` in `IDENTIFY` capabilities. Loopback gateway tests cover offer/answer/ICE round trips, no sequence consumption, stale/duplicate signals, invalid frames, and connection close behavior.

- [x] **Task 3 — Voice roster model and UI.**
  Add a pure `huginn-ui::voice` state: roster upsert/remove by user, self flags, server mute/deafen, speaking expiry, active channel, join/leave/update intents, and connection/error status. Render voice channel rows with participant counts and speaking rings, a voice panel with self mute/deafen controls, participant rows with mute/deafen icons, and explicit connecting/error/unsupported states. Voice UI is hidden when the effective feature flag is false. Tests cover roster replacement, moves, speaking expiry, self-state changes, feature gating, and rendering.

- [x] **Task 4 — WebRTC peer and audio pipeline.**
  Add `huginn-rtc` with a Tokio-backed `webrtc` 0.21 peer wrapper: ICE server mapping, Opus local track, offer/answer/ICE, server-offer rollback/answer, remote track polling, DTLS/SDP validation hooks, connection state events, and clean shutdown. Add `huginn-audio` with cpal device enumeration/selection, 48 kHz capture and playback conversion, Opus encode/decode, a small PCM jitter buffer, mute/deafen/volume gates, and device-loss handling. Tests cover Opus round trips, SDP/profile validation, state transitions, buffer bounds, and device rescanning where the host permits it; real-device tests may be ignored and recorded.

- [x] **Task 5 — App orchestration, docs, and verification.**
  Add `[voice]` configuration (input/output devices and muted/deafened join defaults) with env overrides. Wire join/leave/update/volume intents through the voice worker: REST lifecycle, roster/state application, gateway signaling to/from the peer, audio start/stop, move/gateway-disconnect handling, and fatal-signal cleanup. Display server mute/deafen state; moderator action controls remain permission-gated work for a later chunk because effective permission resolution is not implemented. Update `CLIENT_GUIDE.md` §12 and the voice parts of §7, `docs/PLAN.md`, `docs/architecture.md`, `docs/security.md`, ADR 0004 (voice audio pipeline, AEC deferred), and `docs/PROGRESS.md`. Run `make check`, a process smoke test, and record any device or live-nest test gaps. Stop before C11.

## Acceptance criteria

- A user can join a voice channel, see the authoritative roster before the first event, see joins/leaves/state changes without a refresh, leave explicitly, and move between voice channels without keeping the old PeerConnection.
- The client creates an Opus WebRTC offer with the advertised ICE servers and media policy, handles the server answer and trickle ICE, answers server offers as the polite peer, and closes the peer on fatal signaling or disconnect.
- Mute, self-deafen, server mute/deafen, speaking indicators, and per-user volume are reflected in the UI; a listen-only member never publishes an audio track.
- Voice UI is hidden when voice is unsupported, and the client does not call voice endpoints or send `VOICE_SIGNAL` without the effective flag.
- SDP, ICE candidates, TURN credentials, and session IDs never appear in logs or diagnostics; tokens are never sent to media servers.
- `make check` is green, every touched source file has the AGPL header, the guide is updated, and no protocol value was invented.

## Verification

- `make check` — green locally on macOS arm64; 418 tests, 1 ignored.
- `cargo test -p huginn-api` — 108 passed: voice types, REST validation/routes,
  feature inheritance, signaling redaction.
- `cargo test -p huginn-gateway` — 31 passed including the VOICE_SIGNAL
  loopback round trip that proves signaling consumes no sequence.
- `cargo test -p huginn-rtc` — 4 passed: SDP profile validation, negotiation IDs,
  and a real offer created by webrtc 0.21.
- `cargo test -p huginn-audio` — 9 passed: Opus mono/stereo round trips, PLC,
  downmix, mixer bounds/volume, and device-list typing.
- `cargo test -p huginn-ui` — 135 passed: roster, speaking expiry, controls,
  feature gating, and voice rendering.
- `cargo test -p huginn-client` — 62 passed: config/env precedence, signaling
  routing, shell updates, and participant mapping.
- Process smoke test with `HUGINN_KEY_STORE=file` and a temporary data directory.
  The process stayed alive; no live microphone, TURN server, SFU, or second peer
  was available. AEC/NS/AGC are deferred; listen-only gating needs effective
  permission resolution.

## Stop rule

Do not start C11. Update `docs/PROGRESS.md` with a complete hand-off and stop.
