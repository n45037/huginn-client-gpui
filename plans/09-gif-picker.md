# C09 — GIF picker and provider integration

Status: complete
Goal: add a client-side GIF provider abstraction with Klipy as the default and Giphy as the fallback, a composer GIF picker with search/trending and attribution, `gif` message embeds, and a setting that disables autoplaying external media.
Prerequisites: C08 complete and `make check` green.
Read first: `AGENTS.md`, `docs/PLAN.md`, this file, `docs/PROGRESS.md`, `docs/architecture.md`, `docs/security.md`, `spec/docs/messages.md` §5, the `MessageEmbed` schema, and `spec/fixtures/golden/nest/embed.json`.

Normative reminders:

- `huginn-protocol` defines the embed, not the provider API. A GIF message stores only a `MessageEmbed` with `type: "gif"`, `provider`, `provider_id`, `url`, `preview_url`, `width`, `height`, `title`, and `rating`. The nest validates that both URLs are absolute HTTPS and that the GIF fields are present; the nest never downloads or proxies the media.
- Provider calls are client-side only. Never proxy through the nest, never re-host provider media, never persist provider media or provider bytes, and never send the nest bearer token to a provider.
- Provider API keys are app keys, not user secrets. Default to bring-your-own-key from config; never log the key or put it in an error string. The Klipy key is a path segment, so redact request URLs.
- Attribution is required: the Klipy search placeholder is `Search KLIPY`, and the picker shows a visible `Powered by KLIPY` or `Powered by GIPHY` mark. Keep provider result order; do not reorder or interleave results.
- Only absolute `https://` media URLs may be stored or rendered. Reject or skip `http`, `data:`, `file:`, relative URLs, URLs with credentials, and over-long URLs.
- GIF loading exposes the user's IP to the provider. The `gif.autoplay` setting (default on) controls whether message GIFs load automatically; when off, show a placeholder until the user explicitly reveals the GIF. A user opening the picker is an explicit action and may load preview thumbnails.
- Removed or expired media must degrade to a fallback, not crash or blank the timeline. Handle missing keys, `401`/`403`, `429` with `Retry-After`, provider outages, malformed responses, and empty results.
- The message use of embeds is `content` plus `embeds`; `content` may be empty when at least one embed is present. Embeds are immutable only in the sense that only a full message update replaces them; GIF sends use message create.
- Do not invent nest endpoints, opcodes, fields, or events. The only wire additions are the already-specified `embed` fields and `embeds` on message create.

## Tasks (5 max)

- [x] **Task 1 — GIF provider crate.**
  Implement `huginn-gif` with a provider-neutral `GifClient`, `GifRequest` (search/trending, query, limit, cursor), `GifPage`, `GifItem`, typed `GifError`, and HTTPS/field validation. Add a Klipy adapter for the native `GET https://api.klipy.com/api/v1/{app_key}/gifs/{search|trending}` API using `page`/`per_page`/`q`/`content_filter`, parsing `data.data[]`, `file.{hd,md,sm}.{gif,jpg}` and `has_next`, and a Giphy adapter for `GET https://api.giphy.com/v1/gifs/{search|trending}` using `api_key`/`q`/`limit`/`offset`/`rating`, parsing `data[].images` and pagination. Return no provider bytes, only metadata. Tests with `wiremock` cover query construction, response parsing, pagination, missing keys, 401/429/outage mapping, non-HTTPS rejection, and malformed pages.

- [x] **Task 2 — Embeds and picker model.**
  Carry `Vec<ChatEmbed>` on `ChatMessage` and add a pure `GifPickerState` to `ChatState`: open/close, tab (trending/search), query, loading/ready/error/empty status, items, next cursor, provider attribution, selected GIF chip, and per-message "revealed" state for non-autoplay. Add a pure `ChatEmbed::gif` constructor and a `GifItem` view type. Extend `ShellIntent::SendMessage` with embeds and gate sends on content, attachments, or a selected GIF. Tests cover picker transitions, selection/clearing, embed construction, send gating, and reveal state.

- [x] **Task 3 — GIF picker and embed UI.**
  Add a composer GIF button that opens a picker panel with a `Search KLIPY` input, Trending/Search tabs, a responsive thumbnail grid, loading/error/empty states, attribution, and a selected-GIF chip. Render `gif` embeds under message content: autoplay with `img(url)` when enabled, otherwise a titled placeholder with a Load button. Unknown embed types are ignored, images have an aspect-ratio cap and fallback, and the picker closes on select or Escape/×. Tests cover opening, search intent, result rendering, selection, selected chip, embed rendering, autoplay placeholder/reveal, and unknown embed types.

- [x] **Task 4 — App configuration and provider orchestration.**
  Add `[gif]` config (`provider`, `api_key`, `content_filter`, `rating`, `autoplay`) with `HUGINN_GIF_*` environment overrides and validation. Wire picker intents to a Tokio provider task through `huginn-gif`, apply results/errors to the shell, pass the selected embed through `ChatCommand::Send` into `MessageCreateRequest.embeds` and the outbox, and set autoplay on the shell. Never log URLs containing provider keys or the key itself. Tests cover config/env precedence, intent-to-provider mapping, missing key, 429/outage errors, embed send payloads, and autoplay wiring.

- [x] **Task 5 — Docs and verification.**
  Fill `CLIENT_GUIDE.md` §11 and the embed parts of §9/§10; update `docs/PLAN.md`, `docs/architecture.md`, `docs/security.md`, the reference map, ADR 0003 (GIF provider default and key policy), and `docs/PROGRESS.md`. Run `make check`, smoke-test the app process, and record remaining stubs: settings UI and full media caching are later chunks. Stop before C10.

## Acceptance criteria

- The composer has a GIF picker that searches and shows trending results from Klipy by default, with Giphy as a configurable fallback and visible attribution.
- A selected GIF sends a message whose only new wire payload is a spec-valid `gif` embed; text is optional, and the message renders after confirmation and from cache.
- GIF embeds render as the remote GIF when autoplay is on and as a placeholder until revealed when `gif.autoplay` is false. Media is never downloaded through the nest, persisted, or re-hosted.
- Missing keys, rate limits, provider outages, malformed responses, removed media, and non-HTTPS URLs produce safe, actionable UI without panics or token/key leaks.
- `make check` is green, every touched source file has the AGPL header, `CLIENT_GUIDE.md` is updated, and no protocol value was invented.

## Verification

- `make check` — green locally on macOS arm64; 380 tests, 1 ignored.
- `cargo test -p huginn-gif` — 19 passed: Klipy/Giphy query construction and
  parsing, pagination, missing keys, 401/429/5xx, malformed pages, oversized
  bodies, and HTTPS-only media.
- `cargo test -p huginn-ui` — 127 passed: picker state, selection/send gating,
  embed rendering, autoplay reveal, unknown embeds, and Escape dismissal.
- `cargo test -p huginn-client` — 56 passed: config/env precedence, provider
  mapping, embed send validation, and shell updates.
- Process smoke test — `target/debug/huginn-client` stayed alive for six
  seconds with a file key store and a temporary data directory; the log showed
  the provider and autoplay setting but no key or provider URL.
- No live Klipy/Giphy request was made: the provider adapters are covered by
  wiremock only. Record this in `docs/PROGRESS.md`.
- `git status` clean after the final task commit.

## Stop rule

Do not start C10. Update `docs/PROGRESS.md` with a complete hand-off and stop.
