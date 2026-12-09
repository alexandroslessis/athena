# hermes-rs — guide for coding agents

Read this file first, whole. It is the hub: what this project is, the rules that apply to every
change, the commands, and where everything else is written down. The detailed guides are in
[`docs/`](docs/); read the one for the task at hand before writing code.

## What this project is

> **Phase 9 in progress (2026-12-09).** CP9.1 retired the Tauri app (`crates/desktop`, Hermes's
> frontend, its patches and plugin, the webapp build, `HERMES_COMMIT`, `PORTING.md`), the frozen
> GPUI app (`crates/app`) and the vendored Zed. The app is now the native one alone; the ACP agent
> moved to `crates/acp`. The rest of this guide and the docs it points to are rewritten in CP9.3:
> where they still talk about the page, the gateway's protocol, patches or `PORTING.md`, that is
> history ([docs/native-ui/PHASES.md](docs/native-ui/PHASES.md), Phase 9). There is no installer
> build right now (`scripts/build-installer.ps1` explains and exits 1): a standalone NSIS installer
> is written in CP9.5 (the user's decision, 2026-12-09).

A Windows desktop app: an agent harness in the spirit of **Hermes** (NousResearch's agent,
`../hermes-agent`, Python) on a **Rust backend**, with a native interface:

- **Frontend:** `crates/native` (`hermes-native.exe`), a Rust/GPUI app on GPUI Kit in t3code's
  shape ([docs/native-ui/](docs/native-ui/README.md)). It calls `hermes_core` in-process.
- **Backend:** ours. `crates/core` (`hermes_core`, the application layer); behind it are the agent
  runtime (`crates/runtime`), tools (`crates/tools`), memory (`crates/memory`), the SQLite store
  (`crates/store`), prompts (`crates/prompts`), and the provider/agent-loop layer taken from Goose
  (`crates/llm`, `crates/agent`).
- **For editors:** `crates/acp` (`hermes-acp.exe`), the agent over the Agent Client Protocol for
  Zed and t3code ([docs/acp/](docs/acp/README.md)).
- **Use case it's built for:** a local coding/agent harness on the user's own machine, talking to
  an OpenAI-compatible endpoint (Ollama, LM Studio, llama.cpp, OpenRouter…). It replaces Claude
  Code / opencode / Goose for the user. Nothing hosted, no server mode, no accounts.

## Read next, by task

| Task | Read |
|---|---|
| Any code change | [docs/CONVENTIONS.md](docs/CONVENTIONS.md), [docs/WORKFLOW.md](docs/WORKFLOW.md) |
| Understanding the code | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Testing anything | [docs/TESTING.md](docs/TESTING.md) |
| Implementing a missing feature | [GAPS.md](GAPS.md) (what's missing) → [docs/GAPS-PLAYBOOK.md](docs/GAPS-PLAYBOOK.md) (how to do each one) |
| Something behaves oddly | [docs/PITFALLS.md](docs/PITFALLS.md) — read it *before* debugging; most surprises are in it |
| Building the installer / shipping | None since CP9.1 (`scripts/build-installer.ps1` says why); a standalone NSIS installer comes in CP9.5 ([docs/native-ui/PHASES.md](docs/native-ui/PHASES.md)); [docs/RELEASING.md](docs/RELEASING.md) describes the retired Tauri bundle |
| Performance work | [scripts/perf/README.md](scripts/perf/README.md) |
| Backend v2 (request-frugal agent, self-improvement, security, Rust cleanup) | [docs/backend/PHASES.md](docs/backend/PHASES.md) — planned 2026-11-11; phase by phase, with checkpoints |
| ACP (using the agent from Zed / t3code: `hermes-acp.exe`) | [docs/acp/README.md](docs/acp/README.md), then [docs/acp/PHASES.md](docs/acp/PHASES.md) — built 2026-11-10 (Zed; t3code later) |
| opencode plugin (Hermes memory, skills, self-improvement inside opencode: `hermes-opencode.exe` + TS shim) | [docs/opencode/README.md](docs/opencode/README.md), then [docs/opencode/PHASES.md](docs/opencode/PHASES.md) — planned 2026-11-11, not built |
| Native UI (a Rust/GPUI app in t3code's shape, replacing the Tauri frontend: `hermes-native.exe`) | [docs/native-ui/README.md](docs/native-ui/README.md), then [docs/native-ui/PHASES.md](docs/native-ui/PHASES.md) — planned 2026-11-17; Phases 0–7 done (spike and dev loop, `hermes_core`, design system and app frame, sidebar, thread view, composer incl. approvals and questions, right panel: diff, files, terminal; the Hermes screens: settings, memory, skills, staging, review results, usage, 2026-12-01, Phase 7 merged), Phase 8 CP8.1 built and reviewed (first run, accessibility, scaling, the installer with both apps; 2026-12-01, merged; released in v0.4.5 as a preview beside the Tauri app); the trial's 39 findings built and reviewed as CP8.2 to CP8.9 (2026-12-09, branch `native/p8-trial`, not merged; whole-batch checklist under CP8.9 in `docs/native-ui/progress/phase-8.md`); CP8.10 (six follow-ups: gear icon, sidebar lines, smooth rings and dots, the card's room, cached models) built and reviewed 2026-12-09 on the same branch; the phase stays open for the trial (further findings become CP8.11 and on); ships as v0.5 |

`PLAN.md` and `FEATURES.md` are from the GPUI era (2026-10/11). `FEATURES.md`'s keep/later/drop
scope still holds; `PLAN.md`'s milestones are history. `GAPS.md` is the live to-do list.

## Ground rules (every change)

(Rules 1, 2, 4, 5 and 10's `PORTING.md` / patch parts were about the Tauri page and following
Hermes's commits; both are gone since CP9.1 and the rules are rewritten in CP9.3. `hermes-acp`
still speaks Hermes's `tui_gateway` shapes inside its own process, `crates/acp/src/gateway/`.)

1. **Protocol: port Hermes. Backend: ours.**
   - *Protocol:* the page's protocol (JSON-RPC methods, REST routes, event shapes) stays exactly
     what Hermes's frontend expects. Find how Hermes does it (its frontend's calls, the contract,
     its Python) and port the shapes. A wrong shape is worse than none (rule 5).
   - *Backend:* the agent's behaviour (loop, tools, review, curator, memory, prompts) is ours and
     may deviate from Hermes where that helps (see [docs/backend/PHASES.md](docs/backend/PHASES.md)).
   - *Native UI* (`crates/native`, [docs/native-ui/](docs/native-ui/README.md)): has no protocol;
     it calls `hermes_core` in-process. The protocol rule applies to the Tauri page only.
     When we deviate, the module doc says so and why, and the `PORTING.md` row is marked
     `diverged`, so a Hermes update knows not to re-port it. See
     [docs/WORKFLOW.md](docs/WORKFLOW.md).
2. **Cite the source.** A module ported from Hermes says where from in its header
   (`//! Hermes: \`tools/process_registry.py\` (...)`). These lines are the port map that makes
   Hermes updates tractable. Add a row to `PORTING.md` for a new module.
3. **Copy, never depend.** Code from Hermes, Goose or Zed is copied in and adapted; never add a
   dependency on their repos or published crates. Ordinary crates.io crates are fine — prefer one
   already in `Cargo.lock`. One exception (user, 2026-11-17): the native UI depends on `gpui-kit`
   and the GPUI snapshot crates it pins (`gpui-pre*`), pinned to exact versions (`=x.y.z`) and
   upgraded on purpose. No other Zed code in `crates/native` or `hermes_core`.
4. **Don't touch Hermes's tree.** `../hermes-agent` is read-only. The frontend is rebuilt from it
   by `git archive`; changes go in `crates/desktop/patches/` (rare, small, documented) or
   `plugins/hermes-rs/` (hiding).
5. **Unimplemented means "not here".** A method we don't serve answers JSON-RPC `-32601`, a route
   we don't serve answers 404 `"No such API endpoint"`; the page treats both as "older backend,
   feature absent" and hides or degrades. A *wrong* answer is worse than none. Hide UI for
   features we won't serve (`hide.css` / `plugin.js`).
6. **Shared store schema is frozen.** `sessions.db` is shared with the GPUI app. Don't change its
   schema; keep new per-session data in a JSON side file in the data folder (like
   `branches.json`, `hermes-imports.json`). Additive store *methods* are fine.
7. **Never block the async workers.** File, git, SQLite and process work from an async handler
   goes through `tokio::task::spawn_blocking`.
8. **Prompt caching.** Never rewrite past messages or the system prompt mid-session (compression is
   the one exception). Settings that change what the model sees apply from the next turn or the
   next session.
9. **Tests and a live check for every feature.** Unit tests in the module; a runtime turn test when
   the agent loop is involved; a live check of the native app (`scripts/perf/native-*-check.ps1`,
   docs/TESTING.md §6) where it helps. See [docs/TESTING.md](docs/TESTING.md). Tests make their
   folders with `hermes_testdir::tempdir()` (not `tempfile` directly; the `TestDir` field goes
   LAST in a fixture) and `scripts/clean-test-temp.ps1 -Delete` sweeps what is left: leaked test
   folders once filled 300 GB of the user's disk (docs/PITFALLS.md, "Test folders that do not go
   away").
10. **Leave the docs true.** A feature commit also updates `GAPS.md` (✅ + date), `PORTING.md`
    (map row), `scripts/perf/README.md` (new check), `crates/desktop/patches/README.md` (new
    patch), and any doc it makes stale.

## Working with the user

- The user (Alexandros) is strong in Python, intermediate in C++, new to Rust. When explaining
  Rust, relate it to Python/C++ (trait ≈ abstract base class / concept, `Arc<Mutex<T>>` ≈ a
  shared_ptr to a locked object, crate ≈ package, cargo ≈ pip + venv + make).
- **Never touch the user's running app or data.** Their app runs from `target/debug` or
  `target/release` with data in `%APPDATA%\hermes-rs`. Build with
  `CARGO_TARGET_DIR=target/claude` (theirs locks `target/debug`), test against your own instance
  (the native checks use their own data folders under `target/`), and only ever stop processes
  whose path is under `target\claude`.
- Don't screenshot or drive the user's app. The native UI is checked with layout
  assertions and image snapshots of your own instance only (data in `target/native-test`), as
  cropped images, reviewed by a subagent ([docs/native-ui/README.md](docs/native-ui/README.md),
  "The dev loop"). After a UI-affecting change, end with a
  numbered checklist for the user: where to click, what should happen.
- An API key for real-model tests may be in the environment variable `hermes_rs_or_api_key`
  (OpenRouter). Never print it, log it or write it to a file. Prefer the mock providers.
- Commit when a feature is done and checked; push only when asked. Commit messages end with the
  `Co-Authored-By:` trailer the session tells you to use.
- The user asked for "no performance checks for the time being" (2026-11-04): don't start perf
  investigations unprompted, but don't regress the hot paths either.

## Commands

```powershell
$env:CARGO_TARGET_DIR = "target/claude"
cargo build -p hermes-native                     # the app (debug)
cargo test -p hermes-acp                         # the ACP agent: unit tests and the exe on pipes
cargo test -p hermes_core                        # the application layer
cargo test -p hermes_runtime --test turns        # agent-loop tests against a mock HTTP provider
powershell -NoProfile -File scripts/native/check.ps1   # native UI: build, layout tests, snapshots (docs/TESTING.md §6)
powershell -NoProfile -File scripts/perf/native-thread-check.ps1    # native live turn (mock provider)
powershell -NoProfile -File scripts/native/a11y-check.ps1           # accessibility tree
cargo test -p hermes_tools -p hermes_memory -p hermes_store -p hermes_prompts
cargo build --workspace --locked                 # everything
```

Tools on this machine: Node 26 in `tools/node` (not on PATH: call `tools/node/node.exe`; only
`scripts/acp/acp-probe.mjs` needs it now); Python
via `~/.local/bin/uv.exe run --no-project ...` (`python` on PATH is the Microsoft Store stub);
`git`; `gh` (signed in; releases only, when the user asks). Package names: `hermes-acp`, `hermes_runtime`, `hermes_tools`,
`hermes_memory`, `hermes_store`, `hermes_prompts`, `hermes_llm`, `hermes_agent`, `hermes-native`,
`hermes_core`.

## Where things are

| Path | What |
|---|---|
| `crates/acp/` | `hermes-acp.exe`, the agent for editors over ACP ([docs/acp/](docs/acp/README.md)): `src/acp/` the ACP server, `src/gateway/` the engine it drives (Hermes's `tui_gateway` methods over `hermes_core`, trimmed to what the server calls; moved from the retired `crates/desktop` in CP9.1), `tests/acp.rs` the exe on pipes |
| `crates/core/` | `hermes_core`: the application layer every front end calls (native UI Phase 1): `Core`, typed events, questions (the runtime's `UserBridge`), sessions, the side files, the app lock |
| `crates/runtime/` | Sessions, turns, delegation/subagents, compression, review, curator, MCP |
| `crates/native/` | The native UI on GPUI Kit (`hermes-native.exe`, [docs/native-ui/](docs/native-ui/README.md)); the settings screen (`settings/`, Phase 7: `mod.rs` the screen, `spec.rs` pages as data, `render.rs`, `api.rs` + `backend.rs` + `fixture.rs` the seam to `hermes_core`, `hermes/` Memory, Skills, Staging and Review results, `usage/` the Usage page), the moving things since CP8.5 (`design/motion.rs`: use it for any animation), the app frame since CP2.2 (`app.rs`, `workspace.rs`, `titlebar.rs`, `palette.rs`, `keymap.rs`, `ui_state.rs` = `native-ui.json`), the sidebar (`sidebar/`, Phase 3), the settings screen (`settings/`, a large modal over the window since CP8.9 (`workspace.rs` `settings_modal`); CP7.1: `mod.rs` `SettingsView` and the sections, `pages.rs` every page as data, `spec.rs` the row and control framework CP7.2/7.3 plug into, `render.rs`, `api.rs` the `SettingsApi` trait over the core's typed settings with `backend.rs` (real core) and `fixture.rs`, `schema.rs` what each config key accepts, `editor.rs` the "open in editor" setting; CP7.2 `hermes/`: the Memory, Skills, Staging and Review results pages, reading their own data through `SettingsApi`), the right panel (`panel/`, CP6.1: `mod.rs` the tab strip and `RightPanel`, `diff.rs` the diff tab over GPUI Kit's diff view, `data.rs` patches, scopes and the editor command, `backend.rs` its `hermes_core` calls, `fixture.rs` a fake repository; CP6.2 the Files tab: `files.rs` tree and toolbar, `tree.rs` the tree as data, `viewer.rs` the file view, `finder.rs` the `Ctrl+P` finder, `fs.rs` the disk rules (listing with `.gitignore`, reading, refusals, the index), `fixture_files.rs` a fake project; CP6.3 the Terminal tab and the "+" chooser), the terminal (`terminal/`, CP6.3: `emulator.rs` over `alacritty_terminal`, `session.rs` the `Pty` seam and pump, `view.rs` the renderer and input, `group.rs` per-thread terminals in the drawer and the panel, `fixture.rs` a scripted shell), the composer (`thread/composer/`, CP5.3: `ask.rs` requests and keys, `panel.rs` the approval and question drawer, `../../notify.rs` the taskbar flash and toast of a waiting thread; CP5.1: `model.rs` `ComposerModel` = the footer's controls read from the core, sends, the queue behind a running turn, stop, picks; `view.rs` the card, the queue strip and the model, effort and mode menus; `data.rs` modes, efforts, model filter, drafts kept in `native-ui.json`; the dev prompt strip is gone, `--dev-send` stays), and the thread view (`thread/`, CP4.1 to CP4.3: timeline, markdown, streaming, tool cards, work groups, turn footer, the header in the title bar (`header.rs`, `header_data.rs`); `fixtures/` holds a turn recorded from the real core; CP8.4: `scroller.rs` the virtual list, `navigator.rs` the message navigator's rules) the right-click menus and the selection in tool content (`menu.rs`, `select.rs`, CP8.6: every text field is made with `.context_menu(false)` and wrapped with `menu::FieldMenu`), the first-run welcome page (`onboarding.rs`, CP8.1, a mode of the settings view), the application id (`app_id.rs`), over the app model (`model/`: the one place that calls `hermes_core::Core`, or a fixture with `--fixture`; `model/models.rs` the endpoints' model list, read once and kept, CP8.10), the design layer (`src/design/`; the user's text size and density are `design/tokens.rs` `scale`, read at render, CP8.9) and themes (`src/theme/`), `hermes-native-gallery.exe` (stories), the element dump and layout checks (`src/dev/`, `src/testing.rs`), snapshot baselines (`snapshots/`); CP0.1's spike window is `hermes-native --spike` |
| `crates/tools/` | The agent's tools (terminal, files, search, skills, web, vision, checkpoints…) |
| `crates/memory/` | MEMORY.md / USER.md store and the memory tool |
| `crates/store/` | SQLite: sessions, messages, usage, projects |
| `crates/prompts/` + `prompts/` | Prompt text and tool schemas (`prompts/hermes/` is extracted from Hermes) |
| `crates/llm`, `crates/agent` | From Goose: messages, OpenAI-compatible provider, the agent's inference and tool steps (the loop is `crates/runtime/src/agent_loop.rs`) |
| `scripts/perf/` | The mock provider (`mock_llm.py`) and the native live checks (`native-*-check.ps1`) |
| `scripts/native/` | `check.ps1` (build, layout tests, snapshots) and `a11y-check.ps1` |
| `scripts/acp/` | `acp-probe.mjs`: talks to `hermes-acp.exe` like an editor, by hand |
| `../hermes-agent` | The Hermes clone (read-only reference) |
| `skills/`, `assets/skills/` | Bundled skills (from Hermes), embedded in the binary |
