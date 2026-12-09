# PROGRESS.md — Huginn Client

Updated: 2026-12-09 by OpenCode (C07 discovery and invites)

## Hand-off

- **Last session:** 2026-12-09 — completed C07 (flock well-known/search types
  and client, multi-flock config and persistence, merged discovery model,
  onboarding flock search with filters and partial failures, direct-URL and
  invite-code joins, invite carry-over into registration, and actionable join
  errors).
- **Current chunk:** C07 — Discovery and invites. Status: **complete**.
- **Next chunk:** C08 — Attachments and reactions. `plans/08-attachments-reactions.md`
  does not exist yet; create it from the chunk index in `docs/PLAN.md` before
  writing C08 code.
- **Exact next task:** create `plans/08-attachments-reactions.md`, then C08 task 1.
  Do not start C08 in this session.
- **Build/test:** `make check` is green locally on macOS arm64 with Rust 1.99.0.
  329 tests pass, 0 fail, 1 ignored (real OS-keychain round-trip). Doc tests are
  0. C05–C07 CI have not reported yet at hand-off time; run CI before assuming
  Linux/Windows are green. New code paths are HTTP-only (flock well-known and
  search) plus config/settings persistence.
- **Smoke test:** `target/debug/huginn-client` stayed alive for six seconds with
  `HUGINN_KEY_STORE=file` and a temporary data directory; no panic in the log.
- **Git:** main has the C01–C06 history plus these C07 commits:
  - `feat(api): add flock discovery and search client`
  - `feat: configure multiple flocks and model discovery state`
  - `feat: add multi-flock discovery, invites, and join error states`
  - `docs: complete C07 discovery and invites hand-off`

### What works

- `huginn-api` flocks:
  - `FlockWellKnown`, `FlockSummary`, `FlockLimits`, `FlockNest`,
    `FlockNestListResponse`, `FlockQuery`, `FlockSort`, and listing status.
  - Validation for flock origins, API versions/base URLs, listing IDs, keys,
    tags, feature names, statuses, limits, and timestamps.
  - `FlockClient` with secure URL parsing, redirect refusal, well-known
    discovery, `v1` negotiation, origin-pinned API base, and search with `q`,
    repeatable `tag`/`feature`, `api_version`, `sort`, `limit`, and `cursor`.
  - Wiremock tests for discovery/search, incompatible versions, malformed
    listings, unauthorised-free search (no bearer header), and insecure URLs.
- Multi-flock configuration and persistence:
  - `[discovery] flocks = [...]` and comma-separated `HUGINN_FLOCKS` env
    override; validation, normalization, and deduplication.
  - Runtime additions/removals persist in the local `settings` table under
    `discovery.flocks`; config values seed a fresh install.
- `huginn-ui` discovery:
  - `DiscoveryState` with configured flocks, per-flock health, query/tag/feature
    filters, sort, loading/error/empty states, merged results deduplicated by
    nest ID (listed preferred over unreachable), source-flock attribution, and
    selection.
- Onboarding:
  - Direct nest URL plus optional invite code; direct URLs still work with zero
    flocks.
  - A discovery page with multi-flock search, filters, sort, result cards
    (name, URL, description, tags, status, source flock), add/remove flock
    controls, and per-flock health badges.
  - Selecting a result runs the normal direct nest discovery/authentication path
    and carries any entered invite code.
  - The account step reuses the invite input, and registration falls back to the
    pending invite stored with the connected nest.
  - `registration_closed`, `invalid_invite`, `forbidden`, incompatible versions,
    and unreachable nests/flocks produce distinct actionable messages.
- Retained from C05/C06: cache/outbox, chat timeline, gateway dispatch
  persistence, members/roles/presence/typing, unread badges, and full-resync
  resets.

### What is broken or stubbed

- No invite URL/link format exists in the pinned protocol. The client accepts a
  nest URL plus an invite code; deep links/OS URL handlers are not implemented.
- Flock search currently returns the first page (up to 100 results) per flock;
  there is no "load more" cursor control yet.
- Flock search results are not cached, and a failed flock is only retried on the
  next manual search.
- Channel/room gateway events still are not applied; the sidebar refreshes only
  on a full resync.
- Attachments, reactions, GIFs, replies, mentions, and link handling are later
  chunks.
- The composer is single-line. Shift+Enter is reserved for a multiline editor
  but does not insert a newline. IME/selection/mouse caret are still missing.
- Drafts have store methods and tests but no UI wiring yet.
- Chat REST calls do not refresh an access token on `401 token_expired`.
- Resume state is still process-local; gateway resume tokens do not survive
  restart.
- No live flock/nest end-to-end smoke test was performed. Coverage is
  wiremock/unit tests plus the loopback gateway tests.
- `RootView` is still the static C01 view and is unused.
- Settings/auth-recovery UI is still absent.

### Traps and environment quirks

- **A flock listing is a hint, never an authority.** Use only its canonical
  `url` to run a fresh nest well-known fetch. Never trust the listing's
  `api.base_url`, `gateway.url`, or `public_key` over the nest's own document.
- **Flock API URLs are origin-pinned.** `FlockClient` rejects a well-known whose
  `api.base_url` is cross-origin or insecure; keep the same rule for new flock
  features.
- **Search filters are ANDed.** Repeat `tag`/`feature` pairs in the URL; do not
  join them with commas. Flocks are queried concurrently; per-flock failures
  are health state, not a global failure unless every flock fails.
- **Direct URLs must not depend on flocks.** Keep the direct connect path free
  of discovery state; it is the fallback when every directory is down.
- **The protocol has no invite URL format or invite CRUD endpoints.** Do not
  invent one in the client; accept a nest URL and the `invite_code` registration
  field. `invalid_invite` is terminal for that code.
- **SQLite is bundled and synchronous.** Perform cache/settings writes on
  blocking Tokio tasks, never on the GPUI foreground thread.
- **`huginn-store` deliberately does not depend on `huginn-api`.** The app
  converts protocol objects to cache records and validates cached JSON again.
- **Schema v2 is additive.** `migrate` runs each version step in order; do not
  collapse the v1 and v2 blocks.
- **Message order is `(created_at, message_id)`.** Never sort by ULID.
- **Gateway acknowledgement belongs to the chat worker.** Durable and stateful
  events are acked after their cache/UI application; unknown events are acked
  immediately.
- **Presence has no timestamp or version field.** Apply events in gateway order
  and let the last event win; clear only on a fresh `READY`.
- **Typing expiry is a wall-clock check.** Drop already-expired events and reap
  on the one-second ticker.
- **Unread counts are advisory.** Increment only for non-active channels and
  reset on full resync.
- **Member events are full replacements.** Upsert by user ID; `role.delete`
  removes the ID from every cached member.
- **`debug_bounds` is an accumulating map in GPUI 0.2.2.** Do not assert a
  selector disappeared after appearing; assert the state or use a fresh window.
- **GPUI test support needs the `test-support` dev-dependency.**
- **Gateway v1 has no `RESUME`/`RESUMED` opcode.** Resume is
  `IDENTIFY.d.resume_token`; `READY.resumed == false` triggers refetch/reset.
- **`api.base_url` already includes `/api/v1`.** Flock `api.base_url` includes
  the API path too.
- **Cross-origin API/gateway URLs are rejected.** The connected origin is the
  trust anchor.
- **`SharedString::as_deref()` is not `&str`.** Use `.as_str()`.
- **`SecretStoreSlot` must be installed before any vault call.**
- **Encrypted vault defaults:** Argon2id 64 MiB, t=3, p=1. Minimum passphrase
  length 8.
- **GPUI is pinned to `=0.2.2`; the Metal Toolchain is missing locally.**
  Keep `runtime_shaders`.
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
cargo test -p huginn-store
cargo test -p huginn-api
cargo test -p huginn-gateway
cargo test -p huginn-ui
cargo test -p huginn-client
cargo test -p huginn-api flock::
cargo test -p huginn-ui discovery::
cargo test -p huginn-client onboarding::
```

### Open questions and gaps

- Should invite links use a client-defined deep-link scheme? The pinned protocol
  defines none; wait for a protocol or OS-integration decision before adding one.
- Should flock search support cursor pagination in the UI? The API accepts
  cursors, but the current UI shows only the first page per flock.
- Where should channel/room gateway events be applied? The sidebar sync still
  has no owner.
- Should chat REST calls refresh an access token on `401 token_expired` inside
  the worker, or should C12 own all re-auth?
- Advisory unread counts are approximate if messages arrive while the process
  is offline; a full resync resets them.
- Where should cross-restart gateway resume state live?
- CI has not yet run the flock/discovery/config code on Linux and Windows; check
  the C05–C07 runs before assuming green.
- No unresolved protocol gaps. Flock discovery, search, and invite redemption
  follow the pinned contracts; no endpoint, field, or event was invented.

## Current state

| Item | State |
|---|---|
| Git repository | `main`, C01–C07 commits, origin configured |
| Cargo workspace | complete, 10 crates plus the vendored `xattr` shim |
| App window | onboarding → direct/flock discovery → shell → chat + members |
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
| Gateway chat application | message events, prune, member/role mutations, presence, typing; ack after application |
| Members / presence / typing | implemented: grouped list, role colors, profile card, typing expiry, unread badges |
| Attachments / reactions / GIFs | not started |
| Voice / video | not started |
| CI | C05–C07 runs pending |
| Next chunk | C08 — attachments and reactions |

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
- `make check` green; 329 tests, 1 ignored. Process smoke test stayed alive and
  logged no panic. CI result pending at hand-off.
