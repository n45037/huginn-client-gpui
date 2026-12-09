# ADR 0003 — GIF provider default and key policy

Status: accepted
Date: 2026-12-09
Supersedes: none

## Context

Tenor's public API shut down on 2026-06-30. The client still needs a GIF picker
and `gif` message embeds, but the Huginn protocol deliberately defines only the
embed shape: provider, provider ID, full URL, preview URL, dimensions, title,
and rating. It does not define a provider API, proxy, or media cache.

Two practical constraints follow:

1. The picker needs a default that works for new installs without a central
   Huginn account service.
2. Provider API keys are application keys, not user secrets, but they still
   must not be logged or leaked through error text or URLs.

Loading a GIF also reveals the user's IP address to the provider. The protocol
requires clients to support a "don't autoplay external media" setting.

## Decision

- **Default provider:** Klipy, using its native GIF v1 API
  (`/api/v1/{app_key}/gifs/search` and `/gifs/trending`).
- **Fallback provider:** Giphy, using its native GIF v1 API
  (`/v1/gifs/search` and `/v1/gifs/trending`).
- Both adapters live in `huginn-gif`. The trait boundary is a small
  provider-neutral `GifClient` that returns validated `GifPage` values; views
  never see provider HTTP.
- **Calls are client-side.** The nest is never a proxy. Provider media is never
  downloaded by the nest, cached on disk, re-hosted, or persisted; only a
  protocol `MessageEmbed` is stored in a message.
- **Keys are configuration, not credentials.** `gif.api_key` in `config.toml`
  or `HUGINN_GIF_API_KEY` supplies a bring-your-own-key. An empty key is a
  supported state: the picker shows setup instructions instead of making a
  request. Official builds may compile in a project key later without changing
  this boundary.
- Keys never appear in logs, error strings, debug output, or URLs in error
  text. Klipy puts the key in a path segment, so request URLs are not logged at
  all; `GifClient`'s debug output redacts the key.
- **Attribution is visible.** The Klipy search placeholder is `Search KLIPY`,
  and the picker renders `Powered by KLIPY` or `Powered by GIPHY`.
- **Autoplay is configurable.** `gif.autoplay` defaults to `true`. When it is
  `false`, message GIFs render as a placeholder until the user clicks Load; the
  picker only loads thumbnails because opening it is an explicit action.
- **Network limits:** 10-second timeout, no redirects, a 2 MiB JSON response
  cap, and HTTPS-only media URLs without credentials. Provider JSON is
  untrusted and every result is revalidated before it becomes an embed.

## Consequences

- A fresh install without a provider key can still chat, but the GIF picker
  explains how to configure one.
- Switching providers is configuration-only; the message format is unchanged.
- No provider media crosses the nest, so nest storage and bandwidth stay
  unaffected by GIF usage.
- GPUI's asset loader fetches provider previews and animated embeds directly
  through a reqwest-backed HTTP client installed at app startup. Decoded frames
  live only in GPUI's in-memory image cache; nothing is written to disk or
  re-hosted.
- Provider outages, `401`/`403`, `429`, malformed responses, and removed media
  degrade to a picker error or an image fallback; none can block text chat.
- A future self-hosted Tenor-compatible provider can be added as another
  adapter without changing the UI or the protocol.

## Alternatives considered

- **Keep Tenor as the default:** rejected; the public API is gone.
- **Proxy provider calls through the nest:** rejected; it violates the
  protocol's client-side media rule and exposes the nest to provider outages.
- **Cache provider GIFs locally:** rejected; it re-hosts media and changes the
  privacy model.
- **Treat the provider key as a user secret:** rejected; it is an app key and
  would add pointless keychain prompts. It is still redacted from logs.
- **Always load GIFs:** rejected; the protocol requires an autoplay setting.

## References

- `crates/gif/src/{client,klipy,giphy,model}.rs`
- `crates/app/src/config.rs`
- `crates/app/src/gateway.rs`
- `spec/docs/messages.md` §5
- `spec/schemas/nest/embed.yaml`
