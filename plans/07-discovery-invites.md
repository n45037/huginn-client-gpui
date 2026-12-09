# C07 — Discovery and invites

Status: complete
Goal: search public nests across one or more configured flocks, keep direct nest URLs and invite-code joins working with zero flocks, carry an invite code into registration, and present clear expired/banned/incompatible/unreachable states.
Prerequisites: C06 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `spec/docs/flock.md` §1–§3 and §9, `spec/docs/conventions.md` §7.4, the nest OpenAPI auth/register surface, and the flock well-known/listing/search schemas.

Normative reminders:

- A flock is a replaceable directory, never an authority. Treat every listing as a hint and verify the nest directly over TLS before using it.
- `GET /.well-known/huginn-flock.json` advertises `spec_version`, flock metadata, `api.versions`, `api.base_url`, open feature flags, and optional limits. Choose the highest common REST version; v1 is `v1`.
- Search is `GET /api/v1/nests` with `q`, repeatable `tag` and `feature`, `api_version`, `sort` (`name`, `last_seen`, `created`), `limit` 1–100, and an opaque `cursor`. Filters combine with AND.
- Listings carry `nest_id`, canonical `url`, public metadata, `api`/`gateway` snapshots, feature flags, status (`listed`/`unreachable`; `delisted` is admin-only), and timestamps. Never trust the listing's API/gateway URLs over a fresh nest well-known fetch.
- v1 flocks are independent. Query multiple configured flocks and merge results; a dead flock must not block direct URLs or the other flocks.
- Invite redemption is the `invite_code` field on `POST /api/v1/auth/register`. `403 registration_closed` means the nest requires an invite; `403 invalid_invite` means unknown/expired/exhausted/revoked; an invite is consumed only when registration succeeds.
- The pinned protocol defines no invite URL/link format and no invite management endpoint. The client accepts an invite code and a nest URL; it must not invent a wire endpoint or code format.
- Direct nest URLs remain the fallback and must work with no flock configured.
- Incompatible nests fail with a clear upgrade message instead of a partial connection. Banned keys surface `403 forbidden`; do not retry.

## Tasks (5 max)

- [x] **Task 1 — Flock API client.**
  Add `huginn-api` flock well-known, limits, listing, list-response, query, and sort types with validation. Add `FlockClient` with secure URL parsing, well-known discovery and `v1` negotiation, plus search with every documented filter. Tests with `wiremock` cover discovery, version mismatch, cursor/filter query construction, bearer-free requests, malformed listings, and insecure URLs.

- [x] **Task 2 — Multi-flock configuration and discovery model.**
  Add `[discovery] flocks = [...]` config plus `HUGINN_FLOCKS`, validation, and persistence through local settings so runtime additions survive restart. Add a pure `huginn-ui::discovery` model: flock states, query, loading/error/empty states, merged results deduplicated by nest ID, source-flock attribution, and listed/unreachable handling. Tests cover config parsing, persistence fallback, dedupe, sorting, and partial-failure state.

- [x] **Task 3 — Discovery UI and invite carry-over.**
  Extend onboarding with a discovery panel: direct nest URL, optional invite code, multi-flock search with query, result cards (name, description, tags, status, source flock), add-flock input, refresh, and per-flock failures that do not hide other results. Selecting a result connects to its canonical URL. Prefill the account step's invite code and carry it into registration. Tests cover search submission, result selection, add/remove flock controls, invite prefill, and error/empty states.

- [x] **Task 4 — App orchestration and join errors.**
  Load configured flocks at startup, query them in parallel with a bounded result merge, discover/save added flocks, and connect to selected nests through the existing direct-connect path. Store the pending invite on the connected nest, use it during registration, and map `registration_closed`, `invalid_invite`, `forbidden`, incompatible versions, and unreachable flocks/nests to clear UI messages. Tests use mock flock/nest servers for search merge, direct fallback, invite redemption, incompatible, banned, and invalid-invite paths.

- [x] **Task 5 — Docs and verification.**
  Fill `CLIENT_GUIDE.md` §4, §15, and the reference map; update `docs/PLAN.md`, `docs/architecture.md`, and `docs/PROGRESS.md`. Run `make check`, smoke-test the app process, and record remaining stubs: attachments, GIFs, voice, and settings are later chunks. Stop before C08.

## Acceptance criteria

- With no flocks configured, a user can add a nest by URL and register with an invite code exactly as before.
- With one or more flocks configured, search returns merged, deduplicated results with the source flock and status, and a failed flock shows an error without hiding other results.
- Selecting a search result connects to the canonical nest URL and re-runs nest well-known/version negotiation before authentication.
- An invite code entered before connecting is carried into the account step and included in registration; invalid/expired/closed/banned responses show distinct actionable messages.
- Adding a flock validates and discovers it, saves it locally, and makes it searchable after restart.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no protocol endpoint or field was invented.

## Verification

- `make check` — green locally on macOS arm64; 331 tests, 1 ignored.
- `cargo test -p huginn-api` — 94 passed, including flock discovery/search.
- `cargo test -p huginn-ui` — 110 passed, including discovery and onboarding.
- `cargo test -p huginn-client` — 47 passed, including config persistence,
  flock search merge, direct connect, and invite error mapping.
- `cargo test -p huginn-store` — 15 passed.
- `cargo test -p huginn-gateway` — 25 unit plus 5 loopback tests.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds with a file key store and a temporary data directory; no panic.
- `git status` clean after the final task commit.

## Stop rule

Do not start C08. Update `docs/PROGRESS.md` with a complete hand-off and stop.
