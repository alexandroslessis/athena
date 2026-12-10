# Athena

A local AI agent app for your own machine. Athena runs an agent (a model that can read and edit
your files, run commands and search the web) on a Rust backend, behind a native Windows window.
It talks to any OpenAI-compatible endpoint: Ollama, LM Studio, llama.cpp, OpenRouter, or anything
else that serves `/v1/chat/completions`. Nothing is hosted, there are no accounts, and your
conversations stay in a folder on your disk.

It is built for coding and agent work in your own projects: a desktop alternative to a terminal
coding agent, with the conversation, the diff, the files and a terminal side by side.

Status: version 0.5.0 (2026-12-10). Windows 10/11 x64 only. The interface is native (Rust and
[GPUI](https://www.gpui.rs), through [GPUI Kit](https://github.com/longbridge/gpui-kit)); there is
no web page, no Electron and no WebView. Install it with the per-user installer, or build it from
source (see "Install").

## What it can do

- **Projects and threads.** A sidebar of projects (a folder each, or none) and their threads, with
  search, pinning, archiving, renaming, branching a thread from a message, and a command palette
  (`Ctrl+K`). While the agent works you can queue a message, steer the turn, stop it or retry a
  prompt.
- **A coding agent with tools.** A terminal (PowerShell or Git Bash) and background processes;
  read, write and patch files; search; a todo list; questions back to you; one-call scripts
  (PowerShell, Python or bash); web search and page fetch (no key needed); image analysis; and
  subagents for parallel or background work. The runtime has an MCP client, but MCP servers cannot
  be configured from the app yet ([GAPS.md](GAPS.md)).
- **You stay in control.** Five modes (Manual, Plan, Accept edits, Auto, YOLO) decide what asks
  first; approvals and questions show as a panel above the message box. File edits and commands
  are checked against a path policy, and an optional low-integrity shell sandbox limits where a
  command can write.
- **Skills.** Reusable instructions (`SKILL.md` folders) the agent loads when they fit. A set is
  bundled; you can write your own, keep skills inside a repository, and see what the agent
  learned.
- **Memory.** Notes about you and your projects that carry across threads, in tiers (core, per
  project, archive), with a security scan on every write and a screen to read, edit and delete
  them.
- **Review and curator.** After a turn the agent can review what happened and propose memory and
  skill updates, and a curator tidies the skill library. Writes that come from content the agent
  merely read wait in a staging area for your yes.
- **Panes.** A right panel with the **diff** of what the agent changed (this turn, this thread,
  the working tree or the branch; revert a file), a **Files** tab (tree, viewer, `Ctrl+P`
  finder) and a **terminal**, plus a terminal drawer at the bottom, all on the thread's folder.
- **Models and cost.** Several endpoints, per-model settings, separate models for background jobs
  (titles, compression, review), a provider fallback chain, request limits per provider, and a
  usage page with tokens, requests and prices.
- **Editors.** `athena-acp.exe` lets Zed or t3code use Athena as their agent over the Agent
  Client Protocol, on the same data folder.
- **Looks.** Light and dark themes (t3code's default, Zed's One and Ayu, and your own Zed theme
  files), text sizes in pixels (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`) and density, keyboard shortcuts
  (the JetBrains keymap by default) and accessible names for screen readers.

## Install

**The installer** (from 0.5.0 on). Download `Athena_<version>_x64-setup.exe` from the repository's
GitHub releases and run it. It installs for your Windows user only (no administrator prompt) into
`%LOCALAPPDATA%\Programs\Athena`: `athena.exe` (the app), `athena-acp.exe` (the editor agent), a
Start menu shortcut and, if you tick it, a desktop shortcut. Running a newer installer updates
Athena in place; uninstall it from Settings > Apps > Installed apps. Neither touches your data
(`%APPDATA%\athena`). The installer is not code-signed, so SmartScreen may warn about an unknown
publisher ("More info" > "Run anyway"). Building the installer yourself:
[docs/RELEASING.md](docs/RELEASING.md).

**Build from source.** You need Windows 10/11 x64, the Visual Studio Build Tools (the "Desktop
development with C++" workload and the Windows 11 SDK), Git and [rustup](https://rustup.rs);
`rust-toolchain.toml` pins Rust 1.98.1 and rustup fetches it on the first build.

```powershell
git clone <this repository> athena
cd athena
cargo run --release --bin athena       # the app: target\release\athena.exe (the first build takes a while)
cargo build --release -p athena-acp    # the editor agent: target\release\athena-acp.exe
```

On first start a welcome page asks for an endpoint (its address, an API key if it needs one, and a
model) and a folder to work in. API keys are stored in the Windows Credential Manager, never in a
file.

## Where things live

| What | Where |
|---|---|
| Everything of yours | `%APPDATA%\athena` (set `ATHENA_HOME` to use another folder) |
| Threads | `sessions.db` (SQLite) in that folder |
| Skills and memory | `skills\`, `memories\` and `memory.db` in that folder; a repository's own skills in its `.agents\skills` |
| Your Zed theme files | `themes\` in that folder |
| Working folders of projects that have no folder | `scratch\` in that folder |
| API keys | Windows Credential Manager (service `athena`) |

Copy the data folder to back everything up. One Athena window uses a data folder at a time;
`athena-acp.exe` can run beside it.

## A short tour

1. Start `athena.exe` and finish the welcome page.
2. Add a project (a folder) in the sidebar and press `Ctrl+N` for a new thread.
3. Type a task. `@` mentions a file, `/` lists commands and skills, the paperclip (or dropping a
   file anywhere on the thread) attaches files and images.
4. Watch the tool cards in the conversation and answer approvals in the panel above the message
   box.
5. Open the right panel (`Ctrl+Alt+B`): Diff shows what changed, Files browses the folder,
   Terminal is a shell in it.
6. Open Settings (`Ctrl+,`) for providers, models, tools, budget, memory, skills and usage.

The [user guide](docs/user/README.md) has each of these in detail: [getting started](docs/user/getting-started.md),
[providers and models](docs/user/providers-and-models.md), [modes and approvals](docs/user/modes-and-approvals.md),
[projects and threads](docs/user/projects-and-threads.md), [skills](docs/user/skills.md),
[memory](docs/user/memory.md), [diff, files and terminal](docs/user/panes.md), [settings](docs/user/settings.md),
[keyboard shortcuts](docs/user/shortcuts.md), [using Athena from an editor](docs/user/editors.md) and
[data, backup and troubleshooting](docs/user/data-and-troubleshooting.md). Athena's agent knows
itself too: ask it to set something up and it loads its bundled `athena` skill.

## For developers

Start with [AGENTS.md](AGENTS.md) (the rules and the commands), then the guides in
[docs/](docs/): [architecture](docs/ARCHITECTURE.md), [conventions](docs/CONVENTIONS.md),
[workflow](docs/WORKFLOW.md), [testing](docs/TESTING.md), [pitfalls](docs/PITFALLS.md) and the
native interface's [plan and reference](docs/native-ui/README.md). [GAPS.md](GAPS.md) lists what is
missing and [FEATURES.md](FEATURES.md) what is built.

The crates: `athena` (the app, in `crates/native`), `athena_core` (the application layer the
interface calls), `athena_runtime` (sessions, turns, subagents, review), `athena_tools`,
`athena_memory`, `athena_store` (SQLite), `athena_prompts`, `athena_llm` and `athena_agent`
(providers and the agent's steps), `athena-acp` (the editor agent) and `athena_testdir`.

## Acknowledgements

Athena is heavily inspired by [NousResearch's Hermes Agent](https://github.com/NousResearch/hermes-agent):
its agent design, its skills and its memory. Code was adapted from Goose (the providers and the
agent's steps) and from Zed's GPUI, which Athena uses through GPUI Kit; the layout follows t3code.
All of it is used under its licence: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Licence

GPL-3.0-or-later ([LICENSE](LICENSE)). Third-party code and assets keep their own licences
([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
