# Changelog

All notable changes to the Huginn Client are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
semantic versions for the client build. The pinned protocol version is tracked
separately in [`SPEC_VERSION`](SPEC_VERSION).

No release has been tagged from this tree yet. The release process is in
[`docs/release.md`](docs/release.md).

## [Unreleased]

### Added

- Native GPUI desktop shell with onboarding, nest rail, room/channel sidebar,
  chat, members, voice, video, settings, and responsive layout.
- Ed25519 identity generation, a 24-word BIP39 recovery phrase, OS keychain
  storage, and an Argon2id + XChaCha20-Poly1305 encrypted-file fallback.
- Nest discovery, version negotiation, challenge-response login/registration,
  token refresh, and multi-flock discovery with direct-URL and invite-code
  joins.
- Gateway client with `HELLO`/`IDENTIFY`/`READY`, heartbeat acknowledgement,
  sequence gating, resume, jittered reconnect backoff, and close-code policy.
- SQLite cache with rooms, channels, messages, members, roles, read states,
  advisory unread counts, drafts, settings, and an offline outbox.
- Text chat with cursor pagination, optimistic sends, idempotency nonces,
  edit/delete, unread divider, members, roles, presence, and typing.
- Attachments with progress/cancel, authenticated same-origin previews, file
  cards, private saves, reactions, a lightbox, and HTTPS-only external links.
- Client-side GIF search with Klipy (default) and Giphy (fallback), attribution,
  autoplay controls, and `gif` message embeds. Provider media is never proxied
  or cached.
- WebRTC voice with cpal capture/playback, Opus, roster/self-state UI, and
  polite-offer negotiation; camera/screen video with pure-Rust VP8 encode/decode
  and GPUI tiles.
- Persisted settings for account/audio/video/appearance/notifications/GIF/
  shortcuts/about; native desktop notifications with an inactive-channel policy;
  unread count in the window title and a macOS dock badge.
- `--version` and `--help` command-line paths that exit before GPUI starts.
- Tag-driven release workflow with macOS `Huginn.app`, Linux tar.gz, Windows
  zip, and per-release SHA-256 checksums.
- Documentation integrity checks for links, anchors, the 21 guide sections, and
  the pinned protocol version.
- Discord-style add-nest screen with URL + invite joins, merged flock search,
  per-flock health, inline flock management, and a registration step.
- Remembered nest rail with origin + display-name persistence and identity
  re-authentication when switching nests.

### Changed

- Refreshed the interface again for C15: charcoal/blurple Discord-like surfaces,
  round server avatars, a cleaner sidebar and user panel, a member toolbar
  toggle, raised selected channels, a right-aligned per-message hover toolbar
  (reaction/edit/delete), clickable message authors that open the profile, and a
  single-box composer.
- Click a local or remote video tile to open a large stream preview; click it
  again, use Restore grid, or press Escape to return to the tile grid.
- Screen sharing now streams through ScreenCaptureKit on macOS and Windows
  Graphics Capture on Windows, with polling as the fallback. The local self-view
  is emitted from the unencoded frame before encoding, at a higher resolution and
  at up to the capture frame rate, instead of every third captured frame at
  480×270.
- Remote PLI/FIR keyframe requests are forwarded to the local capture thread, so
  a viewer can recover after packet loss and late subscribers can start decoding.
- Refreshed the interface: deeper layered surfaces, an indigo/violet highlight
  palette, accent-tinted selection states, softer cards and shadows, and larger
  default window bounds.
- Reworked onboarding around a branded card with a gradient mark, clearer
  primary/secondary actions, and a version/AGPL footer.
- Polished the community shell: nest selection rails, sidebar identity header,
  channel header tiles, raised composer, member cards, settings tabs, and
  hover-revealed message actions. Chat text is now 16 px and wraps correctly.

### Fixed

- GPUI now receives a reqwest-backed HTTP client at startup. Remote GIF
  previews, the selected-GIF chip, and animated message embeds load directly
  from provider CDNs instead of failing in the asset cache.
- The HTTP client runs requests on the app's Tokio runtime. Opening the GIF
  picker no longer aborts the process because GPUI's asset executor has no
  Tokio reactor.
- The local video preview no longer waits for VP8 encoding and is no longer
  reduced to 480×270, fixing the slide-show self-view and blurry focused stream.
- Screen capture no longer takes a full Retina `CGWindowListCreateImage`
  screenshot on every frame.
- GIF messages no longer fail with an endless "Failed — retrying" loop. Klipy
  does not report a content rating, so the client now fills the protocol-required
  `title` and `rating` fields (`GIF`, `unrated`) before sending.
- Permanent 4xx send failures leave the outbox and show a "Not sent — …"
  reason; only transport, throttling, and 5xx failures are retried.

### Security

- Private keys, recovery phrases, and tokens never enter the SQLite cache or
  logs. TLS verification is never disabled.
- Release artifacts are unsigned and have no automatic updater. Verify
  `SHA256SUMS` before running a downloaded build. See
  [`SECURITY.md`](SECURITY.md).

### Known gaps

- No account sign-out UI, password recovery, or portable-identity controls.
- No automatic update check, installer, code signing, or notarization.
- No Windows/Linux native unread badge.
- GPUI 0.2.2 has no platform accessibility tree; screen-reader semantics are
  limited.
- AEC/NS/AGC, effective permission resolution, simulcast publishing, and live
  SFU/TURN/device testing remain follow-ups.
- Channel/room gateway events are not applied to the sidebar without a full
  resync; gateway resume state does not survive a restart.
