# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C03 shell and navigation)

## Hand-off

- **Last session:** 2026-12-09 — completed C03 (pure shell navigation model,
  connection banner and channel row components, responsive rail/sidebar/main
  layout, user panel, member column, keyboard shortcuts, onboarding-to-shell
  hand-off, GPUI test support, and docs).
- **Current chunk:** C03 — Shell and navigation. Status: **complete**.
- **Next chunk:** C04 — Gateway client. `plans/04-gateway.md` does not exist
  yet; create it from the chunk index in `docs/PLAN.md` before writing C04 code.
- **Exact next task:** create `plans/04-gateway.md`, then C04 task 1. Do not
  start C04 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  184 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. C03 CI has not reported yet at hand-off time; run it before assuming
  Linux/Windows are green. The GPUI `test-support` dev-dependency adds
  `git2`/`libgit2`, `backtrace`, and X11/Wayland feature edges to test builds,
  so Linux and Windows CI are the first places to check.
- **Git:** main has the C01/C02 history plus these C03 commits:
  - `feat(ui): add shell navigation state and GPUI test support`
  - `feat(ui): add connection banner, channel row, and shell theme layers`
  - `feat(ui): render the community shell with responsive navigation`
  - `feat: open the community shell from onboarding with keyboard navigation`
  - `docs: complete C03 shell and navigation hand-off`

### What works

- `huginn-ui::shell`:
  - `SessionProfile`, `ConnectionState`, `ShellStatus`, `ChannelKind`,
    `NestEntry`, `RoomEntry`, `ChannelEntry`, `ShellLayout`, and `ShellState`.
  - Selection is index-based until C04 supplies stable protocol IDs. Select by
    index, next/previous nest and channel with wraparound, member toggle, nest
    list replacement with clamped selection, and status/connection setters.
  - Channel `type` parsing follows the open schema: `text`, `voice`, `video`,
    and preserved unknown values.
  - Responsive breakpoints: rail 56/64/72 px and sidebar 190/220/240 px at
    <720, <900, and >=900 px; the 220 px member column is only available at
    >=900 px. The default 960 px window therefore shows members.
- `huginn-ui` components and theme:
  - `ConnectionBanner` for online (silent), connecting, reconnecting, offline,
    and incompatible states.
  - `ChannelItem` with kind glyphs, selection, hover, click, unique element key,
    and unknown-kind preservation.
  - New `Theme::rail` and `Theme::content` layers with contrast tests in both
    palettes.
- `huginn-ui::views::shell`:
  - Nest rail with selection ring, channel sidebar with room groups, main pane
    header/topic, user panel, optional member column, and connection banner.
  - Explicit empty (no nest, no channels, pick a channel, no messages), loading,
    and error states with stable debug selectors for tests.
  - GPUI actions and bindings: `alt-up`/`alt-down` previous/next channel,
    `ctrl-alt-up`/`ctrl-alt-down` previous/next nest, `ctrl-shift-m` toggle
    members. The root tracks focus so actions dispatch while the shell is open.
- Onboarding hand-off:
  - `OnboardingIntent::Continue` now carries a `SessionProfile`.
  - The app replaces the onboarding window root with `ShellView` and focuses it.
  - The signed-in screen says “Open shell” instead of the C02 placeholder.
- GPUI test support:
  - `gpui` with `test-support` is a dev-dependency of `huginn-ui` and
    `huginn-client`.
  - Window-level tests render the shell, assert panel bounds and responsive
    widths, drive loading/error/empty states, and dispatch real keystrokes
    through the keymap.
  - An app-level test proves `OnboardingIntent::Continue` replaces the root with
    `ShellView`.
- Process smoke test: `target/debug/huginn-client` with
  `HUGINN_KEY_STORE=file` and a temporary data directory stayed alive for six
  seconds, logged the expected startup line, and produced no panic.

### What is broken or stubbed

- The shell always opens with `ConnectionState::Offline`, one nest, and no
  rooms or channels. C04/C05 hydrate it. The no-channels state is deliberate,
  not an error.
- Add-nest (`+`) and settings `⚙` are disabled until C07/C12. The member column
  always shows “No members loaded yet.”
- Text channels show “No messages yet”; voice/video/unknown channels show
  placeholders. Chat, voice, and video are not started.
- A restored session still stops on the signed-in screen; the user clicks
  **Open shell**. Auto-entering the shell on resume is not implemented.
- `RootView` is still the static C01 view and is no longer used by the app.
- Keyboard shortcuts depend on the shell root retaining focus. The app focuses
  the root immediately after the hand-off. Accessibility and remappable binds
  are C12 work.
- No interactive click-through of the real window was performed. Coverage is
  the GPUI window tests plus process startup. A manual smoke test on macOS,
  Linux, and Windows is still worthwhile.
- CI for C03 is pending. The test-support feature is the main new
  cross-platform risk.
- Automatic token refresh is still not scheduled; C04 should refresh before the
  gateway connect.

### Traps and environment quirks

- **GPUI is pinned to `=0.2.2`.** Do not upgrade without an ADR.
- **GPUI test support needs the `test-support` feature.** `TestAppContext` and
  `#[gpui::test]` are only compiled when the dev-dependency enables it; the
  feature is already set in both `crates/ui/Cargo.toml` and
  `crates/app/Cargo.toml`. Do not remove it or the window tests stop compiling.
- **`VisualTestContext::debug_bounds` needs `debug_selector`, not just `.id()`.**
  The selector map is populated only for elements that call
  `.debug_selector(|| "...".to_owned())`. The shell adds stable selectors such
  as `huginn-nest-rail`, `huginn-channel-sidebar`, `huginn-main-pane`,
  `huginn-members-panel`, `huginn-user-panel`, and the content-state selectors.
- **`debug_bounds` is an accumulating map in GPUI 0.2.2.** `Frame::clear` does
  not remove old selectors, so a test cannot prove an element disappeared by
  asserting `debug_bounds(key).is_none()` after it has appeared once. Assert
  the new state exists and/or check widths of visible panels instead. This bit
  the first responsive tests.
- **`Window::draw` is required in tests.** `window.refresh()` alone does not
  replace `rendered_frame`; the test helper calls `window.draw(cx)` explicitly.
  Use `let _ = window.draw(cx);` to silence the must-use result.
- **Actions need focus.** `bind_shell_keys` only registers bindings; dispatch
  goes through the focused node. The app calls `window.focus` with the shell
  focus handle after `replace_root`, and tests do the same before
  `simulate_keystrokes`.
- **`.on_click` needs an interactive/id'd element.** A plain `Div` chain
  without `.id()` does not expose the click helpers. Attach hover/click to the
  id'd row, not an inner layout div.
- **`api.base_url` already includes `/api/v1`.** Join relative `auth/...` paths
  against it; do not append `/api/v1` twice.
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor.
- **User IDs are not derived from public keys.** `usr_` is a per-nest ULID.
- **Discovery is `/.well-known/huginn`.**
- **Never update the onboarding view synchronously from an intent handler.**
  Spawn work and update through the weak entity. See ADR 0002.
- **`SharedString::as_deref()` is not `&str`;** it derefs to the internal
  `ArcCow`. Use `.as_str()` or `.as_ref()`.
- **Button element IDs are derived from label + variant.** Keep labels unique
  per screen. `ChannelItem` IDs include the caller-provided key.
- **`SecretStoreSlot` must be installed before any vault call.**
- **Encrypted vault defaults:** Argon2id 64 MiB, t=3, p=1; tests use 8 MiB, t=1.
  Minimum passphrase length is 8 characters.
- **Keyring features are enabled for all platforms.** Linux CI needs the
  installed Wayland/X11/fontconfig/dbus packages already listed in the workflow.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
- On macOS, current terminal runs report future-incompat warnings from
  dependency crates (`block`, `proc-macro-error2`). They do not fail the build.
- The Metal Toolchain is missing on this machine; keep GPUI's
  `runtime_shaders` feature unless ADR 0001 changes.

### Commands

```bash
make dev
make test
make lint
make check
make sync-spec
HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
cargo test -p huginn-identity
cargo test -p huginn-api
cargo test -p huginn-ui
cargo test -p huginn-client
cargo test -p huginn-ui views::shell
cargo test -p huginn-client onboarding::tests::continue
```

### Open questions and gaps

- Should a restored session auto-enter the shell instead of stopping on the
  signed-in screen? C03 keeps the confirmation screen; changing it is UX polish.
- C04 must replace the index-based shell selection with stable nest/room/channel
  IDs from the gateway and cache. The current presentation model deliberately
  does not invent IDs.
- Should the member column default closed until presence exists? C03 defaults it
  open when the window is wide enough.
- There is no shortcut remapping or accessibility pass yet; C12 owns both.
- CI has not confirmed that the GPUI `test-support` feature builds on Linux and
  Windows. Check the first C03 run before assuming it is green.
- No unresolved protocol gaps. C03 adds no wire behavior.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01 + C02 + C03 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding view; **Open shell** replaces it with the shell |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Discovery / version negotiation | implemented and tested |
| Auth / tokens / refresh method | implemented and tested |
| Onboarding UI | implemented; interactive flow not automated |
| Shell navigation | implemented; offline with no live channels |
| Shell visual components | rail, sidebar, main pane, user panel, members, banner |
| Keyboard shortcuts | actions + keymap, tested through GPUI dispatch |
| GPUI window tests | enabled with `test-support`; layout and key tests pass |
| Gateway / SQLite / chat | not started |
| CI | C03 run pending |
| Next chunk | C04 — gateway client |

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
- Created the C02 chunk file with five tasks.
- Added Ed25519 identities, BIP39 recovery phrase, canonical auth signing,
  keychain storage, Argon2id + XChaCha20-Poly1305 fallback, identity/session
  vaults, well-known discovery, version negotiation, and the auth client.
- Added the editable text input, onboarding view, app services, Tokio/GPUI
  bridge, startup resume, and docs/guide updates.
- Corrected stale `usr_` and well-known-path statements; implemented the
  `/api/v1`-prefixed `api.base_url` from the golden fixture.
- Inspected CI runs: fixed the Linux Wayland package name, added `libdbus-1-dev`,
  boxed the TOML parse error for the Windows clippy size lint, patched the
  broken `xattr` transitive dependency with `vendor/xattr`, and made the crash
  error-kind test cross-platform.
- Bound stored sessions to the owning public key and rejected cross-origin
  discovery URLs, so a nest document cannot relay credentials to another nest.
- `make check` green; 152 tests, 1 ignored. CI green on macOS, Linux, and
  Windows (run `48127749829`).

### 2026-12-09 — C03 shell and navigation
- Created `plans/03-shell-navigation.md` from the master plan with five tasks.
- Added `huginn-ui::shell`: session profile, connection/status states, open
  channel-kind parsing, nest/room/channel entries, responsive layout, and
  index-based selection with wrapping navigation.
- Added `ConnectionBanner`, `ChannelItem`, and the `rail`/`content` theme
  tokens with contrast and state tests.
- Built `ShellView`: nest rail, room/channel sidebar, main pane, user panel,
  optional member column, connection banner, and explicit empty/loading/error
  states.
- Added GPUI actions and bindings, root focus handling, and the
  `OnboardingIntent::Continue` profile payload.
- Wired the app to replace the onboarding root with the shell and wrote a
  window-level test that proves it.
- Enabled GPUI `test-support` dev-dependencies and added layout, resize,
  status-state, empty-state, and keystroke tests.
- `make check` green; 184 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.
