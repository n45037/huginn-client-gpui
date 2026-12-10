# ADR 0005 — Video capture, VP8, and single-layer publishing

Status: accepted
Date: 2026-12-09
Revised: 2026-12-10 (streaming screen capture, full-size previews)
Supersedes: none

## Context

C11 adds camera and screen video to the existing voice session. The pinned
protocol defines VP8 and VP9 as the baseline video codecs, camera and screen
share as separate m-lines, and no per-track source metadata on the wire. A
track without a RID is a valid single-layer source and the SFU treats it as
full quality. Simulcast publishing with RIDs `q`, `h`, and `f` is optional.

The client must keep capture and codec work off the GPUI foreground thread,
must not request video when `features.video` is false, and must not let a
camera or screen failure end the audio session. The first implementation needs
to build on macOS, Linux, and Windows without a second UI framework or a
webview.

## Decision

- **Codec.** C11 publishes VP8 only. The client offers VP8 when
  `media.video_codecs` contains it, ignores other codecs, and keeps the audio
  session when no common video codec exists. Encoding and decoding use the
  pure-Rust `vp8-encoder` and `vp8-decoder` crates. No native codec build,
  bundled libvpx, or transcoding is added.
- **Capture.** Cameras are enumerated and captured through `nokhwa` with the
  native AVFoundation, Media Foundation, or V4L2 backend with YUYV/RAWRGB
  formats.
  Screens are enumerated through `xcap` and captured through its streaming
  recorder on macOS (ScreenCaptureKit) and Windows (Windows Graphics Capture),
  falling back to polling the selected monitor on other platforms or when the
  recorder cannot start. The streaming path asks for logical-size frames so the
  compositor downscales a Retina display before the CPU pipeline sees it. Both
  paths run on a dedicated capture thread; frames are validated, letterboxed to
  the configured size (default 1280×720), encoded as VP8, and sent through a
  Tokio channel. The unencoded letterboxed frame is emitted as the local
  self-view before encoding, at most every 66ms.
- **Publishing.** C11 publishes one RID-less layer per source. This is
  protocol-valid: the SFU treats a track without a RID as a single full-quality
  source and still performs subscriber-side layer selection and REMB-based
  bandwidth adaptation. Simulcast publishing is a follow-up, not a wire
  requirement for the first release.
- **Negotiation.** Camera and screen tracks are added to the existing
  `VoiceSession` PeerConnection. Camera and screen are separate transceivers.
  Toggling a source adds or removes its track and creates a fresh local offer
  with the existing perfect-negotiation rules. The `self_video` and
  `self_stream` flags are updated through `PATCH /voice` first; a `403` leaves
  the audio session untouched and reports a safe error.
- **Rendering.** The app converts decoded RGBA frames into GPUI `RenderImage`
  values (BGRA) on the worker, downscales remote frames to at most 640×360,
  and sends them to `huginn-ui::video`. The local self-view is the full
  letterboxed frame, so the focused view is sharp on a Retina display. The shell
  renders a local preview and one tile per remote SFU track. v1 has no
  camera/screen label, so tiles use the publisher's display name and the
  member's declared flags only.
- **Keyframe feedback.** A small interceptor marks inbound PLI/FIR as
  application-visible. Each local video track listens for
  `TrackLocalEvent::OnRtcpPacket` and tells its capture thread to force the next
  encoded frame to be a keyframe. This recovers a remote decoder after loss and
  lets late subscribers start decoding.
- **Failure isolation.** A camera or screen permission denial, device loss, or
  capture error stops that source, clears its REST flag, and leaves audio, the
  roster, and the other video source alone. Video surface support is hidden
  when the effective discovery flag is false or the session advertises no VP8.

## Consequences

- Screen capture uses the platform streaming recorder on macOS and Windows and
  falls back to polling elsewhere. The recorder delivers frames at the configured
  rate, downscaled by the compositor when possible, so CPU cost follows encoded
  frames rather than the full native resolution.
- There is no camera hot-plug or default-device switch mid-session. A stream
  error ends that source and the user retries.
- There is no simulcast publishing, layer preference, or client bandwidth hint
  in C11. The SFU's default subscriber selection and REMB remain in effect.
- The pure-Rust VP8 crates carry MIT/Apache-2.0/BSD-3-Clause notices. Release
  artifacts must reproduce the notice shipped with `vp8-encoder`.
- Linux builds of `xcap` need PipeWire and SPA development headers; the CI
  image installs them.
- Effective permission resolution is still absent. The client cannot promise a
  listen-only member never publishes video; it handles the nest's `403` and
  clears the flags. This remains a recorded permission gap.

## References

- [Media](../../spec/docs/media.md)
- [Video schema](../../spec/schemas/nest/voice-media-policy.yaml)
- [Nest video behavior](https://github.com/n45037/huginn-nest/blob/main/docs/video.md)
- [Architecture](../architecture.md)
- [Security](../security.md)
