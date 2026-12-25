---
name: athena
description: "Use when a task is about Athena itself: configuring Athena (its endpoints, skills, memory), or changing Athena's own source code."
version: 1.0.0
author: Athena
license: GPL-3.0-or-later
platforms: [windows]
metadata:
  athena:
    tags: [athena, settings, configuration, endpoints, models, themes, source-code, rust, cargo, development]
    category: autonomous-ai-agents
    related_skills: [athena-tools-guide]
---

# Athena

Athena is the app you are running in: a Windows desktop app (Rust, a native GPUI window) that runs
this agent on the user's machine against any OpenAI-compatible endpoint. This skill says where
Athena keeps things, how each kind of change is made, and the rules for changing its code. It is a
map, not the whole manual: the user guide and the architecture document hold the detail (below).

## 1. Find out which case you are in

**Using the app** (the usual case): the user wants a setting changed, a model added, a skill or a
memory written. Work through the app and your own tools (section 3). No source code is involved.

**Changing Athena's code**: only in a *source checkout*, a folder holding `Cargo.toml`, `AGENTS.md`
and `crates/native/`. Usually it is the thread's own folder; otherwise ask the user where it is.
In a checkout, read `AGENTS.md` first, whole, then the document for the task (section 5).

**The docs**: in a source checkout, `docs/user/` is the user guide (one page per topic:
`getting-started.md`, `providers-and-models.md`, `modes-and-approvals.md`,
`projects-and-threads.md`, `skills.md`, `memory.md`, `panes.md`, `settings.md`, `shortcuts.md`,
`editors.md`, `data-and-troubleshooting.md`) and `docs/ARCHITECTURE.md` explains the code. An
installed app ships no docs folder: then go by this skill and what the Settings screen shows, and
say so when you are unsure.

## 2. Where Athena keeps things

The **data folder** is `%APPDATA%\athena`, or the folder in the `ATHENA_HOME` environment variable
when it is set. In PowerShell: `if ($env:ATHENA_HOME) { $env:ATHENA_HOME } else { "$env:APPDATA\athena" }`.

| Path in the data folder | What it is | Who writes it |
|---|---|---|
| `sessions.db` | Threads and messages (SQLite) | the app |
| `config.json` | Endpoints (`providers`, each with its `context_length` and per-model `model_settings`, e.g. `{"qwen3:32b": {"context_length": 40960}}`), the default endpoint and model, the side-job models | Settings ▸ Providers / Models |
| `endpoint-names.json` | The name each endpoint id was last saved or removed under (a removed one still has a name on the Usage page) | the app |
| `desktop-config.json` | Every other setting, as dotted keys (`budget.profile`, `memory.write_approval`, `approvals.mode`: `manual`, `accept_edits`, `plan`, `auto` or `yolo`, `subagents.choose_models`, `background.wake_agent`, ...) | Settings |
| `native-ui.json` | Window, panels, theme, text size, density, editor, drafts, session tabs | the window |
| `python-envs.json` | The Python environment the user picked per project folder (and subproject), and environments added by path (a found one is only suggested, never written or activated) | the thread details card's Python row |
| `model-overrides.json` | Which models take images (Settings ▸ Models ▸ Image input) | Settings |
| `skills\<category>\<name>\SKILL.md` | The skill library (a git repository when Git is installed) | `skill_manage`, Settings ▸ Skills |
| `memory.db`, `memories\MEMORY.md`, `memories\USER.md` | Memory; the two files are an exported view of the core entries | the `memory` tool, Settings ▸ Memory |
| `themes\*.json` | The user's Zed theme files, watched while the app runs | the user |
| `SOUL.md` | Optional: replaces the agent's default identity text for new threads | the user |
| `scratch\<thread>\` | The working folder of a thread with no project folder | the agent |
| `subagents\<thread>\` | What each subagent of a thread did, as the right panel shows it, and beside it (`.chat.json`) its conversation, to go on with; `models.txt` and `agents.txt`: the models and the agents the thread's `delegate_task` lists; `titles.txt`: it takes titles; `background.txt`: its subagents run in the background unless the call says otherwise | the app |
| `background\<thread>\` | What background subagents and commands came to, until the agent has been told | the app |
| `staging\` | Memory and skill writes waiting for the user's yes | the app |
| `thread-agents\<thread>.json` | The agent a thread was started with, as it was then | the app |
| `updates\` | A downloaded installer and its `.sha256` record (only after the user pressed Download) | Settings ▸ About ▸ Check for updates |
| `logs\acp.log` | The editor agent's log | `athena-acp.exe` |

API keys are never in a file: Windows Credential Manager, service name `athena`, one entry per
endpoint id. An endpoint may instead name an environment variable (`api_key_env` in `config.json`).

Inside a project folder: agent instructions from the first file found of `.athena.md`, ATHENA.md,
`AGENTS.md`, `CLAUDE.md`, `.cursorrules`; the repository's own skills in `.agents\skills\`
(writable), `.athena\skills\` and `.claude\skills\` (read only); plans from `/plan` in
`.athena\plans\`.

## 3. Making changes as the user's agent

Your file tools **refuse every write inside the data folder** (settings, `sessions.db`, themes;
only a thread's own `scratch\<thread>\` folder is writable), and write skills and memory only
through `skill_manage` and `memory`, which scan what goes in. A terminal command that names the
data folder is flagged for approval. So:

- **Settings, endpoints, models, keys:** guide the user through the Settings screen
  (`Ctrl+Alt+S`), naming the page and the exact label. Never ask the user to paste an API key into
  the chat, and never write one into a file. You may read `config.json` and
  `desktop-config.json` to see what is set. If the user insists on a hand edit, it is theirs to
  make, with the app closed (it rewrites the files), keeping the JSON valid.
  - *Add an endpoint:* Settings ▸ Providers ▸ **Add endpoint**: **Name**, **Base URL** (Ollama
    `http://localhost:11434/v1`, LM Studio `http://localhost:1234/v1`, llama.cpp
    `http://localhost:8080/v1`, OpenRouter `https://openrouter.ai/api/v1`), **Default model**,
    **API key** (stored in Credential Manager), **Test connection**, **Add endpoint**; **Make
    default** to use it for new threads.
  - *Change the model:* the model button in the message box (this thread), or Settings ▸ Models ▸
    **Default model** (new threads); image input, side jobs, fallbacks and a model's own
    **Context window** are on that page too.
  - Anything else: Settings has a search box (`Ctrl+F`) over every page.
- **A skill:** `skill_manage` with `create` (see the `athena-tools-guide` skill for every
  parameter). Write the `description` as *when* to use it. Built-in skills are re-copied on start
  while unchanged; to adapt one, create a new skill under another name rather than editing it.
  For a skill that belongs to a repository, write it in that repository's `.agents\skills\`.
- **Skills from other folders:** Settings ▸ Skills ▸ **Skill folders**. `.agents\skills`,
  `.claude\skills` and `.codex\skills` under the user's home folder are on when they exist; the
  user can switch each off or add folders (stored as `skills.folders` and `skills.folders_off`).
  Their skills are read-only; a skill of the user's own with the same name wins. A change counts
  from the next thread.
- **Agents from other folders:** Settings ▸ **Agents** ▸ **Use agents from other folders** (off by
  default; stored as `agents.use_folders`). On, it reads `~\.claude\agents`,
  `~\.config\opencode\agents` (and `agent`) and `~\.agents\agents`, folders the user adds
  (`agents.folders`, `agents.folders_off`), and a project's own: the `agents` folder under its
  `.claude`, `.opencode` or `.agents` (or `agent` under `.opencode`), each of those off until switched
  on (`agents.project_folders`). An agent is a Markdown file with `name`, `description`, optional
  `model` and `tools`, then its instructions; its `tools` only take tools away (`tools:` with nothing
  after it: none are left), and OpenCode's `permission` rules are not used. The user picks one for
  a new thread in the message box, or a `delegate_task` task names one (`agent`). Athena never
  writes these folders.
- **A memory entry:** the `memory` tool. A fact for every thread goes in the notes or the user's
  profile; a fact about one repository in its project tier. It counts from the next thread.
- **A theme:** write the Zed theme file (a family: `{"name", "author", "themes": [...]}`, each
  theme with `name`, `appearance` and `style`) in the thread's folder, then ask the user to copy
  it into the themes folder (Settings ▸ Appearance ▸ **Your themes folder** ▸ **Open folder**). It
  appears under **Theme** at once.
- **The agent's identity or a project's rules:** the user's `SOUL.md` in the data folder, or the
  project's `AGENTS.md`; both are read when a thread starts, never in the middle of one.

## 4. How the code fits together

| Crate (package) | Role |
|---|---|
| `crates/native` (`athena`) | The window: views, design layer, themes, settings screen, first-run page; `athena-gallery.exe` shows every screen with fake data. Calls the core only through `crates/native/src/model/`. |
| `crates/core` (`athena_core`) | The application layer: typed calls and one event stream (`CoreEvent`) for sessions, turns, questions, settings, endpoints, git, files, skills, memory, staging, usage. |
| `crates/runtime` (`athena_runtime`) | Sessions and turns: the agent loop (`agent_loop.rs`), subagents, compression, review, curator, request ledger, MCP client. |
| `crates/tools` (`athena_tools`) | Every tool the agent has, the path policy, approvals, sandbox, staging, the skills store and its index. |
| `crates/memory` (`athena_memory`) | The memory store, its tiers and the threat scan. |
| `crates/store` (`athena_store`) | SQLite: sessions, messages, usage, projects. |
| `crates/prompts` (`athena_prompts`) | The system prompt; text in `prompts/text/`, tool schemas in `prompts/tools/`. |
| `crates/llm`, `crates/agent` (`athena_llm`, `athena_agent`) | The OpenAI-compatible provider and the agent's inference and tool steps. |
| `crates/acp` (`athena-acp`) | `athena-acp.exe`, the agent for Zed and t3code over ACP. |

The flow: a view asks its model, the model calls `athena_core::Core`, the core calls the runtime,
the runtime calls tools and the model endpoint, and events come back up. Detail, with a map from
each screen to its code: `docs/ARCHITECTURE.md`.

Where a change goes:

- **A new tool:** its schema in `prompts/tools/<name>.json` and the list in
  `crates/prompts/src/tools.rs`; the code in `crates/tools/src/` and its dispatch in
  `crates/tools/src/lib.rs`; its toolset in `crates/core/src/toolsets.rs` (the switch in Settings ▸
  Tools); then decide what it means for approvals, taint and the path policy, and add a turn test
  in `crates/runtime/tests/turns.rs`.
- **A new setting:** the key and its default in `crates/core/src/config.rs`, applied to the
  runtime in `crates/core/src/settings.rs` if the runtime needs it, its row in
  `crates/native/src/settings/pages.rs` and what it accepts in `crates/native/src/settings/schema.rs`.
- **A bundled skill:** a folder under `assets/skills/<category>/`, embedded into the app by
  `crates/tools/src/skills.rs` and copied into the user's skills folder on every start.
- **A bundled theme:** `crates/native/assets/themes/` and the list in
  `crates/native/src/theme/mod.rs` (`DEFAULT_DARK` and `DEFAULT_LIGHT` there name the defaults).
- **A keyboard shortcut:** the one table in `crates/native/src/keymap.rs` (and the user guide's
  `docs/user/shortcuts.md`, which a test compares with it).

## 5. Build, test and check

From the checkout's root, in PowerShell. Build into `target/claude`: the user's own build in
`target\debug` or `target\release` may be the very app you are running in, and is locked.

```powershell
$env:CARGO_TARGET_DIR = "target/claude"
cargo build --workspace --locked
cargo test -p athena_core -p athena_tools -p athena_memory -p athena_store -p athena_prompts -p athena_llm -p athena_agent
cargo test -p athena_runtime --test turns        # the agent loop against a scripted model
cargo test -p athena-acp
powershell -NoProfile -File scripts/native/check.ps1   # the window: build, layout tests, snapshots, names and docs checks (about ten minutes; let it finish)
powershell -NoProfile -File scripts/check-names.ps1
powershell -NoProfile -File scripts/check-docs.ps1
powershell -NoProfile -File scripts/clean-test-temp.ps1 -Delete
```

Run only the tests of the crates you changed while you work, and the whole set before you say you
are done. `docs/TESTING.md` explains each layer; `docs/PITFALLS.md` holds most surprises (read it
before debugging).

## 6. Rules for changing Athena's code

These come from `AGENTS.md`; read it for the reasons.

- **Leave the user's app and data alone.** Never stop, rebuild over or drive the running
  `athena.exe`, and never use the user's data folder for tests: run a test instance with
  `ATHENA_HOME` pointing at a folder under `target/`.
- **Copy, never depend:** code from another project is copied in, adapted and credited
  (`THIRD_PARTY_NOTICES.md`), not added as a dependency. Plain crates.io crates are fine; prefer one
  already in `Cargo.lock`.
- **The window calls the core, in-process:** views never touch the runtime, the store or a tool.
- **Don't change the SQLite schema** without the user's yes; keep new data in a JSON side file in
  the data folder.
- **Never block the async workers:** file, git, SQLite and process work from async code goes
  through `tokio::task::spawn_blocking`.
- **Keep the prompt cache:** never rewrite past messages or the system prompt in the middle of a
  thread; settings that change what the model sees apply from the next turn or thread.
- **Tests come with every change**, made with `athena_testdir::tempdir()` (never `tempfile`
  directly).
- **Leave the docs true:** update `FEATURES.md`, `GAPS.md` and every guide the change makes stale;
  a module starts with a `//!` header saying what it is and why.
- **Format only what you changed:** `cargo fmt -p <crate>`, never the whole workspace.
- **Commit only when the user asks**, never push unasked, never commit secrets, the data folder or
  `target/`.
