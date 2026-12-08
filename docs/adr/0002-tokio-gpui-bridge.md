# ADR 0002 — Tokio/GPUI bridge

Status: accepted
Date: 2026-12-08
Supersedes: none

## Context

GPUI owns the foreground thread and must never block on network, database,
crypto, or keychain work. The client still needs async HTTP, WebSocket, and
SQLite work. Mixing a Tokio runtime with GPUI's executors without a rule would
lead to re-entrant entity updates, locks held across awaits, and UI freezes.

## Decision

- The app crate owns one multi-thread Tokio runtime for the process lifetime.
  It is created before the first window and stored in `AppServices`.
- UI components are presentational. They emit typed intents; they never spawn
  background work and never perform I/O.
- An intent handler runs on the GPUI foreground thread. It may only start work:
  - CPU or blocking work uses `Runtime::spawn_blocking` (Argon2id, keychain, and
    later SQLite).
  - Network work uses `Runtime::spawn`.
  - It then spawns a GPUI task with `Context::spawn` that awaits the Tokio
    `JoinHandle` without blocking the foreground thread.
- Results are applied with `WeakEntity::update` on the GPUI foreground thread.
  Tokio tasks never mutate GPUI entities directly.
- Intent handlers must not update the emitting view synchronously. A handler
  that needs to show progress may set the phase before emitting, or wait until
  the asynchronous result arrives.
- No `block_on`, `std::thread::sleep`, or synchronous network call is allowed on
  the foreground thread.
- Locks are held only for short state reads/writes and never across `.await`.
  The runtime handle is shared through `Arc<AppServices>`.

## Consequences

- The same pattern works for gateway events, message sends, uploads, and voice
  device changes.
- A slow keychain or Argon2id unlock does not freeze the window.
- The UI crate keeps zero async and network dependencies, so it remains easy to
  test and reuse.
- Every new intent needs a small amount of wiring code; this is deliberate.
- Dropping the window cancels the GPUI task but not already-running Tokio work.
  Background work must be idempotent and must tolerate an unavailable entity.

## Alternatives considered

- Calling `block_on` from GPUI callbacks: rejected; it freezes the window.
- Running Tokio work on GPUI's background executor: rejected; it mixes
  executors and complicates cancellation and timer behavior.
- A global event channel with a polling timer: rejected in C02 as more complex
  and less direct; may be revisited if many independent producers appear.

## References

- `crates/app/src/services.rs`
- `crates/app/src/onboarding.rs`
- `docs/architecture.md` runtime model
