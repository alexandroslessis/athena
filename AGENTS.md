# Athena: guide for coding agents

Read this file first, whole. It is the hub: what the project is, the rules that apply to every
change, the commands, and where everything else is written down. The detailed guides are in
[`docs/`](docs/); read the one for the task at hand before writing code.

## What this project is

**Athena**: a Windows desktop app that runs an AI agent on a **Rust backend** behind a **native
GPUI interface**. One app, one repository:

- **The app:** `crates/native`, package `athena`, binary `athena.exe`. A native window on GPUI,
  through GPUI Kit, in the shape of t3code (sidebar of projects and threads, conversation,
  composer, right panel with diff / files, command palette, settings modal). Its plan
  and reference: [docs/native-ui/README.md](docs/native-ui/README.md).
- **The application layer:** `crates/core`, `athena_core`. Typed Rust calls and one event stream
  that every front end uses: sessions, turns, questions, git review, files, settings,
  skills, memory, staging, usage. The interface never calls the runtime directly.
- **The backend:** the agent runtime (`crates/runtime`), tools (`crates/tools`), memory
  (`crates/memory`), the SQLite store (`crates/store`), prompts (`crates/prompts`), and the provider
  and agent-step layer adapted from Goose (`crates/llm`, `crates/agent`).
- **The editor agent:** `crates/acp`, binary `athena-acp.exe`: Athena as the agent inside Zed or
  t3code over the Agent Client Protocol ([docs/acp/README.md](docs/acp/README.md)).
- **Use case:** a local coding/agent harness on the user's own machine, talking to an
  OpenAI-compatible endpoint (Ollama, LM Studio, llama.cpp, OpenRouter...). Nothing hosted, no
  server mode, no accounts.
- **Status:** v0.5.17 is built and not released yet (Phase 12's windows 4 and 5, CP12.10 to CP12.14, the last of the phase: the new-thread screen, palette, settings and dialogs; the to-do checklist, folded blocks, errors in plain words, search in threads, Undo; every screen looked at in every state). The last release is v0.5.16, 2026-12-26 (six fixes outside the checkpoints: background commands stay folded, pop-up lists for skills and subagents, the Diff tab with one file at a time and a folder menu, no "Athena" at the top left, a quieter icon). Before it, v0.5.15, released 2026-12-26 (Phase 12's window 3, CP12.7 to CP12.9: the sidebar and title bar, the conversation and the thread details card, and the message box). Before it, v0.5.14, released 2026-12-25 (Phase 12's window 2, CP12.3 to CP12.5: subagents run in the background, one that has ended can go on, and a fix for lost thread messages). Before it, v0.5.13, released 2026-12-25 (window 1, CP12.6, CP12.1 and CP12.2: subagents in the right panel, and the first flaws fixed), and v0.5.12, released 2026-12-24 (Phase 11's window 1, CP11.1 to CP11.5, came out as v0.5.6 on 2026-12-17; v0.5.7 added Open in default app to the file tree menu; window 2, CP11.6 to CP11.10, came out as v0.5.8 on 2026-12-22; window 3, CP11.11 to CP11.16, came out as v0.5.9 on 2026-12-23; window 4, CP11.17 to CP11.20, came out as v0.5.10 on 2026-12-23; window 5, CP11.21 to CP11.23, came out as v0.5.11 on 2026-12-24; window 6, CP11.24 to CP11.26, the last of Phase 11, came out as v0.5.12 on 2026-12-24. v0.5.5 came out on 2026-12-16; 0.5.0, with Phase 9 of the native UI plan, and 0.5.1 came out on 2026-12-10,
  0.5.2 on 2026-12-11; [CHANGELOG.md](CHANGELOG.md)). Phase 10 (the backlog from real use) is done:
  CP10.1 to CP10.7 shipped in 0.5.4, CP10.8 to CP10.12 in 0.5.5. Windows only.
  GPUI only.

Athena is heavily inspired by another open-source agent (its agent design, skills and memory) and
copies code from Goose and Zed's GPUI under their licences
([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)). Nothing here tracks those projects' commits or
copies from them on a schedule; the other agent's name is kept out of the repository by a check
(rule 7).

## Read next, by task

| Task | Read |
|---|---|
| Any code change | [docs/CONVENTIONS.md](docs/CONVENTIONS.md), [docs/WORKFLOW.md](docs/WORKFLOW.md) |
| Understanding the code | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Testing anything | [docs/TESTING.md](docs/TESTING.md) |
| Something behaves oddly | [docs/PITFALLS.md](docs/PITFALLS.md): read it *before* debugging; most surprises are in it |
| What is built, what is missing | [FEATURES.md](FEATURES.md), [GAPS.md](GAPS.md) (the live to-do list) |
| The native interface (look, plan, checkpoints) | [docs/native-ui/README.md](docs/native-ui/README.md), then [docs/native-ui/PHASES.md](docs/native-ui/PHASES.md) |
| Using the agent from Zed / t3code | [docs/acp/README.md](docs/acp/README.md) |
| Building the installer, shipping | [docs/RELEASING.md](docs/RELEASING.md); the user's step-by-step: [docs/INSTALLER-TUTORIAL.md](docs/INSTALLER-TUTORIAL.md) |
| Live checks and numbers | [scripts/perf/README.md](scripts/perf/README.md) |
| What the user sees and does (labels, settings, shortcuts, data folder) | The user guide, [docs/user/README.md](docs/user/README.md): a change to a label, a setting or a key updates its page (the shortcuts page is checked against `crates/native/src/keymap.rs` by a test) |
| The agent changing Athena from inside the app | The bundled `athena` skill, `assets/skills/autonomous-ai-agents/athena/SKILL.md`: keep its paths, commands and rules true when they change |

## Ground rules (every change)

1. **Copy, never depend.** Code from another project (Goose, Zed, t3code, an upstream agent) is
   copied in and adapted, never a dependency on its repository or its published crates. Ordinary
   crates.io crates are fine: prefer one already in `Cargo.lock`. One exception (user, 2026-11-17):
   the native UI depends on `gpui-kit` and the GPUI snapshot crates it pins (`gpui-pre*`), pinned to
   exact versions (`=x.y.z`) and upgraded on purpose, as their own commit. No other Zed code in
   `crates/native` or `athena_core`. Copied code is recorded in `vendor/SOURCES.md` and
   `THIRD_PARTY_NOTICES.md` and keeps its licence header.
2. **The backend's behaviour is ours.** The agent's loop, tools, review, curator, memory and prompts
   are written for this app. A module says in its `//!` header what it is and any decision a reader
   would otherwise question, with the reason. The interface layout follows t3code (structure, sizes,
   tokens, never its code); a native module that copies a layout cites its t3code source in its
   header.
3. **The interface calls `athena_core`, in-process.** Views read models; models call
   `athena_core::Core` through the one `Backend` seam (`crates/native/src/model/`); nothing in the
   UI touches the runtime, the store or a tool directly. A new backend capability gets a typed
   `athena_core` call and, when the UI must react, a `CoreEvent`.
4. **The store's schema changes only on purpose.** `sessions.db` holds the user's threads. Keep new
   per-thread or per-feature data in a JSON side file in the data folder (like `branches.json`,
   `projects.json`, `native-ui.json`); additive store *methods* are fine; a schema change needs the
   user's yes and a migration.
5. **Never block the async workers.** File, git, SQLite and process work reached from an async
   function goes through `tokio::task::spawn_blocking` (docs/ARCHITECTURE.md, "Threading rules").
6. **Prompt caching.** Never rewrite past messages or the system prompt mid-session (compression is
   the one exception). Settings that change what the model sees apply from the next turn or the next
   session.
7. **The old name stays out.** `scripts/check-names.ps1` fails when the name of the project Athena
   grew out of appears in a tracked file or file name outside its allow-list
   (`scripts/check-names.allow`: the licence attribution, the README's acknowledgement, a few named
   data files, each with a reason). It runs at the end of `scripts/native/check.ps1`. Do not add
   entries for convenience.
8. **Tests for every feature.** Unit tests in the module; a runtime turn test when the agent loop is
   involved; for the native UI, layout assertions and snapshot stories (and a live check script when
   a real turn matters). See [docs/TESTING.md](docs/TESTING.md). Tests make their folders with
   `athena_testdir::tempdir()` (not `tempfile` directly; the `TestDir` field goes LAST in a
   fixture), and `scripts/clean-test-temp.ps1 -Delete` sweeps what is left: leaked test folders once
   filled 300 GB of the user's disk (docs/PITFALLS.md, "Test folders that do not go away").
9. **Leave the docs true.** A feature commit also updates [FEATURES.md](FEATURES.md) and
   [GAPS.md](GAPS.md) (a done item leaves the to-do list), `scripts/perf/README.md` for a new live
   check, the module table in docs/native-ui/README.md when a module is added, the user guide
   (`docs/user/`) when a label, setting or key the user sees changes, and any guide it makes
   stale. `scripts/check-docs.ps1` fails on a link or a repository path in the docs that does
   not exist; it runs at the end of `scripts/native/check.ps1`.

## Working with the user

- The user (Alexandros) is strong in Python, intermediate in C++, new to Rust. When explaining
  Rust, relate it to Python/C++ (trait ≈ abstract base class / concept, `Arc<Mutex<T>>` ≈ a
  shared_ptr to a locked object, crate ≈ package, cargo ≈ pip + venv + make).
- **Never touch the user's running app or data.** Their app runs from `target/debug` or
  `target/release` with data in `%APPDATA%\athena`. Build with `CARGO_TARGET_DIR=target/claude`
  (theirs locks `target/debug`), run your own instance with `ATHENA_HOME` pointing at a folder
  under `target/` (the checks use `target/native-test` and `target/native-live`), and only ever
  stop processes whose path is under `target\claude`.
- Don't screenshot or drive the user's app. The native UI is checked with layout assertions and
  image snapshots of your own instance (data in `target/native-test`), as cropped images, reviewed
  by a subagent ([docs/native-ui/README.md](docs/native-ui/README.md), "The dev loop"). After a
  UI-affecting change, end with a numbered checklist for the user: where to click, what should
  happen.
- An API key for real-model tests may be in the environment variable `athena_or_api_key`
  (OpenRouter). Never print it, log it or write it to a file. Prefer the mock providers
  (`scripts/perf/mock_llm.py`, wiremock in the tests).
- Commit when a feature is done and checked; push only when asked. Commit messages end with the
  `Co-Authored-By:` trailer the session tells you to use. Never commit secrets, the data folder or
  `target/`.
- The user asked for "no performance checks for the time being" (2026-11-04): don't start perf
  investigations unprompted, but don't regress the hot paths either.

## Commands

From the repository root, in PowerShell, building into `target/claude`:

```powershell
$env:CARGO_TARGET_DIR = "target/claude"
cargo build --workspace --locked                 # everything
cargo run --bin athena                           # the app (debug; --fixture shows fake data and needs no core)
cargo test -p athena_runtime --test turns        # agent-loop tests against a mock HTTP provider
cargo test -p athena_core -p athena_tools -p athena_memory -p athena_store -p athena_prompts -p athena_llm -p athena_agent
cargo test -p athena-acp                         # the editor agent: unit tests and the black-box tests
powershell -NoProfile -File scripts/native/check.ps1       # native UI: build, layout tests, snapshots, names check, docs check
powershell -NoProfile -File scripts/check-names.ps1        # the old name stays out (-Strict too: no temporary entries are left)
powershell -NoProfile -File scripts/check-docs.ps1         # every doc link and repository path exists
powershell -NoProfile -File scripts/native/a11y-check.ps1  # Windows UI Automation names of our own instance
powershell -NoProfile -File scripts/perf/native-thread-check.ps1   # a live turn against the mock provider
powershell -NoProfile -File scripts/clean-test-temp.ps1    # dry run; add -Delete to remove leaked test folders
```

Package names: `athena` (the app), `athena_core`, `athena_runtime`, `athena_tools`, `athena_memory`,
`athena_store`, `athena_prompts`, `athena_llm`, `athena_agent`, `athena-acp`, `athena_testdir`.
Tools on this machine: Python only through `~/.local/bin/uv.exe run --no-project ...` (`python`
on PATH is the Microsoft Store stub); Node 26 in `tools/node` (gitignored, not on PATH, used by
`scripts/acp/acp-probe.mjs`); `git`; `gh` (signed in; releases only, when the user asks).

Windows notes: PowerShell 5.1 has no `&&`; Git Bash is available, but run `cargo` and the scripts
from PowerShell. Paths in Rust go through `Path`/`PathBuf`; child processes get `CREATE_NO_WINDOW`.
More: docs/PITFALLS.md, "Shell and tooling (Windows)".

## Where things are

| Path | What |
|---|---|
| `crates/native/` | The app (`athena.exe`) and `athena-gallery.exe` (every component and screen with fake data). `src/app.rs`, `workspace.rs`, `titlebar.rs`, `palette.rs`, `keymap.rs`, `ui_state.rs` (`native-ui.json`): the frame. `sidebar/`, `thread/` (timeline, tool cards, header, `composer/`), `panel/` (diff, files, finder), `settings/` (the modal; `athena/` holds Memory, Skills, Staging and Review results; `usage/`), `onboarding.rs`, `model/` (the one place that calls `athena_core`, or a fixture with `--fixture`), `design/` (tokens, components, motion, a11y), `theme/`, `gallery/` and `snapshots/` (stories and baselines), `dev/` and `testing.rs` (the element dump and layout checks) |
| `crates/core/` | `athena_core`: `Core`, typed events, questions (the runtime's `UserBridge`), sessions and turns, settings and the config record, providers and endpoints, git review, files, attachments, skills, memory, staging, usage, the side files, the app lock |
| `crates/runtime/` | Sessions, turns (the agent loop), subagents, compression, review, curator, signals, the MCP client, the request ledger and governor |
| `crates/tools/` | The agent's tools (terminal, files, search, scripts, skills, web, vision, checkpoints...), the path policy, approvals, the shell sandbox, taint and staging |
| `crates/memory/` | The memory store (`memory.db` plus the exported `MEMORY.md` and `USER.md`), tiers, notes, retrieval, the memory tool |
| `crates/store/` | SQLite: sessions, messages, usage, projects; one writer thread |
| `crates/prompts/` and `prompts/` | Prompt text (`prompts/text`, `prompts/identity.md`) and tool schemas (`prompts/tools`), the system-prompt builder |
| `crates/llm`, `crates/agent` | From Goose: messages, the OpenAI-compatible provider, model metadata; the agent's inference and tool steps (the loop is `crates/runtime/src/agent_loop.rs`) |
| `crates/acp/` | `athena-acp.exe`: the editor agent (`src/acp/`), with the gateway layer it drives (`src/gateway/`) |
| `crates/testdir/` | `athena_testdir`: test folders that really get removed on Windows |
| `assets/skills/` | Bundled skills, embedded in the binary and copied into the user's skills folder on every start (`autonomous-ai-agents/athena/` is the skill about Athena itself); `assets/athena/` the icon pack |
| `scripts/` | `native/` (the checks), `perf/` (live checks, the mock model), `acp/` (a probe), `check-names.*`, `check-docs.ps1`, `bump-version.ps1`, `release.ps1`, `build-installer.ps1`, `make-app-icon.py`, `clean-test-temp.ps1` |
| `installer/` | `athena.nsi`: the NSIS installer script (per-user; `scripts/build-installer.ps1` builds it; `app_id.rs`'s test keeps its application id and files true) |
| `docs/` | The guides; `native-ui/` (plan, reference, the phase's progress note, t3code reference images), `acp/`, `user/` (the user guide) |
