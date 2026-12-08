# Huginn Client Implementation Guide

Status: skeleton created by C01. Sections marked **pending** are filled in by
the chunk named in each section. This document is a required deliverable: it
must stay accurate enough for another person or AI to build a Huginn client
without reading this repository's source.

## Normative source

The pinned `huginn-protocol` snapshot in [`spec/`](spec/) is **normative**.
Where this guide, a comment, or an implementation disagrees with the pinned
spec, the spec wins. The vendored version is recorded in
[`SPEC_VERSION`](SPEC_VERSION) and must match `spec/SPEC_VERSION`.

This guide separates:

- **Protocol requirements** — wire behavior defined by `huginn-protocol`.
- **Implementation choices** — how this reference client uses Rust and GPUI.

A third-party client may choose different libraries, but it must produce and
accept the same wire behavior.

## Contents

1. [What a client is and is not](#1-what-a-client-is-and-is-not)
2. [System overview and trust boundaries](#2-system-overview-and-trust-boundaries)
3. [Identity, key storage, recovery phrase](#3-identity-key-storage-recovery-phrase)
4. [Discovery: well-known, flock, direct URL, invites](#4-discovery-well-known-flock-direct-url-invites)
5. [Authentication and token refresh](#5-authentication-and-token-refresh)
6. [REST conventions and error handling](#6-rest-conventions-and-error-handling)
7. [Gateway lifecycle](#7-gateway-lifecycle-hello-identify-ready-heartbeat-resume-dispatch)
8. [Local state and cache model](#8-local-state-and-cache-model)
9. [Text messages, pagination, optimistic sends, edits, deletes](#9-text-messages-pagination-optimistic-sends-edits-deletes)
10. [Attachments and message embeds](#10-attachments-and-message-embeds)
11. [GIF provider integration and attribution](#11-gif-provider-integration-and-attribution)
12. [Voice/video signaling and media pipeline](#12-voicevideo-signaling-and-media-pipeline)
13. [Permissions and UI gating](#13-permissions-and-ui-gating)
14. [Version negotiation and feature flags](#14-version-negotiation-and-feature-flags)
15. [Reconnect, offline, and error UX](#15-reconnect-offline-and-error-ux)
16. [Security requirements](#16-security-requirements)
17. [Minimum viable client walkthrough](#17-minimum-viable-client-walkthrough)
18. [Testing against a local nest and flock](#18-testing-against-a-local-nest-and-flock)
19. [Reference implementation map](#19-reference-implementation-map)
20. [Glossary](#20-glossary)
21. [AI usage guide](#21-ai-usage-guide)

## 1. What a client is and is not

A Huginn client is a native application that talks directly to self-hosted
nests, discovers communities through replaceable flocks, and keeps one portable
identity across nests. It is not a central account service, a protocol
authority, or a proxy for nest or flock behavior.

**Quickstart (pending, C13):** one page that takes a new implementer from a
verified identity to a sent message against a local nest.

## 2. System overview and trust boundaries

**Pending (C13).** Will describe the client, nest, flock, and protocol
relationships, plus what is trusted locally and what is untrusted input.

Until then, see [`docs/architecture.md`](docs/architecture.md) and
[`docs/security.md`](docs/security.md).

## 3. Identity, key storage, recovery phrase

**Protocol requirements.** A user identity is one Ed25519 key pair. The public
key is the raw 32-byte key encoded as unpadded base64url (43 characters). The
private key never leaves the client; nests store only the public key and token
hashes. A nest assigns an opaque `usr_` ULID when the key registers. User IDs
are **not** derived from the public key and clients must not parse or construct
them. User key rotation is not part of v1; losing the private key means creating
a new account on each nest.

The recovery phrase is a client-side encoding of the 256-bit seed as 24 BIP39
English words. It is not a wire value. A client should show it once during
onboarding and require confirmation before allowing normal use. Because anyone
with the words controls the identity, never log, transmit, or store the phrase
in plaintext.

**Request signing.** Authentication is a challenge-response:

1. `POST /api/v1/auth/challenge` with the base64url public key.
2. The server returns `nest_id`, a 43-character base64url `challenge`, and
   `expires_at`.
3. Sign the exact UTF-8 bytes `HUGINN-AUTH-V1\n<nest_id>\n<challenge>` with one
   LF between each part and no trailing newline. The challenge is the ASCII
   string, not its decoded bytes.
4. Send the public key, challenge, and raw 64-byte signature (86 base64url
   characters) to `/api/v1/auth/verify` for an existing account, or
   `/api/v1/auth/register` once for a new account.

Challenges are single-use, valid for 60 seconds, and bound to the key and nest.
A new challenge is required after expiry or a failed attempt.

**Implementation choices in this client.** The seed and signing key use
zeroizing buffers and redacted `Debug` output. The reference implementation
stores the seed in the OS keychain (macOS Keychain, Windows Credential Manager,
Linux Secret Service) and offers an Argon2id + XChaCha20-Poly1305 encrypted-file
fallback. The decrypted identity exists only in memory while the app is running.
Tokens are stored separately from the seed and are cleared on logout. These are
implementation choices; a different client may use another secure store as long
as private material never reaches disk in plaintext.

**Common mistakes.**

- Deriving a `usr_` ID from the public key. The server owns IDs.
- Signing the decoded challenge bytes instead of the base64url text.
- Adding a trailing newline to the canonical string.
- Reusing a challenge after a failed verify.
- Logging the recovery phrase or a seed while debugging storage.

## 4. Discovery: well-known, flock, direct URL, invites

**Pending (C07).** Will cover:

- Fetching `/.well-known/huginn` from a nest.
- Flock search and how a client treats flock results as untrusted.
- Adding a nest by direct URL with zero flocks configured.
- Invite links and their validation.

## 5. Authentication and token refresh

**Pending (C02).** Will cover the challenge-sign-verify flow, token shapes,
refresh rotation, storage, and logout.

## 6. REST conventions and error handling

**Pending (C04).** Will cover request IDs, idempotency nonces, pagination
cursors, retryable versus terminal errors, rate limits, and response decoding.

## 7. Gateway lifecycle: hello, identify, ready, heartbeat, resume, dispatch

**Pending (C04).** Will cover the full WebSocket lifecycle, heartbeat timing,
session resume, sequence tracking, unknown-event handling, and reconnect
backoff.

## 8. Local state and cache model

**Pending (C05).** Will cover the SQLite schema, migrations, cache-as-disposable
semantics, outbox, read states, drafts, and `MESSAGES_PRUNED` handling.

## 9. Text messages, pagination, optimistic sends, edits, deletes

**Pending (C05).** Will cover message fetch, send, edit, delete, reply/reference
rules, pagination, optimistic reconciliation, and failure rollback.

## 10. Attachments and message embeds

**Pending (C08).** Will cover upload/download, limits from discovery metadata,
embed rendering rules, and URL validation.

## 11. GIF provider integration and attribution

**Pending (C09).** Will cover the provider abstraction, Klipy default, Giphy
fallback, attribution, bring-your-own-key policy, 429/outage handling, and the
“don't autoplay external media” setting.

## 12. Voice/video signaling and media pipeline

**Pending (C10/C11).** Will cover gateway signaling, the SFU connection, device
enumeration, Opus, AEC/NS/AGC, camera and screen capture, and rendering.

## 13. Permissions and UI gating

**Pending (C06).** Will cover permission data, computed permissions, how the UI
hides or disables actions, and the rule that the server remains authoritative.

## 14. Version negotiation and feature flags

**Pending (C04).** Will cover API/gateway version negotiation, discovery
metadata, feature flags, limits, and the no-common-version screen.

## 15. Reconnect, offline, and error UX

**Pending (C04/C05).** Will cover connection states, retry policy, offline
outbox behavior, and user-visible error recovery.

## 16. Security requirements

**Pending (C13).** Will consolidate the binding requirements from
[`docs/security.md`](docs/security.md): key handling, token storage, URL
validation, logging redaction, untrusted input, and no TLS bypass.

## 17. Minimum viable client walkthrough

**Pending (C13).** Will provide:

- **Checklist:** identity, nest add, login, gateway connect, channel list,
  message history, send, edit/delete, reconnect, logout.
- **Common mistakes:** trusting flock metadata, inventing fields, blocking the
  UI thread, storing tokens in plaintext, disabling TLS verification, caching
  provider GIF media.

## 18. Testing against a local nest and flock

**Pending (C13).** Will cover running a local nest and flock, fixture data, and
the compatibility matrix against the last two nest releases.

## 19. Reference implementation map

**Pending (C13).** Will map each protocol area to the crate and module in this
repository. Current crate responsibilities are in
[`docs/architecture.md`](docs/architecture.md).

## 20. Glossary

**Pending (C13).** Will define nest, flock, identity, user ID, gateway session,
resume, discovery metadata, embed, outbox, and other terms used by the spec.

## 21. AI usage guide

**Pending (C13).** Will include a suggested prompt that requires the pinned spec
to be treated as normative and forbids inventing wire behavior. Until then:

- Read `AGENTS.md` and the pinned `spec/` before writing client code.
- Never invent endpoints, opcodes, fields, or event names.
- Ignore unknown fields and events.
- Keep private keys and tokens out of prompts and logs.
