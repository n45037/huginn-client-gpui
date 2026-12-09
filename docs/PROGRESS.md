# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C08 attachments and reactions; composer send fix)

## Hand-off

- **Last session:** 2026-12-09 — completed C08 (attachment upload/download,
  reaction add/remove and events, composer upload state with progress/cancel,
  drag-and-drop and paste-image actions, private image previews, file cards,
  lightbox, reaction pills with a quick picker, gateway reaction application,
  and https-only external links). Also fixed the composer send crash: pressing
  Enter or Send cleared the `TextInput` from inside its own key handler, which
  aborted the app with a GPUI re-entrant entity update.
- **Current chunk:** C08 — Attachments and reactions. Status: **complete**.
- **Next chunk:** C09 — GIF picker and provider integration.
  `plans/09-gif-picker.md` does not exist yet; create it from the chunk index in
  `docs/PLAN.md` before writing C09 code.
- **Exact next task:** create `plans/09-gif-picker.md`, then C09 task 1.
  Do not start C09 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  349 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. C05–C08 CI have not reported yet at hand-off time; run CI before assuming
  Linux/Windows are green. New cross-platform risk: `reqwest` multipart (enabled
  on the workspace dependency) and GPUI clipboard/drag-drop APIs.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; no panic in the log.
- **Git:** main has the C01–C07 history plus these C08 commits:
  - `feat(api): add attachment upload/download and reaction routes`
  - `feat(ui): model attachments, uploads, reactions, and links`
  - `feat: add attachment uploads, previews, reactions, and link handling`
  - `docs: complete C08 attachments and reactions hand-off`

### What works

- `huginn-api` attachments and reactions:
  - `ReactionEvent` with add/remove count validation; export from the crate root.
  - Multipart upload with filename/content-type validation, bearer auth, and the
    protocol size ceiling.
  - Authenticated download with a caller byte limit, response media type, and
    same-origin enforcement for absolute/path URLs.
  - Idempotent reaction add/remove with exact percent-encoded emoji paths.
  - Wiremock tests for multipart/auth, download limits/origin rejection,
    PUT/DELETE methods, encoded emoji, and reaction-event validation.
- `huginn-ui` chat model:
  - `ChatMessage` now carries `ChatAttachment` rows and `ChatReaction`
    summaries; `ChatState` owns composer uploads (progress/state/error/ID),
    sendable attachment IDs, reaction toggle/set, emoji-picker target, lightbox
    state, and downloaded preview paths.
  - `split_links` extracts only `https://` links, trims trailing punctuation,
    and preserves surrounding text; `format_bytes` formats file sizes.
- Chat UI:
  - Image previews via `img`, a full-window lightbox, and non-image file cards
    with media type, size, and Save.
  - Reaction pills show counts and own state; every confirmed message has a `+`
    quick picker (eight common emoji); clicking toggles add/remove.
  - Composer upload chips show progress, size, failure text, remove/cancel, and
    block sending until every attachment finishes.
  - Drag-and-drop uploads and Cmd/Ctrl+Shift+V paste-image are wired to the app.
  - Safe HTTPS links render as clickable message segments.
- App orchestration:
  - Reads files off the foreground thread after checking the discovered
    `attachment_mb` limit; pasted bytes are bounded too.
  - Upload tasks emit started/progress/complete/failed updates and can be
    aborted; finished handles are reaped.
  - Message create/outbox payloads carry `attachment_ids`.
  - Image attachments download with bearer auth into owner-only preview files;
    Save writes to `<data_dir>/downloads` with a sanitized filename.
  - `reaction.add`/`reaction.remove` update cached messages by exact count and
    own-user state before the sequence is acknowledged; failed REST toggles
    reload from cache.
  - Only validated HTTPS URLs without credentials are opened through the OS
    handler.
- Retained from C05–C07: cache/outbox, chat, members/presence/typing, unread,
  and multi-flock discovery/invite flows.

### What is broken or stubbed

- No file picker. Files arrive by drag-and-drop or clipboard image paste; a
  native picker/attachment button is later polish.
- Preview downloads are attempted once per attachment per process. A failed
  preview is not retried until a new message event/page load or app restart.
- Preview media files are not evicted with message/channel deletion; cleanup is
  later work.
- Non-image attachments have no open-after-save action; Save writes the file and
  shows the path in a note.
- Reaction add/remove is not queued offline; a failure reloads the cached state.
- Channel/room gateway events still are not applied; the sidebar refreshes only
  on a full resync.
- GIFs, replies, mentions, and embed rendering are later chunks.
- The composer is single-line; drafts have store methods but no UI wiring.
- Chat REST calls do not refresh an access token on `401 token_expired`.
- Resume state is still process-local; gateway resume tokens do not survive
  restart.
- No live-nest attachment/reaction smoke test was performed. Coverage is
  wiremock/unit tests plus the loopback gateway tests.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **Never send a bearer token to a foreign attachment origin.** Resolve
  attachment paths against the connected nest and reject absolute URLs whose
  origin differs. Keep redirects disabled.
- **Uploads are memory-bounded.** Check `limits.attachment_mb` before reading
  the file; pasted bytes are also checked. Do not add a path that skips
  `ensure_upload_size`.
- **Attachments are immutable after send.** Only `attachment_ids` go into a
  create request; edits cannot change them.
- **Reaction counts are authoritative.** Set `count` from the event, not
  increment/decrement. `remove.count` may be 0; drop the summary. `me` only
  changes for the authenticated user's own events.
- **Do not normalize emoji.** The path segment is exact UTF-8; percent-encode it
  in the URL. `👍` and `👍️` are different keys.
- **Only HTTPS leaves the client.** Reject credentials, `http`, `file`, `data`,
  and custom schemes before spawning the OS handler.
- **Private media files are owner-only.** Use `write_private_file` or an
  equivalent 0600 path; never cache provider media or log bytes/tokens.
- **SQLite is bundled and synchronous.** Perform cache/settings writes on
  blocking Tokio tasks, never on the GPUI foreground thread.
- **Schema v2 is additive.** `migrate` runs each version step in order.
- **Message order is `(created_at, message_id)`.** Never sort by ULID.
- **Gateway acknowledgement belongs to the chat worker.** Durable and stateful
  events are acked after cache/UI application; unknown events are acked
  immediately.
- **Presence has no timestamp or version field.** Apply in gateway order, last
  event wins; clear only on fresh `READY`.
- **Typing expiry is a wall-clock check.** Drop already-expired events and reap
  on the one-second ticker.
- **Member events are full replacements.** Upsert by user ID.
- **`debug_bounds` is an accumulating map in GPUI 0.2.2.** Do not assert a
  selector disappeared after appearing; assert the state or use a fresh window.
- **GPUI test support needs the `test-support` dev-dependency.**
- **Gateway v1 has no `RESUME`/`RESUMED` opcode.** Resume is
  `IDENTIFY.d.resume_token`; `READY.resumed == false` triggers refetch/reset.
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor.
- **`SecretStoreSlot` must be installed before any vault call.**
- **GPUI is pinned to `=0.2.2`.** Keep `runtime_shaders`.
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
cargo test -p huginn-api attachment::
cargo test -p huginn-client chat::tests::upload
cargo test -p huginn-ui chat::tests::reactions
```

### Open questions and gaps

- Should the client add a native file picker, or is drag-and-drop/paste enough
  for v1? A picker needs a platform dialog dependency.
- Should preview files be evicted by message/channel deletion or a size cap?
  Current previews are one-shot and left on disk.
- Should attachment download auto-open the saved file, or only reveal the path?
- Reaction toggles are not queued offline; is that acceptable for v1?
- Where should channel/room gateway events be applied? The sidebar sync still
  has no owner.
- Should chat REST calls refresh an access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth?
- Where should cross-restart gateway resume state live?
- CI has not yet run multipart/clipboard/drag-drop code on Linux and Windows.
- No unresolved protocol gaps. Attachment upload/download, reaction add/remove,
  reaction events, and link rules follow the pinned contracts; no endpoint,
  field, or event was invented.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C08 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → discovery → shell → chat + members |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Nest discovery / version negotiation | implemented and tested |
| Flock discovery / multi-flock search | implemented; first page per flock |
| Invite-code join | implemented; no invite URL format in v1 |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; channel IDs and live room/channel lists |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | schema v2: rooms, channels, messages, members, roles, read states, unread counts, outbox, drafts, settings |
| Chat UI | virtualized timeline, grouping, composer, edit/delete, unread divider |
| Outbox / optimistic sends | implemented; retries while gateway is online |
| Gateway application | message/room/member/reaction/prune events, presence, typing; ack after application |
| Members / presence / typing | implemented: grouped list, role colors, profile card, typing expiry, unread badges |
| Attachments | uploads with progress/cancel, drop/paste, previews, lightbox, file cards/save |
| Reactions | pills, quick picker, REST toggles, gateway events |
| Links | https-only external open |
| GIFs / voice / video | not started |
| CI | C05–C08 runs pending |
| Next chunk | C09 — GIF picker and provider integration |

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
