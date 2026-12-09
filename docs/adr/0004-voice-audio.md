# ADR 0004 — Voice audio pipeline

Status: accepted
Date: 2026-12-09
Decision owners: Huginn client maintainers

## Context

C10 needs a voice path that interoperates with the nest's Pion v4 SFU. The
protocol fixes the wire shape: REST creates the session, `VOICE_SIGNAL` carries
SDP and trickle ICE, and media is Opus over DTLS-SRTP to the SFU. It does not
choose client libraries, audio processing, or the playback strategy.

The client must stay responsive while a device opens, an ICE path is negotiated,
or audio is resampled. `webrtc-audio-processing` and `sonora` were considered
for AEC/NS/AGC, but both add a large native build surface and need real-device
validation. Shipping a half-configured echo canceller would be worse than
shipping a clear, measurable path without one.

## Decision

- Use `webrtc` 0.21.x with its Tokio runtime and `rtc` 0.21.x types for the
  PeerConnection, Opus local track, remote track polling, SDP, and ICE.
- Use `cpal` 0.18 for device enumeration, capture, and playback. A dedicated
  `huginn-audio` thread owns the streams; capture/playback cross threads through
  bounded Tokio channels. The GPUI foreground thread never touches a device.
- Use the `opus` crate with its bundled `opusic-sys` build for encode/decode.
  Frames are 48 kHz, 20 ms, mono capture; stereo is negotiated by duplicating the
  mono channel. Bitrate, FEC, and DTX come from `VoiceSession.media.opus`.
- Keep a small bounded PCM mixer per remote user for playback. Per-user volume
  is applied there. The buffer is capped so a stalled consumer cannot grow
  without bound.
- Validate the SDP profile and fingerprint presence before applying an answer
  or offer. The client is the polite peer when the session says so: roll back a
  local offer, answer the server offer, then re-offer with a fresh negotiation
  ID.
- Use the SFU track ID convention (`audio-<user_id>`) to attribute remote audio
  for per-user volume. Track IDs remain opaque when the pattern does not match;
  audio still plays under a fallback user key.
- Do not send the bearer token to an ICE server. TURN credentials, SDP, and
  candidates are redacted from debug output and never logged.
- **AEC/NS/AGC are deferred.** The capture path has no acoustic echo canceller,
  noise suppressor, or automatic gain control in C10. This is a known quality
  gap, recorded in `docs/PROGRESS.md`; headset use is the expected v1 setup. A
  follow-up ADR will choose `webrtc-audio-processing`, `sonora`, or a custom
  pipeline after real-device testing.
- Device loss ends the local media path and shows a safe error; it does not
  hot-loop reconnects. Default-device switching is a later polish item.

## Consequences

- Voice builds on all three CI platforms: cpal needs ALSA on Linux (already in
  CI), CoreAudio on macOS, and WASAPI on Windows. `opusic-sys` requires cmake;
  the Linux CI job installs it and macOS/Windows runners provide it.
- The media path is testable in layers: Opus round trips, mixer bounds, SDP
  profile validation, and peer offer creation run without a real microphone or
  SFU. A live-nest, two-participant test remains manual.
- No AEC means speakerphone echo and background noise are possible. The UI and
  documentation do not claim otherwise; users can mute or use headphones.
- Video/screen tracks can reuse the same peer and SDP validation in C11.
- A future audio-processing choice does not change the wire format or the
  `VOICE_SIGNAL` contract.

## Alternatives considered

- **`webrtc-audio-processing` in C10:** deferred; native build and real-device
  tuning did not fit the chunk, and a bad AEC is worse than none.
- **Decode to a system mixer and rely on the OS:** rejected; it prevents
  per-user volume and jitter control.
- **A custom Opus implementation:** rejected; libopus is the reference codec.
- **Non-trickle SDP only:** rejected; the protocol prefers trickle ICE and the
  server supports it.
- **Resume voice sessions after gateway reconnect:** rejected by the protocol;
  the client must leave and join again.

## References

- `crates/audio/src/{codec,engine}.rs`
- `crates/rtc/src/session.rs`
- `crates/app/src/voice.rs`
- `spec/docs/media.md`
- `spec/docs/adr/0009-media-signaling.md`
