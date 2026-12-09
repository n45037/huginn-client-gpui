# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C09 GIF picker and provider integration)

## Hand-off

- **Last session:** 2026-12-09 — completed C09 (provider-neutral `huginn-gif`
  with Klipy default and Giphy fallback, validated search/trending pages,
  `[gif]` config/env overrides, composer GIF picker with attribution and
  selected-GIF chip, `gif` message embeds, autoplay placeholder/reveal, and
  Tokio provider orchestration).
- **Current chunk:** C09 — GIF picker and provider integration. Status:
  **complete**.
- **Next chunk:** C10 — Voice. `plans/10-voice.md` does not exist yet; create it
  from the chunk index in `docs/PLAN.md` before writing C10 code.
- **Exact next task:** create `plans/10-voice.md`, then C10 task 1. Do not start
  C10 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  380 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. CI for C05–C09 has not reported yet at hand-off time; run CI before
  assuming Linux/Windows are green. Cross-platform risk: the new provider HTTP
  client uses the same `reqwest`/rustls stack as the REST client, and message
  GIFs use GPUI's remote image loader.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; the log showed
  `gif_provider="klipy"` and `gif_autoplay=true`, with no panic, key, or
  provider URL.
- **Git:** main has the C01–C08 history plus these C09 commits:
  - `feat(gif): add Klipy and Giphy provider adapters`
  - `feat(ui): model GIF embeds and picker state`
  - `feat(ui): add the GIF picker and embed rendering`
  - `feat: wire GIF providers into config and chat sends`
  - `fix(config): redact the GIF provider key from debug output`
  - `fix: construct the GIF provider client on Tokio`
  - `docs: complete C09 GIF picker hand-off`

### What works

- `huginn-gif`:
  - `GifClient` with typed `GifError` (`MissingKey`, `Unauthorized`,
    `RateLimited` with `Retry-After`, `Unavailable`, `InvalidResponse`,
    `Network`, `InvalidRequest`), safe user messages, and redacted debug output.
  - Klipy native adapter: `/api/v1/{app_key}/gifs/{search|trending}` with
    `page`, `per_page`, `q`, `content_filter`; nested `file.{md,hd,sm}` parsing
    and `has_next`/`current_page` pagination.
  - Giphy native adapter: `/v1/gifs/{search|trending}` with `api_key`, `limit`,
    `offset`, `rating`, `lang`; `downsized`/`fixed_height`/`original` media,
    static previews, and offset pagination.
  - HTTPS-only media validation without credentials; bounded titles, ratings,
    provider IDs, dimensions, and URLs; malformed items are skipped.
  - 10-second timeout, no redirects, and a 2 MiB response cap.
  - 19 unit tests with `wiremock`, including missing keys, 401, 429,
    5xx/outage, malformed/oversized bodies, insecure media, and key redaction.
- `[gif]` configuration:
  - `provider = "klipy"|"giphy"`, `api_key`, `content_filter`, `rating`,
    `autoplay` with defaults (`klipy`, empty key, `medium`, `pg-13`, `true`).
  - `HUGINN_GIF_PROVIDER`, `HUGINN_GIF_API_KEY`, `HUGINN_GIF_CONTENT_FILTER`,
    `HUGINN_GIF_RATING`, and `HUGINN_GIF_AUTOPLAY` overrides.
  - Invalid providers or non-boolean autoplay values fail startup with a typed
    config error. An empty key is valid and yields setup instructions.
- `huginn-ui`:
  - `ChatEmbed` on messages and a pure `GifPickerState` with open/close,
    trending/search tab, query, loading/ready/error states, page cursor,
    attribution, selected GIF, and per-message reveal state.
  - Composer GIF button opens a picker with the required `Search KLIPY`
    placeholder, Trending/Search tabs, result grid, loading/error/empty states,
    attribution, Load more, selected-GIF chip, and Escape/× dismissal.
  - `gif` embeds render the full provider URL when autoplay is on, or a Load
    placeholder when it is off. Unknown embed kinds are ignored. Image fallback
    text handles removed or unavailable media.
  - Sends are allowed with no text when a GIF is selected; the pending row and
    the `SendMessage` intent carry the embed.
- App orchestration:
  - `ShellIntent::GifSearch` is handled outside the chat worker; one Tokio task
    builds the configured `GifClient`, fetches search/trending (with cursor),
    and applies the page or safe error to the shell.
  - `gif.autoplay` and the provider-specific placeholder are applied when the
    shell opens.
  - Selected embeds map to `MessageEmbed`, go into `MessageCreateRequest.embeds`,
    the outbox payload, the cache, gateway/cached message rendering, and are
    revalidated by the protocol layer.
  - Provider keys are never logged; request URLs are not logged.
- Retained from C05–C08: cache/outbox, chat, members/presence/typing, unread,
  multi-flock discovery/invite flows, attachments, reactions, and safe links.

### What is broken or stubbed

- No live Klipy or Giphy request was made in this session. Coverage is wiremock
  plus local UI tests; a real-key smoke test is still needed before release.
- There is no settings UI for the provider, key, rating/filter, or autoplay.
  C09 is config/env only; C12 owns the settings screen.
- No provider key is baked into official builds yet. The default is empty and
  bring-your-own-key.
- Picker pagination is a Load more button; the UI test suite covers opening,
  search intents, selection, and sending, but not a second page.
- Message GIF media is loaded by GPUI's remote image loader from the validated
  HTTPS `url`; the `huginn-gif` reqwest limits apply to provider JSON, not to
  GPUI's media fetch. There is no client-side media byte cap or redirect policy
  for the rendered image beyond the embed URL validation.
- Removed or expired media falls back to text; it is not retried or replaced.
- Only GIF search/trending is implemented. Stickers, clips, categories,
  autocomplete, and provider register-share/report calls are not.
- GIF edits are not exposed. A message update can replace embeds on the wire,
  but the composer has no "edit GIF" path; editing a message clears the
  selected GIF.
- Channel/room gateway events are still not applied; the sidebar refreshes only
  on a full resync.
- Chat REST calls still do not refresh an access token on `401 token_expired`.
- Resume state is still process-local; gateway resume tokens do not survive
  restart.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **Provider keys are app keys, but still redact them.** Klipy puts the key in a
  URL path segment. Never log provider request URLs, error responses, or debug
  output containing the key. `GifClient`'s manual `Debug` prints `<redacted>`.
- **Never send the nest bearer token to a provider.** Provider calls carry only
  the app key and search parameters.
- **Only absolute HTTPS media may be stored or rendered.** Reject credentials,
  `http`, `data`, `file`, relative URLs, control characters, and over-long
  values. Invalid provider items are skipped, not repaired.
- **No provider media persistence.** Provider bytes are never written to
  SQLite, the cache, or disk; only embed metadata is stored.
- **A GIF embed is all-or-nothing on the wire.** For `type: "gif"`, the nest
  expects `provider`, `provider_id`, `preview_url`, `width`, `height`, `title`,
  and `rating` (title/rating may be null). Do not send a partial embed.
- **Klipy IDs arrive as JSON numbers.** Convert them to strings for
  `provider_id`; do not assume `u64` formatting matches the provider's stable
  string.
- **Empty message text is valid with embeds.** `MessageCreateRequest` validates
  content/embeds/attachments together; do not add a text sentinel for GIF-only
  sends.
- **Autoplay is a privacy setting.** When `gif.autoplay` is false, do not render
  the message GIF URL at all; show the placeholder until the user reveals that
  exact embed. Opening the picker is an explicit action and may load thumbnails.
- **GPUI remote `img` can fail on 404/removal.** Always provide a fallback; the
  test HTTP client returns 404, so UI tests must not assert that an image body
  loaded.
- **`debug_bounds` accumulates in GPUI 0.2.2.** Do not assert that a selector
  disappeared after it appeared; assert state or use a fresh window.
- **Provider result order is part of the terms.** Do not reorder or interleave
  results; render the page as returned.
- **Giphy and Klipy use different rating fields.** Klipy uses
  `content_filter`; Giphy uses `rating`. Keep both in config and map the right
  one per adapter.
- **The HTTP response body is capped at 2 MiB.** Do not switch to
  `response.json()` without preserving the cap; provider JSON is untrusted.
- **SQLite is bundled and synchronous.** Perform cache/settings writes on
  blocking Tokio tasks, never on the GPUI foreground thread.
- **Schema v2 is additive.** `migrate` runs each version step in order.
- **Message order is `(created_at, message_id)`.** Never sort by ULID.
- **Gateway acknowledgement belongs to the chat worker.** Durable and stateful
  events are acked after cache/UI application; unknown events are acked
  immediately.
- **Presence has no timestamp or version field.** Apply in gateway order, last
  event wins; clear only on fresh `READY`.
- **Typing expiry is a wall-clock check.** Drop already-expired events and reap
  on the one-second ticker.
- **Member events are full replacements.** Upsert by user ID.
- **GPUI test support needs the `test-support` dev-dependency.**
- **Gateway v1 has no `RESUME`/`RESUMED` opcode.** Resume is
  `IDENTIFY.d.resume_token`; `READY.resumed == false` triggers refetch/reset.
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor.
- **`SecretStoreSlot` must be installed before any vault call.**
- **GPUI is pinned to `=0.2.2`.** Keep `runtime_shaders`.
- `cargo fmt --all -- --check` must pass; the Makefile runs it before clippy.
- macOS terminal runs report future-incompat warnings from `block` and
  `proc-macro-error2`; they do not fail the build.

### Commands

```bash
make dev
make test
make lint
make check
make sync-spec
HUGINN_KEY_STORE=file HUGINN_DATA_DIR=/tmp/huginn-data cargo run -p huginn-client
HUGINN_GIF_PROVIDER=klipy HUGINN_GIF_API_KEY=... cargo run -p huginn-client
cargo test -p huginn-gif
cargo test -p huginn-client
cargo test -p huginn-ui
cargo test -p huginn-client config::tests::gif
cargo test -p huginn-ui chat::tests::gif
cargo test -p huginn-ui views::shell::tests::gif
```

### Open questions and gaps

- Should the provider key/settings move into the SQLite settings table and the
  C12 settings screen, or stay in `config.toml`? Current precedence is
  built-in defaults → TOML → `HUGINN_GIF_*`.
- Should official builds bake in a project key? The ADR allows it without
  changing the client boundary, but no build-time key path exists yet.
- Should message media be fetched through the app with a byte cap and redirect
  policy, instead of GPUI's remote image loader? That would make removal and
  size handling stricter but adds an in-memory image pipeline.
- Should the picker paginate automatically on scroll, or is Load more enough
  for v1?
- Should `gif.autoplay` default to false for stricter privacy? It is true now,
  matching common chat clients, with a documented opt-out.
- Is a provider register-share/analytics call required by Klipy/Giphy terms for
  this client? The current integration sends no share events.
- Where should channel/room gateway events be applied? The sidebar sync still
  has no owner.
- Should chat REST calls refresh an access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth?
- Where should cross-restart gateway resume state live?
- CI has not yet run the new provider HTTP code on Linux and Windows.
- No unresolved protocol gaps. The `gif` embed and message create behavior use
  the pinned contract as-is; the provider APIs are implementation choices, not
  protocol.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C09 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → discovery → shell → chat + members |
| Identity / recovery phrase | implemented and tested |
| Keychain / encrypted fallback | implemented; real-keychain test ignored |
| Nest discovery / version negotiation | implemented and tested |
| Flock discovery / multi-flock search | implemented; first page per flock |
| Invite-code join | implemented; no invite URL format in v1 |
| Auth / token refresh | login/register/refresh tested; gateway pre-connect refresh |
| Shell navigation | implemented; channel IDs and live room/channel lists |
| Gateway lifecycle | handshake, heartbeat, dispatch order, resume, backoff |
| SQLite cache | schema v2: rooms, channels, messages, members, roles, read states, unread counts, outbox, drafts, settings |
| Chat UI | virtualized timeline, grouping, composer, edit/delete, unread divider |
| Outbox / optimistic sends | implemented; retries while gateway is online |
| Gateway application | message/room/member/reaction/prune events, presence, typing; ack after application |
| Members / presence / typing | implemented: grouped list, role colors, profile card, typing expiry, unread badges |
| Attachments | uploads with progress/cancel, drop/paste, previews, lightbox, file cards/save |
| Reactions | pills, quick picker, REST toggles, gateway events |
| Links | https-only external open |
| GIFs | Klipy default, Giphy fallback, picker search/trending, embeds, autoplay setting |
| Voice / video | not started |
| Settings UI | not started |
| CI | C05–C09 runs pending |
| Next chunk | C10 — Voice |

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
- Added Ed25519 identities, BIP39 recovery phrase, canonical auth signing,
  keychain storage, Argon2id + XChaCha20-Poly1305 fallback, identity/session
  vaults, well-known discovery, version negotiation, and the auth client.
- Added the editable text input, onboarding view, app services, Tokio/GPUI
  bridge, startup resume, and docs/guide updates.
- Fixed Linux/Wayland packages, `libdbus-1-dev`, the Windows clippy size lint,
  and the `xattr` build; made the crash test cross-platform.
- Bound stored sessions to the owning public key and rejected cross-origin
  discovery URLs.
- `make check` green; 152 tests, 1 ignored. CI green on all three platforms
  (run `48127749829`).

### 2026-12-09 — C03 shell and navigation
- Added the pure shell model, connection banner, channel row, theme layers,
  responsive shell layout, keyboard shortcuts, and onboarding-to-shell hand-off.
- Enabled GPUI window tests.
- `make check` green; 184 tests, 1 ignored. CI green on all three platforms
  (run `48130289478`).

### 2026-12-09 — C04 gateway client
- Added gateway frame types, redacted tokens, jittered backoff, sequence gate,
  heartbeat watchdog, close policy, session store, and the Tokio WebSocket loop.
- Added loopback handshake/resume/heartbeat-timeout tests.
- Wired app bootstrap, token refresh, and shell connection states.
- `make check` green; 228 tests, 1 ignored. CI green on all three platforms
  (run `48302744880`).

### 2026-12-09 — C05 text chat
- Created `plans/05-text-chat.md`.
- Added the SQLite cache with rooms, channels, messages, read states, outbox,
  drafts, settings, migrations, prune, and retry state.
- Added room/channel/message REST types and authenticated cursor routes.
- Added the chat timeline model, virtualized list, composer, message actions,
  unread divider, and shell protocol IDs.
- Added the Tokio chat worker: hydration, cached-first history, optimistic
  sends, outbox retry, edit/delete rollback, gateway message/prune application,
  `resumed: false` refetch, and ack-after-commit.
- `make check` green; 270 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — C06 members, presence, typing
- Created `plans/06-members-presence.md`.
- Added member/role/presence/typing wire types, validation, and authenticated
  member/role cursor routes.
- Bumped the local cache to schema v2 with members, roles, and advisory unread
  counts plus a verified v1→v2 migration.
- Added the pure member model, grouped member column with role colors and
  presence dots, profile card, typing indicator, and sidebar unread badges.
- Extended the chat worker to hydrate members/roles cache-first, apply
  member/role/presence/typing events before acknowledgement, expire typing, and
  reset ephemeral state on a full resync.
- `make check` green; 304 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — C07 discovery and invites
- Created `plans/07-discovery-invites.md`.
- Added flock well-known/listing/search types and a validated `FlockClient`
  with origin pinning and `v1` negotiation.
- Added `[discovery] flocks`/`HUGINN_FLOCKS`, settings-backed runtime flock
  persistence, and a pure merged discovery model.
- Added the onboarding discovery page: parallel multi-flock search, filters,
  sort, result cards, add/remove flock controls, and per-flock health.
- Carried invite codes from connect into registration and mapped closed,
  invalid, banned, incompatible, and unreachable errors.
- `make check` green; 331 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — composer send crash fix
- Fixed the GPUI "cannot update TextInput while it is already being updated"
  abort triggered by Enter or Send: the submit callback cleared the composer
  entity from inside the input's key handler. `TextInput::on_submit` now returns
  whether the value was accepted and the input clears itself; the Send button
  clears after `submit_composer` returns.
- Added component tests for accepted and rejected submits and a shell test that
  drives the real focus/type/Enter path.
- `make check` green; 349 tests, 1 ignored. No protocol-visible change.

### 2026-12-09 — C08 attachments and reactions
- Created `plans/08-attachments-reactions.md`.
- Added multipart upload, authenticated same-origin downloads, reaction
  add/remove routes, reaction event validation, and wiremock coverage.
- Added the chat attachment/reaction/upload/link model and composer state.
- Added image previews, lightbox, file cards, reaction pills/picker, upload
  chips with progress/cancel, drag-and-drop, paste-image, and https link
  rendering.
- Added app upload tasks, private preview/download writes, attachment IDs in
  the outbox, reaction event application, and OS link opening.
- `make check` green; 347 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.

### 2026-12-09 — C09 GIF picker and provider integration
- Created `plans/09-gif-picker.md`.
- Added `huginn-gif` with a provider-neutral client, Klipy native and Giphy
  native adapters, safe error typing, HTTPS/field validation, response caps,
  and 19 wiremock tests.
- Added `[gif]` config and `HUGINN_GIF_*` env overrides with provider/autoplay
  validation.
- Added `ChatEmbed`, selected-GIF picker state, message embeds, composer GIF
  button/picker, attribution, selected-GIF chip, autoplay placeholder/reveal,
  and Escape/× dismissal.
- Added app provider tasks, shell autoplay/placeholder wiring, and embed
  propagation through `ChatCommand::Send`, `MessageCreateRequest.embeds`, the
  outbox, cache, and message rendering.
- Added ADR 0003 (GIF provider default and key policy), filled
  `CLIENT_GUIDE.md` §11 and the embed parts of §10, and updated README, PLAN,
  architecture, and security docs.
- `make check` green; 380 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic or key. No live provider request was made; CI result pending.
