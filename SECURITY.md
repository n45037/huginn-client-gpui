# Security policy

## Supported versions

The client is pre-1.0. Security fixes target the latest `0.1.x` release and the
current `main` branch. Older builds may not receive backports.

## Reporting a vulnerability

Do **not** open a public issue for a suspected vulnerability. Use the
repository's private security advisory form:

<https://github.com/n45037/huginn-client/security/advisories/new>

Include:

- the client version and pinned protocol version (`huginn-client --version`);
- the operating system and, when relevant, whether the build is an unsigned
  release artifact or a local build;
- the affected component (identity storage, REST, gateway, cache, attachments,
  GIF providers, voice, video, packaging, or documentation);
- a minimal reproduction or proof of concept, with secrets and real message
  contents removed;
- the impact you believe is possible.

Never send a private key, recovery phrase, access token, refresh token, TURN
credential, provider key, or production message data. Test-only keys and
fixtures are fine.

There is no formal response SLA or bug bounty. Reports are acknowledged as soon
as practical, and a fix is coordinated before public disclosure.

## Scope

In scope:

- the `huginn-client` binary and `huginn-*` crates in this repository;
- key, token, cache, notification, attachment, GIF, voice, and video handling in
  the client;
- the release scripts, workflow, documentation, and package contents;
- a build or packaging flaw that can make a user run attacker-controlled code.

Out of scope for this repository:

- protocol design issues — report them to `huginn-protocol`;
- nest behavior, permissions, retention, or SFU issues — report them to
  `huginn-nest`;
- flock listing, search, moderation, or database issues — report them to
  `huginn-flock`;
- third-party GIF provider behavior, or the fact that loading provider media
  reveals the user's IP address (that is documented and controlled by the
  autoplay setting);
- a compromised operating system, keychain, or local account;
- findings that require a user to paste a private key or recovery phrase into an
  untrusted program.

## Security model

- Private keys and recovery phrases stay in the OS keychain or the encrypted
  file vault. They are never logged, transmitted, or written to SQLite.
- Access and refresh tokens live only in the secure store. They are sent only as
  `Authorization: Bearer` headers to the connected nest over HTTPS.
- TLS verification is never disabled. Nest, API, and gateway origins are pinned
  to the origin the user entered. Authenticated requests do not follow
  redirects.
- All nest, flock, gateway, user, provider, and file input is untrusted. The
  client validates sizes, shapes, URL schemes, and origins before use.
- GIF provider calls are direct from the client. Provider media is never
  proxied, cached, or re-hosted. The autoplay setting controls whether external
  media is loaded without an explicit reveal.
- Voice and video media travel over DTLS-SRTP to the nest SFU. The SFU is part
  of the nest trust boundary; v1 has no end-to-end encryption. SDP, ICE
  candidates, TURN credentials, and `voice_session_id` are treated as sensitive.
- Logs go to stderr and exclude keys, tokens, message contents, SDP, ICE
  credentials, and provider keys. The crash log records only panic location,
  panic message, client version, and timestamp.
- Release artifacts are unsigned and have no automatic updater. Verify the
  published `SHA256SUMS` before running a downloaded build.

The complete binding rules are in [`docs/security.md`](docs/security.md), and the
third-party client requirements are in
[`CLIENT_GUIDE.md`](CLIENT_GUIDE.md#16-security-requirements).
