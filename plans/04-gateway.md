# C04 — Gateway client

Status: complete
Goal: connect the signed-in client to the nest gateway over WSS, complete the HELLO/IDENTIFY/READY handshake, answer heartbeats, apply sequenced dispatches, reconnect with exponential backoff and resume, and feed connection/event updates into the GPUI shell.
Prerequisites: C03 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `docs/adr/0002-tokio-gpui-bridge.md`, and the pinned gateway contract (`spec/docs/gateway.md`, `spec/docs/errors.md` §5, `spec/asyncapi/gateway.v1.yaml`, `spec/schemas/gateway/{hello,identify,ready,heartbeat,dispatch}.yaml`).

Normative reminders:

- The pinned `spec/` snapshot is normative. Do not invent opcodes, fields, events, or close codes.
- v1 handshake is `HELLO` → `IDENTIFY` → `READY`. Resume is `IDENTIFY.d.resume_token`; acceptance is `READY.d.resumed`. There is no `RESUME`, `RESUMED`, `HEARTBEAT_ACK`, or `INVALID_SESSION` opcode.
- Authentication happens only in `IDENTIFY`. Tokens must never appear in the WebSocket URL, handshake headers, cookies, subprotocols, logs, or error strings.
- Every frame is one UTF-8 JSON text frame. Unknown server opcodes and unknown fields are ignored; malformed known frames are protocol errors.
- The client answers every server `HEARTBEAT` with the highest processed sequence. A missing liveness signal triggers a reconnect with resume.
- `DISPATCH.seq` must be applied in order. Duplicates and old sequence numbers are ignored; a gap must not be applied and triggers reconnect/resume or a REST resync.
- Resume failure is `READY.resumed == false`, not an error opcode. A fresh session refetches state through REST.
- Reconnect uses exponential backoff with jitter, starting at 1 second and capping at 60 seconds. `4002`, `4010`, `4001`, `4003`, `4000`, `1009`, and unknown `4xxx` codes are not auto-retried in a tight loop.
- `4009` requires at least a 10-second backoff.

## Tasks (5 max)

- [x] **Task 1 — Gateway protocol types.**
  Add `huginn-api` gateway types for `HELLO`, `IDENTIFY`, `READY`, `HEARTBEAT`, `DISPATCH`, client frames, redacted access/resume tokens, and unknown-op handling. Validate versions, session IDs, token lengths, heartbeat policies, sequence bounds, event names, and object payloads. Tests cover valid frames, unknown fields ignored, unknown server ops ignored, malformed frames rejected, token redaction, and IDENTIFY serialization.

- [x] **Task 2 — Gateway core state.**
  Add `huginn-gateway` errors, a jittered exponential `Backoff`, a sequence gate, a heartbeat watchdog, close-code policy, and an in-memory gateway session store for resume state and last acknowledged sequence. Tests cover backoff growth/cap/jitter bounds, in-order/duplicate/gap sequences, fresh vs resumed READY, watchdog deadlines, every documented close code, and monotonic acknowledgements.

- [x] **Task 3 — WebSocket connection loop.**
  Add a Tokio connection loop using `tokio-tungstenite` with rustls: connect, wait for `HELLO`, validate the selected version, send `IDENTIFY`, await `READY`, answer heartbeats, forward dispatches, detect liveness timeout, and reconnect with resume. Expose an event channel and a handle for acknowledgements and shutdown. Tests use a loopback fake gateway for handshake, heartbeat acknowledgement, resume after a drop, and terminal authentication failure.

- [x] **Task 4 — App wiring and shell updates.**
  Add an app-level gateway bootstrap that loads the stored session, refreshes an expired access token through REST before connecting, rediscovers the gateway URL and negotiated version, starts the gateway after the shell opens, acknowledges dispatches, and maps gateway status to the shell connection banner. Tests cover the expiry/refresh decision and status mapping without a live nest.

- [x] **Task 5 — Docs and verification.**
  Fill in `CLIENT_GUIDE.md` §7 (gateway lifecycle) and update §15, `docs/PLAN.md`, and `docs/PROGRESS.md`. Run `make check`, smoke-test the app process, and record remaining stubs: no SQLite cache, no channel/message hydration until C05, and no cross-restart resume persistence until the cache chunk. Stop before C05.

## Acceptance criteria

- A signed-in client completes the gateway handshake with a loopback or real nest and reports online only after a valid `READY`.
- `IDENTIFY` carries the access token and selected version, never the URL or a log line.
- Server heartbeats are acknowledged with the highest processed sequence within the advertised timeout.
- Dispatches are applied in sequence; duplicates are ignored, gaps stop application and trigger reconnect/resume.
- A dropped connection reconnects with backoff and the latest resume token; `resumed: false` is surfaced as a fresh sync requirement.
- Authentication, forbidden, incompatible-version, and revoked-session closes do not hot-loop.
- The shell banner reflects connecting, online, reconnecting, offline, and incompatible states.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no protocol values were invented.

## Verification

- `make check` — green locally on macOS arm64; 228 tests, 1 ignored.
- `cargo test -p huginn-api` — 58 passed, including 10 gateway frame tests.
- `cargo test -p huginn-gateway` — 25 unit tests plus 5 loopback WebSocket
  tests pass.
- `cargo test -p huginn-client` — 29 passed.
- `cargo test -p huginn-ui` — 76 passed.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds in file key-store mode and produced no panic.
- CI — pending at hand-off; the new gateway stack is the main cross-platform
  risk.
- `git status` clean after the final task commit.

## Stop rule

Do not start C05. Update `docs/PROGRESS.md` with a complete hand-off and stop.
