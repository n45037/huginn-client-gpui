# PROGRESS.md — Huginn Client

> **Archived 2026-12-10.** This Rust/GPUI client is retired and superseded by
> the C++/Qt client in [`huginn-client`](https://github.com/n45037/huginn-client).
> No further sessions run in this repository. The history below is kept as a
> reference for pitfalls and verified behavior.

Updated: 2026-12-10 by OpenCode (media latency, GIF send, and picker fixes)

## Hand-off

- **Last session:** 2026-12-10 — fixed the GIF picker crash, streamed screen
  capture, decoupled and enlarged the local preview, forwarded PLI/FIR keyframe
  feedback, and fixed GIF sends rejected by the nest's null title/rating rule.
- **Current chunk:** C15 — Interface and nest discovery. **Status: complete.**
- **Next chunk:** none planned. Review the C15 UI against a live nest, then cut
  `v0.1.0` following [`release.md`](release.md).
- **Exact next task:** run a disposable nest RC.2 and a flock, then exercise
  the rail plus → flock search → join/registration → switch path. Specifically
  re-test screen sharing in a **release** build, the GIF picker with remote
  thumbnails, a real GIF send, and a second viewer receiving the stream.
- **Build/test:** `make check` is green locally on macOS arm64; `cargo test
  --workspace` reports 511 passed, 0 failed, 1 ignored. `make docs-check` is
  green with 6 integration tests. `cargo build --release -p huginn-client` is
  green. CI has still not run C05–C15 on Linux/Windows.
- **Smoke tests:** the release binary stayed alive for six seconds with no
  panic. No live screen-share or GIF-picker interaction was performed in this
  session. The non-Tokio HTTP path is covered by a regression test that
  reproduces the GIF crash without entering a Tokio runtime. The capture and
  PLI paths are covered by model/interceptor tests, not a live SFU. GIF sends
  are covered by provider-shape, embed, and create-request tests.
- **Git:** main has C01–C15 history plus the GIF/media fixes. No release tag was
  cut.

### What works

- **Discord-style shell.** Both themes now use a charcoal/blurple palette. The
  nest rail uses round server avatars with a left selection pill, the sidebar
  header has an inline create-channel action, category rows have carets, the
  user panel is a Discord-style bottom bar, the channel header has a member
  toggle, selected channels use the raised row treatment, message avatars are
  32 px, and the composer is one raised box with a bare input, GIF action, and
  send button. A right-aligned hover toolbar carries the reaction, edit, and
  delete actions.
- **Author profiles.** Clicking a message author's avatar or name opens the
  same profile card as the member list and reveals the member column if it was
  hidden.
- **Remote GIF media.** `run_app` installs a reqwest-backed
  `gpui::http_client::HttpClient`, so picker thumbnails, the selected-GIF chip,
  and animated message embeds load directly from provider CDNs. The client does
  not persist provider media.
- **Large stream previews.** Clicking any video tile (local camera/screen or a
  remote track) opens a large focused view with the stream name; clicking again,
  Restore grid, or Escape returns to the tile grid. Focus clears automatically
  when the source or track ends.
- **Streaming screen capture.** macOS uses xcap's ScreenCaptureKit recorder and
  Windows uses Windows Graphics Capture; Linux and recorder failures fall back to
  monitor polling. The streaming path asks for logical-size frames, so a Retina
  display is downscaled by the compositor instead of capturing every native
  pixel. The capture thread logs per-second FPS and capture/scale/encode/preview
  timings at debug level.
- **Live self-view before encode.** The local preview is the unencoded
  letterboxed frame, emitted at most every 33ms before VP8 encoding. It is the
  full configured frame size (1280×720 by default), so the focused preview
  matches the Retina physical size instead of a 480×270 upscale.
- **PLI/FIR keyframe recovery.** A custom interceptor marks inbound keyframe
  feedback as application-visible; each local video track forwards it to its
  capture thread, which forces the next encoded frame to be a keyframe.
- **GIF picker HTTP safety.** The GPUI HTTP adapter now runs reqwest on the app's
  Tokio runtime, so opening the picker cannot hit "no reactor running" on GPUI's
  asset executor. A regression test drives `send` from a non-Tokio executor.
- **GIF sends.** Klipy does not report a rating and may omit a title, so
  `ChatEmbed::gif` fills the nest-required `GIF` / `unrated` values instead of
  sending null. Outgoing create/update requests validate the complete GIF shape
  before enqueueing. Incoming messages stay lenient for older nests.
- **Permanent send failures.** Only transport, `408`/`425`/`429`, and `5xx`
  failures stay in the outbox. Other 4xx and decode/redirect failures remove the
  entry and mark the optimistic row with a "Not sent — …" reason instead of
  retrying forever.
- **Add-nest screen.** The previously disabled rail plus opens an in-shell
  screen with URL + invite join, a working flock search (sort, per-flock health,
  partial failures), inline flock add/remove, and result cards with Join
  buttons. It is rendered by `ShellView` and emits `ShellIntent` values only.
- **Remembered nests and switching.** The app persists an origin + display-name
  `KnownNest` list (`nests.known`) and renders it in the rail. Selecting another
  rail item re-runs challenge/verify with the portable identity, stores the new
  session, stops the old gateway generation, and opens a fresh shell. A new
  identity reaches the username step in the shell and finishes registration.
- **RC.2 adoption.** `make sync-spec` vendors the complete
  `1.0.0-rc.2` snapshot. The sync script now writes `SPEC_SOURCE` with the
  source tag, commit, and manifest SHA-256
  `f58f136f7768613de5a270ee012cf51714d40c39804e05d4781bc9271a571f20`.
  CI has a separate `protocol contract` job pinned to
  `spec-v1.0.0-rc.2`.
- **Room/channel API.** `huginn-api` has typed `RoomCreateRequest`,
  `RoomUpdateRequest`, `ChannelCreateRequest`, and `ChannelUpdateRequest`
  values with validation. `NestClient` exposes authenticated create, update,
  and delete methods for rooms and channels, plus `send_typing`. Wiremock tests
  cover all routes and bearer headers.
- **Server settings tab.** The settings pane now has a Server tab that lists
  the selected nest's rooms and channels, creates rooms, creates text or voice
  channels, renames rooms/channels from the input fields, and deletes rooms or
  channels. All work is emitted as `ShellIntent` values and executed by the
  Tokio chat worker; the GPUI thread never performs I/O.
- **Structure events.** The chat worker applies `room.create`, `room.update`,
  `room.delete`, `channel.create`, `channel.update`, and `channel.delete` by
  reloading rooms/channels and emitting `ChatUpdate::Structure`. The shell
  updates the sidebar and keeps the active timeline unless that channel
  disappeared.
- **Typing sends.** Composer edits call `TextInput::on_change`, which emits
  `ShellIntent::SendTyping`; the worker throttles to one request per three
  seconds per channel and ignores delivery failures. Incoming `typing.start`
  display is unchanged.
- **Docs.** `CLIENT_GUIDE.md` documents RC.2, room/channel CRUD, and the typing
  trigger. README, architecture, PLAN, and CHANGELOG are updated.

### What is broken or stubbed

- **No live add-nest/switch run.** The plus screen, flock search, custom URL
  join, registration step, and nest switching were not exercised against a
  running nest/flock. They are covered by widget and service tests only.
- **One active gateway.** Only the selected nest holds a gateway and chat
  worker. Switching tears the old one down and reconnects; inactive rails do not
  receive live events or unread counts yet.
- **Known nests cannot be forgotten.** There is no rail context menu or forget
  action yet. A failed switch leaves the add-nest screen open with the server
  error.
- **No live end-to-end run.** The Server tab, typing, and structure refresh were
  not exercised against a running nest RC.2 or a real gateway in this session.
- **No live screen/GIF run.** ScreenCaptureKit streaming, the GIF picker, and
  PLI-driven keyframe recovery are covered by codec/interceptor and non-Tokio
  HTTP tests only. Re-test them in a release build on macOS and with a second
  viewer before tagging `v0.1.0`.
- **Linux screen capture still polls.** The streaming recorder is enabled for
  macOS and Windows; Linux falls back to `Monitor::capture_image` until the
  PipeWire recorder is exercised in CI.
- **Chat REST 401 refresh remains.** Chat REST calls still do not transparently
  refresh an expired access token; the gateway refresh path is separate.
- **Room/channel UI is partial.** The Server tab does not expose position
  reordering, channel topics, NSFW, or slowmode. Those fields are supported by
  the API and documented, but not editable in the UI yet.
- **No permission pre-resolution.** The Server tab is shown to every signed-in
  member; unauthorized edits fail with the nest's `403`/`404`. The UI does not
  compute effective `MANAGE_CHANNELS` locally.
- **Resume state is process-local.** Gateway resume tokens still do not survive
  an app restart.
- **No release tag or signing.** Artifacts remain unsigned and updates manual.
- Existing C11–C13 gaps remain: no AEC/NS/AGC, no simulcast publishing, no
  Windows/Linux native unread badge, read-only account settings, and no GPUI
  accessibility tree.

### Traps and environment quirks

- **`Application::new()` installs a null HTTP client.** Remote `img()` sources
  fail in the asset cache unless `run_app` calls `.with_http_client(...)`. Keep
  the reqwest adapter wired when changing startup; local file images are
  unaffected.
- **GIF media is fetched by GPUI, not `huginn-ui`.** The UI only passes validated
  HTTPS URLs to `img()`. The app installs the HTTP client at startup; do not add
  a second download path or persist provider bytes.
- **Run video in a release build.** The dev profile leaves `vp8-encoder` and
  `vp8-decoder` unoptimized, and the encoder self-decodes every frame under
  `debug_assertions`. `make dev` is fine for UI work; `cargo run --release -p
  huginn-client` is the supported way to judge capture latency.
- **ScreenCaptureKit logical frames.** `OutputSize::Logical` returns monitor
  points (for example 1512×982 on a 3024×1964 display). The letterbox step still
  scales to the configured 1280×720; do not assume the recorder returns exactly
  the configured size. `excludes_own_windows(true)` keeps the client window out
  of its own share, avoiding a preview mirror.
- **The recorder channel is rendezvous (`sync_channel(0)`).** Read frames
  continuously on the capture thread; do not add an unbounded queue or the
  ScreenCaptureKit callback will block on stale frames.
- **`nests.known` stores public metadata only.** It is a JSON array of origin +
  display name. Never add tokens or session records to it; sessions stay in the
  secret vault.
- **Known nests are cached in memory.** `AppServices::install_known_nests` runs
  at startup so `known_nests()` is safe on the GPUI thread. Do not turn it back
  into a SQLite read from the foreground.
- **The rail prefers `known_nests`; tests may use `ShellState::nests`.** When the
  known list is empty the rail falls back to the state's nests, which keeps the
  keyboard-navigation fixtures working.
- **Switching stops the old gateway by generation.** `gateway::start` calls
  `begin_gateway_start`, which stops the stored `GatewayHandle`; the old event
  loop checks `is_gateway_current` before applying events. Keep that guard.
- **Join/registration helpers are shared with onboarding.** `connect_nest`,
  `register`, `search_flocks`, `add_flock`, `ConnectOutcome`, and the search
  outcome types are `pub(crate)` so the shell can reuse them. Do not duplicate
  the challenge/verify flow.
- **`SPEC_SOURCE` is generated by `scripts/sync-spec.sh`.** Do not hand-edit
  it; rerun `make sync-spec` after a new protocol tag.
- **The protocol contract CI job is pinned to an exact tag.** Update the
  workflow ref together with the snapshot.
- **`ChatUpdate::Structure` is not `Channels`.** `Channels` opens the first
  text channel and is for initial load; `Structure` preserves the active
  timeline and only falls back when the active channel disappeared.
- **Room/channel mutations require MANAGE_CHANNELS.** The client does not
  pre-resolve it; show the server error.
- **Typing is throttled in the worker, not the view.** Keep the three-second
  guard; the server also rate-limits and returns `429`.
- **`TextInput::on_change` runs only for user edits**, not `set_value` or
  `clear`; programmatic clears do not emit typing.
- **Server tab inputs are shared.** Room rename/create both read the room-name
  input; channel rename/create both read the channel-name input. Clear them
  after emitting to avoid accidental repeats.
- **`make check` is the gate.** Visual-only edits still need fmt, clippy, tests,
  and build.
- **`spec/` is untouched by C14 except through `make sync-spec`.** Never hand-
  edit the vendored snapshot.
- **`docs-check` validates links, anchors, sections, and versions.** New guide
  links must resolve.
- **No live provider or OS-keychain request was made.** The ignored keychain
  test remains manual.

### Commands

```bash
make dev
make test
make lint
make check
make docs-check
make package
make sync-spec

cargo test -p huginn-api room_channel_crud
cargo test -p huginn-ui server_settings_create_and_delete_emit_intents
cargo test -p huginn-ui known_nests
cargo test -p huginn-ui nest_flow
cargo test -p huginn-client known_nests_persist
cargo test -p huginn-client --test docs
```

### Open questions and gaps

- Review C15 against a disposable nest RC.2 and flock before tagging `v0.1.0`.
- Should the rail allow forgetting a nest, or renaming a saved display name?
- Should inactive rail entries show unread counts when only one gateway is
  connected? That likely needs a notification/badge strategy, not another
  socket.
- Should switching preserve the old nest's draft and last channel selection per
  nest instead of the shared cache defaults?
- Should the Server tab hide when the member lacks `MANAGE_CHANNELS`, or show
  the server's 403? A local permission resolver would improve the UX.
- Should reordering, topics, NSFW, and slowmode become editable in the Server
  tab?
- Should chat REST retry once after a token refresh? The gateway already
  refreshes before connecting, but long sessions can outlive the access token.
- Should resume state persist across restarts?
- **Protocol gap: GIF metadata nullability.** `spec/schemas/nest/embed.yaml`
  permits `title` and `rating` to be null, while `spec/docs/messages.md` and
  the nest require non-null values for `type: "gif"`. The client sends the
  `GIF` / `unrated` fallbacks so current nests work. The protocol repo should
  choose one rule: require non-null strings in the schema/docs, or relax the
  nest to accept null.
- Rejected optimistic rows show "Not sent — …" but have no retry or edit action;
  the user must retype or reselect the GIF. A retry affordance is a follow-up.
- `ApiError::Status` keeps the code and request ID but drops the safe
  `field`/`reason` details from the nest error envelope, so rejected rows show
  a generic message. Surfacing that detail is a follow-up.
- CI still needs C05–C15 on Linux and Windows.
- `member.remove` remains defined but unproduced by the nest; the client handles
  it if a future removal flow emits it.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C15 commits; no release tag |
| Protocol snapshot | `1.0.0-rc.2`, `SPEC_SOURCE` recorded |
| Cargo workspace | complete, 10 crates plus `vendor/xattr` |
| App window | 1180×760 default, 720×520 minimum; onboarding → shell |
| Identity / recovery / keychain | implemented and tested |
| Discovery / flocks / invites | implemented in onboarding and the shell add-nest screen |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; Discord-style rail, channels, add-nest screen |
| Remembered nests | origin + name persisted; switch re-authenticates and restarts the gateway |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | schema v2 plus local settings JSON |
| Chat UI | virtualized timeline, composer, right-aligned reaction/edit/delete toolbar, clickable author profiles, unread divider |
| Room/channel management | Server settings tab: create, rename, delete rooms and channels |
| Room/channel events | `room.*`/`channel.*` refresh the sidebar, preserving the active timeline |
| Typing | incoming display plus throttled `POST /channels/{id}/typing` |
| Members / presence | grouped list, role colors, profile card, presence dots |
| Attachments | uploads with progress/cancel, previews, lightbox, file cards |
| Reactions | pills, quick picker, REST toggles, gateway events |
| Links | https-only external open |
| GIFs | Klipy default, Giphy fallback, picker, direct CDN image loading, animated embeds, autoplay setting, protocol-complete sends with title/rating fallbacks |
| Voice / video | REST lifecycle, `VOICE_SIGNAL`, cpal+Opus, VP8 camera/screen, streaming screen capture, full-size live preview, PLI keyframe recovery, click-to-focus large stream preview |
| Settings | persisted pane; Account, Audio, Video, Server, Appearance, Notifications, GIF, Shortcuts, About |
| Notifications | native desktop queue + policy, unread title, macOS dock badge |
| Accessibility | keyboard actions and labels; no GPUI accessibility tree |
| Packaging | macOS `.app` zip, Linux tar.gz, Windows zip; unsigned |
| CI | local green; protocol contract job added; Linux/Windows C05–C14 pending |
| Next work | live review, then `v0.1.0` |

## Session log

### 2026-12-10 — GIF sends and permanent failures
- Diagnosed every Klipy GIF as a nest `400 invalid_request`: Klipy never
  reports a rating, so `ChatEmbed::gif` serialized `"rating": null`, and the
  nest requires non-null `title` and `rating` for `type: "gif"`.
- `ChatEmbed::gif` now fills `GIF` / `unrated` when the provider omits those
  fields, and outgoing create/update validation mirrors the nest's GIF shape.
  Incoming message validation stays lenient for older nests.
- Split outbox failures: transport, `408`/`425`/`429`, and `5xx` retry;
  other 4xx/decode/redirect errors remove the entry and mark the optimistic row
  `Rejected` with a safe "Not sent — …" reason instead of "Failed — retrying"
  forever.
- Added provider-shape, embed, create/update validation, retry-classification,
  and rejected-row tests. `make check` is green with 511 tests.
- Recorded the protocol nullability gap for `huginn-protocol`.

### 2026-12-10 — video latency and GIF picker crash
- Diagnosed the self-view latency: it was emitted only every third capture
  iteration *after* a serial full-Retina `capture_image`, downscale, I420
  conversion, and VP8 encode. Release removed the debug penalty but left the
  per-frame capture cost.
- Switched macOS/Windows screen capture to xcap's streaming recorder
  (ScreenCaptureKit / Windows Graphics Capture) with `OutputSize::Logical` and
  a polling fallback.
- Moved the local preview before encoding, made it time-throttled at 33ms, and
  removed the 480×270 downscale; it now uses the letterboxed frame directly.
- Added per-second debug throughput counters in the capture thread.
- Fixed the GIF picker crash: GPUI polls `HttpClient::send` on its own executor,
  which has no Tokio reactor. `ReqwestHttpClient` now spawns the exchange on the
  app runtime and awaits a oneshot. Added a regression test that polls from a
  non-Tokio thread.
- Added a PLI/FIR interceptor and per-track listener; the capture thread forces
  a keyframe on request.
- `make check`, `make docs-check`, and the release build are green; 504 tests
  pass. No live screen share, GIF picker, or second peer was exercised.

### 2026-12-09 — large stream previews
- Added `VideoFocus` to the pure video model: local preview or one remote track.
- Clicking any video tile opens a large focused view; clicking it again,
  Restore grid, or Escape returns to the grid. Focus clears when a track or the
  local preview ends.
- Added model and widget coverage for local and remote focus.
- `cargo test -p huginn-ui` is green with 167 tests.

### 2026-12-09 — GIF asset loading fix
- Reproduced the live `gpui::asset_cache` failures: `Application::new()` installs
  a null HTTP client, so every remote `img()` source failed even though the URL
  was publicly reachable.
- Added `http_client::ReqwestHttpClient` implementing GPUI's `HttpClient` over
  the existing reqwest/rustls stack, with 30 s/10 s timeouts, a 32 MiB image cap,
  HTTPS-only remote media (loopback HTTP in debug), and wiremock tests.
- Wired the client through `Application::with_http_client` at startup, fixing
  picker thumbnails, the selected-GIF chip, and animated message embeds. No
  provider media is persisted or re-hosted.
- Updated the client guide, ADR 0003, and changelog.

### 2026-12-09 — C15 message hover toolbar and author profiles
- Moved the reaction add button, edit action, and delete action into a
  right-aligned hover toolbar on each sent message. Reaction pills and the
  quick emoji picker stay under the message.
- Clicking a message author's avatar or name opens their member profile card
  and reopens the member column when it was hidden.
- Added widget coverage for the author profile path and model coverage for
  `ShellState::show_members`.
- `cargo test -p huginn-ui` is green with 166 tests; the workspace reports 497
  passed. `make check` and `make docs-check` were rerun at hand-off.

### 2026-12-09 — C15 interface and nest discovery
- Moved both themes to a charcoal/blurple Discord-like palette.
- Reshaped the nest rail, sidebar header, user panel, channel header, selected
  channel row, message avatars, and composer.
- Added the in-shell add-nest screen: URL + invite join, flock search and sort,
  per-flock health, inline flock add/remove, result cards, and a registration
  step.
- Added `KnownNest` persistence (`nests.known`, origin + name only), rail
  rendering, identity re-authentication on switch, and gateway generation
  hand-off so the old connection stops.
- Added `ShellIntent` values for switch/join/register/search/add-flock/
  remove-flock and shared the onboarding auth/search helpers with the shell.
- Added model, widget, and service tests; `cargo test --workspace` is 496
  passed, 0 failed, 1 ignored. `make check` and `make docs-check` are green.
- The debug binary stayed alive for six seconds with no panic. No live
  nest/flock/UI interaction was performed.

### 2026-12-09 — C14 integration feedback
- Vendored protocol `1.0.0-rc.2`; updated `SPEC_SOURCE`, current docs, and the
  CI protocol-contract job.
- Added validated room/channel create/update/delete request types and
  authenticated client methods plus `send_typing`; added wiremock coverage.
- Added the Server settings tab with create, rename, and delete for rooms and
  channels.
- Added throttled composer typing sends and `room.*`/`channel.*` structure
  refresh via `ChatUpdate::Structure`.
- Updated `CLIENT_GUIDE.md`, README, architecture, PLAN, and CHANGELOG.
- Verified `make check` and `make docs-check`.
- No live nest/gateway smoke was performed; no release tag was cut.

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

### 2026-12-09 — C12 Settings and notifications
- Created `plans/12-settings-notifications.md` from the chunk index.
- Added the pure settings model, `SettingsValues` serde/sanitization/redacted
  debug, tab catalog, dirty/saving states, device/account/about data, and
  shortcut catalog.
- Added versioned SQLite settings persistence over config/env defaults, service
  and voice-worker apply, theme switching, GIF provider/autoplay updates, and
  audio/video next-join defaults.
- Added the settings pane with Account, Audio, Video, Appearance,
  Notifications, GIF, Shortcuts, and About; Save/Reset/Close; device choices;
  theme/GIF controls; and read-only build/path info.
- Added native desktop notifications with a non-blocking queue and a testable
  created/non-self/inactive-channel policy, total unread in the window title,
  and a macOS dock badge via safe `objc2` calls.
- Added settings and notification keybinds, Escape close, save/reset/tab
  shortcuts, a shortcut catalog, API-key focus, and the GPUI accessibility
  limitation note.
- Added ADR 0006, guide/architecture/security/README/PLAN updates.
- `make check` green; 476 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. No live desktop notification, dock badge, screen reader, or
  OS permission prompt was exercised; Windows/Linux native badges and account
  sign-out remain gaps; CI result pending.

### 2026-12-09 — C13 Polish and release
- Created `plans/13-polish-release.md` from the chunk index.
- Filled every pending `CLIENT_GUIDE.md` section (quickstart, system/trust
  boundaries, REST, permissions, version negotiation, security, MVP walkthrough,
  local nest/flock testing, implementation map, glossary, and AI usage) and
  removed stale chunk-pending wording.
- Added `crates/app/tests/docs.rs`: relative links, heading anchors, the 21
  guide sections, pending markers, and the root/spec/manifest version match. It
  caught and fixed the §10 TOC anchor and a sibling-checkout link in ADR 0005.
- Added `make docs-check` and an explicit CI documentation step.
- Added release-profile settings, `scripts/package.sh` (macOS `Huginn.app` zip,
  Linux tar.gz), `scripts/package.ps1` (Windows zip), a tag-driven
  `.github/workflows/release.yml`, and `/dist/` to `.gitignore`.
- Added `--version`/`--help` before GPUI, safe unknown-argument errors, and the
  manual-update About text.
- Added `SECURITY.md`, `CHANGELOG.md`, `docs/release.md`, and ADR 0007
  (unsigned artifacts, checksums, manual updates, rollback).
- `make check` green; 488 tests, 1 ignored; docs check 6 tests. Debug process
  smoke stayed alive for six seconds with no panic. Release package built on
  macOS arm64; `plutil` passed, `SHA256SUMS` verified, and the packaged
  `--version` printed `huginn-client 0.1.0` / `huginn-protocol 1.0.0-rc.1`.
  No release tag, signing, notarization, Windows/Linux package run, or C13 CI
  run was performed; CI result pending.

### 2026-12-09 — interface refresh (post-C13)

- Refreshed both themes: layered `background`/`rail`/`surface`/`elevated`/
  `content` colors, indigo-violet accent with `accent_alt` and translucent
  `accent_soft`, and softer danger/success/warning tones. Added a theme test for
  `elevated` and `accent_soft`.
- Rebuilt onboarding around a 600 px branded card: gradient "H" mark, SELF-HOSTED
  chip, descriptive eyebrow, primary/secondary button hierarchy, richer error
  banner, bordered recovery-word tiles, and a version/AGPL footer.
- Polished the shell: nest rail accent bar, sidebar avatar header, rounded user
  card with connection dot, channel-header glyph tile and room badge, raised
  composer, member/profile cards, member count pill, settings tab background and
  accent selection, empty-state ornament, and lightbox shadow.
- Increased chat text to 16 px, fixed long-message wrapping by constraining list
  rows and full-width segments, and made the reaction-add control hover-only
  through `ShellView::hovered_message`.
- Raised the default window to 1180×760 (minimum 720×520).
- `make check` green; 489 tests, 1 ignored. Verified onboarding, dark/light shell,
  and settings screenshots locally with a temporary preview example (removed
  before the commit). No live gateway/voice session was exercised.

