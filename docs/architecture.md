# Architecture

Status: C01 foundation. The crate boundaries and runtime rules below are
stable; most behavior is not implemented yet.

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
- Tokio runs network, database, audio, and media work.
- Background results cross back to GPUI entities through channels and are
  applied on the foreground thread.
- No network, database, audio, or media call runs on the foreground thread.
- Long-running operations expose progress and cancellation.
- The UI stays responsive while the gateway reconnects, a message sends, or an
  audio device changes.

The bridge between Tokio and GPUI is not implemented yet. The decision record
for it is planned in the ADR list in `docs/PLAN.md`.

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
- `components` — button, icon button, input chrome, avatar, badge, tooltip.
- `root` — the top-level view placed in the main window.

Components are presentational. They receive data and callbacks from the app
crate and never fetch, persist, or decode protocol payloads.

## Configuration and startup

Startup order in C01:

1. Resolve platform paths, the TOML file, and environment overrides.
2. Validate the theme name.
3. Initialize `tracing` on stderr.
4. Install the panic hook that appends to the crash log.
5. Open the main GPUI window.

The SQLite cache, keychain, nest discovery, token refresh, and gateway connect
join this sequence in later chunks.

## Cross-repo contracts

- Protocol changes start in `huginn-protocol`, then land in nest, flock, and
  client.
- The client must work with the current and previous nest API major version
  where possible.
- Direct nest connection and invite links must work with zero flocks
  configured.
