# C08 — Attachments and reactions

Status: complete
Goal: upload and render message attachments with progress, cancellation, image previews, a lightbox, file cards, and safe link handling; add reaction pills, a quick emoji picker, and gateway reaction application.
Prerequisites: C07 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `spec/docs/messages.md` §5–§8, `spec/docs/events.md` §6/§7, the nest attachments/reactions OpenAPI operations, and the attachment/reaction schemas.

Normative reminders:

- Upload is `POST /api/v1/channels/{channel_id}/attachments` as `multipart/form-data` with one `file` part. It requires bearer auth plus `VIEW_CHANNEL`/`SEND_MESSAGES`, returns `201 Attachment` with `message_id: null`, and is size-limited by the nest's advertised `limits.attachment_mb` (`413` when exceeded).
- Attach uploaded IDs with `attachment_ids` on message create. IDs must belong to the same member and be unattached; `400 invalid_request` otherwise. Attachments are immutable after send.
- An attachment download requires bearer auth and `VIEW_CHANNEL`. `Attachment.url` is either an absolute `/api/v1/...` path or an absolute `https://` URL. Never send a bearer token to a different origin; resolve paths against the connected nest and reject foreign absolute URLs.
- `width`/`height` are populated for images and null otherwise. Attachment URLs are private, not shareable links.
- Reactions are `PUT`/`DELETE` on `/channels/{channel_id}/messages/{message_id}/reactions/{emoji}/@me`, idempotent, `204`. The emoji is exact UTF-8, percent-encoded in the path, 1–64 code points; do not normalize.
- `reaction.add`/`reaction.remove` carry `{channel_id, message_id, user_id, emoji, count}`. `add.count >= 1`; `remove.count` may be 0. `me` is true when `user_id` is the authenticated user. Apply counts exactly; never decrement blindly.
- Message delete removes its reactions and attachments. A full message update replaces content/embeds but attachments are immutable.
- Link handling: only `https` URLs may leave the client; never execute remote content or open `http`, `file`, `data`, or custom schemes.
- Uploads and downloads are private. Never log bytes, tokens, or private URLs; no provider media caching.
- Cache is disposable; previews are convenience files with owner-only permissions.

## Tasks (5 max)

- [x] **Task 1 — Attachment and reaction API.**
  Add `ReactionEvent` and validate attachment/reaction payloads. Add authenticated multipart upload (bounded bytes), authenticated same-origin attachment download with a caller byte limit, and idempotent reaction add/remove with correct emoji path encoding. Tests with `wiremock` cover multipart/auth, download origin rejection, size limits, reaction methods, and event validation.

- [x] **Task 2 — Chat model for attachments, reactions, links, and picker state.**
  Extend `ChatMessage` with attachment and reaction rows. Add pending-upload state (uploading/uploaded/failed, progress, cancel/remove), image/file classification, authenticated preview paths, emoji picker target, lightbox state, and a pure `split_links` helper. Tests cover upload transitions, sendable attachment IDs, reaction toggling, link splitting, and preview/lightbox state.

- [x] **Task 3 — Attachment and reaction UI.**
  Render image previews and file cards, a lightbox overlay, reaction pills, a quick emoji picker, and composer attachment chips with progress/cancel/remove. Add drag-and-drop and paste-image actions, link buttons for safe `https` URLs, and upload/error states. Tests cover chips, progress, cancel, preview/lightbox, reaction toggle intents, picker, file cards, and link rendering.

- [x] **Task 4 — App upload, download, reaction, and link orchestration.**
  Read files off the foreground thread with the advertised size limit, upload with progress/cancel, send `attachment_ids` through the outbox, download authenticated previews and user-requested files, apply `reaction.add`/`reaction.remove` to the cache/UI, send optimistic reaction add/remove, and open only validated `https` links in the OS browser. Tests cover large files, failed/cancelled uploads, preview/download writes, reaction event ordering, reaction REST failure, and link command validation.

- [x] **Task 5 — Docs and verification.**
  Fill `CLIENT_GUIDE.md` §10, the reaction parts of §7/§9, and the reference map; update `docs/PLAN.md`, `docs/architecture.md`, and `docs/PROGRESS.md`. Run `make check`, smoke-test the app process, and record remaining stubs: GIFs, voice, and settings are later chunks. Stop before C09.

## Acceptance criteria

- A user can attach a file by drag-and-drop or paste-image action; uploads show progress, can be cancelled or removed, and only completed IDs are sent with the message.
- Oversized, rejected, or failed uploads show a retryable error and never block text-only sends.
- Sent messages render image previews via authenticated same-origin downloads and file cards for other types; images open in a lightbox and preview files are owner-only.
- Reaction pills show counts and own state; clicking toggles add/remove, the quick picker works, failures roll back or reload, and `reaction.add`/`reaction.remove` update cached messages by exact count.
- Only validated `https` links are opened externally; no bearer token is ever sent to a foreign origin.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no protocol value was invented.

## Verification

- `make check` — green locally on macOS arm64; 347 tests, 1 ignored.
- `cargo test -p huginn-api` — 98 passed, including multipart/download/reaction
  routes and reaction-event validation.
- `cargo test -p huginn-ui` — 117 passed, including upload progress, reactions,
  links, attachment rendering, and lightbox.
- `cargo test -p huginn-client` — 52 passed, including upload task progress and
  failures, private file permissions, reaction application, and link validation.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds with a file key store and a temporary data directory; no panic.
- `git status` clean after the final task commit.

## Stop rule

Do not start C09. Update `docs/PROGRESS.md` with a complete hand-off and stop.
