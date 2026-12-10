# Huginn Client (GPUI) — archived

> **Archived 2026-12-10.** This Rust/GPUI client is retired and superseded by
> the C++/Qt client in
> [`huginn-client`](https://github.com/n45037/huginn-client). The repository is
> read-only and kept for reference; it is not developed further. The protocol
> and its pinned snapshot remain valid, and `CLIENT_GUIDE.md` moved to the new
> repository.

The reference desktop client for the Huginn network: a native, Discord-like
application written in Rust with GPUI. It connects directly to self-hosted
nests, discovers communities through replaceable flocks, and works without a
central account service.

The pinned protocol specification in [`spec/`](spec/) is normative. The client
implements that contract; it does not define it.

## Status

C15 (Interface and nest discovery) is complete against protocol `1.0.0-rc.2`.
The repository builds a Cargo workspace and provides Ed25519 identities, a
24-word BIP39 recovery phrase, keychain and encrypted-file storage, nest and
flock discovery, version negotiation, challenge-response login/registration,
token storage and refresh, a remembered-nest rail with identity-based nest
switching and an in-shell add-nest screen, the gateway client, a SQLite cache
with an offline outbox, chat, members, presence, typing sends and display,
room/channel management in the Server settings tab, room/channel event
application, attachments,
reactions, safe links, client-side GIF search with Klipy (default) and Giphy
(fallback), WebRTC voice with Opus capture/playback, camera/screen video with
pure-Rust VP8 encode/decode, a persisted settings pane, desktop notifications,
and an unread title/dock badge. The third-party client guide is
complete, documentation links and the pinned protocol version are checked in
CI, and tag-driven packaging produces unsigned macOS, Linux, and Windows
archives with SHA-256 checksums. Updates are manual. See
[`docs/release.md`](docs/release.md) and ADR 0007.

The OS keychain is the default secret store. Set `security.key_store = "file"`
in the config or `HUGINN_KEY_STORE=file` to use the Argon2id +
XChaCha20-Poly1305 vault at `<data_dir>/vault.huginn`.

See [`docs/PROGRESS.md`](docs/PROGRESS.md) for the exact next task and known
traps.

## Requirements

- Rust 1.99.0 (pinned by `rust-toolchain.toml`).
- macOS, Linux, or Windows. GPUI is pre-1.0; the version is pinned in
  `Cargo.toml` and explained in
  [`docs/adr/0001-gpui-version.md`](docs/adr/0001-gpui-version.md).
- On Linux, the X11/Wayland, D-Bus, font, PipeWire, SPA, and codec build
  packages listed in `.github/workflows/ci.yml`. Camera and screen capture use
  the platform native backends; screen capture on Wayland needs the desktop
  portal/PipeWire session.
- The pinned GPUI pulls a tar crate that needs the small `xattr` compatibility
  shim in `vendor/xattr`; it is patched through `[patch.crates-io]`.

## Commands

```bash
make dev        # run the desktop app
make test       # cargo test --workspace
make lint       # fmt check + clippy with -D warnings
make check      # lint + test + build
make docs-check # links, anchors, guide sections, pinned version
make package    # build a local release archive under dist/
make sync-spec  # re-vendor the pinned protocol snapshot
```

Direct equivalents:

```bash
cargo run -p huginn-client
cargo run -p huginn-client -- --version
cargo run -p huginn-client -- --help
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Release builds are unsigned and updates are manual. The About pane links to
GitHub releases; verify the published `SHA256SUMS` before running a downloaded
archive.

## Configuration

The client reads `config.toml` from the platform configuration directory
resolved by the `directories` crate (`HUGINN_CONFIG` overrides the path). Every
key has a default, so the file is optional. Preferences saved from the in-app
Settings pane are stored in the local SQLite cache and override the config/env
defaults on the next start; corrupt saved settings fall back to the config.

```toml
[logging]
filter = "info"

[ui]
theme = "dark" # or "light"

[gif]
provider = "klipy"      # or "giphy"
api_key = ""            # bring your own provider app key
content_filter = "medium" # Klipy: off, low, medium, high
rating = "pg-13"        # Giphy: y, g, pg, pg-13, r
autoplay = true         # false shows a Load button before external media

[voice]
input_device = ""       # empty uses the system default
output_device = ""      # empty uses the system default
self_mute = false
self_deaf = false

[video]
camera_device = ""      # empty uses the first camera
# screen_source = 1     # omitted uses the primary screen
width = 1280
height = 720
fps = 30
camera_bitrate_bps = 1500000
screen_bitrate_bps = 2500000
start_camera = false    # never capture without an explicit default
start_screen = false

[notifications]
desktop = true          # native alerts for inactive-channel messages
```

Environment overrides:

| Variable | Meaning |
|---|---|
| `HUGINN_CONFIG` | Path to `config.toml` |
| `HUGINN_DATA_DIR` | Directory for the crash log and local data |
| `HUGINN_LOG_FILTER` | Overrides `logging.filter` |
| `HUGINN_THEME` | Overrides `ui.theme` |
| `HUGINN_KEY_STORE` | Overrides `security.key_store` |
| `HUGINN_FLOCKS` | Overrides `discovery.flocks` |
| `HUGINN_GIF_PROVIDER` | Overrides `gif.provider` |
| `HUGINN_GIF_API_KEY` | Overrides `gif.api_key` |
| `HUGINN_GIF_CONTENT_FILTER` | Overrides `gif.content_filter` |
| `HUGINN_GIF_RATING` | Overrides `gif.rating` |
| `HUGINN_GIF_AUTOPLAY` | Overrides `gif.autoplay` |
| `HUGINN_VOICE_INPUT` | Overrides `voice.input_device` |
| `HUGINN_VOICE_OUTPUT` | Overrides `voice.output_device` |
| `HUGINN_VOICE_SELF_MUTE` | Overrides `voice.self_mute` |
| `HUGINN_VOICE_SELF_DEAF` | Overrides `voice.self_deaf` |
| `HUGINN_VIDEO_CAMERA` | Overrides `video.camera_device` |
| `HUGINN_VIDEO_SCREEN` | Overrides `video.screen_source` |
| `HUGINN_VIDEO_WIDTH` | Overrides `video.width` |
| `HUGINN_VIDEO_HEIGHT` | Overrides `video.height` |
| `HUGINN_VIDEO_FPS` | Overrides `video.fps` |
| `HUGINN_VIDEO_CAMERA_BITRATE` | Overrides `video.camera_bitrate_bps` |
| `HUGINN_VIDEO_SCREEN_BITRATE` | Overrides `video.screen_bitrate_bps` |
| `HUGINN_VIDEO_START_CAMERA` | Overrides `video.start_camera` |
| `HUGINN_VIDEO_START_SCREEN` | Overrides `video.start_screen` |
| `HUGINN_NOTIFICATIONS_DESKTOP` | Overrides `notifications.desktop` |

Logs go to stderr. The crash log records the panic location, panic message,
client version, and a timestamp; it does not dump the environment or
configuration.

## Repository layout

```text
crates/app       binary entry point, lifecycle, configuration, window creation
crates/ui        GPUI views, theme, and presentational components
crates/api       REST client, protocol types, typed errors
crates/gateway   WebSocket lifecycle, heartbeat, resume, dispatch
crates/identity  keypair, recovery phrase, keychain, request signing
crates/store     SQLite cache, migrations, outbox, read states
crates/rtc       WebRTC peer connection and signaling
crates/audio     capture/playback, Opus, audio processing
crates/media     camera and screen capture
crates/gif       client-side GIF provider abstraction
spec/            vendored huginn-protocol snapshot, generated by make sync-spec
```

## Documentation

- [`CLIENT_GUIDE.md`](CLIENT_GUIDE.md) — implementation guide for third-party
  clients.
- [`docs/PLAN.md`](docs/PLAN.md) — stable plan and chunk index.
- [`docs/architecture.md`](docs/architecture.md) — crate boundaries and runtime
  model.
- [`docs/security.md`](docs/security.md) — security requirements.
- [`docs/release.md`](docs/release.md) — packaging, verification, signing
  status, and rollback.
- [`SECURITY.md`](SECURITY.md) — vulnerability reporting and scope.
- [`CHANGELOG.md`](CHANGELOG.md) — user-visible changes.
- [`docs/PROGRESS.md`](docs/PROGRESS.md) — session hand-off.

## License

AGPL-3.0-or-later. See [`LICENSE`](LICENSE). Every source file carries the
project notice defined in [`AGENTS.md`](AGENTS.md).
