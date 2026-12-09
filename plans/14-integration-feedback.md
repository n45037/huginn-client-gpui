# C14 — Integration feedback

Status: in progress
Goal: adopt protocol `1.0.0-rc.2` and close the client-side integration gaps:
room/channel management, structure events, typing sends, and profile metadata.
Prerequisites: C13 complete; nest RC.2 exposes room/channel CRUD, profiles, and
the typing trigger; `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, `docs/PROGRESS.md`,
`docs/architecture.md`, `CLIENT_GUIDE.md` sections 6, 9, 10, 14, and 18, this
file.

## Tasks (4 max)

- [x] **Task 1 — RC.2 adoption and CI contract check.** Run `make sync-spec`,
  record `SPEC_SOURCE`, update the current-version docs, and add a protocol
  contract check to CI against the pinned tag.
- [x] **Task 2 — Room/channel and typing API.** Add typed create/update/delete
  requests, authenticated client methods, field validation, and wiremock tests.
- [x] **Task 3 — Servers settings and structure events.** Add a Server settings
  tab that creates/deletes rooms and text/voice channels, sends throttled typing
  indicators from the composer, and applies `room.*`/`channel.*` gateway events
  by refreshing the sidebar without resetting the active timeline.
- [x] **Task 4 — Guide, tests, and hand-off.** Update `CLIENT_GUIDE.md` and
  README where protocol-visible, run `make check`, `make docs-check`, exercise a
  local smoke test if possible, and update `docs/PROGRESS.md`.

## Acceptance criteria

- The vendored snapshot is `1.0.0-rc.2`; `SPEC_SOURCE` records its manifest.
- Room/channel create/update/delete match the pinned schemas and enforce
  validation before network calls.
- The Server tab is usable with a live nest, reports 403 safely, and never
  blocks the GPUI thread.
- `room.*` and `channel.*` dispatches refresh the sidebar; the active channel is
  preserved unless it disappeared.
- Composer edits send at most one typing request per three seconds per channel.
- `make check` and `make docs-check` pass.
- `CLIENT_GUIDE.md` documents the new REST operations and event handling.

## Stop rule

Stop after the C14 hand-off.
