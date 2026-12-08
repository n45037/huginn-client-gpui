# Security

Status: requirements and C01 foundation. Identity, key storage, tokens, and
network code are not implemented yet. This document is binding for every chunk
that adds them.

## Trust boundaries

Trusted locally:

- The user.
- The client binary and its configuration file.
- The pinned protocol snapshot in `spec/`.

Untrusted:

- Every HTTP response from a nest or flock.
- Every WebSocket frame from a gateway.
- Every message, profile, embed, attachment, and link authored by another user.
- GIF provider responses and media.

Treat untrusted input as data. Never render HTML, execute remote content, or
follow an unvalidated URL.

## Identity and keys

- Generate a 32-byte seed and an Ed25519 keypair.
- Encode the seed as a 24-word BIP39 recovery phrase and show it exactly once
  during onboarding, with confirmation.
- The raw 32-byte Ed25519 public key (unpadded base64url) is the portable
  identity. The `usr_` user ID is an opaque per-nest ULID assigned by the nest;
  it is not derived from the public key.
- Private keys live only in the OS keychain:
  - macOS Keychain
  - Windows Credential Manager
  - Linux Secret Service
- Fallback: an Argon2id + XChaCha20-Poly1305 encrypted file.
- Never log, print, commit, or transmit a private key, seed, or recovery
  phrase.
- Clear key material and cached private data on logout.

These features land in C02 and later. No key material exists in the repository
today.

## Tokens

- Access tokens are short-lived; refresh tokens rotate.
- Store tokens in the keychain or encrypted store, never in plaintext config.
- Do not put tokens in logs, crash records, URLs, or error messages.
- Clear tokens on logout and on identity reset.
- TLS verification is never disabled, including development builds.

## URLs and external content

- Only `https` is allowed for remote media and links.
- Parse and validate a URL before opening it in the system browser.
- Do not follow redirects to non-`https` schemes.
- Do not proxy, cache, or re-host GIF provider media. Store only the provider
  URL and metadata that the protocol defines for embeds.
- GIF provider calls reveal the user's IP to the provider. The “don't autoplay
  external media” setting must keep working, and the picker must attribute the
  provider.

## Logging and crash reports

- Logs go to stderr through `tracing`.
- The crash log records the panic location, panic message, client version, and
  timestamp. It does not dump the environment, configuration, tokens, or keys.
- Panic messages raised by this codebase must stay free of secrets.
- Redact tokens, keys, recovery phrases, and message contents from every log
  line.
- Do not include message contents in diagnostics; include IDs and status
  codes instead.

## Local data

- The SQLite cache is disposable. The nest is authoritative.
- Clear private caches on logout.
- Outbox entries use idempotency nonces so retries cannot duplicate messages.
- GIF provider results are in-memory only; provider media is never persisted.
- `MESSAGES_PRUNED` removes cached messages older than the cutoff, and the
  client must handle a cache gap by refetching.

## Compatibility and feature gating

- Discovery metadata determines API/gateway versions, features, and limits.
- Unsupported features are hidden or disabled with an explanation.
- There is no partial connection when no common version exists.
- Unknown fields and events are ignored.

## Repository hygiene

- Never commit secrets, tokens, API keys, certificates, or production data.
- Every source file carries the AGPL-3.0-or-later header.
- Report security issues privately to the maintainer rather than in a public
  issue.
