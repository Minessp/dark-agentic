# Dark Hub

Desktop hub (Tauri 2) to run faceless ("dark") YouTube channels: idea hunting → per-channel molds → production (script, voice, edit, thumb, SEO) → scheduled upload → analytics. Inspired by genieytb.com.

**Hard rule:** AI runs through the official subscription CLIs (Gemini CLI, Codex, Codex CLI) as subprocesses. Never add an AI API key path.

Plan + phase status: `docs/PLAN.md`. Update its checklist when a phase item lands. Read it instead of re-deriving scope.

## Layout

- `src/`: React 19 + Vite + Tailwind v4 + TanStack Query. `App.tsx` = sidebar shell, `pages/*.tsx` = one file per section.
- `src-tauri/src/`: Rust core. `lib.rs` wires state and commands. `db.rs` = SQLite + migrations. `tools.rs` = CLI/sidecar detection, `resolve()`, `command()`/`run()`. `ai/` CLIs, `google.rs` OAuth+YouTube, `studio.rs` channel studio, `ideas.rs`, `pipeline.rs` production, `publish.rs` upload+analytics, `media/` tts/pexels/kit/render, `secrets.rs` DPAPI. Always spawn through `tools::command()` (no console flash, kill on drop).
- `src-tauri/migrations/NNN_*.sql`: append-only. Register new files in `db::MIGRATIONS`. Never edit a shipped migration.
- DB file: `%APPDATA%\com.darkhub.app\hub.db`.

## Commands

- `pnpm build`: typecheck + frontend build (fast check, no Rust).
- `cd src-tauri && cargo test`: Rust unit tests.
- `cd src-tauri && cargo check`: fast Rust compile check. Prefer it over `tauri dev` for verification.
- `pnpm tauri dev`: run the app. `pnpm tauri build`: installer.

## AI CLI facts (verified 2026-12-08, don't re-run --help)

Gemini CLI login is dead: Google moved it to **Antigravity CLI** `~/.gemini/bin/agy.exe` (not on PATH; `tools::resolve` finds it). Its plan also serves Codex and GPT models (`agy models`, `agy usage`).

| CLI | Invocation | stdin | Resume |
|---|---|---|---|
| `agy` | `--output-format stream-json --input-format stream-json [--model id]` (no `-p`) | `{"event":"user","message":{"content":"..."}}` + newline | `--conversation <id>` |
| `Codex` | `-p --output-format stream-json --verbose --include-partial-messages` | raw prompt | `--resume <id>` |
| `codex` | `exec [resume <id>] --json --skip-git-repo-check [-m model] -` | raw prompt | `exec resume <id>` |

agy output: `init.conversation_id`, `step_update{step_type:"agent_response", text_delta}`, `result{status:SUCCESS|ERROR, response, error}`. Parsers + fixtures: `src-tauri/src/ai/parse.rs`.

## Agent chat (MCP)

`mcp.rs` serves MCP over HTTP inside the app at `127.0.0.1:47821/mcp?k=<token>` (token DPAPI secret `mcp_token`; requests with an Origin header are rejected). Wiring per CLI lives in `Provider::args(.., agent=true)`: Codex `--mcp-config` + `--allowedTools mcp__darkhub ...`, Codex `-c mcp_servers.darkhub.url=...`, Antigravity reads `~/.gemini/config/mcp_config.json` (written by `agy mcp add darkhub <url>` at startup) and needs `--settings '{"permissions":{"allow":["mcp(darkhub/*)"]}}'` in headless mode. New Hub tools go in `tool_list()` + `call()`.

Conversations live in `chat.rs` (tables `chats`, `chat_messages`): one background worker per chat answers queued messages turn by turn, `LIVE` holds the turn in progress, stop = abort task (ai::run kills the CLI process tree). Events: `chat` {chat_id, event} for deltas, `chats` (chat id) when rows change.

## Media facts

- ffmpeg on PATH (`~/.raea/bin`) is a minimal build without libx264/libass. `tools::resolve("ffmpeg")` picks the first build with libx264 (winget Gyan.FFmpeg).
- Edge TTS (`msedge-tts` crate, blocking) returns WordBoundary timings in 100 ns ticks; captions come from them (no whisper).
- The Bash tool collapses `\` to `\` even inside quoted heredocs. Write Rust with backslashes through Write/Edit.

## Conventions

- UI text is pt-BR. Code, comments and commits are English.
- Dark theme tokens live in `src/index.css` `@theme`: `ink panel raised line mute ember`. Use them, not raw hex.
- Tauri commands return `Result<T, String>` once they can fail. Frontend calls go through `invoke` inside `useQuery`/`useMutation`.
- Keep deps minimal. Check `Cargo.toml`/`package.json` before adding one.

## Token hygiene

- Never read `src-tauri/target/`, `node_modules/`, `dist/`, `src-tauri/gen/`, `pnpm-lock.yaml`, `Cargo.lock` (blocked in `.Codex/settings.json`).
- Pipe build/test output through `tail`. On failure, grep for `error`.
- Grep for a symbol before opening a whole file. Read with offset/limit.
