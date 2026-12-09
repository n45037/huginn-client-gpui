# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C05 text chat)

## Hand-off

- **Last session:** 2026-12-09 — completed C05 (SQLite cache and outbox,
  room/channel/message REST types and routes, optimistic sends, edit/delete,
  virtualized chat timeline, unread divider, gateway dispatch persistence with
  ack-after-commit, prune handling, and read states).
- **Current chunk:** C05 — Text chat. Status: **complete**.
- **Next chunk:** C06 — Members, presence, typing. `plans/06-members-presence.md`
  does not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C06 code.
- **Exact next task:** create `plans/06-members-presence.md`, then C06 task 1.
  Do not start C06 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  268 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. C05 CI has not reported yet at hand-off time; run it before assuming
  Linux/Windows are green. The new pieces are bundled SQLite (`rusqlite`) and
  the app cache/chat worker.
- **Git:** main has the C01–C04 history plus these C05 commits:
  - `feat(store): add SQLite cache, outbox, drafts, and read states`
  - `feat(api): add rooms, channels, and message REST types`
  - `feat(ui): add chat timeline, composer, and message actions`
  - `feat: hydrate chat, persist dispatches, and retry the outbox`
  - `docs: complete C05 text chat hand-off`

### What works

- `huginn-store`:
  - Bundled SQLite with `user_version` migrations, WAL, foreign keys, and a
    busy timeout.
  - Tables for nests, rooms, channels, messages, read states, outbox, drafts,
    and settings.
  - Canonical message JSON plus indexed channel/author/time columns.
  - Ordered upsert/recent reads, prune boundaries (missing boundary reported),
    null-boundary clear, read states, drafts, settings.
  - Outbox enqueue/due/attempt/remove with persisted attempt counts.
- `huginn-api` chat:
  - `Room`, `Channel`, `Message`, `MessageEmbed`, `Attachment`,
    `ReactionSummary`, `PageInfo`, list responses, create/update requests, and
    `MessageQuery`.
  - Full validation for IDs, content length, nonce printable-ASCII rules,
    embed HTTPS URLs, attachment metadata, event cursors, and page envelopes.
  - Authenticated cursor loops for rooms/channels, message page listing with one
    selector, create with nonce, edit, and delete.
  - Wiremock tests for cursor pages, bearer auth, create replay conflict,
    malformed messages, and edit/delete routes.
- `huginn-ui` chat:
  - `ChatState` with five-minute/author grouping, clock formatting, pending and
    failed rows, style of own-message actions, unread divider, prune, optimistic
    edit, and history reload that preserves optimistic rows.
  - `ShellView` now renders a virtualized bottom-aligned message list, a
    single-line composer (Enter sends), load-older button, edit/delete actions,
    and loading/error/empty states.
  - Shell nest/room/channel entries now carry protocol IDs; channel selection
    emits `ShellIntent::ChannelSelected`.
  - `TextInput` supports an Enter-submit callback and a GPUI test for it.
- App chat worker:
  - Hydrates rooms/channels from REST into SQLite, then the selected channel.
  - Sends cached history first, then the newest REST page, preserving offline
    readability.
  - Generates optimistic rows in the view; the worker persists the outbox and
    sends with the same nonce.
  - Confirms/fails optimistic rows, retries due outbox entries on a 2-second
    tick while online, and reloads from cache after edit/delete failures.
  - Applies `message.create/update/delete` and `messages.pruned` to SQLite and
    acknowledges the gateway sequence only after the cache write.
  - Clears/refetches on a missing prune boundary, applies read states, and
    refetches channels/history after `READY.resumed == false`.
  - GPUI receives `ChatUpdate` values on a channel and applies them through a
    weak `ShellView`.
- App startup:
  - `AppServices` now opens `<data_dir>/cache.sqlite` at startup and exposes it
    to the chat worker.
  - The gateway intent handler maps shell chat intents to worker commands.
  - Tests cover intent mapping, chat update application, nest ordering, cache
    round-trips, retry scheduling, and event payload decoding.

### What is broken or stubbed

- No channel/room gateway events are applied yet: `channel.create/update/delete`
  and `room.*` still advance the sequence but leave the sidebar stale until a
  reconnect/hydrate. C06 or a dedicated sidebar-sync task should handle them.
- No members, presence, typing, roles, or member column data.
- Embeds are parsed and cached but not rendered; attachments, reactions, GIFs,
  replies, mentions, and link handling are later chunks.
- The composer is single-line. Shift+Enter is reserved for a multiline editor
  but does not insert a newline. IME/selection/mouse caret are still missing.
- Drafts have store methods and tests but no UI wiring yet.
- The unread divider is rendered from the persisted read state, but the view
  does not emit `MarkRead` yet; the worker has the command and handler.
- Chat REST calls do not refresh an access token on `401 token_expired`. The
  gateway bootstrap refreshes before connect, but a long-running session can
  fail sends/edits until restart.
- Resume state is still process-local. The outbox survives restart; gateway
  resume tokens do not.
- Message list scroll anchoring is basic: append and initial load scroll to the
  bottom; prepending an older page uses `ListState::splice`. There is no
  "new messages while scrolled up" affordance yet.
- No cache eviction/size bound beyond retention prune; the newest 100 messages
  per channel are loaded for display.
- No live-nest chat smoke test was performed. Coverage is store/API/UI/wiremock
  plus the loopback gateway tests.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **SQLite is bundled and synchronous.** Open it in `AppServices::new`, but
  perform every query through `spawn_blocking` (the chat worker uses a helper).
  Never touch SQLite on the GPUI foreground thread.
- **`huginn-store` deliberately does not depend on `huginn-api`.** It stores
  canonical JSON plus indexed columns; the app converts protocol objects to
  cache records and validates cached JSON again before rendering.
- **`AppServices::new` now creates `cache.sqlite`.** Tests that use a temp data
  dir get a real SQLite file; keep temp dirs per test.
- **Message order is `(created_at, message_id)`.** Do not sort by ULID or decode
  IDs. The prune boundary uses the cached boundary's `(created_at, id)`.
- **A missing prune boundary is not an error to swallow.** The worker clears the
  channel cache and reloads; the UI must not keep stale older rows.
- **Gateway acknowledgement now belongs to the chat worker.** Message events are
  acked after the SQLite write; unknown events are acked immediately. Do not
  reintroduce an ack in the gateway event loop.
- **Outbox retries must reuse the exact nonce and body.** A new nonce on retry
  can duplicate a message. `next_retry` starts at 1 s, doubles, caps at 60 s.
- **Optimistic rows are keyed by nonce.** `ChatState::confirm` replaces the
  pending row and removes a duplicate authoritative ID if the gateway event
  arrived first.
- **History reload preserves pending/failed rows, but channel switches clear
  them from the view.** The outbox still has them and a later confirmation will
  push them into the active timeline only if the channel matches. The app
  ignores confirmations for other channels.
- **`ChatState` owns presentation timestamps as RFC 3339 strings.** Parse with
  `time`; never assume UTC offsets are absent.
- **`ListState` count must track chat row count.** `ShellView` syncs via
  `splice`/`reset`; forgetting this desynchronizes rendering and scrolling.
- **Composer Enter is handled inside `TextInput`.** Shift+Enter is intentionally
  not submitted; a multiline editor is future work.
- **`debug_bounds` is an accumulating map in GPUI 0.2.2.** Do not assert a
  selector disappeared after appearing; use visible widths or a fresh window.
- **GPUI test support needs the `test-support` dev-dependency** in `huginn-ui`
  and `huginn-client`.
- **Gateway v1 has no `RESUME`/`RESUMED` opcode.** Resume is
  `IDENTIFY.d.resume_token`; `READY.resumed == false` triggers refetch.
- **`api.base_url` already includes `/api/v1`.**
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor.
- **`SharedString::as_deref()` is not `&str`.** Use `.as_str()`.
- **`SecretStoreSlot` must be installed before any vault call.**
- **Encrypted vault defaults:** Argon2id 64 MiB, t=3, p=1. Minimum passphrase
  length 8.
- **GPUI is pinned to `=0.2.2`; the Metal Toolchain is missing locally.**
  Keep `runtime_shaders`.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
- macOS terminal runs report future-incompat warnings from `block` and
  `proc-macro-error2`; they do not fail the build.

### Commands

```bash
make dev
make test
make lint
make check
make sync-spec
HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
cargo test -p huginn-store
cargo test -p huginn-api
cargo test -p huginn-gateway
cargo test -p huginn-ui
cargo test -p huginn-client
cargo test -p huginn-client chat::
cargo test -p huginn-ui chat::
```

### Open questions and gaps

- Where should channel/room gateway events be applied? C06 is members/presence,
  but the sidebar sync has no owner yet. Consider a small channel-sync task in
  C06 or C12.
- Should chat REST calls refresh the access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth? A long session currently degrades
  send/edit until restart.
- Should the unread divider be cleared automatically when the channel is open
  and visible? The worker persists the newest read point, but no `MarkRead`
  intent is emitted yet.
- Where should cross-restart gateway resume state live: the `nests` table, a
  dedicated `gateway_sessions` table, or keychain-adjacent storage? Resume
  tokens are bearer credentials for replaying private events.
- Should older-page loading preserve an explicit scroll anchor when a user is
  reading history? `ListState::splice` preserves the list offset, but the app
  has no "jump to present" affordance.
- CI has not yet run the bundled SQLite/chat worker on Linux and Windows; check
  the first C05 run before assuming green.
- No unresolved protocol gaps. The implementation follows the pinned chat and
  retention contracts; no opcodes, fields, or events were invented.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C05 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → shell → gateway → chat hydration |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Discovery / version negotiation | implemented and tested |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; channel IDs and live room/channel lists |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | rooms, channels, messages, read states, outbox, drafts, settings |
| Chat UI | virtualized timeline, grouping, composer, edit/delete, unread divider |
| Outbox / optimistic sends | implemented; retries while gateway is online |
| Gateway chat application | message create/update/delete and prune, ack after cache |
| Members / presence / typing | not started |
| Attachments / reactions / GIFs | not started |
| Voice / video | not started |
| CI | C05 run pending |
| Next chunk | C06 — members, presence, typing |

## Session log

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
- `make check` green; 268 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.
