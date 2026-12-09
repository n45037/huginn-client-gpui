# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C06 members, presence, typing)

## Hand-off

- **Last session:** 2026-12-09 — completed C06 (member/role REST types and
  cursor routes, cache schema v2, member column with role colors and presence,
  profile card, typing indicator, advisory unread badges, gateway
  member/role/presence/typing application before acknowledgement, and
  full-resync resets).
- **Current chunk:** C06 — Members, presence, typing. Status: **complete**.
- **Next chunk:** C07 — Discovery and invites. `plans/07-discovery-invites.md`
  does not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C07 code.
- **Exact next task:** create `plans/07-discovery-invites.md`, then C07 task 1.
  Do not start C07 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  304 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. C05 and C06 CI have not reported yet at hand-off time; run CI before
  assuming Linux/Windows are green. New cross-platform risk is unchanged:
  bundled SQLite (`rusqlite`) plus the new schema v2 migration.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; no panic in the log.
- **Git:** main has the C01–C05 history plus these C06 commits:
  - `feat(api): add members, roles, presence, and typing types`
  - `feat(store): cache members, roles, and unread counts`
  - `feat(ui): render members, presence, typing, and unread badges`
  - `feat: hydrate members and apply presence, typing, and unread events`
  - `docs: complete C06 members and presence hand-off`

### What works

- `huginn-api` members and roles:
  - `Member`, `Role`, `MemberListResponse`, `RoleListResponse`,
    `MemberRemoveEvent`, `RoleDeleteEvent`, `PresenceUpdateEvent`, and
    `TypingStartEvent`.
  - Validation for user/role IDs, display names and nicknames, timestamps,
    nickname/role bounds, `#RRGGBB` colors, decimal permission strings,
    positions, duplicate roles, and the open presence-status grammar.
  - Authenticated cursor loops for `GET /api/v1/nest/members` and
    `GET /api/v1/nest/roles`.
  - Wiremock tests for member/role pagination, bearer auth, malformed roles,
    unknown presence statuses, and expired typing payloads.
- `huginn-store` schema v2:
  - Versioned migrations from v1 to v2; a v1 database keeps its messages and
    gains the new tables in place.
  - `members` (canonical `Member` JSON plus join time), `roles` (canonical
    `Role` JSON plus position), and `unread_counts` (advisory per-channel
    counts).
  - Member/role replace, upsert, delete, and ordered list methods; unread
    increment, set, list, and reset methods.
- `huginn-ui` members:
  - `MembersState` with members and roles by ID, presence last-write-wins,
    unknown statuses preserved, five-minute typing expiry, online/unknown/
    offline grouping, nickname/display-name resolution, and highest colored
    role selection.
  - `ChannelEntry` carries an advisory unread count; `ShellState` updates it
    by protocol channel ID.
  - The member column renders grouped rows with presence dots, avatars, role
    colors with a contrast fallback, and an owner badge.
  - Clicking a member opens a profile card with join date, presence, roles,
    owner/timeout state, and a close action.
  - The composer shows `X is typing…`, two-name labels, or
    `Several people are typing…` from unexpired entries.
  - Sidebar rows show unread badges; selecting a channel clears the badge.
  Keyboard channel and nest navigation now emits `ChannelSelected` so the
  worker actually opens the newly selected channel.
- App member orchestration:
  - The chat worker hydrates members and roles cache-first, refetches them on a
    fresh `READY` or an empty/invalid cache, and emits `MembersLoaded`.
  - `member.add/update/remove`, `role.create/update/delete`, `presence.update`,
    and `typing.start` are applied to the cache/UI before the sequence is
    acknowledged.
  - Typing entries are reaped on a one-second ticker and stale events are
    dropped at receipt.
  - Unread counts increment only for non-active channels and clear when a
    channel opens, is marked read, or receives a message while active.
  - A full resync (`resumed: false`) clears presence and typing, resets unread
    counts, and reloads members/roles and channels.
- Retained from C05: SQLite cache/outbox, rooms/channels/messages, optimistic
  sends, edits/deletes, virtualized chat, unread divider, prune handling,
  gateway ack-after-persist, and token-refresh-before-connect.

### What is broken or stubbed

- No channel/room gateway events are applied yet: `channel.create/update/delete`
  and `room.*` still advance the sequence but leave the sidebar stale until a
  reconnect/hydrate.
- Role assignment, nicknames, moderation, permissions UI, and member search are
  later work; the client displays role data but does not change it.
- v1 has no client-to-server typing message and no read-state endpoint, so the
  client only displays typing and keeps read state/unread counts locally.
- Attachments, reactions, GIFs, replies, mentions, and link handling are later
  chunks.
- The composer is single-line. Shift+Enter is reserved for a multiline editor
  but does not insert a newline. IME/selection/mouse caret are still missing.
- Drafts have store methods and tests but no UI wiring yet.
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
- No live-nest member/presence/typing smoke test was performed. Coverage is
  store/API/UI/wiremock plus the loopback gateway tests.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **SQLite is bundled and synchronous.** Open it in `AppServices::new`, but
  perform every query through `spawn_blocking` (the chat worker uses a helper).
  Never touch SQLite on the GPUI foreground thread.
- **`huginn-store` deliberately does not depend on `huginn-api`.** It stores
  canonical JSON plus indexed columns; the app converts protocol objects to
  cache records and validates cached JSON again before rendering.
- **Schema v2 is additive.** `migrate` runs each version step in order; do not
  collapse the v1 and v2 blocks or a real v1 database loses its tables.
- **`AppServices::new` creates `cache.sqlite`.** Tests that use a temp data dir
  get a real SQLite file; keep temp dirs per test.
- **Message order is `(created_at, message_id)`.** Do not sort by ULID or decode
  IDs. The prune boundary uses the cached boundary's `(created_at, id)`.
- **A missing prune boundary is not an error to swallow.** The worker clears the
  channel cache and reloads; the UI must not keep stale older rows.
- **Gateway acknowledgement belongs to the chat worker.** Durable and stateful
  events are acked after their cache/UI application; unknown events are acked
  immediately. Do not reintroduce an ack in the gateway event loop.
- **Presence has no timestamp or version field.** Apply events in gateway order
  and let the last event win. Clear presence only on a fresh `READY`; a later
  event always replaces the stored status. Unknown statuses are not errors.
- **Typing expiry is a wall-clock check, not a sequence check.** Drop events
  whose `expires_at` is already past, and reap entries on the one-second ticker.
  A replayed older expiry must not shorten a newer one.
- **Unread counts are advisory.** Increment only for non-active channels and
  reset on full resync; never treat them as protocol state or authorization.
- **Member events are full replacements.** Upsert by user ID; tolerate the
  joining member's own `member.add` after `READY`. `role.delete` removes the ID
  from every cached member.
- **Role colors are presentation data.** Validate `#RRGGBB`, fall back to the
  theme text color when contrast is poor, and never gate actions on color.
- **Outbox retries must reuse the exact nonce and body.** A new nonce on retry
  can duplicate a message. `next_retry` starts at 1 s, doubles, caps at 60 s.
- **Optimistic rows are keyed by nonce.** `ChatState::confirm` replaces the
  pending row and removes a duplicate authoritative ID if the gateway event
  arrived first.
- **`ChatState` owns presentation timestamps as RFC 3339 strings.** Parse with
  `time`; never assume UTC offsets are absent.
- **`ListState` count must track chat row count.** `ShellView` syncs via
  `splice`/`reset`; forgetting this desynchronizes rendering and scrolling.
- **`debug_bounds` is an accumulating map in GPUI 0.2.2.** Do not assert a
  selector disappeared after appearing; assert the state or use a fresh window.
  The C06 profile-card and unread tests rely on this.
- **GPUI test support needs the `test-support` dev-dependency** in `huginn-ui`
  and `huginn-client`.
- **Gateway v1 has no `RESUME`/`RESUMED` opcode.** Resume is
  `IDENTIFY.d.resume_token`; `READY.resumed == false` triggers refetch/reset.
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
cargo test -p huginn-ui members::
cargo test -p huginn-ui views::shell::
```

### Open questions and gaps

- Where should channel/room gateway events be applied? C07 is discovery/invites,
  but the sidebar sync still has no owner. Consider a small sidebar-sync task in
  C07 or C12.
- Should chat REST calls refresh the access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth? A long session currently degrades
  send/edit until restart.
- Should the unread divider be cleared automatically when the channel is open
  and visible? The worker persists the newest read point, but no `MarkRead`
  intent is emitted yet.
- Advisory unread counts are approximate if messages arrive while the process
  is offline; a full resync resets them. A future local read model could
  recompute counts from cached messages per channel instead.
- Where should cross-restart gateway resume state live: the `nests` table, a
  dedicated `gateway_sessions` table, or keychain-adjacent storage? Resume
  tokens are bearer credentials for replaying private events.
- Should older-page loading preserve an explicit scroll anchor when a user is
  reading history? `ListState::splice` preserves the list offset, but the app
  has no "jump to present" affordance.
- CI has not yet run the bundled SQLite/schema-v2/member code on Linux and
  Windows; check the first C05/C06 runs before assuming green.
- No unresolved protocol gaps. The implementation follows the pinned member,
  role, presence, typing, and chat contracts; no fields or events were invented.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C06 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → shell → gateway → chat + member hydration |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Discovery / version negotiation | implemented and tested |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; channel IDs and live room/channel lists |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | schema v2: rooms, channels, messages, members, roles, read states, unread counts, outbox, drafts, settings |
| Chat UI | virtualized timeline, grouping, composer, edit/delete, unread divider |
| Outbox / optimistic sends | implemented; retries while gateway is online |
| Gateway chat application | message events, prune, member/role mutations, presence, typing; ack after application |
| Members / presence / typing | implemented: grouped member list, role colors, profile card, typing expiry, unread badges |
| Attachments / reactions / GIFs | not started |
| Voice / video | not started |
| CI | C05/C06 runs pending |
| Next chunk | C07 — discovery and invites |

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
