# PLAN.md — Huginn Client

Status: C15 interface and nest discovery complete; first public release pending
Updated: 2026-12-09
Repository: `huginn-client`

## 1. Vision

Build the reference desktop client for Huginn: a fast, native, Discord-like app that connects directly to self-hosted nests and treats discovery services as replaceable.

The client must:

- Work without a central account service.
- Let a user keep one portable identity across nests.
- Connect directly to a nest by URL or invite, even if every flock is down.
- Degrade gracefully when a nest is older than the client.
- Be understandable enough that someone can build another client from `CLIENT_GUIDE.md`.

## 2. Non-goals

For the first public release:

- Mobile or web clients.
- Direct messages.
- End-to-end encrypted DMs.
- Video and screen sharing (voice comes first).
- Lua bot management UI.
- App-store distribution. Releases are GitHub binaries.
- A second UI framework or a webview.

## 3. Stack and pinned versions

| Area | Choice |
|---|---|
| Language | Rust stable (local toolchain 1.99) |
| UI | GPUI `=0.2.2` initially; isolated behind `huginn-ui` |
| Async runtime | Tokio for network/database/audio; bridge to GPUI explicitly |
| HTTP | `reqwest` with rustls |
| WebSocket | `tokio-tungstenite` |
| Local cache | SQLite via `rusqlite` (bundled) |
| Identity | Ed25519 (`ed25519-dalek`), BIP39 recovery phrase |
| Key storage | `keyring` + encrypted-file fallback |
| Voice/video | `webrtc` 0.21.x, `cpal`, Opus |
| GIFs | Client-side provider abstraction: Klipy default, Giphy fallback |
| IDs | ULID |
| Errors | `thiserror` for typed errors, `anyhow` at the app edge |
| Logging | `tracing` + `tracing-subscriber` |
| Config | TOML + env overrides |

GPUI is pre-1.0. The pinned version is deliberate. Any upgrade needs an ADR and a smoke test on macOS, Linux, and Windows. If 0.2.2 cannot build on Windows, C01 records the fallback: a pinned Zed git revision or the community fork, chosen by ADR.

## 4. Architecture

### Crates

```text
crates/
  app/        binary, lifecycle, window creation, dependency wiring
  ui/         GPUI views, components, theme, layout, input handling
  api/        REST client, protocol types, errors, retries
  gateway/    WebSocket lifecycle, heartbeat, resume, event bus
  identity/   keypair, recovery phrase, keychain, request signing
  store/      SQLite cache, migrations, outbox, read states
  rtc/        WebRTC peer connection and voice/video signaling
  audio/      cpal capture/playback, Opus, AEC/NS/AGC, jitter buffer
  media/      camera, screen capture, video frame rendering
  gif/        provider trait, Klipy/Giphy adapters, attribution metadata
```

Dependency direction:

```text
app -> ui, api, gateway, identity, store, rtc, audio, media, gif
ui  -> (no network, no database)
api -> protocol types, identity (for signing)
gateway -> api, identity
store -> (no UI)
rtc/audio/media/gif -> (no UI)
```

`huginn-ui` may depend on shared view models, but it must not perform network or database I/O directly.

### Runtime model

- GPUI owns the foreground thread.
- A Tokio runtime runs network, database, audio, and media tasks.
- Results are sent to GPUI entities through channels and applied on the foreground thread.
- Long-running operations expose progress and cancellation.
- The app must remain responsive while the gateway reconnects, a message sends, or a voice device changes.

### Data flow

```text
User action -> UI entity -> command -> background task -> API/gateway
                                              |
                                              v
                                       local cache update
                                              |
                                              v
                                      UI entity notification
```

Optimistic UI is allowed for message sends, edits, and reactions. Every optimistic mutation needs a server-confirmed reconciliation path and a failure rollback.

## 5. Client lifecycle

1. Load config, theme, and settings.
2. Open the local SQLite cache and run migrations.
3. Load the identity from the keychain.
4. Restore the last active nest and channel.
5. Fetch `/.well-known/huginn` for each saved nest.
6. Negotiate the highest common API/gateway version.
7. Refresh tokens if needed; connect the gateway.
8. Hydrate channels, members, roles, and recent messages from cache, then sync.
9. Show connection state: online, reconnecting, incompatible, offline.

First-run onboarding:

1. Welcome and identity creation.
2. Show the recovery phrase once; require confirmation.
3. Add a nest by URL, invite, or flock search.
4. Register or log in.
5. Join and open the default channel.

## 6. Identity and security

- Generate a 32-byte seed and Ed25519 keypair.
- Encode the seed as a 24-word BIP39 recovery phrase.
- Store the private key in the OS keychain:
  - macOS Keychain
  - Windows Credential Manager
  - Linux Secret Service
- Fallback: Argon2id + XChaCha20-Poly1305 encrypted file.
- The raw 32-byte Ed25519 public key (unpadded base64url) is the portable
  identity. The `usr_` user ID is an opaque per-nest ULID assigned by the nest.
- Login: challenge -> sign -> verify -> access token + refresh token.
- Access tokens are short-lived; refresh tokens are rotated.
- Never log keys, tokens, message contents, or decrypted cache data.
- Treat nest and flock responses as untrusted.
- Only open `https` links; never render HTML or execute remote content.

## 7. Protocol and compatibility

- `huginn-protocol` is normative. The client vendors a pinned snapshot in `spec/` and records `SPEC_VERSION`.
- Discovery metadata determines:
  - API versions
  - Gateway versions
  - Feature flags (`text`, `voice`, `video`, `attachments`, `lua`)
  - Limits (message length, attachment size)
- The client chooses the highest common version.
- Unknown fields and gateway events are ignored.
- Unsupported features are hidden or disabled with an explanation.
- If there is no common version, show a clear “update client or nest” screen; do not attempt a partial connection.
- Compatibility tests run against the last two nest release images.

## 8. Local data model

SQLite tables:

- `accounts` — user ID, public key, display name, avatar cache key
- `nests` — URL, nest ID, name, icon cache key, API version, features, last seen
- `channels` — nest ID, channel ID, room ID, type, name, position
- `messages` — channel ID, message ID, author, content, embeds JSON, timestamp, edited timestamp
- `read_states` — channel ID, last read message ID, last read timestamp
- `outbox` — local nonce, channel ID, payload, attempts, next retry
- `settings` — key/value
- `drafts` — channel ID, content

Rules:

- Cache is disposable. The nest is authoritative.
- `MESSAGES_PRUNED` removes cached messages older than the cutoff.
- The outbox uses idempotency nonces so retries cannot duplicate messages.
- GIF provider results are in-memory only; never persist provider media.
- Clear private caches on logout.

## 9. UI map

```text
┌──────┬────────────────┬─────────────────────────────┬──────────────┐
│ Nest │ Rooms/Channels │ Chat / Voice / Settings     │ Members      │
│ rail │ sidebar        │ main view                   │ (optional)   │
└──────┴────────────────┴─────────────────────────────┴──────────────┘
```

Views:

- Welcome / onboarding
- Nest discovery and join
- Chat
- Voice channel
- Settings (account, audio, video, appearance, GIF provider)
- Profile popover
- Command palette / quick switcher

Base components: avatar, button, icon button, input, modal, tooltip, context menu, scrollable, message row, channel item, role badge, connection banner, toast.

Accessibility and keyboard navigation are part of C12, not an afterthought.

## 10. GIF provider integration

Tenor is unavailable: Google shut down the Tenor API on June 30, 2026. The client uses a provider abstraction.

- Default: **Klipy**, native GIF v1 API.
- Fallback: **Giphy**, native GIF v1 API.
- Optional later: a self-hosted Tenor-compatible provider behind the same
  adapter boundary.
- Provider calls are made directly from the client. No nest proxy, no media re-hosting, no persistent media cache.
- API keys are app keys, not secrets. Default is bring-your-own-key; official builds may bake in a project key at build time.
- Attribution is required in the picker.
- Messages store only a `MessageEmbed` with provider, provider ID, URL, preview URL, dimensions, title, and rating.
- Handle 429s, missing keys, provider outages, and removed media.
- GIF loading exposes the user's IP to the provider; offer a “don't autoplay external media” setting.

## 11. Voice and video

Voice (C10):

- Join/leave a voice channel through gateway signaling.
- Enumerate and select input/output devices.
- cpal capture/playback.
- Opus encode/decode.
- AEC/NS/AGC pipeline; deferred by ADR 0004 after evaluating
  `webrtc-audio-processing` / `sonora`.
- WebRTC peer connection to the nest SFU.
- Mute, deafen, per-user volume, speaking indicators.
- Handle device unplug, default-device changes, and network loss.

Video (C11):

- Camera and screen capture on a dedicated thread.
- VP8 encode/decode in pure Rust; single-layer publishing.
- Render decoded frames in GPUI as a local preview and remote tiles.
- Camera/screen toggles, source picker, and REST self flags.
- Handle permission denied, device unplug, and no common codec.
- Simulcast publishing and layer hints remain a recorded follow-up.

## 12. Third-party client guide

`CLIENT_GUIDE.md` at the repository root is a required deliverable.

It must:

- Be self-contained enough to implement a client from scratch.
- State that the pinned protocol spec is normative.
- Separate protocol requirements from GPUI implementation choices.
- Include a one-page quickstart, a minimum viable client checklist, common mistakes, a glossary, and an AI usage section with a suggested prompt.
- Be updated in the same commit as any protocol-visible behavior change.

Required sections:

1. What a client is and is not
2. System overview and trust boundaries
3. Identity, key storage, recovery phrase
4. Discovery: well-known, flock, direct URL, invites
5. Authentication and token refresh
6. REST conventions and error handling
7. Gateway lifecycle: hello, identify, ready, heartbeat, resume, dispatch
8. Local state and cache model
9. Text messages, pagination, optimistic sends, edits, deletes
10. Attachments and message embeds
11. GIF provider integration and attribution
12. Voice/video signaling and media pipeline
13. Permissions and UI gating
14. Version negotiation and feature flags
15. Reconnect, offline, and error UX
16. Security requirements
17. Minimum viable client walkthrough
18. Testing against a local nest and flock
19. Reference implementation map
20. Glossary
21. AI usage guide

Maintenance:

- C01 creates the skeleton with all 21 headings.
- Each chunk fills in its section.
- C13 validates the complete guide, including links and `SPEC_VERSION`.
- CI checks that internal links and the pinned `SPEC_VERSION` are valid.

## 13. Milestones

| Milestone | Outcome |
|---|---|
| M0 Foundations | C01: workspace, GPUI window, CI, guide skeleton |
| M1 Text MVP | C02–C05: identity, shell, gateway, chat |
| M2 Community | C06–C09: members/presence, discovery, attachments/reactions, GIF picker |
| M3 Voice | C10: audio pipeline and SFU connection |
| M4 Video | C11: camera and screen share |
| M5 Release | C12–C13: settings/notifications, polish, packaging, guide validation |

## 14. Chunk index

| Chunk | Status | File |
|---|---|---|
| C01 Foundation | complete | `plans/01-foundation.md` |
| C02 Identity and onboarding | complete | `plans/02-identity-onboarding.md` |
| C03 Shell and navigation | complete | `plans/03-shell-navigation.md` |
| C04 Gateway client | complete | `plans/04-gateway.md` |
| C05 Text chat | complete | `plans/05-text-chat.md` |
| C06 Members, presence, typing | complete | `plans/06-members-presence.md` |
| C07 Discovery and invites | complete | `plans/07-discovery-invites.md` |
| C08 Attachments and reactions | complete | `plans/08-attachments-reactions.md` |
| C09 GIF picker and provider integration | complete | `plans/09-gif-picker.md` |
| C10 Voice | complete | `plans/10-voice.md` |
| C11 Video and screen share | complete | `plans/11-video.md` |
| C12 Settings and notifications | complete | `plans/12-settings-notifications.md` |
| C13 Polish and release | complete | `plans/13-polish-release.md` |
| C14 Integration feedback | complete | `plans/14-integration-feedback.md` |
| C15 Interface and nest discovery | complete | `plans/15-interface-nest-discovery.md` |

Each chunk has 3–5 tasks and must fit in one session. See `AGENTS.md` for the stop rule.

## 15. Cross-repo contracts

- `huginn-protocol` — normative OpenAPI/AsyncAPI/JSON Schema and fixtures.
- `huginn-nest` — REST and gateway server; discovery metadata.
- `huginn-flock` — search and directory API.
- This repo — reference client and `CLIENT_GUIDE.md`.

Rules:

- Protocol changes start in `huginn-protocol`, then land in the other repos.
- The client must not depend on a specific nest release.
- The client must work with the current and previous API major version where possible.
- Direct nest connection and invite links must work with zero flocks configured.

## 16. Risks

| Risk | Mitigation |
|---|---|
| GPUI churn | Pin `=0.2.2`; isolate UI; ADR before upgrade |
| GPUI Windows support | Verify in C01; fallback to pinned Zed revision or community fork via ADR |
| Async/UI threading bugs | One bridge pattern; no I/O on the foreground thread; tests for event ordering |
| Protocol drift | Vendored spec, fixtures, compatibility CI, `CLIENT_GUIDE.md` |
| Voice device/AEC complexity | Voice after text MVP; test on real devices and networks |
| GIF provider shutdown or terms change | Provider abstraction; Klipy default + Giphy fallback; no re-hosting |
| Keychain differences | Abstract storage; encrypted-file fallback; test all three platforms |
| Cache divergence after retention | Handle `MESSAGES_PRUNED`; cache is disposable; refetch on mismatch |

## 17. Decisions and ADRs

Create ADRs in `docs/adr/` for:

- GPUI version and platform support.
- Tokio/GPUI bridge design.
- Local cache schema and migration strategy.
- Voice audio pipeline and AEC choice — `docs/adr/0004-voice-audio.md` (AEC
  deferred by the ADR).
- Video capture, VP8, and single-layer publishing — `docs/adr/0005-video.md`.
- Settings persistence, notifications, and accessibility —
  `docs/adr/0006-settings-notifications.md`.
- GIF provider default and key policy — `docs/adr/0003-gif-provider.md`.
- Packaging and update strategy — `docs/adr/0007-packaging-update.md`.

## 18. Current state

- C01 is complete: Cargo workspace, pinned GPUI window, config/logging/crash
  plumbing, theme, base components, Makefile, CI workflow, vendored `spec/`
  snapshot at `1.0.0-rc.1`, and the `CLIENT_GUIDE.md` skeleton.
- C02 is complete: Ed25519 identities, BIP39 recovery phrase, keychain and
  encrypted-file storage, session storage, well-known discovery, version
  negotiation, auth/token client, an editable text input, the onboarding view,
  and the Tokio/GPUI bridge.
- C03 is complete: pure shell navigation state, connection banner and channel
  row components, rail/sidebar/main-pane/user-panel layout, responsive
  breakpoints, keyboard shortcuts, and the onboarding-to-shell hand-off. GPUI
  test support is enabled for window-level layout tests.
- C04 is complete: gateway frame types, redacted access/resume tokens, jittered
  reconnect backoff, sequence gating, heartbeat watchdog, close-code policy,
  the Tokio WebSocket loop with resume, loopback tests, and app bootstrap that
  refreshes tokens and maps gateway status into the shell banner.
- C05 is complete: SQLite cache and migrations, canonical message storage,
  rooms/channels/message REST types and routes, cursor pagination, optimistic
  sends, outbox retry, edit/delete, virtualized chat timeline with grouping and
  timestamps, unread divider, gateway message/prune application, and
  ack-after-persist.
- C06 is complete: member and role REST types and cursor routes, cache schema
  v2 with members/roles/unread counts, a pure member/presence/typing model,
  grouped member column with role colors and presence dots, member profile
  card, typing indicator, advisory unread badges, gateway member/role/presence/
  typing application before acknowledgement, and full-resync resets.
- C07 is complete: flock well-known/listing/search types and a validated
  `FlockClient`, `[discovery]` multi-flock config plus persisted runtime
  additions, a pure discovery model with merged/deduplicated results, onboarding
  flock search with filters and partial failures, direct-URL and invite-code
  joins, invite carry-over into registration, and actionable closed/invalid/
  banned/incompatible/unreachable errors.
- C08 is complete: attachment upload/download API, reaction add/remove and
  event types, composer upload state with progress/cancel, drag-and-drop and
  paste-image actions, private image previews via authenticated same-origin
  downloads, file cards with save, lightbox, reaction pills with a quick picker,
  gateway reaction application, and https-only external link opening.
- C09 is complete: a provider-neutral `huginn-gif` crate with Klipy (default)
  and Giphy (fallback) adapters, validated search/trending pages, `[gif]`
  configuration and environment overrides, a composer GIF picker with search,
  attribution, selected-GIF chip, `gif` message embeds, non-autoplay
  placeholders, and app orchestration on Tokio. Provider media is never cached
  or proxied.
- C10 is complete: voice REST types/routes, `VOICE_SIGNAL` gateway transport,
  the `media.v1` capability, a pure roster/speaking/self-state model, voice
  channel UI and controls, cpal capture/playback, Opus encode/decode, a
  webrtc 0.21 peer with polite-offer rollback and SDP validation, and app
  orchestration. Full AEC/NS/AGC remains deferred.
- C11 is complete: camera and screen enumeration/capture (ScreenCaptureKit and
  Windows Graphics Capture streaming with a polling fallback), RGBA/I420
  conversion, pure-Rust VP8 encode/decode, camera and screen tracks on the
  existing voice PeerConnection, remote VP8 depacketization/decode with PLI
  requests, inbound PLI/FIR keyframe recovery for local tracks, a pure
  video-stage model with source picker and tiles, GPUI `RenderImage` rendering,
  `[video]` configuration, REST `self_video`/`self_stream` orchestration, and
  per-source permission/device failure isolation. Simulcast publishing remains
  a recorded follow-up.
- C12 is complete: a pure settings model, versioned SQLite persistence over
  config defaults, a settings pane for account/audio/video/appearance/
  notifications/GIF/shortcuts/about, runtime theme/GIF/audio/video apply,
  native desktop notifications with a bounded policy, total unread in the
  window title plus a macOS dock badge, and keyboard access/keybind catalog.
  Screen-reader semantics, Windows/Linux native badges, and account sign-out
  remain follow-ups.
- C13 is complete: the 21-section `CLIENT_GUIDE.md` is filled in; a Rust
  documentation test checks relative links, anchors, required sections, pending
  markers, and the pinned `SPEC_VERSION`; release-profile packaging scripts
  produce a macOS `Huginn.app`, Linux tar.gz, and Windows zip; a tag-driven
  release workflow verifies the tag/version match, runs tests, packages, and
  publishes combined SHA-256 checksums; `--version`/`--help` exit before GPUI;
  and `SECURITY.md`, `CHANGELOG.md`, `docs/release.md`, and ADR 0007 record the
  unsigned/manual-update policy.
- A post-C13 interface refresh (not a planned chunk) added layered theme tokens,
  a branded onboarding card, shell chrome polish, a raised composer, member and
  settings card styling, wrapping 16 px chat text, hover-revealed reaction
  controls, and 1180×760 default window bounds. No wire behavior changed.
- C15 is complete: the shell uses a Discord-like charcoal/blurple palette with a
  reshaped server rail, cleaner sidebar header/user panel, member toolbar
  toggle, a right-aligned per-message hover toolbar, clickable message authors
  that open the profile, click-to-focus large stream previews for local and
  remote video, and a single-box composer. The rail plus opens an
  add-nest screen with URL/invite joins, merged flock search, per-flock health,
  and inline flock
  management. Remembered nests are stored as origin + display name, rendered in
  the rail, and selected by re-authenticating the portable identity; switching
  stops the old gateway before opening a fresh shell. No wire behavior changed.
- `make check` is green locally on macOS arm64. CI is green on macOS, Linux,
  and Windows for C04; C05–C15 CI results are pending at hand-off. The local
  macOS package and its checksum were verified.
- Release artifacts are unsigned and not notarized. Windows and Linux packaging
  paths are defined but were not executed locally; no release tag has been cut.
- Next: review the final tree and cut `v0.1.0` following
  [`release.md`](release.md).
