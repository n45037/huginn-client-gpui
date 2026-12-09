# C06 — Members, presence, typing

Status: complete
Goal: hydrate the nest member and role lists, render a grouped member column with role colors and presence, apply `member.*`/`role.*`/`presence.update`/`typing.start` events, show typing indicators, add a member profile card, and derive per-channel unread badges from local read state.
Prerequisites: C05 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `docs/adr/0002-tokio-gpui-bridge.md`, and the pinned member/presence contract (`spec/docs/events.md` §5, §6, §10, §11; `spec/openapi/nest.v1.yaml` Members and Roles; `spec/schemas/nest/member*.yaml`, `role*.yaml`, `user-summary.yaml`, and the gateway member/presence/typing schemas).

Normative reminders:

- A `Member` is the REST object `{user, nickname, joined_at, roles, timeout_until, is_owner}`. `member.add`/`member.update` carry the full object; `member.update` is a full replacement. `member.remove` carries only `{user_id}`.
- `member.add`, `member.update`, and `member.remove` are nest-scoped. The joining member receives their own `member.add` after `READY`; tolerate it.
- Role assignment is read-only in v1. Never invent role-assignment or moderation calls. Roles are ordered by descending `position`; `color` is a `#RRGGBB` triplet or null; `permissions` is an opaque decimal string the client only preserves.
- `presence.update` carries `{user_id, status}`. Known statuses are `online`, `idle`, `dnd`, and `offline`; unknown values are an unknown presence, not an error. A member with no event is `offline`. The event is authoritative when received; a later event replaces it. The gateway emits online members after `READY`; it does not need to emit every offline member.
- `typing.start` carries `{channel_id, user_id, expires_at}`. It is advisory and not persisted. Ignore an event whose `expires_at` has passed. `READY` does not expose earlier typing, so a full resync clears the indicator.
- v1 defines no client-to-server typing message and no read-state endpoint. The client only displays typing events and keeps read state locally. Do not invent an endpoint or opcode.
- `READY.d` does not include members. Fetch `GET /api/v1/nest/members` and `GET /api/v1/nest/roles` with bearer auth and follow opaque cursors.
- Read state is a disposable local cache. A full resync (`READY.resumed == false`) may clear advisory unread counts; the nest remains authoritative.
- Member and role payloads are untrusted. Validate IDs, lengths, timestamps, and colors before caching or rendering. Never use presence or role color for authorization.
- The member column is already laid out. It stays hidden below the wide breakpoint and by user preference.

## Tasks (5 max)

- [x] **Task 1 — Member and role API.**
  Add `huginn-api` `Member`, `UserSummary` reuse, `Role`, `MemberListResponse`, `RoleListResponse`, and the gateway payload shapes for `member.add`/`member.update`/`member.remove`, `presence.update`, and `typing.start`. Validate IDs, nickname/display-name lengths, timestamps, role colors, positions, and booleans. Add authenticated `list_members` and `list_roles` cursor loops. Tests with `wiremock` cover pagination, bearer auth, malformed members/roles, unknown presence statuses, and expired typing payloads (validation only; expiry is applied by the worker).

- [x] **Task 2 — Cache schema and shell model.**
  Bump `huginn-store` to schema v2 with versioned migrations and add cached `members`, `roles`, and `unread_counts` tables plus replace/upsert/remove/list and unread increment/clear/read methods. Add a pure `huginn-ui::members` model: roles by ID, members by user ID, presence replacement with unknown-status preservation, five-minute typing expiry helpers, nickname/display-name resolution, highest-role color, and online/offline grouping. Add an unread count to `ChannelEntry` and `ShellState::set_channel_unread`. Tests cover migrations from v1, member/role cache round-trips, event ordering, stale presence, unknown presence, typing expiry, role-color precedence, and unread clamping.

- [x] **Task 3 — Member column, profile card, typing, unread badges.**
  Render the member column from the model: online/offline groups, avatar, nickname-or-display-name, role color, presence dot, and owner badge; empty/loading states stay explicit. Clicking a member opens a presentational profile card (joined date, roles with colors, owner/timeout state, close action). Render a typing indicator above the composer (`X is typing…`, two names, or `Several people are typing…`) driven by unexpired entries. Render per-channel unread badges in the sidebar and clear them on selection. Tests cover rendering, grouping, role colors, profile card open/close, typing labels, and unread badge visibility.

- [x] **Task 4 — App member orchestration.**
  Extend the chat worker to hydrate members and roles cache-first at `READY`, refetch on `resumed: false` or an empty cache, cache every member/role mutation, apply `member.add/update/remove`, `role.*`, `presence.update`, and `typing.start` before acknowledging the sequence, emit `MembersLoaded`, `PresenceChanged`, `Typing`, and `Unread` updates, expire typing on a short ticker, increment unread only for non-active channels, clear the selected channel on open/mark-read, and reset advisory presence/typing/unread on a full resync. Tests cover event ordering, stale presence, expired typing, unread increment/clear, and member cache reload without a live nest.

- [x] **Task 5 — Docs and verification.**
  Fill `CLIENT_GUIDE.md` §8, the member/presence/typing parts of §7/§15, and any role-color notes; update `docs/PLAN.md`, `docs/architecture.md`, and `docs/PROGRESS.md`. Run `make check`, smoke-test the app process, and record remaining stubs: attachments, GIFs, invites/discovery UI, and voice are later chunks. Stop before C07.

## Acceptance criteria

- After `READY`, the client lists members and roles from the cache immediately, refetches them through REST, and renders online/offline groups with role colors.
- `member.add`, `member.update`, `member.remove`, `role.create`, `role.update`, and `role.delete` update the cached and rendered state; the member's own `member.add` does not duplicate them.
- `presence.update` replaces the prior status, unknown values render as an unknown presence, and members without an event are offline.
- The typing indicator shows only unexpired events for the selected channel and disappears when `expires_at` passes or after a full resync.
- The member profile card shows nickname/display name, avatar, join date, roles, owner state, and timeout state without inventing fields.
- Channel rows show unread badges derived from local read state; opening or marking a channel read clears its badge, and a full resync resets advisory counts.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no protocol values were invented.

## Verification

- `make check` — green locally on macOS arm64; 303 tests, 1 ignored.
- `cargo test -p huginn-api` — 83 passed, including member/role cursor routes.
- `cargo test -p huginn-store` — 15 passed, including the v1→v2 migration.
- `cargo test -p huginn-ui` — 101 passed, including member grouping, profile
  card, typing, and unread rendering.
- `cargo test -p huginn-client` — 39 passed, including member/role cache
  round-trips, presence ordering, typing expiry, and unread targeting.
- `cargo test -p huginn-gateway` — 25 unit plus 5 loopback tests.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds with a file key store and a temporary data directory; no panic.
- `git status` clean after the final task commit.

## Stop rule

Do not start C07. Update `docs/PROGRESS.md` with a complete hand-off and stop.
