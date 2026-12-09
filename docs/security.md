# Security

Status: C13. Identity generation, the recovery phrase, keychain and encrypted
fallback storage, session token storage, discovery, authentication, the
gateway, cache, attachments, reactions, GIFs, voice, video, settings,
notifications, and release packaging are implemented. The rules below are
binding for the client and for third-party clients.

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
- Fallback: one encrypted vault file with Argon2id key derivation and
  XChaCha20-Poly1305 authenticated encryption. The header (KDF parameters, salt,
  and nonce) is authenticated as associated data, every write uses a fresh
  nonce, and files are replaced atomically with `0600` permissions on Unix.
- The keychain is the default. Set `security.key_store = "file"` (or
  `HUGINN_KEY_STORE=file`) to use the encrypted fallback deliberately.
- Never log, print, commit, or transmit a private key, seed, or recovery
  phrase. Secret types zeroize on drop and redact `Debug` output.
- Clear key material and cached private data on logout.

C02 implements these rules. The encrypted fallback passphrase is never stored;
the user must unlock the vault after a restart. Losing both the vault passphrase
and the recovery phrase loses the identity.

## Tokens

- Access tokens are short-lived; refresh tokens rotate.
- Store tokens in the keychain or encrypted store, never in plaintext config.
  C02 stores the last nest session in the same secure store as the identity,
  records the owning public key with it, and discards a session that does not
  match the active identity.
- Do not put tokens in logs, crash records, URLs, or error messages. The API
  error type keeps status, code, request ID, and retry delay; it does not retain
  response bodies or token values.
- Clear tokens on logout and on identity reset.
- TLS verification is never disabled, including development builds. The REST
  client follows no redirects and sends bearer tokens only in the
  `Authorization` header in later chunks.

## URLs and external content

- The origin the user enters is the trust anchor. A well-known document must not
  move `nest.public_url`, `api.base_url`, or the gateway URL to a different
  origin; C02 rejects such documents to prevent cross-nest credential relay.
- Only `https` is allowed for remote media and links.
- Parse and validate a URL before opening it in the system browser.
- Do not follow redirects to non-`https` schemes.
- Do not proxy, cache, or re-host GIF provider media. Store only the provider
  URL and metadata that the protocol defines for embeds.
- GIF provider calls reveal the user's IP to the provider. The “don't autoplay
  external media” setting must keep working, and the picker must attribute the
  provider.
- Never send a nest bearer token to a GIF provider. Provider requests carry only
  the app key and search parameters.
- Provider API keys are app keys, not user secrets, but are still redacted from
  logs, debug output, and error strings. Klipy places the key in a path
  segment, so request URLs are never logged.
- Validate every provider media URL as absolute HTTPS without credentials
  before storing or rendering it. Provider JSON is untrusted and response
  bodies are capped.

## Voice and media

- Voice is gated by the effective discovery `voice`/`media` flag. Do not call
  voice endpoints or send `VOICE_SIGNAL` when it is false.
- Never send the nest bearer token to a STUN or TURN server. ICE credentials
  are ephemeral, scoped to the voice session, and never logged, cached, or
  included in `voice.state`.
- Treat SDP, ICE candidates, remote addresses, and `voice_session_id` as
  sensitive. Do not log them or put them in diagnostics. `VoiceSignal` and
  `IceServer` redact those fields in `Debug`.
- Validate the SDP profile and DTLS fingerprint presence before applying an
  answer or offer. Refuse a changed certificate without a new negotiation.
- Media is DTLS-SRTP to the nest SFU; the SFU can see media and is part of the
  nest trust boundary. There is no end-to-end encryption in v1.
- Video is gated by the effective discovery `video`/`media` flag and a common
  VP8 entry in the session media policy. Do not enumerate capture devices,
  request OS permission, add video m-lines, or set `self_video`/`self_stream`
  when either gate is false.
- Camera and screen capture require explicit user toggles (or explicit config
  defaults). Never capture or publish a screen without the user turning screen
  share on, and never start capture from a background refresh.
- Frames, encoded VP8 payloads, screen contents, and decoder errors are not
  logged, persisted, or sent anywhere except the session's SFU. The client does
  not record or re-host video.
- Camera and screen failures stop only that source and clear its REST flag.
  They must not end audio, expose the other source, or spin on reconnects.
- Device enumeration and capture run on a background thread; the foreground
  only receives prepared `RenderImage` tiles.
- Audio and device callbacks run off the GPUI foreground thread. Never block
  the UI on a device, codec, or ICE operation.
- A member without `SPEAK` is listen-only; the client must not publish an audio
  track. Server mute/deafen and permission changes are enforced by the nest.
- Device loss ends the local media path cleanly; do not spin on reconnects.

## Settings and notifications

- Settings live only in the local SQLite `settings` table and service memory.
  The config file/environment are startup defaults; a persisted record may
  override them. Sanitize every loaded record and ignore corrupt records.
- Never persist private keys, recovery phrases, access tokens, refresh tokens,
  passwords, or message contents in settings. The GIF provider key is an app
  key under ADR 0003; it may be stored locally but must be redacted from
  `Debug`, logs, crash reports, and user-visible diagnostics.
- Saving settings must not log the values. Provider keys and message text are
  sensitive even when they are not account secrets.
- Desktop notifications may show an author name and message text on the user's
  desktop. They are optional, fire only for newly created non-self messages in
  inactive channels, and never go to the nest or an analytics service. Do not
  log accepted notification bodies.
- The window title and dock badge contain only a count and the app name; no
  channel, author, or message text.
- Keyboard and accessibility code must not weaken focus, Escape, or save-path
  behavior. GPUI 0.2.2 has no platform accessibility tree; record that
  limitation instead of claiming screen-reader support.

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

## Release and updates

- Release builds come from a clean `v*` tag whose version matches
  `Cargo.toml`; the workflow verifies the pinned spec version and runs the
  workspace tests before packaging.
- Artifacts include `LICENSE` and `THIRD_PARTY_NOTICES.md`. A combined
  `SHA256SUMS` file is published with the archives; users verify it before
  running a downloaded build.
- 0.1.0 artifacts are unsigned and not notarized. The documentation and About
  pane say so. Never claim OS publisher verification that did not happen.
- There is no automatic updater. The client does not check for updates,
  download an installer, or execute a remote update. An automatic updater would
  need a new ADR, signature verification, rollback, and a trust model.
- The release workflow uses only the default `GITHUB_TOKEN` with
  `contents: write`. It carries no signing keys, notarization credentials,
  tokens, or production data. A future signing step must use protected CI
  secrets and never commit a certificate or private key.
- A published tag is immutable. A bad build gets a patch version; do not retag
  or silently replace an artifact.
- Report vulnerabilities privately as described in
  [`../SECURITY.md`](../SECURITY.md), not in a public issue.

## Repository hygiene

- Never commit secrets, tokens, API keys, certificates, or production data.
- Every source file carries the AGPL-3.0-or-later header.
- Report security issues privately to the maintainer rather than in a public
  issue.
