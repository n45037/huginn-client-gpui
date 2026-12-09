# C15 — Discord-style interface and nest discovery

Status: complete
Goal: make the shell read like Discord, turn the disabled rail plus button into
a working add-nest flow, and let a signed-in identity join or switch nests
without restarting the client.
Prerequisites: C14 complete; flock search and session authentication already
exist in onboarding; `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, `docs/PROGRESS.md`,
`docs/architecture.md`, `CLIENT_GUIDE.md` sections 3, 4, 5, and 9, this file.

## Tasks (4 max)

- [x] **Task 1 — Discord-style shell refresh.** Move both themes to a
  charcoal/blurple palette, reshape the nest rail and selection indicator,
  simplify the sidebar header and user panel, add a channel-header member
  toggle, and rebuild the composer as a single raised control.
- [x] **Task 2 — Add-nest screen and flock discovery.** Make the rail plus open
  an in-shell add-nest screen with URL + invite join, flock search/sort/results,
  and inline flock add/remove controls. All work is emitted as `ShellIntent`
  values; the view never performs I/O.
- [x] **Task 3 — Remembered nests and custom joins.** Persist a public
  `KnownNest` list (origin and name only), show it in the rail, and switch
  active nests by re-authenticating the portable identity. Reuse the existing
  challenge/verify flow, carry registration through the shell, and stop the
  previous gateway cleanly.
- [x] **Task 4 — Tests, docs, and hand-off.** Add model/widget tests for the
  rail and add-nest intents, app service persistence tests, update the guide and
  architecture notes, run `make check` and `make docs-check`, and write the
  hand-off.

## Acceptance criteria

- The rail plus is enabled and opens a usable add-nest screen.
- Flock search shows merged results, per-flock health, and partial failures.
- A URL join works with zero flocks configured; an invalid URL fails in the
  add-nest screen without blocking the foreground thread.
- A new identity on a nest reaches a username step and can finish registration
  from the shell.
- Remembered nests persist across restarts as origin + display name only; no
  tokens are written to the known-nest setting.
- Switching a rail item re-authenticates the current identity and opens a fresh
  shell/gateway; the old gateway is stopped.
- `make check` and `make docs-check` pass.

## Stop rule

Stop after the C15 hand-off.
