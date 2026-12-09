# C05 — Text chat

Status: complete
Goal: load rooms, channels, and message history from a nest, render a virtualized chat timeline, send/edit/delete messages with optimistic updates and an offline outbox, apply message gateway events in order, prune cached history on `messages.pruned`, and persist everything in SQLite.
Prerequisites: C04 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `docs/adr/0002-tokio-gpui-bridge.md`, and the pinned chat contract (`spec/docs/messages.md`, `spec/docs/retention.md`, `spec/docs/events.md` §7/§9, `spec/openapi/nest.v1.yaml` rooms/channels/messages, and the message/channel/room/page schemas).

Normative reminders:

- Messages are ordered oldest to newest by `(created_at, id)`. Do not sort by message ID or decode ULIDs.
- Pagination uses one opaque cursor (`before`, `after`, or `around`) and `page.prev` walks older. Never send two selectors.
- Message creation requires a printable-ASCII `nonce` of 16–128 characters, unique per author. Retries reuse the same nonce. A different body with the same nonce is `409 nonce_conflict`.
- `Message` is the authoritative representation. `message.create`/`message.update` carry the exact REST object; `message.update` is a full replacement. Clients ignore unknown event types and still advance the sequence.
- `messages.pruned` carries `before_message_id`; delete cached messages older than that boundary, or clear the channel when it is null. Never sort by ID.
- Acknowledgements happen only after the event is persisted. C05 moves the gateway ack from C04's delivery point to the cache commit.
- `READY.resumed == false` requires a REST refetch. Do not pretend cached state is current.
- Cache is disposable. The nest is authoritative. Never store GIF media or plaintext tokens.
- Attachments, GIF embeds, reactions, members, and presence are later chunks; message structs must still tolerate their fields.

## Tasks (5 max)

- [x] **Task 1 — SQLite cache and outbox.**
  Add `huginn-store`: bundled SQLite, migrations, WAL/busy-timeout setup, nests/rooms/channels/messages/read_states/outbox/drafts tables, and typed methods for channel replacement, ordered message upsert/recent/pagination/prune, read-state updates, outbox enqueue/due/attempt/remove, and drafts. Store the canonical message JSON plus indexed channel/time fields. Tests cover migrations, cache reload, ordering, prune boundaries (including a missing boundary), outbox backoff state, drafts, and read states.

- [x] **Task 2 — Chat API.**
  Add `huginn-api` room/channel/message/page/embed/attachment/reaction types, validation, and authenticated REST methods for listing rooms and channels (cursor loop), listing messages with one cursor selector, sending with a nonce, editing, and deleting. Tests with `wiremock` cover pagination, bearer auth, cursor queries, create replay/nonce conflict, edit/delete success and errors, and malformed responses.

- [x] **Task 3 — Chat model and UI.**
  Add a pure `ChatState` (message rows, five-minute/author grouping, clock formatting, pending/failed sends, edit state, unread boundary, prune) and a virtualized GPUI message list with a single-line composer (Enter sends), send button, load-older action, failed-send label, edit/delete actions for own messages, and empty/loading/error states. Add protocol IDs to shell nest/room/channel entries and emit `ShellIntent::{ChannelSelected, SendMessage, EditMessage, DeleteMessage, LoadOlder}`. The view remains I/O-free. Tests cover grouping, timestamps, pending replacement, prune, composer nonce/submit rules, and GPUI rendering.

- [x] **Task 4 — App chat orchestration.**
  Add a Tokio chat worker: hydrate rooms/channels and the selected channel at `READY`, load cache first then REST, apply dispatch events and ack only after persistence, handle `resumed: false` with a REST refetch, send/edit/delete with optimistic updates, persist the outbox, retry due entries with backoff, and update read states. Send `ChatUpdate` values to the GPUI shell through a weak entity. Tests cover send failure, edit conflict, cache reload, prune, outbox retry, and status transitions without a live nest.

- [x] **Task 5 — Docs and verification.**
  Fill `CLIENT_GUIDE.md` §8, §9, and the message-event parts of §7/§15; update `docs/PLAN.md`, `docs/architecture.md`, and `docs/PROGRESS.md`. Run `make check`, smoke-test the app process, and record remaining stubs: reactions, attachments, GIFs, members, presence, and typing are later chunks. Stop before C06.

## Acceptance criteria

- A signed-in client hydrates visible rooms/channels and the newest message page, then renders messages oldest-to-newest with grouped authors and timestamps.
- Sending creates an immediate pending row with a valid nonce, persists an outbox entry, and reconciles to the server message. Failures remain retryable and eventually send from the outbox.
- Editing and deleting an own message update the cache and timeline; a failed edit is rolled back or reloaded from the nest.
- Older pages load through `page.prev` without duplicating messages; duplicates from REST or gateway are idempotent.
- Gateway `message.create/update/delete` and `messages.pruned` update the cache, timeline, and read state before the sequence is acknowledged.
- `READY.resumed == false` triggers a REST refetch of channels and the active channel.
- Cached messages survive a store reopen; prune removes only messages older than the boundary; a missing boundary triggers refetch.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no protocol values were invented.

## Verification

- `make check` — green locally on macOS arm64; 270 tests, 1 ignored.
- `cargo test -p huginn-store` — 12 passed.
- `cargo test -p huginn-api` — 71 passed, including chat route tests.
- `cargo test -p huginn-ui` — 88 passed.
- `cargo test -p huginn-client` — 34 passed.
- `cargo test -p huginn-gateway` — 25 unit plus 5 loopback tests.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds in file key-store mode and produced no panic.
- CI — pending at hand-off; bundled SQLite is the main new cross-platform risk.
- `git status` clean after the final task commit.

## Stop rule

Do not start C06. Update `docs/PROGRESS.md` with a complete hand-off and stop.
