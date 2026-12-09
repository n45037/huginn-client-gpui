# C12 — Settings and notifications

Status: complete
Goal: add a persisted settings surface (account, audio, video, appearance, notifications, GIF, shortcuts, about), native desktop notifications with an unread badge, keyboard/accessibility improvements, and the supporting runtime plumbing.
Prerequisites: C11 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `CLIENT_GUIDE.md` §12, §15, `docs/adr/0003-gif-provider.md`, `docs/adr/0004-voice-audio.md`, and `docs/adr/0005-video.md`.

Normative reminders:

- Settings are local client state. Do not add a REST endpoint, gateway event, opcode, field, or nest-side preference store for this chunk.
- Never persist private keys, recovery phrases, access tokens, refresh tokens, or message contents in settings or logs. The GIF provider API key is an app key under ADR 0003, not a user secret; it may live in the local settings store, but never in a log, crash report, or notification.
- Tokens continue to live only in the keychain or encrypted-file vault. Logout and token clearing remain outside this chunk unless the settings UI only reads the current session.
- A notification may contain an author name and message text on the user's desktop. It must be off when disabled, must not fire for the active channel, must not notify the author's own messages, and must never be sent to a remote service.
- The theme and device choices are presentation/runtime settings only. They never authorize an action; the nest remains authoritative.
- Apply audio/video/notification settings at runtime where the existing workers allow it. A live voice session does not hot-swap devices; record that changing a device applies to the next join or the next toggle.
- GPUI is pinned to `=0.2.2`. It has no platform accessibility-tree API; implement focus, tab stops, labels, and keyboard navigation, and record the remaining screen-reader limitation instead of inventing a second UI framework.
- Never block the GPUI foreground thread with SQLite, device enumeration, or `notify-rust`. Persist and enumerate on Tokio/blocking tasks; marshal results back to entities.
- Never invent settings keys or wire values. The local schema is additive and versioned.

## Tasks (5 max)

- [x] **Task 1 — Settings model and persistence.**
  Add a pure `huginn-ui::settings` model with tabs, `SettingsValues`, dirty/saving/saved/error states, device/account/about data, and validation/clamping. Add app-side settings records in the existing SQLite `settings` table under one versioned key, load them at startup after the config file, merge them over config defaults, and persist saves atomically. Tests cover defaults, round trips, corrupt/unknown records, clamping, dirty tracking, and startup precedence.

- [x] **Task 2 — Settings UI and runtime apply.**
  Add a settings pane opened from the sidebar gear with Account, Audio, Video, Appearance, Notifications, GIF, Shortcuts, and About tabs. Wire Save/Reset/Close, theme switching, GIF provider/key/autoplay, audio/video device choices, notification toggles, and read-only session/about/log paths. Add `ShellIntent` and app-worker plumbing to persist and apply values; push updated audio/video configs to the voice worker. Tests cover tab navigation, editing/saving, theme and GIF application, and shell rendering selectors.

- [x] **Task 3 — Native notifications and unread badge.**
  Add a background notifier using `notify-rust` behind a testable policy. Emit an incoming-message update only for created messages in inactive channels, skip the author's own messages, and notify through a non-blocking queue when enabled. Track total unread and show it in the window title, with a macOS dock badge where the safe GPUI/objc2 APIs allow it. Tests cover policy decisions, disabled behavior, unread totals, and badge formatting.

- [x] **Task 4 — Keybinds and accessibility.**
  Add `Cmd/Ctrl+,` to open settings, extend Escape to close the pane, add settings-tab keyboard shortcuts, and publish a shortcut catalog in the settings UI. Add focus/tab stops to settings controls, accessible labels/tooltips, and a clear keyboard path through the pane. Record the GPUI 0.2.2 screen-reader limitation. Tests cover the new actions, tab selection, close behavior, and focusable controls.

- [x] **Task 5 — Docs and verification.**
  Update `CLIENT_GUIDE.md` §15/§17, `docs/PLAN.md`, `docs/architecture.md`, `docs/security.md`, ADR 0006 (settings persistence and notification policy), README, and `docs/PROGRESS.md`. Run `make check`, a process smoke test, and record any platform notification, accessibility, or live-device gaps. Stop before C13.

## Acceptance criteria

- The settings pane opens from the sidebar gear and `Cmd/Ctrl+,`, closes with Escape, and supports all listed tabs without blocking the foreground.
- Appearance, GIF, audio, video, and notification settings save to the local store, survive a restart, and reach the existing services/workers. Invalid or corrupt records fall back safely.
- Theme changes repaint the app; GIF provider/key/autoplay changes reach the next GIF search; audio/video choices reach the next join or capture toggle.
- Desktop notifications fire only for enabled, inactive-channel, non-self messages and never when disabled. Total unread appears in the window title and, where supported, the macOS dock badge.
- Settings controls have a keyboard path and labels; the GPUI accessibility limitation is recorded, not hidden.
- No private key, token, message content, or provider key appears in logs, crash reports, or non-user-requested output.
- `make check` is green, every touched source file has the AGPL header, the guide is updated, and no protocol value was invented.

## Verification

- `make check` — green locally on macOS arm64; 476 tests, 1 ignored.
- `cargo test -p huginn-ui settings` — settings model defaults, JSON round
  trips, sanitization, tab cycling, dirty/reset, steppers, GIF cycles,
  shortcut catalog, and provider-key redaction.
- `cargo test -p huginn-ui settings_pane` / `settings_shortcut` — pane render,
  tab selection, save intent, Escape close, and keyboard actions.
- `cargo test -p huginn-client settings::` — config mapping, store round trip,
  corrupt-record fallback, sanitization, persisted-over-config precedence, and
  service config conversion.
- `cargo test -p huginn-client notifications::` — policy, disabled queue,
  bounded/flattened body, and enabled queue acceptance.
- Process smoke test with `HUGINN_KEY_STORE=file` and a temporary data
  directory. The process stayed alive for six seconds and logged no panic.
- No live desktop notification, macOS dock badge, screen reader, or OS
  permission prompt was exercised. Windows/Linux native badges, account
  sign-out, typed numeric settings fields, and a true update check remain
  recorded gaps.

## Stop rule

Do not start C13. Update `docs/PROGRESS.md` with a complete hand-off and stop.
