# AGENTS.md — Huginn Client

## Mission

Build the reference desktop client for Huginn: a native, Discord-like app written in Rust with GPUI. The client connects directly to self-hosted nests, discovers communities through replaceable flocks, and works without any central account service.

This repository is also the home of `CLIENT_GUIDE.md`, the implementation guide for third-party clients. That guide is a required deliverable, not optional documentation.

## Repository boundary

This repo owns:

- GPUI application shell, views, components, and theming.
- Identity generation, recovery phrase, and OS keychain storage.
- REST and WebSocket gateway clients.
- Local SQLite cache, offline outbox, and read-state cache.
- Voice/video client pipeline and device handling.
- GIF provider integration and message embeds.
- Desktop packaging and release artifacts.

This repo does **not** own:

- The wire protocol. `huginn-protocol` is normative.
- Nest server behavior. `huginn-nest` owns that.
- Flock directory behavior. `huginn-flock` owns that.
- Server-side permissions. The client only reflects them.

## Read order (every session)

1. `AGENTS.md`
2. `docs/PLAN.md`
3. `docs/PROGRESS.md` — read the **Hand-off** section first
4. `plans/<current-chunk>.md`

Do not read every chunk file or the whole repository. Read only what the current chunk references. Keep the session context bounded.

## Hard rules

- Work **one chunk at a time**. A chunk has 3–5 tasks. Stop at the chunk boundary even if there is time left.
- Update the task checkboxes in the current chunk file as you complete them.
- Update `docs/PROGRESS.md` before ending every session, including a complete hand-off note.
- Do not start the next chunk. The next agent starts from the hand-off, not from your session memory.
- If the current chunk file does not exist, create it from the chunk index in `docs/PLAN.md` before writing code.
- Protocol-visible behavior changes must update `CLIENT_GUIDE.md` in the same commit.
- Never invent endpoints, opcodes, fields, or event names. If the spec is missing something, stop and record the gap in `docs/PROGRESS.md`.
- API v1 is additive-only: ignore unknown fields and events, and feature-gate optional behavior on nest discovery metadata.
- GPUI is pinned to `=0.2.2` until an ADR changes it. Keep GPUI-specific code behind `huginn-ui`.
- Never block the GPUI foreground thread. Network, database, audio, and media work runs on background tasks; marshal results back to entities explicitly.
- Private keys live only in the OS keychain or the encrypted-file fallback. Never log, print, commit, or transmit them.
- GIF provider calls are client-side only. Do not proxy, cache, or re-host provider media. Store only the provider URL and metadata in message embeds.
- Never commit secrets, tokens, API keys, certificates, or production data.
- Every source file must start with the AGPL-3.0-or-later header defined in **License headers**. A file without the header is not done.
- Run `make check` before claiming a task is done.
- Commit after each task with a conventional commit message.
- If `.git` does not exist, initialize it in C01 and make the initial commit.

## Session protocol

1. Read the four files in the read order.
2. Check `docs/PROGRESS.md` for the exact next task and known traps.
3. If code exists, run `make check` to establish a green baseline.
4. Work tasks in order, checking boxes and committing after each task.
5. Stop at the chunk boundary.
6. Update `docs/PROGRESS.md` with status, what works, what is broken, next task, traps, and commands.
7. Push the branch if a remote exists.

## Commands

These commands are created in C01. Until then, they are targets, not guarantees.

```bash
make dev       # run the desktop app
make test      # cargo test --workspace
make lint      # cargo fmt --check + cargo clippy --all-targets -- -D warnings
make check     # lint + test + build
make sync-spec # update the vendored protocol snapshot
```

Direct commands:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p huginn-client
```

## License headers

Every source file must begin with the AGPL-3.0-or-later header below. It is the
notice described by `LICENSE`; the license file contains the project notice and
the terms and conditions, without the how-to-apply appendix.

```text
Huginn Client — the native, Discord-like desktop client for the Huginn network.
Copyright (C) 2026 Artemii Fedotov (n45037)

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU Affero General Public License as published
by the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU Affero General Public License for more details.

You should have received a copy of the GNU Affero General Public License
along with this program.  If not, see <https://www.gnu.org/licenses/>.
```

Use the file's comment syntax: `//` for Go and Rust, `--` for SQL and Lua, and
`#` for shell scripts, Makefiles, and Dockerfiles. Put a shebang first when one
exists. Leave one blank line between the header and the first package comment
or code.

Scope: Go, Rust, SQL, shell, Makefile, Dockerfile, Lua, and any future source
language. Markdown, TOML, YAML, JSON, and compose files are exempt, as are
vendored or generated files that keep an upstream header. In a Dockerfile, keep
the `# syntax=...` parser directive on the first line and place the header after
it.

Rules:

- New files are not complete until the header is present.
- Keep the first line accurate for this repository; never change the copyright line.
- Never remove, shorten, or replace the header.
- If a generated or vendored file cannot carry the header, record the exception in `docs/PROGRESS.md`.

## Definition of done

A task is done only when:

- Code is implemented and follows the architecture boundaries below.
- Tests cover the new behavior, including failure paths.
- `make check` is green.
- Every new or modified source file carries the AGPL header from **License headers**.
- `CLIENT_GUIDE.md` is updated if the behavior is protocol-visible or relevant to third-party clients.
- The chunk checkbox is checked.
- The commit is made with a conventional message.
- `docs/PROGRESS.md` is updated before the session ends.

## Architecture map (intended)

```text
client/
  AGENTS.md
  CLIENT_GUIDE.md          # third-party client implementation guide
  docs/
    PLAN.md
    PROGRESS.md
    architecture.md
    security.md
    adr/
  plans/
    01-foundation.md
    ...
  spec/                    # pinned snapshot of huginn-protocol
  SPEC_VERSION
  crates/
    app/                   # binary entry point, app lifecycle, windows
    ui/                    # GPUI views, components, theme, layout
    api/                   # REST client, types, errors, retry
    gateway/               # WebSocket lifecycle, heartbeat, resume, event bus
    identity/              # keypair, recovery phrase, keychain, signing
    store/                 # SQLite cache, migrations, outbox
    rtc/                   # WebRTC peer connection and signaling
    audio/                 # cpal, Opus, AEC/NS/AGC, jitter buffer
    media/                 # camera, screen capture, video rendering
    gif/                   # provider abstraction, Klipy/Giphy adapters
  assets/
  scripts/
```

Rules:

- `huginn-ui` contains GPUI widgets and views only.
- `huginn-api`, `huginn-gateway`, `huginn-identity`, `huginn-store`, `huginn-rtc`, `huginn-audio`, `huginn-media`, and `huginn-gif` must not depend on `huginn-ui`.
- Protocol types belong in a generated or hand-written `huginn-protocol` module inside `huginn-api`; do not scatter JSON shapes across views.
- The app crate wires dependencies together; it does not contain business logic.

## Cross-repo contracts

- `huginn-protocol` is normative. The client vendors a pinned snapshot in `spec/` and records the version in `SPEC_VERSION`.
- Do not change wire behavior in a client-only session. If a protocol change is required, stop and record it in `docs/PROGRESS.md`; the change starts in `huginn-protocol`, then lands in nest/flock/client.
- The client must work with the current and previous nest API major version where possible.
- `CLIENT_GUIDE.md` must stay accurate enough that another person or AI can build a client without reading this repository's source.

## Security rules

- Treat all nest and flock responses as untrusted input.
- Validate URLs before opening them; only `https` for remote media and links.
- Do not render HTML or execute remote content.
- Store access tokens and refresh tokens in the keychain or an encrypted store, not plaintext config.
- Clear tokens and cached private data on logout.
- Redact tokens, keys, and message contents from logs.
- GIF embeds reveal the user's IP to the provider; keep the “don't autoplay external media” setting working.
- Never disable TLS verification, even in development builds.

## Hand-off note requirements

`docs/PROGRESS.md` must contain:

- Last session date and agent.
- Current chunk and exact next task.
- Build/test status.
- What works.
- What is broken or stubbed.
- Traps, environment quirks, and commands that matter.
- Open questions or protocol gaps.

The hand-off is written for an agent with no memory of the previous session. If it would not be enough to continue, it is not complete.

## What not to do

- Do not add a second UI framework or a webview.
- Do not put protocol logic in GPUI components.
- Do not store provider GIF binaries.
- Do not invent a local-only message format that the nest cannot validate.
- Do not work on multiple chunks in one session.
- Do not modify the vendored `spec/` by hand; use `make sync-spec`.
- Do not add or edit a source file without the AGPL header.
