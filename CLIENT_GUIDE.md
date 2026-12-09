# Huginn Client Implementation Guide

Status: C10. Identity, secure storage, authentication, onboarding, discovery,
the gateway, chat, members, attachments, reactions, GIF embeds, and voice
sessions are documented; sections marked **pending** are filled in by the chunk
named in each section. This document is a required deliverable: it must stay
accurate enough for another person or AI to build a Huginn client without
reading this repository's source.

## Normative source

The pinned `huginn-protocol` snapshot in [`spec/`](spec/) is **normative**.
Where this guide, a comment, or an implementation disagrees with the pinned
spec, the spec wins. The vendored version is recorded in
[`SPEC_VERSION`](SPEC_VERSION) and must match `spec/SPEC_VERSION`.

This guide separates:

- **Protocol requirements** — wire behavior defined by `huginn-protocol`.
- **Implementation choices** — how this reference client uses Rust and GPUI.

A third-party client may choose different libraries, but it must produce and
accept the same wire behavior.

## Contents

1. [What a client is and is not](#1-what-a-client-is-and-is-not)
2. [System overview and trust boundaries](#2-system-overview-and-trust-boundaries)
3. [Identity, key storage, recovery phrase](#3-identity-key-storage-recovery-phrase)
4. [Discovery: well-known, flock, direct URL, invites](#4-discovery-well-known-flock-direct-url-invites)
5. [Authentication and token refresh](#5-authentication-and-token-refresh)
6. [REST conventions and error handling](#6-rest-conventions-and-error-handling)
7. [Gateway lifecycle](#7-gateway-lifecycle-hello-identify-ready-heartbeat-resume-dispatch)
8. [Local state and cache model](#8-local-state-and-cache-model)
9. [Text messages, pagination, optimistic sends, edits, deletes](#9-text-messages-pagination-optimistic-sends-edits-deletes)
10. [Attachments and message embeds](#10-attachments-and-message-embeds)
11. [GIF provider integration and attribution](#11-gif-provider-integration-and-attribution)
12. [Voice/video signaling and media pipeline](#12-voicevideo-signaling-and-media-pipeline)
13. [Permissions and UI gating](#13-permissions-and-ui-gating)
14. [Version negotiation and feature flags](#14-version-negotiation-and-feature-flags)
15. [Reconnect, offline, and error UX](#15-reconnect-offline-and-error-ux)
16. [Security requirements](#16-security-requirements)
17. [Minimum viable client walkthrough](#17-minimum-viable-client-walkthrough)
18. [Testing against a local nest and flock](#18-testing-against-a-local-nest-and-flock)
19. [Reference implementation map](#19-reference-implementation-map)
20. [Glossary](#20-glossary)
21. [AI usage guide](#21-ai-usage-guide)

## 1. What a client is and is not

A Huginn client is a native application that talks directly to self-hosted
nests, discovers communities through replaceable flocks, and keeps one portable
identity across nests. It is not a central account service, a protocol
authority, or a proxy for nest or flock behavior.

**Quickstart (pending, C13):** one page that takes a new implementer from a
verified identity to a sent message against a local nest.

## 2. System overview and trust boundaries

**Pending (C13).** Will describe the client, nest, flock, and protocol
relationships, plus what is trusted locally and what is untrusted input.

Until then, see [`docs/architecture.md`](docs/architecture.md) and
[`docs/security.md`](docs/security.md).

### Reference shell and navigation

The reference client keeps presentation state separate from the wire. The shell
model (`ShellState`) owns nest/room/channel selection, layout breakpoints,
connection status, and main-pane load state. The GPUI view only renders that
model and emits selection callbacks; it performs no network or database I/O.

- **Nest rail:** one item per nest, with a selection ring. The rail is 56 px at
  the 640 px minimum window width, 64 px below 900 px, and 72 px otherwise.
- **Room/channel sidebar:** rooms group channels in display order. The sidebar is
  190 px, 220 px, or 240 px at the same breakpoints. Known channel `type` values
  are `text`, `voice`, and `video`; an unknown type renders as a generic channel
  rather than failing.
- **Main pane:** channel header, topic, and an explicit empty, loading, or error
  state. The reference client does not fabricate messages or channels while the
  gateway and cache are absent.
- **Member column:** optional and 220 px wide. It is only shown when the window
  is at least 900 px wide and the user has not toggled it off.
- **Connection banner:** silent when online; otherwise it distinguishes
  connecting, reconnecting, offline, and incompatible states.
- **Keyboard shortcuts (reference client):** `alt-up` / `alt-down` previous and
  next channel, `ctrl-alt-up` / `ctrl-alt-down` previous and next nest,
  `ctrl-shift-m` toggle the member column. Shortcuts are a client choice; no
  shortcut is part of the protocol.

Channel and room data must come from the gateway/cache path. A client must not
invent local channels that the nest cannot validate. The reference shell starts
with the signed-in nest and an explicit “no channels yet” state until the
gateway and cache chunks hydrate it.


## 3. Identity, key storage, recovery phrase

**Protocol requirements.** A user identity is one Ed25519 key pair. The public
key is the raw 32-byte key encoded as unpadded base64url (43 characters). The
private key never leaves the client; nests store only the public key and token
hashes. A nest assigns an opaque `usr_` ULID when the key registers. User IDs
are **not** derived from the public key and clients must not parse or construct
them. User key rotation is not part of v1; losing the private key means creating
a new account on each nest.

The recovery phrase is a client-side encoding of the 256-bit seed as 24 BIP39
English words. It is not a wire value. A client should show it once during
onboarding and require confirmation before allowing normal use. Because anyone
with the words controls the identity, never log, transmit, or store the phrase
in plaintext.

**Request signing.** Authentication is a challenge-response:

1. `POST /api/v1/auth/challenge` with the base64url public key.
2. The server returns `nest_id`, a 43-character base64url `challenge`, and
   `expires_at`.
3. Sign the exact UTF-8 bytes `HUGINN-AUTH-V1\n<nest_id>\n<challenge>` with one
   LF between each part and no trailing newline. The challenge is the ASCII
   string, not its decoded bytes.
4. Send the public key, challenge, and raw 64-byte signature (86 base64url
   characters) to `/api/v1/auth/verify` for an existing account, or
   `/api/v1/auth/register` once for a new account.

Challenges are single-use, valid for 60 seconds, and bound to the key and nest.
A new challenge is required after expiry or a failed attempt.

**Implementation choices in this client.** The seed and signing key use
zeroizing buffers and redacted `Debug` output. The reference implementation
stores the seed in the OS keychain (macOS Keychain, Windows Credential Manager,
Linux Secret Service) and offers an Argon2id + XChaCha20-Poly1305 encrypted-file
fallback. The decrypted identity exists only in memory while the app is running.
Tokens are stored separately from the seed and are cleared on logout. These are
implementation choices; a different client may use another secure store as long
as private material never reaches disk in plaintext.

**Common mistakes.**

- Deriving a `usr_` ID from the public key. The server owns IDs.
- Signing the decoded challenge bytes instead of the base64url text.
- Adding a trailing newline to the canonical string.
- Reusing a challenge after a failed verify.
- Logging the recovery phrase or a seed while debugging storage.

## 4. Discovery: well-known, flock, direct URL, invites

**Nest discovery.** Before authenticating to a nest, fetch
`https://<nest>/.well-known/huginn` and validate it. The document carries the
nest ID and public URL, the Ed25519 key (when it registers with flocks), REST
`api.versions`/`api.base_url`, gateway `gateway.versions`/`gateway.url`, open
feature flags, optional limits, and optional search tags/software. Choose the
highest common REST and gateway version before touching credentials. The
advertised REST/gateway origins must match the origin the user entered; a
cross-origin document is rejected. Direct nest URLs and invite-code joins must
work with zero flocks configured.

**Flock discovery.** A flock serves
`/.well-known/huginn-flock.json` with `spec_version`, public flock metadata,
`api.versions` (highest first), `api.base_url`, open feature flags, and optional
limits. v1 flocks expose `v1` REST and are independent directories.

Search is `GET {api.base_url}/nests` with these optional parameters:

- `q` — case-insensitive text over listing name and description (1–200 chars).
- `tag` — repeatable; every supplied tag must match.
- `feature` — repeatable; every supplied flag must be true.
- `api_version` — required REST version such as `v1`.
- `sort` — `name` (default), `last_seen`, or `created`.
- `limit` — 1–100, default 50.
- `cursor` — opaque cursor from the previous page.

Listings include `nest_id`, canonical `url`, name/description/icon, tags,
`spec_version`, `public_key`, API/gateway snapshots, feature flags, limits,
software, status (`listed`/`unreachable`; `delisted` is admin-only), and
timestamps. Treat all of it as a hint:

- Query every configured flock; merge and deduplicate by nest ID.
- Show which flock supplied a result and whether it is unreachable.
- A failed flock must not hide results from another flock or block direct URLs.
- A listing's `api`, `gateway`, and `public_key` snapshots are never a substitute
  for a fresh nest well-known fetch over TLS. Use the listing `url` only to
  start a normal direct connection.

**Invites.** The pinned protocol defines no invite URL/link format and no invite
management endpoint. The only normative redemption path is the `invite_code`
field on `POST /api/v1/auth/register`. A client can accept a nest URL plus an
invite code and carry the code into the account step. Keep these responses
distinct:

- `403 registration_closed` — the nest requires an invite; ask for one.
- `403 invalid_invite` — unknown, expired, exhausted, or revoked; do not retry.
- `403 forbidden` — the identity may be banned; do not retry.
- `404 not_registered` — expected first step; continue to registration.

An invite is consumed only when registration succeeds, so a failed attempt may
be retried with the same code.

**Implementation choices in this client.** `huginn-api::FlockClient` validates
flock URLs, refuses redirects, pins the advertised API origin, negotiates `v1`,
and exposes typed search. The client stores flock URLs in
`[discovery] flocks` (or `HUGINN_FLOCKS`, comma-separated) and persists runtime
additions in local settings so they survive restart. Onboarding queries all
flocks concurrently; partial failures remain visible as per-flock health while
successful results stay usable. Selecting a result runs the normal direct nest
discovery and authentication path. The invite field on the connect step is
reused and prefilled on the account step, and a pending invite is stored with
the connected nest until registration finishes.

## 5. Authentication and token refresh

**Protocol requirements.** Authentication has five endpoints under
`/api/v1/auth`:

| Endpoint | Purpose | Success |
|---|---|---|
| `POST /auth/challenge` | Bind a 60-second single-use challenge to a public key | `200` with `nest_id`, `challenge`, `expires_at` |
| `POST /auth/verify` | Authenticate an existing account | `200` token pair |
| `POST /auth/register` | Create an account | `201` token pair |
| `POST /auth/refresh` | Rotate a refresh token | `200` token pair |
| `POST /auth/logout` | Revoke a refresh token | `204` |

The challenge request body is `{"public_key": "<43-char base64url>"}`. Verify
and register send the same public key, the challenge string, and the 86-character
base64url signature over the canonical bytes from section 3. Register also
sends `username`, an optional `display_name`, and an optional `invite_code`.

Token responses have this shape:

```json
{
  "token_type": "Bearer",
  "access_token": "<opaque>",
  "access_expires_at": "2026-12-08T12:15:00.000Z",
  "refresh_token": "<opaque rotating>",
  "refresh_expires_at": "2027-01-07T12:00:00.000Z",
  "user": {
    "id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
    "display_name": "Ada",
    "avatar_url": null,
    "created_at": "2026-12-08T12:00:00.000Z"
  }
}
```

Send the access token only as `Authorization: Bearer <access_token>` over HTTPS.
Do not inspect its contents. Refresh tokens rotate on every successful refresh:
replace the old pair immediately. Reuse of an already-rotated token
revokes the whole token family with `401 token_revoked`, so a client must
serialize refreshes for one session. Logout is idempotent and returns `204`
even for an already-useless token; discard both tokens locally regardless of
the response.

Important error codes:

- `404 not_registered`: the key has no account here; register once, then verify.
- `409 already_registered`: another client created the account; go back to verify.
- `409 username_taken`: ask for a different username.
- `403 registration_closed` / `403 invalid_invite`: registration is not allowed
  or the invite is unusable.
- `401 invalid_signature`: the signed bytes or key did not match.
- `401 challenge_expired`: request a fresh challenge.
- `401 token_expired`: refresh once, then retry the original request.
- `401 token_revoked`: re-authenticate; do not retry the old refresh token.

**Implementation choices in this client.** The discovered `api.base_url`
already includes the `/api/v1` prefix (for example
`https://nest.example.test/api/v1`), so the client joins relative auth paths
against it rather than appending `/api/v1` again. The reference client validates
the well-known document and selects the highest common REST and gateway versions
before touching credentials. It requires `nest.public_url`, `api.base_url`, and
`gateway.url` to share the origin the user connected to. A cross-origin API or
gateway is rejected because a document served by one host could otherwise relay
the user's signatures and tokens to another nest. A future setting may allow an
explicitly trusted API origin. The client does not follow redirects on API
requests. The
login-or-register helper starts with verify, uses a fresh challenge for
registration, and falls back to verify if registration races with another
client. One expired challenge is retried; persistent expiry is surfaced as an
error. Tokens are kept in the same secure store as the identity seed and are
never written to SQLite or logs.

**Common mistakes.**

- Reusing a challenge for both verify and register.
- Sending the old refresh token after a successful rotation.
- Treating `not_registered` as a fatal error instead of as a registration cue.
- Following a redirect on an authenticated request.
- Storing tokens in plaintext config or including them in log fields.

## 6. REST conventions and error handling

**Partially implemented (C02).** REST requests use HTTPS (HTTP only on
loopback), JSON bodies, and the pinned `/api/v1` base URL. Every non-2xx JSON
response carries one error envelope with a stable lowercase `code`, a
diagnostic `message` that clients must not parse or display, optional `details`,
and a `request_id` matching `X-Request-Id`. Clients ignore unknown envelope
fields and unknown codes, decide recovery from the HTTP status plus the known
code, and honor `Retry-After` on `429`. The reference client validates URLs,
does not follow redirects, bounds response bodies, and never logs tokens or
response bodies. Cursor pagination and message idempotency nonces are implemented
for the chat routes; the remaining list and attachment conventions arrive in
later chunks.

## 7. Gateway lifecycle: hello, identify, ready, heartbeat, resume, dispatch

**Protocol requirements.** The gateway URL comes from `/.well-known/huginn`
(`gateway.url`) and its versions from `gateway.versions`. Use WSS; plain WS is
allowed only for loopback development. Authentication happens only in
`IDENTIFY`. Never put an access token or resume token in the WebSocket URL,
subprotocol, cookies, or handshake headers. Every frame is one UTF-8 JSON text
frame; binary frames are not used in v1.

1. Open the socket. Send nothing until `HELLO` arrives.
2. `HELLO` must arrive within 5 seconds. It carries `gateway_version`,
   `heartbeat_interval_ms`, `heartbeat_timeout_ms`, `max_payload_bytes`,
   `resume_window_ms`, and `server_time`. Read the policy from every
   connection; do not cache it. If the advertised version is unsupported,
   close with `1000` and show an upgrade requirement instead of retrying in a
   loop.
3. Send `IDENTIFY` within 10 seconds of `HELLO`. Include the REST access token,
   the selected gateway version, optional advisory capabilities, and an
   optional `resume_token`. Use the highest version the client supports that
   the nest advertised. Advertise `media.v1` when implementing voice so the
   gateway accepts `VOICE_SIGNAL`.
4. Wait for `READY`. It carries the authenticated user, negotiated version,
   session ID (diagnostics only, not a credential), heartbeat policy, resume
   token and expiry, `resumed`, and the current `last_seq`. Do not process any
   `DISPATCH` before `READY`.

**Heartbeats.** The gateway sends `HEARTBEAT` with the latest sequence. The
client answers with `ack_seq`, the highest sequence it has processed, within
`heartbeat_timeout_ms`. Acknowledgements must never move backwards. A client
may also send a heartbeat acknowledgement at any time, at most once per second.
Acknowledge only after the event is processed or persisted — the acknowledgement
defines the resume point. Treat one heartbeat interval plus one timeout without
any server frame as a dead connection and reconnect with resume.

**Dispatch.** Each `DISPATCH` has a positive `seq` scoped to one user stream.
Sequences increase by exactly one and never reset or repeat. Apply events in
order. Ignore duplicates and any sequence below the expected value. If `seq` is
greater than expected, do not apply it: stop, reconnect with the resume token,
or refetch state through REST. Unknown event types are ignored but still advance
the processed sequence, because the envelope is open and v1 is additive-only.

**Voice signaling.** `VOICE_SIGNAL` is not a `DISPATCH`: it carries no sequence,
is never replayed by resume, and is never stored. Do not acknowledge it and do
not let it advance the sequence gate. Validate its type and fields before
sending it into the media layer. See §12.

**Resume and reconnect.** Every `READY` issues a new resume token and
invalidates the previous one. To resume, reconnect, complete `HELLO`, and send
`IDENTIFY` with the latest token. `READY.resumed == true` means replay follows
from the last acknowledged sequence. `READY.resumed == false` is a successful
fresh session; discard state that depends on missed events and refetch through
REST. There is no separate `RESUME`, `RESUMED`, `HEARTBEAT_ACK`, or
`INVALID_SESSION` opcode in v1.

Reconnect with exponential backoff and jitter, starting at 1 second and capping
at 60 seconds. Refresh the REST access token through `/api/v1/auth/refresh`
before reconnecting when the token is expired; do not send a new `IDENTIFY` on
the same socket.

**Close codes.** `4002` and `4010` require re-authentication and must not be
auto-retried. `4001` means an unsupported version; show an upgrade path.
`4000`, `4003`, `1009`, and unknown `4xxx` codes are not hot-looped. `4004`,
`4008`, and `4011` reconnect with backoff and resume. `4009` waits at least 10
seconds before retrying. `1001` and `1011` reconnect with backoff. A normal
`1000` close is not automatically retried unless the user asked to reconnect.
Unknown `4xxx` codes are treated as non-retryable until the client upgrades or
re-authenticates.

**Implementation choices in this client.** `huginn-api` owns the v1 frame
types and redacted token wrapper; `huginn-gateway` owns the socket task,
sequence gate, heartbeat watchdog, close policy, backoff, and in-memory resume
state. The controller exposes an event channel and an acknowledgement handle to
the app. The app refreshes an access token that expires within 60 seconds,
rediscovers the gateway URL and negotiated version, then starts the controller
after the shell opens. The app hands every `DISPATCH` to a Tokio chat worker;
message create/update/delete, `messages.pruned`, member/role mutations,
`presence.update`, and `typing.start` are processed before the sequence is
acknowledged. Unknown events are ignored and acknowledged immediately. Resume
state is process-local; persisting it across restarts is still pending.

Ephemeral events keep their protocol meaning in the worker: `presence.update`
is last-write-wins for that user, and `typing.start` is dropped when its
`expires_at` has already passed. Typing entries are also reaped on a short
ticker so the indicator disappears without another event. A full resync
(`resumed: false`) clears presence and typing before the server resends its
current state.

**Common mistakes.**

- Putting the access token in the WebSocket URL or handshake headers.
- Assuming heartbeat policy is stable across connections.
- Acknowledging a dispatch on receipt instead of after processing/persistence.
- Applying an event after a sequence gap, or renumbering a replay.
- Inventing a resume opcode or treating `resumed: false` as an error.
- Tight-looping reconnect on authentication, version, or unknown `4xxx` closes.


## 8. Local state and cache model

**Protocol requirements.** The cache is disposable; the nest is authoritative.
Store only data the client may show to the signed-in user, and never store
access tokens, refresh tokens, private keys, recovery phrases, or provider media
binaries. A logout or identity switch clears private cached data.

**Reference schema (SQLite).** The reference client keeps one SQLite database
per data directory with these tables:

- `nests` — nest ID, canonical URL, name, negotiated REST/gateway major, last
  seen.
- `rooms` — nest ID, room ID, name, position, creation time.
- `channels` — nest ID, channel ID, room ID, open `type`, name, topic, position,
  NSFW, slowmode, creation time.
- `messages` — nest ID, channel ID, message ID, author ID, plain text, creation
  time, and the canonical serialized `Message` JSON.
- `members` — nest ID, user ID, join time, and the canonical serialized
  `Member` JSON. Members are replaced wholesale after a full resync and
  upserted by `member.add`/`member.update`.
- `roles` — nest ID, role ID, display position, and the canonical serialized
  `Role` JSON. Assignment is read-only in v1.
- `read_states` — channel ID, last read message ID, last read timestamp.
- `unread_counts` — channel ID and an advisory unread count. This is local
  convenience state, never a protocol value; a full resync may reset it.
- `outbox` — idempotency nonce, channel ID, plain text, canonical create-request
  JSON, attempts, next retry time, creation time.
- `drafts` — channel ID and unsaved composer text.
- `settings` — local key/value settings; no secrets.

The reference database enables WAL, `foreign_keys`, a busy timeout, and a
versioned `user_version` migration number. Rich objects are stored as canonical
JSON plus indexed columns for ordering and pruning; clients must validate
cached JSON again before rendering it. The current schema version is 2; a v1
database migrates in place without losing messages.

**Ordering and pruning.** Messages are cached and read oldest to newest by
`(created_at, id)`. Upserts are idempotent by message ID. `messages.pruned` with
a boundary deletes rows strictly older than that boundary; a null boundary
clears the channel. A missing boundary means the cache cannot apply the prune
locally and must refetch the channel. Never sort by message ID or decode ULIDs.

**Outbox.** A send inserts the optimistic row and an outbox entry before the
network call. The nonce is the primary key. Retries reuse the exact same nonce
and body; success removes the entry and replaces the pending row with the
authoritative message. Failures increment `attempts`, schedule `next_retry_at`
with capped exponential backoff, and keep the row visible as failed. Outbox
entries survive a restart and are retried when the gateway is online.

**Reference implementation choices.** The app opens the database at startup,
does all reads and writes on blocking Tokio tasks, and feeds the GPUI shell
through a channel. It loads up to 100 recent cached messages, then fetches the
newest 50 from REST. Drafts and read states are local convenience data, not
protocol state.

**Members, roles, presence, and typing.** `GET /api/v1/nest/members` and
`GET /api/v1/nest/roles` use bearer auth and opaque cursors; follow `page.next`
until it is null. A member carries a `user` summary, a nullable per-nest
`nickname`, join time, role IDs, an optional timeout end, and an owner flag.
Render the nickname first and fall back to the user display name. Use the
highest-position assigned role with a color for the name; role colors are
presentation data, not authorization.

`member.add` and `member.update` carry the full `Member`; treat them as
replacements. `member.remove` carries only `{user_id}`. `role.delete` carries
only `{role_id}`; remove that ID from every cached member. The joining member
may receive their own `member.add` after `READY`; upserting by user ID makes it
idempotent. `presence.update` is last-write-wins and nest-scoped. Known statuses
are `online`, `idle`, `dnd`, and `offline`; preserve unknown values as an
unknown presence and default members without an event to offline. Do not use
presence for authorization.

`typing.start` is advisory and channel-scoped. Remove the indicator at
`expires_at`, ignore a replayed event whose expiry has passed, and never treat
typing as proof that a message will arrive. v1 has no client-to-server typing
message and no read-state endpoint: display typing events and keep read state
locally. Unread badges are therefore advisory and may reset on a full resync.

**Common mistakes.**

- Treating the cache as authoritative after a failed resume.
- Reusing a nonce with different content.
- Storing provider GIF bytes or tokens in SQLite.
- Applying a prune boundary by sorting message IDs.
- Writing to SQLite on the GPUI foreground thread.

## 9. Text messages, pagination, optimistic sends, edits, deletes

**Protocol requirements.** Message pages are ordered oldest to newest by
`(created_at, id)`. Send one of `before`, `after`, or `around` at most; `limit`
is 1–100. `page.prev` walks toward older messages and `page.next` toward newer.
Deduplicate by message ID across pages and gateway events.

Creating a message requires a `nonce` of 16–128 printable ASCII characters,
unique per author. A retry with the same nonce and equivalent body returns the
original message (`200`); the first create is `201`. Reusing a nonce with
different content is `409 nonce_conflict`. Content is limited by the smaller of
4000 code points and the nest's advertised limit; whitespace-only content with
no embeds or attachments is invalid. Edits replace content and/or embeds and set
`edited_at`; attachments are immutable. Deletes are idempotent `204`. Authors
may edit/delete their own messages; `MANAGE_MESSAGES` may act on others.

**Optimistic flow.** Render a pending row immediately with a generated nonce and
a local ID. Persist the outbox entry before the request. On success replace the
pending row with the authoritative `Message` and acknowledge it in the cache. On
failure keep the row as failed/retrying; do not invent a server message ID.
Gateway `message.create`/`message.update` carry the full authoritative object:
replace, do not merge. `message.delete` for an unknown message is ignored.
`message.update` after a failed local edit wins; reload from the nest if the
client cannot reconcile.

**Read state and unread.** Store the last read message ID and timestamp. A
retention prune keeps `last_read_at` as a fallback so evicting the cursor does
not mark the channel unread again. The reference UI renders an unread divider
before the first unread message.

**Reference implementation choices.** `huginn-ui::chat` owns grouping (same
author within five minutes), clock formatting, pending/failed rows, edit state,
prune, and the unread boundary. `views::shell` renders a virtualized bottom-
aligned list and a single-line composer; Enter sends, Shift+Enter is reserved
for a future multiline editor. The app's Tokio chat worker owns SQLite, REST,
and gateway application, and acknowledges a sequence only after the cache write.
`READY.resumed == false` triggers a channel/channel-list refetch. Attachments,
reactions, members, presence, typing, and GIF embeds are implemented.

**Common mistakes.**

- Sending two pagination selectors or treating `page.next` as older history.
- Generating a new nonce on retry.
- Applying a gateway event before its sequence.
- Acknowledging before the cache commit, then losing the event on reconnect.
- Letting an unknown event type stall the sequence.


## 10. Attachments, reactions, and message embeds

**Upload.** `POST /api/v1/channels/{channel_id}/attachments` is
`multipart/form-data` with one `file` part. It requires bearer auth plus
`VIEW_CHANNEL`/`SEND_MESSAGES`, returns `201 Attachment` with `message_id: null`,
and is limited by the nest's advertised `limits.attachment_mb`. Read the file
only after checking its size, show progress, and let the user cancel before the
request is committed. Pasting image bytes is supported; write any temporary
copy with owner-only permissions and upload the same `file` part.

**Attach and send.** Upload first, then send `attachment_ids` with the message.
IDs must refer to the same member's unattached uploads; unknown or foreign IDs
return `400 invalid_request`. Attachments are immutable after send. Optimistic
message rows may preview local metadata, but only server attachment IDs go into
the create request. A failed upload stays removable and never blocks a
text-only send.

**Download and render.** `Attachment.url` is either an absolute `/api/v1/...`
path or an absolute `https://` URL. Every download requires bearer auth. Resolve
paths against the connected nest and reject any absolute URL with a different
origin, so the token can never leak to another host. Do not follow redirects.
Image attachments (`content_type` starts with `image/`) can be downloaded into a
private owner-only preview file and rendered with `img`; use a lightbox for the
full view. Other types render as a file card (name, media type, size) with an
explicit save action. Attachment URLs are private, not shareable links.

**Reactions.** `PUT`/`DELETE` on
`/api/v1/channels/{channel_id}/messages/{message_id}/reactions/{emoji}/@me` add
and remove the current member's reaction. Both are idempotent `204`. The emoji
is exact UTF-8, percent-encoded in the path, 1–64 code points; do not normalize.
`reaction.add`/`reaction.remove` carry `{channel_id, message_id, user_id, emoji,
count}`. Apply the exact count; `me` becomes true for an add by the current user
and false for a removal by the current user. `remove.count` may be 0, which
drops the summary. A delete for an unknown message is ignored. Optimistic
reaction UI must roll back or reload when the REST call fails.

**Links.** Detect absolute `https://` URLs in message text and offer an explicit
open action. Only `https` may leave the client; reject `http`, `file`, `data`,
custom schemes, and URLs with embedded credentials. Never render remote HTML or
execute remote content.

**Embeds.** A message carries up to ten embeds; `content` may be empty only when
at least one embed or attachment is present. v1 defines `type: "gif"` with
`provider`, `provider_id`, `url`, `preview_url`, `width`, `height`, `title`, and
`rating`. Validate both URLs as absolute HTTPS before rendering; unknown embed
types are stored in the cache and ignored by the view. The nest never fetches,
proxies, or validates provider media beyond the URL shape, so removed media and
provider outages must degrade to a fallback rather than break the timeline. See
§11 for provider behavior and autoplay.

## 11. GIF provider integration and attribution

**Protocol boundary.** The protocol does not define a provider API. It defines
only the `gif` embed, and the nest never downloads or proxies provider media. A
client makes provider requests directly, stores only embed metadata in the
message, and renders the provider URL itself.

**Providers.** The reference implementation uses Klipy as the default and Giphy
as the fallback. Both are queried through native provider APIs:

- Klipy search: `GET /api/v1/{app_key}/gifs/search` with `page`, `per_page`,
  `q`, and an optional `content_filter` of `off`, `low`, `medium`, or `high`;
  trending is `GET /api/v1/{app_key}/gifs/trending`. The response contains
  `data.data[]`; map `id` (a number or string) to `provider_id`, `title` or
  `slug` to `title`, `file.md.gif` (falling back to `hd`/`sm`) to `url`, and
  `file.md.jpg` (falling back to `sm`/`hd`) to the static preview. Dimensions
  come from the chosen full rendition. `data.has_next` and `current_page` give
  the next page.
- Giphy search: `GET /v1/gifs/search` with `api_key`, `q`, `limit`, `offset`,
  `rating`, and `lang=en`; trending is `GET /v1/gifs/trending`. The response
  contains `data[]`; map `id` to `provider_id`, `title` to `title`, `rating` to
  `rating`, a bounded rendition (`downsized`, then `fixed_height`, then
  `original`) to `url`, and `fixed_height_still`/`downsized_still` to
  `preview_url`. Use `pagination.offset + count < total_count` for the next
  page. Other providers may be added behind the same result shape.

Do not reorder provider results, insert ads, or interleave providers: the
provider's ranking and composition are part of its terms. Provider API keys are
application keys, not user secrets. Configure `gif.provider`, `gif.api_key`,
`gif.content_filter`, and `gif.rating`; an empty key is a supported state that
shows setup instructions instead of making a request. Never log the key, put it
in error text, or send the nest bearer token to a provider. Klipy places the key
in a path segment, so log no request URLs at all.

**Embed construction.** Set `type: "gif"`, `provider` to the stable lowercase
name (`klipy`/`giphy`), and copy the provider ID, full HTTPS URL, static preview
HTTPS URL, dimensions, title, and rating. Validate every field against the
protocol schema before sending; skip a result with an unsafe or malformed URL
rather than repairing it. A message may contain only embeds and no text, so the
create request needs no special text sentinel. The nest validates the embed and
returns the canonical message; cache and render that object.

**Attribution and privacy.** Render a visible `Powered by KLIPY` or
`Powered by GIPHY` mark in the picker and use the required `Search KLIPY`
placeholder for Klipy. Loading a provider image reveals the user's IP address
to that provider. `gif.autoplay` defaults to on; when off, message GIFs show a
placeholder until the user explicitly reveals them, and the picker only loads
thumbnails after the user opens it. Never persist provider bytes, proxy media
through the nest, or re-host it.

**Failure handling.** An empty key yields setup instructions. `401`/`403` means
the key is wrong; `429` should surface `Retry-After` when present; `5xx` and
network failures are temporary; malformed JSON and non-HTTPS media are rejected
without storing anything. Empty result pages are valid and render an empty
state. Removed or expired media must fall back to a placeholder or error text,
never a panic or a blank message row.

**Reference implementation.** `huginn-gif` owns the provider abstraction,
requests, response validation, and redacted errors. `huginn-app` reads `[gif]`
config, starts provider requests on Tokio, and applies them to the shell.
`huginn-ui` owns the picker state and renders thumbnails and embeds; it performs
no network I/O.

## 12. Voice/video signaling and media pipeline

**Feature gate.** Voice is available only when the effective discovery flag is
true: `features.voice` when present, otherwise `features.media`. A false value
disables the surface. `video` uses the same inheritance rule and controls camera
and screen tracks; C11 implements those tracks. Do not call a voice endpoint or
send `VOICE_SIGNAL` without the effective voice flag.

**REST lifecycle.** A voice session is bound to one user, one gateway
connection, and one `voice` or `video` channel. v1 allows one session per user
per nest.

| Method | Path | Success |
|---|---|---|
| `GET` | `/api/v1/channels/{channel_id}/voice` | `200 VoiceRoster` |
| `POST` | `/api/v1/channels/{channel_id}/voice` | `201` new session, `200` idempotent rejoin |
| `PATCH` | `/api/v1/channels/{channel_id}/voice` | `200 VoiceSession` |
| `DELETE` | `/api/v1/channels/{channel_id}/voice` | `204`, idempotent |
| `PATCH` | `/api/v1/channels/{channel_id}/voice/{user_id}` | `200 VoiceState` |

Join takes an optional `VoiceJoinRequest` (`self_mute`, `self_deaf`,
`self_video`, `self_stream`), returns the ICE servers, media policy, `polite`,
and the post-join roster. A text channel is `400`; a hidden channel is `404`; a
missing permission is `403`; a disabled or full SFU is `503
voice_unavailable` with `details.reason`. Self updates need at least one field;
an update without an active session is `409`. Moderation needs
`MUTE_MEMBERS`/`DEAFEN_MEMBERS` and role hierarchy. Leave is idempotent and
emits `voice.state` with a null `channel_id`. Joining another channel is a move:
the old session ends, the old `voice_session_id` is invalid immediately, and
the client discards the old PeerConnection. Voice sessions are not resumed after
a gateway reconnect or nest restart.

**Gateway signaling.** `VOICE_SIGNAL` is an unsequenced gateway message, not a
`DISPATCH`. It is not replayed by resume and is not stored. The client sends
`offer`, `answer`, and `ice`; the server also sends `error`. A malformed signal
closes the gateway with `4000`; sustained abuse with `4009`. Every signal carries
`voice_session_id` and, except errors, a fresh `negotiation_id`; offers and
answers carry `sdp`, ICE carries a candidate object or `candidate: null` for
end-of-candidates. SDP is capped at 256 KiB and a candidate at 2048 bytes.

**Perfect negotiation.** The client is the polite peer when
`VoiceSession.polite` is true. After join, add the allowed local tracks, create
an offer, set it locally, and send `VOICE_SIGNAL offer`. Apply the server answer
with the same negotiation ID. When the server offers a new track set, answer it.
If a server offer arrives while the client has an outstanding local offer, roll
back the local offer, answer the server offer, then send a fresh offer with a
new negotiation ID. Treat `fatal: true` as session-over; for unknown error
codes, `fatal` is authoritative. `negotiation_conflict` is non-fatal.

**SDP, ICE, and security.** Use one BUNDLE transport, `a=rtcp-mux` on every
media section, trickle ICE, DTLS-SRTP, and `UDP/TLS/RTP/SAVPF`. The client offers
`a=setup:actpass` and `a=ice-options:trickle`; the server answers
`a=setup:active`. Validate the DTLS fingerprint in the answer and refuse a
changed certificate without a new negotiation. STUN/TURN URLs come only from the
join response; TURN credentials are ephemeral and must never be logged or
persisted. Never send the bearer token to an ICE server. ICE-TCP is a fallback.
A failed ICE path means leave and join again; there is no successful-session
signal for a dead media path.

**Codec policy.** Opus is mandatory: 48 kHz, mono or stereo, 10/20/40/60 ms
frames, negotiated bitrate ceiling, in-band FEC, optional DTX. The SFU forwards
RTP without transcoding. The client owns jitter buffering, packet-loss
concealment, AEC, noise suppression, and gain control. The reference client uses
a small PCM buffer after Opus decode and per-user mixing; it does not yet run a
full AEC/NS/AGC chain, so those processing stages are a later polish item. A
member without `SPEAK` joins listen-only and must not publish an audio track.

**Video.** Video uses the same session, PeerConnection, ICE servers, and
`VOICE_SIGNAL` frames. It is gated by the effective video flag: `features.video`
when present, otherwise `features.media`. A false value disables camera and
screen capture. The client must also find a common codec in
`VoiceSession.media.video_codecs`; the reference client implements VP8 only. If
no common video codec exists, keep the audio session and disable video rather
than failing the join.

Camera and screen share are separate m-lines and separate SFU sources. v1
carries no per-track source metadata, so `self_video` and `self_stream` are the
member's declared state, not a label for a decoded track. Add a track only when
the user turns that source on, update `PATCH /voice` with `self_video` or
`self_stream` first, and create a fresh local offer after adding or removing the
track. A `403` means the member lacks `STREAM`: stop the video attempt, clear
the local flag, and keep audio, the roster, and the other source. A camera or
screen capture failure, permission denial, or device loss stops only that
source; it is not a session failure. Leaving, moving, gateway loss, and fatal
signaling still close the whole peer.

Publish one RID-less layer per source. A track without a RID is a valid
single-layer source and the SFU treats it as full quality. Simulcast RIDs `q`,
`h`, and `f` are optional and are not required for a working client. Layer
selection is server-side; there is no client subscription message. The client
should honor REMB and transport-wide congestion feedback through its WebRTC
stack.

Capture, scaling, encode, and decode must run off the foreground thread. The
reference client captures on a dedicated thread, letterboxes to 1280×720 by
default, encodes VP8 in pure Rust, adds camera and screen tracks to the existing
peer, depacketizes VP8 from `video-<user_id>-<mid>` tracks, requests a keyframe
with a PLI after decode gaps, and downscales remote frames to 640×360 before
rendering them as GPUI `RenderImage` tiles. Never block the UI on a camera,
screen, codec, or ICE call.

**Events and UI.** `voice.state` is the lasting roster record and is a full
replacement per user; a null `channel_id` means the member left. `voice.speaking`
is advisory and rate-limited. Render self mute/deafen, server mute/deafen,
speaking indicators, participant counts, and per-user volume. Video renders a
local preview plus one tile per remote track, with a camera toggle, screen-share
toggle, and source picker. UI state is not authorization; the nest and SFU
enforce permissions.

**Failure handling.** Do not spin on a failed join. Retry `503` with backoff and
never retry `403`/`404` without a user action. On a fatal signal, gateway close,
nest restart, or move, close the PeerConnection and end the local session. A
listen-only member stays in the roster. Removed participant rows come from
`voice.state`, not from RTP silence.

**Reference implementation.** `huginn-api` owns all voice/ICE/media types and
REST routes. `huginn-gateway` carries `VOICE_SIGNAL` and emits it without touching
the sequence gate. `huginn-ui::voice` owns the roster, self flags, speaking
expiry, and per-user volume, and `views::shell` renders the voice panel.
`huginn-audio` owns cpal device streams, Opus, capture framing, and the playback
mixer. `huginn-media` owns camera and screen enumeration/capture, RGBA/I420
conversion, and VP8 encode/decode. `huginn-rtc` owns the webrtc 0.21
PeerConnection, the local Opus and VP8 tracks, remote track decode, video
depacketization and PLI requests, and polite-offer rollback.
`crates/app/src/voice.rs` owns the REST lifecycle, capture lifecycle, media
bridge, and gateway signal routing; `huginn-ui::video` owns the video-stage
model and source picker.

## 13. Permissions and UI gating

**Partially implemented (C06).** The client displays role IDs, names, colors,
and positions from the role list, and mirrors them on members. It preserves the
opaque `permissions` decimal string but does not yet compute effective
permissions or gate actions. Role color is styling only. Presence and role
labels never authorize an action; the nest checks every request and remains
authoritative. Full permission resolution and action gating arrive with a later
chunk.

## 14. Version negotiation and feature flags

**Pending (C04).** Will cover API/gateway version negotiation, discovery
metadata, feature flags, limits, and the no-common-version screen.

## 15. Reconnect, offline, and error UX

**Partially implemented (C03–C12).** The reference shell has explicit
connection states — online, connecting, reconnecting, offline, and incompatible
— with a banner for every non-online state, and separate empty, loading, and
error content. The gateway reconnects with exponential backoff and resume, and
maps terminal closes to an error state. Sends are optimistic, persist to the
outbox, and retry with capped backoff while online; `resumed: false` triggers a
channel and history refetch. A full resync also clears advisory presence,
typing, and unread counts, then reloads members and roles from REST. Typing
indicators expire without requiring another event. Discovery keeps direct
connection available when every flock is down, shows per-flock failures next to
successful search results, and distinguishes `registration_closed`,
`invalid_invite`, `forbidden`, incompatible versions, and unreachable nests.
Terminal `4002`/`4010` closes show a session-expired error, but the
re-authentication screen remains pending (C13).

**Settings and notifications.** Settings are local client state, not a wire
contract. Persist one versioned JSON record in the local `settings` table; the
config file and environment are startup defaults, and a valid persisted record
overrides them. Sanitize every loaded record and fall back to config on a
corrupt or unknown record. Theme changes replace the GPUI theme global; GIF,
audio, and video values update the services and the voice worker's next-join
defaults. A live voice session does not hot-swap devices. Never store private
keys, recovery phrases, or bearer tokens in settings; the GIF provider key is
an app key under ADR 0003 and must not be logged.

Desktop notifications are optional and client-side. Accept one only when the
toggle is on, the message was newly created, the author is not the local user,
and the message is not in the currently selected channel. Flatten and bound the
body before showing it; never send it to the nest or an analytics service.
The window title shows the total advisory unread count as `Huginn (N)`; macOS
also sets a dock badge. A native taskbar/Unity badge is a later platform
follow-up.

Keyboard access: `Cmd/Ctrl+,` opens settings, Escape closes it, `Cmd/Ctrl+S`
saves, `Cmd/Ctrl+Shift+R` resets, `Ctrl+Alt+Left/Right` and
`Cmd/Ctrl+Shift+1…8` move tabs. GPUI 0.2.2 has no platform accessibility tree,
so controls use labels/tooltips and a keyboard path, but screen-reader
semantics remain limited.

## 16. Security requirements

**Pending (C13).** Will consolidate the binding requirements from
[`docs/security.md`](docs/security.md): key handling, token storage, URL
validation, logging redaction, untrusted input, and no TLS bypass.

## 17. Minimum viable client walkthrough

**Pending (C13).** Will provide:

- **Checklist:** identity, nest add, login, gateway connect, channel list,
  message history, send, edit/delete, reconnect, logout.
- **Common mistakes:** trusting flock metadata, inventing fields, blocking the
  UI thread, storing tokens in plaintext, disabling TLS verification, caching
  provider GIF media.

## 18. Testing against a local nest and flock

**Pending (C13).** Will cover running a local nest and flock, fixture data, and
the compatibility matrix against the last two nest releases.

## 19. Reference implementation map

Current mapping:

| Area | Crate / module |
|---|---|
| Ed25519, BIP39, canonical auth bytes | `crates/identity/src/{identity,phrase,auth}.rs` |
| Keychain and encrypted vault | `crates/identity/src/storage/` |
| Identity and session records | `crates/identity/src/storage/vault.rs` |
| Well-known and auth wire types | `crates/api/src/protocol/` |
| Flock well-known, listing, and search types | `crates/api/src/protocol/flock.rs` |
| Flock discovery and search client | `crates/api/src/flock.rs` |
| REST transport, errors, URL validation | `crates/api/src/{client,error,validation}.rs` |
| Version negotiation | `crates/api/src/version.rs` |
| Login-or-register flow | `crates/api/src/session.rs` |
| Chat REST types and message routes | `crates/api/src/{protocol/chat,client}.rs` |
| Member, role, presence, typing types | `crates/api/src/protocol/member.rs` |
| SQLite cache, outbox, drafts, read states | `crates/store/src/lib.rs` |
| Chat timeline state and grouping | `crates/ui/src/chat.rs` |
| Member, role, presence, typing model | `crates/ui/src/members.rs` |
| Chat list, composer, and message actions | `crates/ui/src/views/shell.rs` |
| Member column, profile card, typing row | `crates/ui/src/views/shell.rs` |
| Chat worker, hydration, outbox retry | `crates/app/src/chat.rs` |
| Attachment upload/download and reactions | `crates/api/src/{client,protocol/chat}.rs` |
| Upload, preview, reaction, and link orchestration | `crates/app/src/chat.rs` |
| GIF provider adapters and validation | `crates/gif/src/` |
| GIF picker state, embed model, autoplay reveal | `crates/ui/src/chat.rs` |
| GIF config, provider tasks, embed sends | `crates/app/src/{config,gateway,chat}.rs` |
| Voice REST types, ICE/media policy, VOICE_SIGNAL | `crates/api/src/protocol/{voice,gateway}.rs` |
| Voice roster, speaking, self flags | `crates/ui/src/voice.rs` |
| Voice channel panel and controls | `crates/ui/src/views/shell.rs` |
| Opus, cpal capture/playback, mixer | `crates/audio/src/{codec,engine}.rs` |
| WebRTC peer, SDP validation, remote tracks | `crates/rtc/src/session.rs` |
| Voice REST/media/gateway orchestration | `crates/app/src/voice.rs` |
| Camera/screen capture, VP8 encode/decode | `crates/media/src/{capture,codec}.rs` |
| Video stage model, tiles, source picker | `crates/ui/src/video.rs` |
| Settings model, tabs, shortcut catalog | `crates/ui/src/settings.rs` |
| Settings pane and keyboard actions | `crates/ui/src/views/shell.rs` |
| Settings persistence and service apply | `crates/app/src/settings.rs` |
| Desktop notification policy and queue | `crates/app/src/notifications.rs` |
| Unread title and macOS dock badge | `crates/ui/src/{shell,platform}.rs` |
| Discovery and invite state | `crates/ui/src/discovery.rs` |
| Flock search and join orchestration | `crates/app/src/onboarding.rs` |
| Gateway frames and token redaction | `crates/api/src/protocol/gateway.rs` |
| Gateway connection, heartbeat, resume | `crates/gateway/src/{client,heartbeat,session}.rs` |
| Backoff, sequencing, close policy | `crates/gateway/src/{backoff,sequence,close}.rs` |
| Gateway bootstrap and shell status | `crates/app/src/gateway.rs` |
| Shell navigation and layout state | `crates/ui/src/shell.rs` |
| Shell view, keyboard actions | `crates/ui/src/views/shell.rs` |
| Connection banner and channel row | `crates/ui/src/components/{connection_banner,channel_item}.rs` |
| GPUI components and onboarding | `crates/ui/src/` |
| Runtime bridge, app wiring, shell hand-off | `crates/app/src/{services,onboarding}.rs` |

**Pending (C13).** Will validate the complete map and add packaging, update,
and release details. Current crate responsibilities are in
[`docs/architecture.md`](docs/architecture.md).

## 20. Glossary

**Pending (C13).** Will define nest, flock, identity, user ID, gateway session,
resume, discovery metadata, embed, outbox, and other terms used by the spec.

## 21. AI usage guide

**Pending (C13).** Will include a suggested prompt that requires the pinned spec
to be treated as normative and forbids inventing wire behavior. Until then:

- Read `AGENTS.md` and the pinned `spec/` before writing client code.
- Never invent endpoints, opcodes, fields, or event names.
- Ignore unknown fields and events.
- Keep private keys and tokens out of prompts and logs.
