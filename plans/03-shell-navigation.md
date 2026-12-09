# C03 — Shell and navigation

Status: complete
Goal: replace the post-auth placeholder with a native community shell that a user can navigate by mouse and keyboard, with a nest rail, room/channel sidebar, user panel, main pane, connection banner, responsive layout, and explicit empty, loading, and error states.
Prerequisites: C02 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/adr/0001-gpui-version.md`, `docs/adr/0002-tokio-gpui-bridge.md`, and the pinned spec for the shapes the shell will eventually display (`spec/schemas/nest/channel.yaml`, `spec/schemas/nest/room.yaml`, `spec/schemas/nest/nest-info.yaml`).

Normative reminders:

- C03 performs no network or database I/O. The gateway (C04) and the local cache (C05) hydrate the shell later.
- Do not invent wire fields, endpoints, or events for the shell. The shell's view models are local presentation state.
- Channel `type` is open: `text`, `voice`, and `video` are known v1 values; unknown values render as an unknown channel kind instead of failing.
- The nest name in the rail comes from the authenticated session or the discovery document. No new account service is involved.
- Keyboard shortcuts use GPUI actions and must be documented in `CLIENT_GUIDE.md` once they exist.

## Tasks (5 max)

- [x] **Task 1 — Shell state and navigation.**
  Add a pure, testable shell model to `huginn-ui`: `SessionProfile`, `NestEntry`, `RoomEntry`, `ChannelEntry`, `ChannelKind`, `ShellStatus`, `ShellLayout`, and `ShellState`. Selection is index-based until the gateway supplies stable protocol IDs. Implement select by index, next/previous nest, next/previous channel, member-panel toggle, and connection/status setters with clear no-op behavior for empty lists. Tests cover wrapping, invalid indices, nest changes resetting the channel selection, unknown channel kinds, member visibility at each layout breakpoint, and status transitions.

- [x] **Task 2 — Shell components and theme tokens.**
  Add a reusable `ConnectionBanner` with online, connecting, reconnecting, offline, and incompatible states, plus a `ChannelItem` row with a text/voice/video/unknown glyph, selected state, hover state, and click intent. Add `rail` and `content` colors to `Theme` so the rail, sidebar, and main pane read as distinct layers in both palettes. Tests cover banner visibility/labels, accessible contrast on every new surface, channel kinds, and selected/hover behavior.

- [x] **Task 3 — Shell view layout and states.**
  Build `ShellView` from the model: nest rail with selection indicator, room/channel sidebar with group headings, main pane header and body, bottom user panel, optional member column, and connection banner. Render explicit empty (no nest, no channels, no channel selected), loading, and error states. Compute responsive widths from the window viewport: rail 56–72 px, sidebar 190–240 px, members only when the window is wide enough. The view is presentational and performs no I/O. Tests use GPUI's test support to render the view, assert layout bounds at wide and compact widths, and verify that empty/error content is present.

- [x] **Task 4 — Keyboard shortcuts and app wiring.**
  Add GPUI actions and key bindings for previous/next channel (`alt-up` / `alt-down`), previous/next nest (`ctrl-alt-up` / `ctrl-alt-down`), and member-panel toggle (`ctrl-shift-m`). Route the onboarding `Continue` intent, carrying the signed-in profile, into `Window::replace_root` with the shell and focus the shell root. Keep the onboarding flow for first run and restored sessions. Tests cover action dispatch through the keymap and the onboarding intent payload.

- [x] **Task 5 — Docs and verification.**
  Update `CLIENT_GUIDE.md` with the shell/navigation model, keyboard shortcuts, and the rule that channel hydration belongs to the gateway/cache chunks. Update `docs/PLAN.md` status and `docs/PROGRESS.md` hand-off, including the GPUI `test-support` dev-dependency and any platform risk. Run `make check` and smoke-test the app: complete or restore onboarding, enter the shell, switch nests/channels, and toggle members. Record remaining stubs (no live channel data until C04/C05, disabled add-nest/settings actions).

## Acceptance criteria

- After authentication or a restored session, `Continue` replaces the onboarding root with the community shell.
- The shell shows the nest rail, channel sidebar, selected channel header or an explicit empty state, user panel, and a connection banner when not online.
- Empty, loading, and error states are distinct and do not pretend that data exists.
- Mouse selection and the documented keyboard shortcuts change nest/channel selection without blocking the foreground thread.
- The layout adapts to compact and wide windows; the member column disappears when there is not enough room.
- Every new or modified source file carries the AGPL header, `make check` is green, and no wire behavior or protocol values were invented.

## Verification

- `make check` — green locally on macOS arm64; 184 tests, 1 ignored.
- `cargo test -p huginn-ui` — 76 passed.
- `cargo test -p huginn-client` — 25 passed.
- GPUI window tests — core panels, compact resize, status states, empty state,
  and keyboard dispatch pass.
- App test — `OnboardingIntent::Continue` replaces the root with `ShellView`.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds in file key-store mode and produced no panic.
- CI — pending at hand-off; the GPUI `test-support` feature is the main new
  cross-platform risk.
- `git status` clean after the final task commit.

## Stop rule

Do not start C04. Update `docs/PROGRESS.md` with a complete hand-off and stop.
