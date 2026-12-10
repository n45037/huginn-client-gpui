# Architecture

Status: C13. The crate boundaries and runtime rules below are stable. Identity,
secure storage, nest and flock discovery, authentication, onboarding, the
community shell, the gateway client, the SQLite cache, text chat, members,
roles, presence, typing, advisory unread badges, multi-flock search,
invite-code joins, attachments, reactions, private image previews, safe
external links, client-side GIF search/embeds, WebRTC voice, camera capture,
screen share, video rendering, local settings, desktop notifications, an
unread title/dock badge, release packaging, and the completed third-party
client guide are implemented. Release artifacts are unsigned and updates are
manual.

## Goals

- A fast, native desktop client with no webview.
- Direct connections to self-hosted nests, with flocks as replaceable discovery.
- One portable identity across nests.
- Graceful compatibility with older nests.
- A clear boundary between the protocol contract and GPUI implementation.

## Crates

| Crate | Package | Responsibility | Must not depend on |
|---|---|---|---|
| `crates/app` | `huginn-client` | Startup, configuration, window creation, wiring between crates | UI internals, business logic |
| `crates/ui` | `huginn-ui` | GPUI views, theme, presentational components | `huginn-api`, `huginn-gateway`, `huginn-store`, any I/O |
| `crates/api` | `huginn-api` | REST client, protocol types, typed errors | `huginn-ui` |
| `crates/gateway` | `huginn-gateway` | WebSocket lifecycle, heartbeat, resume, dispatch | `huginn-ui` |
| `crates/identity` | `huginn-identity` | Keypair, recovery phrase, keychain, signing | `huginn-ui` |
| `crates/store` | `huginn-store` | SQLite cache, migrations, outbox, read states | `huginn-ui` |
| `crates/rtc` | `huginn-rtc` | WebRTC peer connection and signaling | `huginn-ui` |
| `crates/audio` | `huginn-audio` | Capture/playback, Opus, audio processing | `huginn-ui` |
| `crates/media` | `huginn-media` | Camera and screen capture | `huginn-ui` |
| `crates/gif` | `huginn-gif` | Client-side GIF provider adapters | `huginn-ui` |

Dependency direction:

```text
app -> ui, api, gateway, identity, store, rtc, audio, media, gif
ui  -> gpui, shared view-model types only
api -> protocol types, identity (for signing)
gateway -> api, identity
store -> no UI
rtc/audio/media/gif -> no UI
```

`huginn-api`, `huginn-gateway`, `huginn-identity`, `huginn-store`,
`huginn-rtc`, `huginn-audio`, `huginn-media`, and `huginn-gif` must never
depend on `huginn-ui`.

## Runtime model

- GPUI owns the foreground thread.
- One multi-thread Tokio runtime runs network, database, crypto, audio, and
  media work for the process lifetime.
- Blocking work (Argon2id, OS keychain, SQLite) uses `spawn_blocking`. Network
  work uses `spawn`. The foreground awaits the Tokio handle from a GPUI task;
  it never calls `block_on`.
- The UI emits typed intents. An app-level handler starts work, then applies the
  result through a weak entity on the foreground thread. UI code does not mutate
  itself synchronously from an intent handler.
- Long-running operations expose progress and cancellation.
- The UI stays responsive while the gateway reconnects, a message sends, or an
  audio device changes.

See [`adr/0002-tokio-gpui-bridge.md`](adr/0002-tokio-gpui-bridge.md) for the
decision and the rules that keep it safe.

## Discovery and flocks

`huginn-api` owns the nest well-known client and the flock well-known/search
client. Both validate untrusted documents, never follow redirects, require WSS
or loopback for the gateway, and pin API URLs to the discovery origin. A flock
listing is treated as a hint: only its canonical nest URL is used, and the app
re-runs nest discovery, version negotiation, and authentication before trusting
it.

Configured flocks come from `[discovery] flocks` or `HUGINN_FLOCKS` and are
persisted in local settings when added at runtime. Onboarding queries every
configured flock concurrently and merges results by nest ID, keeping per-flock
health so one failing directory does not hide another's results. Direct nest
URLs and invite-code joins work with zero flocks. An invite code is carried with
the pending connected nest and included in registration; it is not a protocol
URL or a separate endpoint.

## Gateway client

`huginn-gateway` runs one Tokio controller task per gateway stream. The task
owns the WebSocket, waits for `HELLO`, sends `IDENTIFY`, applies `READY`, answers
heartbeats, orders `DISPATCH` envelopes, and reconnects with a jittered
exponential backoff. A `GatewaySessionStore` keeps the latest resume token and
the highest acknowledged sequence for the life of the process.

The app receives `GatewayEvent` values through a Tokio channel and applies them
to the shell through a weak entity. `GatewayHandle` accepts monotonic
acknowledgements and a clean stop. The controller rate-limits unsolicited
heartbeat acknowledgements to one per second; a server heartbeat always gets a
response.

The app bootstrap loads the stored session off the foreground thread, refreshes
an access token that expires within 60 seconds, rediscovers the gateway URL and
negotiated version, persists the refreshed token pair, and starts the
controller after the shell opens. Tokens never appear in the URL, handshake
headers, logs, or error strings. Cross-restart resume persistence waits for a
later cache change.

## Local cache and chat

`huginn-store` owns one SQLite database per data directory. Migrations are
versioned through `PRAGMA user_version`; WAL, foreign keys, and a busy timeout
are enabled. Rooms, channels, canonical message JSON, members, roles, read
states, advisory unread counts, outbox entries, drafts, and local settings live
there. Tokens, keys, and provider media never do. The cache is disposable and
every cached object is validated again before rendering. Schema v2 adds the
member, role, and unread tables; a v1 database migrates in place.

`huginn-store` does not depend on `huginn-api`; the app converts protocol
objects to cache records. This keeps the storage layer unaware of wire versions.

The app's chat worker runs on Tokio and owns REST chat calls, cache writes, and
gateway dispatch application. UI intents enter through an unbounded command
channel; `ChatUpdate` values return to a GPUI task that updates a weak
`ShellView`. Gateway sequences are acknowledged by the worker only after the
corresponding cache write. Optimistic sends insert an outbox row first and retry
with the same nonce. Reads and writes use `spawn_blocking`.

The GPUI chat view keeps a virtualized bottom-aligned list, a five-minute
author-grouping rule, pending/failed rows, an unread divider, and a single-line
composer. The member column groups online, unknown, and offline members, uses
the highest-position role color for names, and opens a profile card on click.
Typing indicators are advisory and disappear at `expires_at`; composer edits
send a throttled `POST /channels/{id}/typing` through the chat worker. The view
performs no I/O and never sees an access token.

The chat worker also hydrates members and roles cache-first, refetches them on a
fresh `READY`, and applies member/role mutations, `presence.update`, and
`typing.start` before acknowledging the sequence. A full resync clears presence,
typing, and advisory unread counts. `room.*` and `channel.*` events refresh the
sidebar without resetting the active timeline unless that channel disappeared.
Unread counts increment only for channels
that are not currently active and clear when a channel opens or is marked read.

## Attachments and reactions

The app uploads files off the foreground thread after checking the discovered
`attachment_mb` limit, emits progress, and aborts the task on cancel. Only
completed attachment IDs enter message create requests and the outbox. Uploaded
media is downloaded with bearer auth only when the URL resolves to the connected
nest origin; absolute foreign URLs are rejected so a token cannot leak. Image
previews and user-requested saves are written as owner-only files under the data
directory and never expose storage keys.

Reaction add/remove is optimistic in the view and confirmed by the REST call or
a `reaction.add`/`reaction.remove` event. Events set the exact count, with `me`
derived from the authenticated user; zero-count removals drop the summary.
External links are limited to absolute HTTPS URLs without credentials and open
through the OS handler; remote content is never rendered or executed.

## GIF providers

`huginn-gif` owns the provider-neutral `GifClient`, the Klipy default, and the
Giphy fallback. Adapters make direct HTTPS requests with a 10-second timeout,
no redirects, and a 2 MiB response cap. Provider JSON is untrusted: every
result URL must be absolute HTTPS without credentials, dimensions and metadata
are bounded, and malformed items are skipped. The crate returns metadata only;
it never downloads, caches, or re-hosts provider media, and its debug output
redacts the API key.

The app reads `[gif]` configuration, validates the provider during startup, and
starts a provider task from the shell's `GifSearch` intent. The task runs on
Tokio and applies the page or a safe error to the shell's pure picker state.
The selected GIF becomes a protocol `gif` embed on the message create request;
the outbox stores the full request as usual. Provider keys are app keys, not
user secrets, but are still excluded from logs and error text.

`huginn-ui` renders the picker, attribution, selected-GIF chip, and message
embeds. It performs no provider I/O. `gif.autoplay` controls whether message
GIFs load automatically; when disabled, the view shows a placeholder until the
user reveals that embed. The picker only loads thumbnails after the user opens
it. A full message update replaces embeds; attachments remain immutable.

## Voice

`huginn-api` owns the voice REST and `VOICE_SIGNAL` types, TURN credential
redaction, ICE/media policy validation, and the authenticated join/update/
leave/roster/moderation routes. `huginn-gateway` carries unsequenced
`VOICE_SIGNAL` frames in both directions and advertises `media.v1`; signaling
never enters the sequence gate or the resume buffer.

`crates/app/src/voice.rs` owns one voice worker. It calls the REST lifecycle,
starts `huginn-audio` on a dedicated audio thread, builds `huginn-rtc` with the
session's ICE servers and media policy, and runs a media bridge that maps local
SDP/ICE to `VOICE_SIGNAL` and server signals back into the peer. A gateway
disconnect, move, fatal signal, device loss, or explicit leave stops the
PeerConnection and audio streams. Sessions are never resumed automatically.

`huginn-audio` captures 48 kHz mono frames, encodes Opus, decodes remote payloads,
and mixes per-user PCM into a bounded playback buffer. `huginn-rtc` uses webrtc
0.21 with a tokio runtime, one local Opus track, remote track polling by
`audio-<user_id>` track ID, and polite-offer rollback. It validates the SDP
profile and fingerprint presence before applying an answer or offer. The
reference implementation does not yet run AEC/NS/AGC; those are deferred.

`huginn-ui::voice` owns the pure roster, self mute/deafen, server flags,
speaking expiry, and per-user volume. `views::shell` renders voice channel
participants and a join/leave/mute/deafen panel. The surface is hidden when the
effective discovery voice flag is false.

## Video

Video rides the same `VoiceSession`, PeerConnection, ICE servers, and
`VOICE_SIGNAL` frames. `features.video` (or inherited `features.media`) and a
common VP8 entry in `VoiceSession.media.video_codecs` gate the surface. The
client never adds video tracks or sets `self_video`/`self_stream` when either
gate is false.

`huginn-media` owns camera enumeration and capture through `nokhwa`, screen
enumeration and capture through `xcap` (ScreenCaptureKit/Windows Graphics
Capture streaming with a polling fallback), RGBA/I420 conversion and
letterboxing, and pure-Rust VP8 encode/decode. Capture runs on a dedicated
thread; encoded frames reach the peer through a Tokio channel. The unencoded
letterboxed frame is emitted as the local self-view before encoding. No capture
or codec call runs on the GPUI foreground thread.

`huginn-rtc` adds a camera and/or screen `TrackLocalStaticSample` to the
existing peer, each with its own VP8 transceiver. A toggle adds or removes the
track and creates a fresh offer under the same polite-negotiation rules.
Remote `video-<user_id>-<mid>` tracks are depacketized with the VP8 RTP
depacketizer, decoded to RGBA, downscaled for the UI, and emitted to the app;
decode gaps send a rate-limited PLI. Inbound PLI/FIR for a local track is marked
for the application by a keyframe interceptor and forces the capture thread's
next frame to be a keyframe. C11 publishes one RID-less layer per
source, which the SFU treats as full quality. Simulcast publishing and client
layer hints are a recorded follow-up.

`crates/app/src/voice.rs` updates `self_video`/`self_stream` through REST before
starting or stopping capture, keeps camera and screen failures isolated from
audio, and tears video down on leave, move, gateway loss, or fatal signaling.
`huginn-ui::video` owns the stage model, device choices, source picker, local
preview, and remote tiles; `views::shell` renders them with GPUI
`RenderImage` values prepared off the foreground thread.

## Settings and notifications

`huginn-ui::settings` is a pure model of local preferences: appearance, audio
and video devices, notification toggle, GIF provider/key, shortcut catalog,
read-only account/about data, and a Server tab for room/channel create, rename,
and delete. The Server tab emits intents; the chat worker performs the REST
mutation and refreshes the sidebar. The settings pane lives in `views::shell`
beside the chat and voice panes and is opened from the sidebar gear or
`Cmd/Ctrl+,`. It performs no I/O.

`crates/app/src/settings.rs` persists one versioned JSON record in the SQLite
`settings` table. The config file and environment are startup defaults; a valid
persisted record overrides them, and corrupt records fall back safely. Saving
updates the services, the GPUI theme global, and the voice worker's next-join
defaults on Tokio, then marshals the result back to the shell. The GIF provider
key is an app key under ADR 0003 and is never logged. Audio/video device changes
apply on the next join or capture toggle, not to a live session.

`crates/app/src/notifications.rs` owns a testable notification policy and a
dedicated `notify-rust` queue thread. Only newly created, non-self messages in
inactive channels notify when the user toggle is on. Bodies are flattened and
bounded; nothing is sent to the nest or an analytics service. The shell sums
advisory unread counts into the window title, and `huginn-ui::platform` sets a
macOS dock badge with safe `objc2` calls. Windows/Linux native badges remain a
follow-up.

Keyboard access is part of the shell: open/close/save/reset and tab actions are
bound in `bind_shell_keys`, and the shortcut catalog is shown in Settings.
GPUI 0.2.2 has no platform accessibility tree, so labels, tooltips, focus, and
keyboard paths are provided while screen-reader semantics remain limited.

## Packaging and release

`crates/app/src/cli.rs` handles `--version` and `--help` before configuration,
the keychain, SQLite, or GPUI start. With no arguments the binary follows the
normal app lifecycle.

A `v*` tag drives `.github/workflows/release.yml`. The workflow verifies the tag
against `[workspace.package].version`, verifies the pinned spec version, runs
the workspace tests, and builds on macOS, Linux, and Windows. `scripts/package.sh`
creates `Huginn.app` plus a zip on macOS and a tar.gz on Linux;
`scripts/package.ps1` creates a zip on Windows. Every archive includes the
notices and a local `SHA256SUMS`; the publish job recomputes one combined
checksum file. Builds use the release profile in the workspace `Cargo.toml`
(thin LTO, one codegen unit, stripped symbols).

Release artifacts are unsigned and not notarized. There is no updater: the About
pane links to GitHub releases and the user verifies the checksum before running
a downloaded archive. A future signing, notarization, or update change requires
a new ADR and a documented key-custody plan. See
[`release.md`](release.md) and [ADR 0007](adr/0007-packaging-update.md).

The documentation check is a normal Rust integration test
(`crates/app/tests/docs.rs`), so `cargo test --workspace` runs it. It scans root
Markdown, `docs/`, and `plans/`, checks relative files and heading anchors,
requires the 21 guide sections, rejects pending guide markers, and compares
`SPEC_VERSION` with `spec/SPEC_VERSION` and `spec/manifest.json`.

## Data flow

```text
User action -> UI entity -> command -> background task -> API/gateway
                                              |
                                              v
                                       local cache update
                                              |
                                              v
                                      UI entity notification
```

Optimistic UI is allowed for message sends, edits, and reactions. Every
optimistic mutation needs a server-confirmed reconciliation path and a failure
rollback.

## Protocol boundary

- `huginn-protocol` is normative. The pinned snapshot lives in `spec/` and its
  version is recorded in `SPEC_VERSION` and `spec/SPEC_VERSION`.
- Never hand-edit `spec/`. Use `make sync-spec`.
- Protocol types live in `huginn-api`, not in views.
- Unknown fields and gateway events are ignored. Behavior is feature-gated on
  discovery metadata.
- No endpoint, opcode, field, or event name may be invented in the client.

## UI structure

`huginn-ui` owns:

- `theme` — color tokens and contrast helpers.
- `components` — button, icon button, editable text input, input chrome,
  avatar, badge, tooltip, channel row, and connection banner.
- `shell` — pure navigation, selection, layout, and connection state. No GPUI
  rendering, network, or database access.
- `views::onboarding` — welcome, recovery phrase, confirmation, vault
  passphrase, nest URL, registration, working, and signed-in states.
- `views::shell` — remembered-nest rail, room/channel sidebar, main pane, user
  panel, member column, connection banner, and responsive layout. It also owns
  the add-nest screen (URL join, flock discovery, registration), the GPUI
  keyboard actions, and their bindings.
- `root` — the static C01 foundation view. The app no longer uses it; removing
  it is deferred.

Components are presentational. They receive data and callbacks from the app
crate and never fetch, persist, or decode protocol payloads. The onboarding view
emits `OnboardingIntent` values and knows nothing about HTTP, keychains, or the
protocol types. The shell renders `ShellState` and reports selection changes;
channel and member data are hydrated by later gateway and cache chunks.

## Configuration and startup

Startup order in C03:

1. Resolve platform paths, the TOML file, and environment overrides.
2. Validate the theme and the `security.key_store` backend.
3. Initialize `tracing` on stderr.
4. Install the panic hook that appends to the crash log.
5. Create the Tokio runtime and the secure-store slot.
6. Choose the first onboarding phase:
   - keychain: show `Working`, then load the identity/session in the background;
   - file: show `CreatePassphrase` when the vault is absent, otherwise
     `UnlockVault`.
7. Open the main GPUI window and install the onboarding intent handler.
8. After authentication or a restored session, the signed-in screen hands the
   shell a `SessionProfile`; the app replaces the window root with `ShellView`
   and focuses it so the navigation shortcuts work. The shell starts offline
   with the signed-in nest and no channels until the gateway and cache feed it.
9. The gateway bootstrap loads the stored session, refreshes the access token
   when it is near expiry, rediscovers the gateway URL and version, and starts
   the gateway controller. Status events update the shell connection banner;
   dispatch ordering and resume are handled by the controller.
10. Once the gateway reaches `READY`, a Tokio chat worker hydrates rooms,
    channels, and the active channel, then applies dispatches to SQLite before
    acknowledging them. The shell receives plain view updates over a channel.

The token refresh loop and the remaining media pipeline join this sequence in
later chunks.

## Cross-repo contracts

- Protocol changes start in `huginn-protocol`, then land in nest, flock, and
  client.
- The client must work with the current and previous nest API major version
  where possible.
- Direct nest connection and invite links must work with zero flocks
  configured.
