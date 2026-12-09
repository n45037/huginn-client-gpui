# ADR 0006 — Settings persistence, notifications, and accessibility

Status: accepted
Date: 2026-12-09
Supersedes: none

## Context

C12 adds a settings surface for appearance, audio, video, notifications, GIF,
account information, shortcuts, and build/about information. The client already
has a config file and environment overrides for startup, a SQLite `settings`
table used by discovery, and no native notification or unread-badge path.
Notification bodies contain author names and message text, so they need an
explicit policy. GPUI 0.2.2 has focus and tab stops but no platform
accessibility tree.

## Decision

- **Persistence.** The app stores one versioned JSON `SettingsValues` record
  under `settings.v1` in the existing SQLite `settings` table. The config file
  and environment remain startup defaults; a valid persisted record overrides
  them. Every loaded/saved record is sanitized (theme, provider names, filters,
  bitrate and dimension bounds, empty device IDs). A missing or corrupt record
  falls back to the config without echoing its contents.
- **Apply.** Saving updates the settings record, service configurations, the
  GPUI theme global, the GIF provider/autoplay state, and the voice worker's
  next-join defaults. Audio/video device changes do not hot-swap a live voice
  session; they apply on the next join or capture toggle. A failed save leaves
  the pane open with a safe error and does not apply partial values.
- **Sensitive values.** Private keys, recovery phrases, and bearer tokens are
  never part of settings. The GIF provider API key is an app key under ADR
  0003 and may live in the local settings record, but it is never logged,
  included in a crash report, or sent anywhere except the provider.
- **Notifications.** Desktop notifications use `notify-rust` on a dedicated
  queue thread so D-Bus and the platform notification center never block the
  UI or Tokio workers. A notification is accepted only when the user toggle is
  on, the message was newly created, the author is not the local user, and the
  message is not in the currently selected channel. Bodies are flattened and
  capped at 200 characters. Nothing is sent to the nest or an analytics
  service, and acceptance is not logged.
- **Unread badge.** The shell title shows `Huginn (N)` for the sum of advisory
  channel unread counts. macOS also sets the dock tile badge through safe
  `objc2-app-kit` calls on the main thread. Windows and Linux use the title
  only; a taskbar/Unity badge is a follow-up.
- **Keyboard and accessibility.** `Cmd/Ctrl+,` opens settings, Escape closes
  it, `Cmd/Ctrl+S` saves, `Cmd/Ctrl+Shift+R` resets, `Ctrl+Alt+Left/Right` and
  `Cmd/Ctrl+Shift+1…8` move between tabs. The GIF provider key is a focusable
  text field and the settings catalog documents the bindings. Controls keep
  text labels/tooltips. GPUI 0.2.2 does not expose a platform accessibility
  tree, so screen-reader support is recorded as limited rather than faked.

## Consequences

- Persisted UI settings win over the config file and environment at startup.
  This is intentional for user-edited preferences; a future revision may add a
  "reset to config" action.
- Settings are local to one installation. There is no account sync.
- A corrupt settings row degrades to config defaults; the user can re-save.
- Native notifications depend on the OS permission and notification service.
  Failures are logged without message content and do not affect chat.
- The macOS dock badge is implemented; Windows/Linux native badges remain a
  follow-up. The window title works everywhere.
- Sign-out, password recovery, and account-portable identity controls are not
  part of this ADR and remain future work.
- Full screen-reader semantics require a GPUI upgrade or a platform adapter;
  the current keyboard path is an explicit best effort.

## References

- [Settings model](../../crates/ui/src/settings.rs)
- [Persistence](../../crates/app/src/settings.rs)
- [Notifications](../../crates/app/src/notifications.rs)
- [Security](../security.md)
- [Architecture](../architecture.md)
- [GIF provider ADR](0003-gif-provider.md)
