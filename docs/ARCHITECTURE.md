# Architecture

How a click in the window becomes a model request and a tool call, and where each piece lives.
Read [AGENTS.md](../AGENTS.md) first. The interface itself (look, modules, the dev loop) is in
[native-ui/README.md](native-ui/README.md); this file is the backend and how the pieces meet.

Module headers in the backend crates cite "Phase N of the Backend v2 plan" (the request-frugal
agent, review, curator, taint and staging, fallbacks, deferred tools; 2026-11) and its phase
notes. That plan was finished and removed from the tree in Phase 9; what it decided is described
here and in the module docs, and the plan itself, with its reasons and measurements, is in git:
`git show 35f1ca2:docs/backend/PHASES.md` (notes: `git show 35f1ca2:docs/backend/progress/phase-11.md`
and so on). The native UI's phase notes 0 to 8, cited the same way, are at the same commit under
`docs/native-ui/progress/`.

## The picture

```
┌──────────────────────────── athena.exe ───────────────────────────────────────────┐
│                                                                                   │
│  main thread: GPUI app ── window ── Workspace                                     │
│    sidebar · thread view + composer · right panel (diff, files)                   │
│    settings modal · command palette · toasts      (crates/native, design layer)   │
│        │ calls through the one `Backend` seam         ▲ CoreEvents (one channel)  │
│        ▼                                              │                           │
│  tokio runtime (4 workers, "athena-runtime")                                      │
│   athena_core::Core ── the application layer, typed calls, no JSON:               │
│     │  sessions, turns and their queue, questions (approvals, clarify), settings, │
│     │  providers, skills, memory, staging, usage, git, files …                    │
│     ▼                                                                             │
│   athena_runtime::Runtime ── sessions, turns, subagents, compression, review, MCP │
│     ├─ athena_agent (the agent's steps) ── athena_llm (OpenAI-compatible HTTP) ───┼──► model endpoint
│     ├─ athena_tools (terminal, files, search, skills, web, vision, checkpoints…)  │
│     ├─ athena_memory (memory.db, MEMORY.md / USER.md)                             │
│     ├─ athena_store (SQLite sessions.db)                                          │
│     └─ athena_prompts (system prompt, tool schemas from prompts/)                 │
└───────────────────────────────────────────────────────────────────────────────────┘

┌──────────── athena-acp.exe (an editor starts it) ─────────────────────────────────┐
│  stdin/stdout JSON-RPC (Agent Client Protocol) ── AcpServer ── gateway layer ──   │
│  the same Runtime and tools, in its own process, on the same data folder          │
└───────────────────────────────────────────────────────────────────────────────────┘
```

Python analogy: `Core` is the service layer (typed functions and an event bus), `Runtime` the agent
library under it, and the GPUI views are the client that holds an `Arc<Core>` (a refcounted shared
pointer) and renders what the events say. Everything runs in one process. The editor agent is a
second program that builds its own `Runtime`.

## Crates

| Crate | Package | Role |
|---|---|---|
| `crates/native` | `athena` | The app (`athena.exe`) and `athena-gallery.exe`: windows, views, design layer, themes, settings, the first-run page. No backend logic; it calls `athena_core` through `model/` (the `Backend` trait with `CoreBackend`, and `FixtureBackend` for `--fixture`, tests and the gallery). Modules: [native-ui/README.md](native-ui/README.md) |
| `crates/core` | `athena_core` | The application layer: `Core` over the runtime; typed `CoreEvent`s (`events.rs`); the questions (`questions.rs`, the runtime's `UserBridge`); sessions, projects, branch, archive and workspace moves and their side files; turns (`turns.rs`: submit, the queue, titles); a failed request that waits to be tried again (`request_retry.rs`); waking an idle agent when its background work ends (`wake.rs`), and one start of a turn at a time in a thread (`starts.rs`); the `/` menu (`commands.rs`); attachments; files, git and the review pane (`files.rs`, `git.rs`, `git_review.rs`); the Files tab's writes (`file_ops.rs`: new, rename, paste, duplicate, delete to the Recycle Bin; in the folder the native panel's `project_root` names, one of `Core::thread_folders`: the project's and the thread's own) over the path rules shared with the file view (`project_path.rs`); the editors installed (`editors.rs`); export; the config record and Settings put on the runtime (`config.rs`, `settings.rs`); providers, endpoints, auxiliary models and the fallback chain; usage and the request ledger's numbers; toolsets, skills, memory, staging, learning; maintenance and the curator; the app lock (`lock.rs`); the words for a count in a sentence (`words.rs`) |
| `crates/runtime` | `athena_runtime` | Sessions and turns over the agent: `Runtime`. `lib.rs` (API), `session.rs`, `session_actor.rs` (each session's actor), `queued_steer.rs` (a queued prompt joining the running turn), `agent_loop.rs` and `ops.rs` (the loop and its checks), `delegate.rs` + `subagents.rs`, `kept_child.rs` + `again.rs` (a subagent that goes on after its end), `compress.rs`, `review.rs` (agentic review), `signals.rs` (learning signals), `skill_outcomes.rs`, `review_once.rs` (the evidence review), `review_schedule.rs`, `background.rs` (what background work came to, told to the agent once), `curator.rs` + `curator/`, `adapt.rs` (a waiting write in conflict fitted to the current text), `mcp.rs` (an MCP client, stdio and HTTP), `commands.rs`, `guards.rs`, `ledger.rs` + `governor.rs` (request accounting), `budget.rs` (budget profiles), `preinject.rs`, `context_pack.rs`, `deferred.rs`, `fallback.rs`, `turnlock.rs` |
| `crates/agent` | `athena_agent` | The agent's steps (adapted from Goose): stream a reply (`inference.rs`, with the fallback chain and the tries of a failed request, `retry.rs`), run tool calls (`tool.rs`); the loop that drives them is the runtime's `agent_loop.rs`. `events.rs` has `AgentEvent` |
| `crates/llm` | `athena_llm` | Messages, the OpenAI-compatible provider, retries (adapted from Goose). `observer.rs` reports every model POST (purpose, session, provider) to the request ledger; `discovery.rs` lists an endpoint's `/models` and fills gaps from `canonical/` (a trimmed, compiled-in model catalogue: PITFALLS, "The model catalog") |
| `crates/tools` | `athena_tools` | Every agent tool and `SessionTools` (the per-session tool set). One module per family; `paths.rs` and `path_policy.rs` (where edits and commands may go); `approval.rs` (the dangerous-command check); `script.rs` + `script_guard.rs` (`run_script`); `taint.rs` and `staging.rs` (what the session read that the user did not write, and the writes it leaves for the user; `staging/rebase.rs` plans a waiting write again on the current text, `staging/together.rs` tells whether one of several approved together is still the change that was read, `staging/adapt.rs` checks a model's version of one in conflict); `index.rs` (the local FTS5 index `index.db` over skills and memory); `sandbox.rs` + `sandbox_labels.rs` (the OS sandbox); `checkpoints.rs`; `skills.rs`, `skill_manage.rs`, `skill_folders.rs`, `agent_files.rs` (agents from other folders), `project_skills.rs`, `provenance.rs`, `curator.rs` |
| `crates/memory` | `athena_memory` | The memory store and tool: `store.rs` (the API every caller uses), `db.rs` (`memory.db`), `sync.rs` (the files as an exported view), `tiers.rs`, `notes.rs`, `similar.rs`, `retrieval.rs`, `threats.rs`, `tool.rs` |
| `crates/store` | `athena_store` | SQLite: sessions, messages, usage, projects. `writer.rs`: one writer thread owns the write connection and commits in batches; reads use their own connection (see "The store's writer"). `titles.rs`: the user's own text of a prompt an editor wrapped, for the thread's title |
| `crates/prompts` | `athena_prompts` | Builds the system prompt; tool schemas; coding-command, side-question and Adapt prompts. Text comes from `prompts/` |
| `crates/acp` | `athena-acp` | `athena-acp.exe`: the agent for an editor over ACP (`src/acp/`), driving the gateway layer in `src/gateway/` (typed requests, the hub that turns `CoreEvent`s into event frames, transcript rows, commands, attachments) |
| `crates/testdir` | `athena_testdir` | Test folders that really get removed on Windows (dev-dependency) |

## Startup (`crates/native/src/app.rs`)

1. `app_id::set_for_this_process` gives the process its application id (toasts and the taskbar).
2. The data folder (`ATHENA_HOME`, else `%APPDATA%\athena`) is found, and `athena_core::AppLock`
   takes `<data>/app.lock`; when another Athena window holds it, a message box says "Athena is
   already open" and the process exits (`--fixture` takes no lock).
3. A tokio runtime with 4 workers is built; GPUI keeps the main thread. Themes are read from the
   bundled families and `<data>/themes/` (watched while the app runs); the remembered text sizes
   and window position (`native-ui.json`) are applied.
4. The window opens at once; the core is built on a background thread (`Core::new`: `Runtime::new`,
   the store, seeding the bundled skills on a first run), then `Core::start(true)` puts the
   Settings on the runtime and starts the auto-archive sweep and the curator's schedule. `true`
   because this app is the one on the folder; the editor agent passes `false`.
5. With no endpoint configured the workspace shows the welcome page (`onboarding.rs`).
6. On close, the store's writer is drained (the tokio runtime gets two seconds for its blocking
   tasks).

The app logs warnings and errors to stderr (fixed at WARN in `crates/native/src/lib.rs`
`log_to_stderr`; `RUST_LOG` does not change it). The editor agent logs to stderr and
`logs\acp.log`, filtered by `RUST_LOG` (default `info`).

## The editor agent (`crates/acp`)

`athena-acp.exe` (a console program) is the agent for an editor (Zed, t3code): no window, JSON-RPC
lines on stdin/stdout (Agent Client Protocol). It builds the same `Runtime` as the app and drives
it through the gateway layer in `crates/acp/src/gateway/`: `Gateway::call(method, params, outbox)`
is a typed request in, and the events that arrive on the outbox (`message.delta`, `tool.start`,
`approval.request`, …) become `session/update`s. Plan and reference: [acp/README.md](acp/README.md),
[acp/PROTOCOL.md](acp/PROTOCOL.md). (Rewriting this layer straight onto `athena_core` is listed in
[GAPS.md](../GAPS.md).)

| Module | Role |
|---|---|
| `acp/mod.rs` | `run()`: logging to `logs\acp.log` and stderr (**stdout is the protocol**), runtime, gateway, serve stdio |
| `acp/rpc.rs` | Line framing, requests both ways (`Sender::request` waits for the editor's answer), one writer |
| `acp/server.rs` | `AcpServer`: the methods, per-session state, the event pump, approval and question tasks |
| `acp/translate.rs` | One turn's events → updates (pure) |
| `acp/tools.rs`, `history.rs`, `prompt.rs`, `permissions.rs`, `controls.rs` | Pure mappings: tool cards and diffs; stored rows → replay; ACP content blocks → text and images; approvals and questions; model, effort and mode options |

It shares the data folder with the app, which may run at the same time (SQLite is in WAL mode): a
thread started in Zed is in the app's sidebar. The runtime's `turnlock` and `reload_if_stale` keep
two windows on one data folder from running or overwriting one thread (PITFALLS, "Two windows").
Tests: `crates/acp/tests/acp.rs` (the real exe on pipes against a scripted model), probe:
`scripts/acp/acp-probe.mjs`.

## Feature map: screen → code → check

Where to look first for each thing the user sees. Native modules are under `crates/native/src/`;
core modules under `crates/core/src/`.

| Screen / command | Native | Core and below | Check |
|---|---|---|---|
| Sidebar: projects, threads, search, pin, rename, delete, archive | `sidebar/` | `projects.rs`, `sessions.rs`, `archive.rs`, `project_data.rs` | `sidebar/tests.rs` |
| Thread: timeline, tool cards, work log, footer | `thread/` (`view.rs`, `model.rs`, `tools.rs`, `work.rs`, `scroller.rs`) | `turns.rs`, `stream.rs`, `transcript.rs`; runtime `start_turn` | `thread/tests*`, `thread/recording.rs`, `scripts/perf/native-thread-check.ps1` |
| Header and details card (branch, Push, Changes, context, Open in) | `thread/header.rs`, `thread/details.rs`, `settings/editor.rs` | `git.rs`, `git_review.rs`, `usage.rs`, `editors.rs` (the editors installed) | `thread/header_tests.rs`, `settings/editor_tests.rs`, `editors.rs`'s tests |
| Menus, drop-downs and lists (their shape) | `design/menu.rs`, `design/kit_menu/` (GPUI Kit's menu, copied), `menu.rs` (right-click) | none | `gallery/details.rs`, `menu_tests.rs`, the snapshots |
| Composer: send, queue, steer, stop, modes, model, effort | `thread/composer/` | `turns.rs`, `settings.rs`, `providers.rs`; tools `approval.rs` | `thread/composer/tests*`, `real_tests.rs` |
| `@` mentions, `/` commands, attachments, drops | `thread/composer/mention.rs`, `suggest.rs`, `attach.rs`, `drop.rs` | `paths.rs`, `commands.rs`, `attachments.rs` | `composer/tests/input.rs`, `composer/tests/skills.rs` |
| Approvals and questions | `thread/composer/ask.rs`, `panel.rs`, `notify.rs` | `questions.rs` (`CoreBridge`); tools `approval.rs` | `tests/asking.rs`, `scripts/perf/native-approval-check.ps1` |
| Right panel: diff, files, finder | `panel/` | `git_review.rs`, `files.rs`, `file_ops.rs`, `project_path.rs`, `open_file.rs` | `panel/*_tests.rs`, `panel/real_tests.rs` |
| Settings: General to About | `settings/` (`pages.rs`, `spec.rs`, `render.rs`, `backend.rs`) | `config.rs`, `settings.rs`, `providers.rs`, `endpoints.rs`, `aux_models.rs`, `fallback.rs`, `toolsets.rs`, `maintenance.rs`, `archive.rs`, `export.rs` | `settings/tests.rs`, `real_tests.rs` |
| Settings: Memory, Skills, Staging, Review results | `settings/athena/` | `memory.rs`, `skills.rs`, `staging.rs`, `learning.rs`; `athena_memory`, tools `skills.rs` | `settings/athena/tests.rs` |
| Settings ▸ General ▸ Import threads | `settings/import.rs`, `model/import.rs` (the run) | `import/` (the sources: `sources.rs`, `opencode/`; a read-only copy of their database, `history.rs`, `imports.json`); runtime `import_session`, store `insert_session` | `settings/tests.rs`, `import/tests.rs` |
| Settings: Usage | `settings/usage/` | `usage.rs` (reads `Store::usage_rows_since` and the ledger) | `settings/usage/tests.rs` |
| First run | `onboarding.rs` | `endpoints.rs` | `onboarding/tests.rs` |
| Palette, keys, themes, text size | `palette.rs`, `keymap.rs`, `theme/`, `design/tokens.rs` | none | `keymap.rs`, `workspace_tests.rs` |
| A sent message edited and sent again | `thread/model/editing.rs`, `thread/composer/editor.rs`, `composer/model/edit.rs` | `edit_prompt.rs`, `turns.rs` (the cut and its undo), `cuts.rs` (what is cut, on disk until the new prompt is stored); tools `checkpoints/edits.rs` | `thread/tests/edit.rs`, `composer/real_tests/edit.rs`, core `edit_prompt/tests.rs` |
| `/branch`, `/btw`, `/bg`, `/undo`, `/retry` | the thread footer and composer | `branch.rs`, `sessions.rs`, runtime `side_question`, `background`, `rewind` | core and turn tests |
| Subagents | the thread's own state (`thread/delegations.rs`, `thread/subagent.rs`, fed by `thread/model/subagents.rs`), drawn as a line each (`thread/subagent_row.rs`) and in the right panel (`panel/subagents.rs`, `thread/subagent_view.rs`, its composer `thread/composer/child.rs`); the panel of their models (`thread/composer/models.rs`) | runtime `delegate.rs`, `child_models.rs`, `subagents.rs`, `subagent_log.rs`, `kept_child.rs`, `again.rs`; `athena_agent::subagent_log`; core `delegation.rs`, `subagent_models.rs` | `turns.rs` (with `tests/child_models/`), `subagent_models_tests.rs`, `thread/tests/subagents.rs`, `composer/tests/asking.rs`, `scripts/perf/native-subagents-check.ps1`, `scripts/perf/native-again-check.ps1` |
| Background commands | the card of a `terminal(background=true)` call, live after it (`thread/model/processes.rs`, `thread/tools.rs`, `cards.rs`); the line under the last message (`thread/now.rs`, `thread/now_details.rs`) | tools `process.rs` (bounded output, the `ProcessSnapshot` sent at most twice a second, Stop by job object), `process_records.rs`; `CoreEvent::ProcessChanged`; core `delegation.rs` | `process_tests.rs`, `background_tests.rs` (core), `thread/tests/background.rs`, `scripts/perf/native-background-check.ps1` |
| Background work told to the agent | the line for each job (`thread/background_line.rs`), which leads to its card, or to the right panel for a subagent (`thread/model/processes.rs`); background subagents in the line under the conversation | tools `background_results.rs` (the results that wait); runtime `background.rs` (the note, once), `delegate.rs` (children that outlive the turn), `Runtime::wake`; core `wake.rs` (when an idle agent is woken, and how the thread stands meanwhile); `CoreEvent::BackgroundDelivered`, `CoreEvent::BackgroundRest` | runtime `tests/background/`, core `wake/tests.rs`, `thread/tests/subagents/in_background.rs`, `scripts/perf/native-wake-check.ps1` |
| Shell sandbox | Settings ▸ Sandbox | tools `sandbox.rs`, `sandbox_labels.rs`; `commands.rs` `/sandbox` | tools unit tests |

## A turn, end to end

1. The composer's model calls `Backend::submit`, which is `Core::submit(SubmitTurn, hooks)`
   (`athena_core::turns`). `hooks` is a `TurnHooks` object the front end passes: the core's loop
   calls it on a blocking thread at the points that need the front end (the provider's settings,
   the turn's options, the store-backed bits of the footer).
2. The core queues the prompt if a turn is running, else cuts the conversation for a retry, sets a
   provisional title, resolves the provider (from Settings), attachments (`attachments.rs`) and
   the `TurnOptions` (`Core::turn_options`: the model's known window, the session's effort, the
   side jobs' models and the fallback chain: use it for every runtime call that takes options),
   then `runtime.start_turn(...)` (or `start_turn_with_images`, `start_turn_with_call` for
   `/review`'s scripted first tool call).
   An edited message (`Core::edit_prompt`, `edit_prompt.rs`) is the same submit with the cut before that
   message: the core first reads what cannot be undone and returns it as a question with nothing
   changed; agreed to, it puts the files back (`checkpoints/edits.rs`), cuts and submits. A step that
   fails writes the files and the messages back, and so does a turn that ended before its prompt was
   stored (`TurnEnd::restored`: the front end reads the thread again; `TurnEnd::files_left` names a
   file that did not get the agent's work back). A cut, Retry's too, writes the messages it takes to
   `cuts/<session>.json` first (`cuts.rs`), and the file goes when the new prompt is stored or the
   messages are back: one that is there at the start is finished then (`Core::start`), so Athena
   closed in between loses nothing. While a thread's cut is open, another prompt to it waits.
3. `Runtime::start_turn` (`runtime/src/lib.rs`): loads the session from the store, builds the system
   prompt once per session (`athena_prompts`, kept for caching), builds `SessionTools` minus
   disabled toolsets, wraps them in the per-turn ops (`ops.rs`: `GuardedTools` checks paths,
   approvals and disabled tools; `UnhandledToolCalls` answers unknown or disabled tool names;
   `DeliverSteer` injects `/steer` text and the queue's front when its Steer switch is on,
   `queued_steer.rs`), and runs the agent loop (`agent_loop.rs`, below) on a
   task. It returns a `Turn` with an `events` channel and a cancel handle.
4. The agent streams from `athena_llm`'s OpenAI-compatible provider, runs tool calls
   (`athena_tools`), queues each message for the store's writer (committed in ~5 ms batches, and
   flushed before `TurnFinished`), and emits `AgentEvent`s.
5. The core's loop (`turns.rs` `TurnRun`) publishes those as `CoreEvent`s on its bus
   (`TextDelta`, `ToolStarted`, `ToolCompleted`, `Status`, `Usage`, `TurnStarted`, `TurnEnded`,
   `Subagent`, `TitleChanged`, `ApprovalRequested`, `ClarifyRequested`, `ModelsRequested`, `Settled`, ...). The app's
   model forwards them to the open thread, the sidebar, the notifier and the count on the taskbar
   icon (`taskbar/`, the sidebar's marks counted). On `TurnFinished` it
   publishes `TurnEnded`, runs the next queued prompt (none after a **Stop**: the queue then waits
   for the user, `turns.rs`'s header), titles a new session (the aux "titles"
   model), and the background review may run. Just before `TurnFinished` the runtime scores the
   turn's learning signals (`signals.rs`: corrections, denials, workarounds, long turns, explicit
   requests; no request) and hands them to the signal store's writer thread; a rewind or `/undo`
   adds one too. The same step writes the outcome of every skill the turn used (attached by the
   index, or loaded with `skill_view`) into the skill's record (`skill_outcomes.rs`, on a blocking
   thread), and a correction in the message makes the previous turn's uses `corrected`.
   Under `budget.review_mode = idle_once` (the `requests` profile) the turn's end arms the
   session's idle timer (`review_schedule.rs`); a quiet session with signals at the threshold, or
   one the user switched away from, gets one evidence review. Under `nudges` the counters or the
   score start the agentic review (`review.rs`) right after the turn.
6. Approvals and clarify questions: the runtime calls its `UserBridge`
   (`athena_core::questions::CoreBridge`), which publishes them as `CoreEvent`s and waits for the
   front end's `Core::answer`. The composer shows the panel; the sidebar marks the thread. A
   session's requests stand in a line, as the panel shows them: an approval nobody answers is denied
   after five minutes (`APPROVAL_TIMEOUT`), counted only while it is the first
   (`Core::bring_question` puts one there). A subagent's request is drawn twice under its one prompt
   id, in the thread's composer and in the subagent's own (CP12.2): the first answer takes it, and
   `Settled` closes it in both.

Delegation: the `delegate_task` tool goes to `Delegator` (`runtime/src/delegate.rs`), which runs
child agents (at most the budget profile's `delegate_max_children`), registers them in `Subagents`
(`subagents.rs`) so they can be listed, followed, steered and interrupted, and relays their
progress as `AgentEvent::Subagent{kind, payload}` → `CoreEvent::Subagent`. What a child writes, thinks
and runs goes another way (CP11.21): `subagent_log.rs`'s `Recorder` collects it into numbered batches,
about ten a second (`SubagentSteps`, `CoreEvent::SubagentSteps`), and into a side file. Everyone who
follows a child folds the same batches into the same `SubagentLog`; a gap, or a thread opened in the
middle, reads the whole log (`Core::subagent_log`) and goes on from its number. The parent model gets
the summaries only.

A message to a child (`Core::redirect_subagent`, CP12.2) is queued for its next step and, when it was
taken, declines the child's own requests it names. A child ends only when nothing is queued
(`Subagents::go_on` decides that under one lock), so a message is either read or refused, never lost:
one that comes during the last step makes the child go on, inside the call when the call waits for it.
Its last reply is the result; when it fails or is stopped on such a message, the answer it had is told too.

**After its end** (`Core::message_subagent`, CP12.3) a message makes a child go on. Beside its log a
child keeps its conversation (`kept_child.rs`: the messages, the system prompt as sent, provider,
model, effort, agent, folder and taint; never a key), written after each step. `again.rs` answers a
message with *steered* (it runs), *started* or *refused* and why. To start it: the child's file lock,
which its last run gives back once its result is stored, so there is one run at a time in every
process; a place among the background children; its call still in the thread; its folder and its
provider still there. Then its log is opened again with the message (`Change::Again`, which counts the
run) and it runs in the background with a new step budget and the thread's mode of now. Its old
prompt and messages are sent as they were, so the provider's cache holds, and its old taint is its
own and its parent's. Each run is a job of its own (`<id>-r2`), told once like any background work.
The store has only how the first run ended: `Core::subagents_gone_on` names those whose logs know more.

In the interface a thread's subagents are one state of its model (CP12.1, `thread/delegations.rs`),
which the conversation's lines and the right panel's tab both draw. It is filled by the events, by the loaded rows
and by `Core::delegations` (every `delegate_task` call of the thread with its result, also of pages
that are not loaded). Rows are made only for the one on screen; its steps are told to its timeline
alone (`ThreadEvent::SubagentSteps`), so neither the conversation nor the list is drawn for them. The
model names each child in a few words (`title` of `delegate_task`); only threads started since then
offer that (`subagents/<session>/titles.txt`), as the tool's schema is part of the cached prompt.

What a child runs on (CP11.23, `runtime/src/child_models.rs`): a model of a configured provider and an
effort, decided per task in this order: the user's pick in the panel, the call's `model` and `effort`,
the default (`subagents.*` in the settings), the thread's own. The runtime knows no provider but the
turn's, so it asks the `ModelHost` the core sets (`core/src/subagent_models.rs`) for another one's
address, key, context window and image input. They are read when the child is about to start, after the
panel: a provider deleted meanwhile refuses the call, and nothing falls back to another provider's
key (only a *default* whose provider is gone does, to the thread's own model, with a notice). One child
that cannot run refuses the whole call before any starts. Requests are counted, and the daily limit
checked, under the child's own provider. The panel is `UserBridge::choose_models` →
`CoreEvent::ModelsRequested` → `Core::answer_models`, asked only when the front end says it can show it
(`TurnOptions::asks_child_models`), the setting is on and the mode is not YOLO. The models the tool's
description names are fixed for a thread (`subagents/<session>/models.txt`; a branch takes its thread's), so
that the prompt cache holds. What the user picked in a panel that still waits is kept by its request in the
app model (`Asks::keep_picks`), so another thread or request can be opened meanwhile.

What a child asks (CP11.22): each child has its own `ChildBridge`, which puts its name (`Asker`) on a
request and hands it to the parent's `UserBridge` under the parent's session id; from there it is a
request like any other (step 6), with its own prompt id and its own waiting call. The child's tools
share the parent's mode and "for this session" answers (`SessionTools::following`), so what asks is
decided as for the thread itself, at the moment of the call. The answer is the user's: the parent
model hears nothing of it. `/bg`
(`Runtime::background`) is a detached child; `/btw` (`Runtime::side_question`) is one tool-less
request over a snapshot.

In the background (CP11.25; the default since CP12.5, `background: false` waits): the call answers with the children's ids and they
run on as tasks of their own, off the turn's cancel token, at most `delegate_max_children` of a thread
at once. Their own Stop, and closing, moving or deleting the thread, end them. Their requests carry
`Asker::background`, so the end of the turn leaves them standing. The default is a thread's own, as its tool's
description is part of the cached prompt: `subagents/<session>/background.txt` marks the threads started with it, a
branch takes its thread's, and one without it is sent the old words and waits
(`delegate::background_as_before`). `/review`'s call says `false`. The result of such a child, and of a
process started with `notify`, takes one way back:

1. **It waits on disk** (`background/<thread>/`, `athena_tools::background_results`): a file while the
   job runs, held open by its process, and its result when it ends. A running file nobody holds was
   left by an Athena that is gone, and reads as "ended when Athena was closed".
2. **A turn takes it in** (`runtime/src/background.rs`) as a new message, the *note*: after a batch of
   tool results (`ops::DeliverSteer`, where a steer goes in), in front of the user's next message
   (`begin_turn`), or as the start of a turn of its own (`Runtime::wake`). Only a turn, which holds the
   session's run slot and its cross-process lock, writes one; it leaves out what the conversation tells already
   and removes the files once the note is saved. So a result is told once, whatever ends when.
   For an idle agent the results of one call are one reason to wake: while a child of the call still runs, those that
   ended are *held* (`background::Waiting::is_held`). Held is not hidden: a step, a prompt and a wake for another
   reason take every result there is. A run the user started (CP12.3) holds nothing.
3. **An idle agent is woken** by the core (`wake.rs`), half a second after a job ended and after a turn
   that ended with nothing queued, if the setting is on and the last turn was not stopped (after one
   that failed: only for a job that ended later). A start takes a while, so a prompt and a wake each
   hold the thread's `Starting` (`starts.rs`) from their check until their turn runs: a prompt waits
   for the wake's turn and queues behind it, a wake looks again later. The
   runtime has the last word: a job must have ended by itself, and no more than `WAKES_IN_A_ROW` (5)
   turns may start this way without a message from the user.
4. **The thread says how it stands** (CP12.5): `CoreEvent::BackgroundRest`, just before `Idle` and when it changes
   until the next turn, with `Rest`: children run, a turn is due, how many results wait for the user's message. While
   `Rest::goes_on` the thread is not finished; it ends with a turn or with a `Rest` that goes on no more, whatever
   became of the children. From it the app has the sidebar's "Waiting", the notification that comes once
   (`AppModel::rested`), and the line of what waits (`thread/now.rs`).

The note is the model's only (`agent_visible`); it carries its jobs in its metadata, from which the
transcript makes `Entry::Background`, and a cut that drops a note puts them back to wait. The editor
agent takes results in at a step or with the next prompt, never wakes, waits for its children by default and refuses `background`
ones (`TurnOptions::background_subagents`), as it has no way to show them. What a background child
reads from outside taints its parent at once (`SessionTools::taints_at_once`): the parent works on
beside it, in the same files.

### The conversation is a list of shared messages

`athena_llm::conversation::Conversation` is `Vec<Arc<Message>>` (Python: a list of references, so a
copy of the list is a shallow copy; C++: a `vector<shared_ptr<const Message>>`). The live
conversation of an `OpenSession` (`conversation: Mutex<Conversation>`) and everything derived from it
share the same messages:

- `OpenSession::snapshot()` (what each pass of the agent loop sees), a review's or the compressor's view,
  `HistoryReplaced` events and `Conversation::clone()` copy pointers only.
- Changing a message goes through `Arc::make_mut`: copy-on-write. `Conversation::push` (a streamed
  chunk merging into the last message), `TurnRuntime::update_message`, `ConversationEffect::
  ensure_message_ids`, `compress::undo` and the repair passes of `fix_conversation` copy a message only
  if a snapshot or projection still holds it; a message nobody else holds is changed in place. A
  snapshot never sees a later change.
- The request is built as `Vec<Arc<Message>>` (`inference.rs`: `request_base` -> `messages_for_provider`
  -> `finalize_request`; `applies` builds the same pointer list once more to decide whether the model is
  next, without copying a message); a message with nothing to hide, repair or merge is the
  conversation's own `Arc` all the way to `Provider::stream(.., &[Arc<Message>])`, where the OpenAI
  formatter turns it into JSON (the one copy the wire needs). `Message::has_content_hidden_from_agent`
  decides whether `agent_visible_content` would change anything.
- Plain `Vec<Message>` is still what the store loads, what the transcript functions take
  (`Runtime::messages`, `rewind`, `/diff`... return `Conversation::to_vec()`, a deep copy: these run
  on a user's click, not per request) and what a one-message request is built from.
- `messages()` is `&[Arc<Message>]` and `messages_mut()` is `&mut Vec<Arc<Message>>`: never assign through
  an element (`make_mut` it), or a snapshot would see the change. Helpers over a conversation's list take
  `&[Arc<Message>]` (`athena_llm::conversation::arcs(vec)` wraps plain messages, mostly for tests);
  `Store::replace_messages` and the OpenAI formatter are generic over `Borrow<Message>`.

### The store's writer

`athena_store::Store` has two connections to `sessions.db`. The **write** connection belongs to
one thread (`crates/store/src/writer.rs`, "athena-store-writer"; C++: a worker thread with a
message queue owning the connection); every write is a job on its channel, run in the order sent.
The **read** connection is separate (`query_only`; WAL lets it read while the writer writes). An
in-memory store (tests) has one connection that both use.

- **Queued writes** (`Store::queue(StoreOp)`): the turn path. `TurnRuntime::append`,
  `update_message`, `drop_trailing_errors`, a replaced history, compaction and token usage queue
  their write and go on (`session.rs`). `Err` from `queue` is an *earlier* queued write of that
  session that failed: the turn stops there, as when writes were synchronous.
- **Waiting writes**: every other `Store` write method (`create_session`, `set_title`,
  `replace_messages`, `delete_session`, projects...) is a job too, and returns once committed with
  its own result. So it never overtakes a queued write, and the synchronous API callers use is
  plain blocking calls.
- **Batches**: from the first job, the writer keeps collecting for `BATCH_WINDOW` (5 ms), up to
  `MAX_BATCH` (256), and stops early at a waiting write or a flush. One `BEGIN IMMEDIATE`; each
  job in a savepoint (a failing job is rolled back alone and reported, the rest commit); a failed
  `COMMIT` is retried job by job. A queued upsert of a message that a later job of the batch
  upserts again (a streamed reply) is skipped.
- **Reads see every write sent before them**: each read method calls `Writer::settle` first,
  which asks the writer to commit now and waits (no wait when nothing is pending). No caller
  needs to remember a flush for read-after-write in this process.
- **Flush and errors**: `flush()` / `flush_session(id)` commit and return the queued failures
  (each reported once). `Runtime` calls `flush_turn` before every `TurnFinished` (a turn, the
  early-out path, `/compress`, a panicked turn) and `after_save` turns a failure into
  `TurnStatus::Failed("... not fully saved ...")`. Failures are also logged at `error`.
- **Exit**: `Store::shutdown()` (and `Drop`) drains the queue and joins the thread; the app
  calls it when the window closes, ACP when stdin closes. A killed process loses at most the batch
  not yet committed (~5 ms); never a finished turn. After shutdown, writes run inline.
- Other processes (the editor agent, a second `Store` on the file) see committed rows only: a flush
  (or a turn's end) is what makes queued writes visible to them.

### The session actor

Each session's control state belongs to one thread, its actor (`crates/runtime/src/session_actor.rs`; C++: a
worker thread with a message queue owning its data; Python: a thread reading a `queue.Queue`). Everything else holds
a `SessionHandle` (from `Runtime`'s `SessionRegistry`, the one map by session id) and sends it `Command`s, handled
one at a time in the order sent:

- **What it owns**: which `OpenSession` is loaded (`Attach` / `Detach`), the **run slot** (`ClaimRun` /
  `Release`, with the turn's cancel token and steer box), the agentic review's slot (`ClaimReview`,
  `ReleaseReview`, the paused review's `IdleEpoch` / `ConfirmIdle`), the review counters, and the front end's state
  (`PageState`: queued prompts and whether they wait, live, the model picked mid-turn, the effort pick, the revision,
  images held for the next prompt). The data a turn works on (`record`, `conversation`, `context`) stays on
  `OpenSession` under its mutexes (the turn is its only writer while it holds the run slot).
- **Reads** go to the published `SessionStatus` (swapped whole after each command, before its answer): no round
  trip. **Writes and check-then-act** are commands, always waited for (`ask` from sync code, `ask_async` from
  async code).
- **`RunGuard`** (RAII) is the turn's claim: dropping it frees the slot and the cross-process `TurnLock` on every
  path. **Stop** cancels the published token directly, never behind the queue.
- **A queued prompt leaves the queue in one command** (`TakeNext`, `TakeSteer`, `Promote` +
  `Dequeue`), into one turn, so it is never sent twice; until then it stays queued. `Promote` ("Send now") also
  cancels the running turn, in the same step: a moment later, that turn could take the prompt as a steer. Between
  `TakeNext` and `ClaimRun` there is no turn to cancel, so a Stop or a "Send now" is kept (`Starting`) and
  cancels that prompt's turn once it has started (`Started`).
- **Never blocks**: handlers do in-memory work only (no IO, no awaits, no call to a handle), so a synchronous wait
  is bounded like a mutex; that is also why the actor is a thread and not a task (synchronous `start_turn` from a
  one-thread runtime). A stopped actor or a panicking handler answers `Gone`, never hangs.
- Lifecycle: started on first use (no IO), kept across a close or a workspace move, removed on delete; it ends when
  its last handle (a turn or a review still ending) lets go. Rules for new code: PITFALLS "The session actor".

### The agent loop

`crates/runtime/src/agent_loop.rs` runs a turn, a `delegate_task` child, the agentic review and the curator.
It replaced Goose's `StateMachine` (a `Vec` of `Step` trait objects) with the same rules written out; Python:
a `while True:` over a fixed list of `if`s.

- **Passes.** Each pass takes a snapshot (`TurnRuntime::load`, which also takes a one-shot output cap a retry
  set), then asks the checks in a fixed order; the first that acts ends the pass, its effects are applied
  (`TurnRuntime::apply_effects`: memory, the store's queue, events), and its `Next` decides:
  `Continue` / `Retry(reason)` start another pass, `Done` ends the run; a pass where nothing acts ends it too.
  Order: iteration budget, validate tool calls, run tools, unanswered calls, the wait before a failed request
  is tried again, `/steer`, length continuation, empty response, provider error, compression, inference (`AgentLoop::check`). One pass is one action, and
  every pass starts again at the top (after tools ran the budget is asked before the next request).
- **Checks** are plain methods (`ops.rs`, `AutoCompress::check` in `compress.rs`) returning
  `Checked = Result<Option<Outcome>>`: `None` = nothing to do here; else effects plus `Next`. `Reason` names
  every retry rule (`TruncatedToolCall`, `InvalidToolName`, `InvalidJson`, `LengthContinuation`,
  `EmptyAfterTools`, `ThinkingOnly`, `IterationLimit`, `EmptySummary`...); counters live in `TurnState`.
  The agent crate's `ToolOperation` and `InferenceRunner` keep their Goose `Operation` / `Inference` traits; the
  loop maps their result (`Applied` + `Continuing` -> `Continue`). The inference step's own empty-reply retries
  and the fallback chain stay inside `InferenceRunner` (one model call's business).
- **A failed request is tried again in one place** (CP11.14): the provider layer sends a loop's request once
  (`Provider::stream`) and reports; `InferenceRunner` decides (`crates/agent/src/retry.rs`: up to `http_retries`
  tries per failing request, 5 s and doubling, a `Retry-After` as given; one while a fallback can take over),
  and the wait is a check of its own
  (`RetryWait`), after the tools, so that Stop drops it like any other and Retry now (`Runtime::retry_now`)
  ends it. What fails and is tried again: rate limits, overload, 5xx, timeouts, dropped connections, a stream
  that ends early (`athena_llm::retry::should_retry`). Of a reply cut off midway the text stays and the model is
  asked to go on (`CONTINUE_NUDGE`, hidden, stored only with an answer to it; `transcript::entries` reads the
  parts as one reply); a tool call that had arrived whole runs first, once. Steps:
  `AgentEvent::Retry` -> `CoreEvent::Retry` -> the row in the thread (`crates/native/src/thread/retry.rs`); a
  subagent's go as `subagent.retry` to its line and its pane, a review's and the curator's nowhere. Side jobs without a loop
  (titles, summaries, the approval judge) call `Provider::complete`, which does its own tries, silently, up
  to the same limit.
- **Stop.** The token is checked before each check, and each check is raced against Stop with `biased`
  priority for the check: one that finishes in the poll that sees Stop keeps its result (tools rely on it), one
  still waiting is dropped. `finalize` then saves the interrupted step's leftovers (the inference step's
  streamed text and usage), answers the turn's unanswered tool calls ("Tool call was interrupted before
  completing"), then the other steps' leftovers. An error from a check ends the run without that, unless Stop
  came first.
- A review and the curator have no `/steer` and no compression (`steer: None`, `compress: None`), as before.

## Settings and data

Two settings files, with different owners; don't mix them up:

| File | Read/written by | Holds |
|---|---|---|
| `config.json` | `providers::Settings::load` (read, leniently), `endpoints.rs`, `aux_models.rs` (written in place through `config_file.rs`: one lock, an atomic rename, unknown keys kept, a file that does not parse never written over) | providers (custom endpoints, each with its `context_length` and per-model `model_settings`), the default model, the side jobs' models (`aux_models`) |
| `desktop-config.json` | `athena_core` `config.rs` (`ConfigRecord::value("a.b")`, `set_value`) | everything on the Settings screen except the endpoints, as dotted keys (`approvals.mode`, `memory.memory_char_limit`, `budget.profile`...); `fallback_providers` is the fallback chain (read per turn by `fallback.rs`) |

The native app's own preferences (window, panels, theme, text size, drafts) are the third file,
`native-ui.json` (below), written by the interface, never by the core.

`Core::apply_settings()` (`athena_core` `settings.rs`) pushes `desktop-config.json` values into the
runtime (approvals mode, checkpoints, memory limits, disabled toolsets, budget knobs). Call it after
any settings write that affects the runtime; it runs at startup inside `Core::start`, the one call
every front end makes after `Core::new`. Defaults live in `athena_core` `config.rs`
(`defaults()`); what each key accepts, and its description on the Settings screen, is
`crates/native/src/settings/schema.rs` and `pages.rs`.

**Request accounting**: every model request is announced by
`athena_llm::observer` to the `Ledger` (`runtime/src/ledger.rs`, one thread owning `requests.json`),
labelled with a purpose (`main`, `review`, `curator`, `title`, `approval`, `compress`, `delegate`,
`btw`, `adapt`) taken from a task-local context: set around each turn and background job, re-labelled
for steps inside a turn. `governor.rs` turns today's count and the provider's daily limit into
allow / warn / deny per purpose. The limit comes from the endpoint's `daily_request_limit`
(Settings ▸ Providers) or the `requests.limits.<provider id>` config key, else it is learned from a
provider's "N of N" 429. The Usage page and the composer's allowance gauge read it.

**Provider fallback**: see "The provider fallback chain" at the end of this file.

**Budget profiles**: `runtime/src/budget.rs` holds every limit the agent loop spends
requests or tokens on (iteration budget, retry caps, compression thresholds, result/read/search
sizes, delegation width) as `BudgetKnobs`, bundled by `budget.profile` = `requests` (default, also
for configs without the key) | `balanced` (the old constants) | `tokens`, with per-knob overrides
`budget.<knob>`. `apply_settings` hands them to `Runtime::set_budget`; each turn copies
`Runtime::budget()` once. The profile's wording in the system prompt (and the shape of its skills
block: full, categories under `requests`, names under `tokens`) is chosen when a session is created
and stored with it. Settings ▸ Budget and limits shows the select.

**Per-turn pre-injection**: with `skills_preload` / `memory_preload` above 0 (`requests`:
3 / 3), `Runtime::begin_turn` asks the local index (`Runtime::index()`, `tools/src/index.rs`) with the
user's message, the last assistant message and the project name, off the async workers
(`preinject::retrieve`, `spawn_blocking`, 3 s limit, any failure means no block), and the message
is added in the turn's task with a `<context>` block in front of its text (`runtime/src/preinject.rs`).
The block is part of the stored message, so resume, rewind and branches replay it byte for byte and the
prompt cache holds; nothing per-turn reaches the system prompt. The message's `preinject` note lists
what was attached (skill names, memory ids): that is how a skill is attached once per conversation
(read off the messages the model still sees, so a rewind that drops the message, or a compaction
that hides it from the model, frees it again), and how `preinject::strip` / `user_text` give the
thread view, `/undo`, rewind, the `/review` briefing and the compaction summarizer only what the user
typed (session search's rows: `athena_store::without_attached_context`, the same cut).

**Skills written by other programs** are seen without a restart: each index query first looks at the
names, sizes and times of the skill files of the user's folder and every outside folder that is on
(`LocalIndex::sync_library`, the project's folder has `sync_project`), and `Core::commands` (the `/`
menu) starts the same look on its own thread. A look that takes over a second (a sleeping drive) is
made beside the query from then on, so that a turn's retrieval keeps its three seconds. The system prompt's list stays as the thread was
created with it. **Which skills' text a thread's model has** is read from the stored messages
(`core/src/loaded.rs`: the `preinject` note, the names typed, the `skill_view` results still in
view), for the "Skill loaded" lines (`CoreEvent::SkillsLoaded`) and the thread details.

**Short tool schemas**: `prompts/tools/{skill_manage,session_search,memory,delegate_task}.json`
carry only what a call needs plus `Details: skill_view athena-tools-guide`; the rest (every parameter,
examples, gotchas, the old text) is the bundled skill `assets/skills/autonomous-ai-agents/athena-tools-guide`,
loaded on demand with `skill_view` (the local index never retrieves it, so it is never pre-injected). `crates/prompts/src/tools.rs` holds byte budgets (`SHORTENED`) and
the snapshot test; `prompts/tools/README.md` has the rules.

**Deferred tools** (`runtime/src/deferred.rs`, `crates/prompts/src/deferred.rs`): in a `tokens` session
(`budget.tool_schemas: deferred`) the main agent's tool chain is `GuardedTools { DeferredTools { DelegatingTools { SessionTools } } }`.
`DeferredTools::tools` lists the core tools, `tool_search`, then the tools the conversation has loaded (`loaded_in`: a function of the
answered `tool_search` / direct deferred calls, so resume, rewind, branch and compaction need no stored state); `call` answers
`tool_search` with the schemas. A session is deferred exactly when its frozen prompt holds the *sealed* `# Deferred tools` block (built by
`PromptSource` for `PromptTools::Deferred`, which also drops `skill_manage` and the guidance that names it; the seal is a checksum of the
prompt before the block, so a copy in a context file does not count). A compaction or a model switch keeps the session's kind
(`PromptTools::of_session`). The block also records which MCP tools stay core; later ones are deferred. A call to a deferred tool that is
not loaded is answered by `UnhandledToolCalls` with the schema. In every other profile (and any session whose prompt lacks the block) the
wrapper is transparent. Review, curator and subagents do not go through it. The decisions and the cache cost are in PITFALLS "Deferred tool
schemas".

**First-turn context pack** (`runtime/src/context_pack.rs`): under `requests`
(`budget.context_pack`; `balanced` and `tokens` off) the first user message of a session whose folder is
inside a git repository (`project_skills::find_root`, a worktree counts) gets a `<repo-context>` element
at the front of its `<context>` block (`Block::with_pack`, or a block of its own): branch, the last 5
commit subjects, `git status --short`, the project file names, the README head and a depth-3
`.gitignore`-aware tree, at most 14,000 characters. Collected in the turn's task (`spawn_blocking`, 12 s
overall, every `git` call 4 s with `core.fsmonitor` and `.gitattributes` filters off and no inherited `GIT_*`
variables, output capped; a failure leaves a part out), cached
per repository + HEAD + a fingerprint of the status text in `<data>/cache/context-pack/` (32 files at
most), stored with the message (resume and rewind replay it; the front end, `/undo` and session search see only
what was typed, through the `preinject` note), never in the system prompt, once per session (a session that
already has a user message gets none). Repository text is untrusted: tags escaped, a README past the
context-file threat scan; it does not taint (PITFALLS "The first-turn context pack").
`read_file` also takes `paths` (up to 20 files, one entry each) and `search_files` `group_by_file`.

Data folder (`%APPDATA%\athena`, or `ATHENA_HOME`):

| Path | Owner |
|---|---|
| `sessions.db` | `athena_store` (threads, messages, usage, projects) |
| `config.json` | `athena_core` `providers.rs`, `endpoints.rs`, `aux_models.rs` (providers with their context windows, default model, side-job models) |
| `endpoint-names.json` | `athena_core` `endpoints.rs` (`EndpointNames`): each endpoint id's name and host as last saved or removed; ids stay the keys everywhere else, and a person is shown the current name; a file that does not parse is left as it is |
| `desktop-config.json` | `athena_core` `config.rs` (the config record Settings writes, dotted keys) |
| `native-ui.json` | `crates/native` `ui_state.rs` (window, panels, theme, text size, drafts, notifications, the count on the taskbar icon, editor, the session tabs: `thread_tabs` and `tabs`, CP11.5) |
| `python-envs.json` | `athena_core` `python_env/store.rs`: the Python environment the user picked per project root and subproject (never a suggestion: only picks are written), and the ones added by path with their scope (CP11.4); a file that does not parse reads as empty |
| `generation-stats.json` | `athena_core` `usage.rs` (tokens/s per session) |
| `branches.json` | `athena_core` `branch.rs` (child → parent session) |
| `stopped-turns.json` | `athena_core` `stopped.rs`: per thread, the message ids of the prompts whose turns the user stopped, so that Retry stays in sight after a restart (CP12.8); copied to a branch, deleted with the thread, an id no longer in the thread goes when its next turn ends |
| `thread-agents/<session>.json` | `athena_runtime` `agents.rs`: the agent a thread was started with, as it was then; copied to a branch, deleted with the thread |
| `subagents/<session>/<call>.<task>.json` | `athena_runtime` `subagent_log.rs`: what each `delegate_task` child did (`SubagentLog`: the newest 200 steps, 256 KB; long tool output cut), written when it starts, every 3 s and when it ends; deleted with the thread, or with the calls a retry or an edited message cuts away; a branch copies those of the calls it keeps. `<call>.<task>.chat.json` (CP12.3, `kept_child.rs`): its conversation, whole, to go on with, held by the process that runs it; `<call>.<task>.again.json`: that it went on after its end; both live as the log does. `models.txt` beside them: the models the thread's `delegate_task` names (CP11.23), `agents.txt`: the agents (CP11.26), `titles.txt`: that its `delegate_task` takes titles (CP12.1), and `background.txt`: that its subagents run in the background by default (CP12.5); they are copied to every branch and no cut removes them |
| `processes/<session>/<process>.json` | `athena_tools` `process_records.rs`: a background command as a window shows it (`ProcessSnapshot`: command, folder, the newest 8 KB of output with secrets masked, state), written when it starts, at most once a second while it prints and when it ends; one still `running` in a file that no live process backs reads as ended with Athena; deleted with the thread, or with the calls a retry or an edited message cuts away; a branch copies the ended ones of the calls it keeps. Written for the app only (the editor agent keeps none) |
| `background/<session>/<job>.running`, `<job>.json` | `athena_tools` `background_results.rs`: a background job that runs (held open by its process), and what one that ended came to (`FinishedJob`), until the agent is told; removed once the turn that told it is saved (one whose end the agent read itself with `process_manage` stays, for a cut that drops that reading); deleted with the thread, or with the calls a retry or an edited message cuts away |
| `imports.json` | `athena_core` `import/record.rs`: the threads imported from other apps (source, their id, the thread here, when, the folder it ran in); a file that does not parse is never overwritten and refuses an import |
| `import-tmp/` | `athena_core` `import/`: the copy of another app's database while it is read; removed afterwards |
| `archived-sessions.json` | `athena_core` `archive.rs` (archived sessions, last auto-archive sweep) |
| `session-workspaces.json` | `athena_core` `workspace.rs` (a moved session's git identity) |
| `app.lock` | `athena_core` `lock.rs`: held open by the running app (not by the editor agent); a second app says "Athena is already open" and exits |
| `projects.json` | `athena_core` `project_data.rs`: each project's icon (a glyph name or a picture file), the sessions put in a project by choice (a folderless project, or a move onto one) and the sessions kept out of any folder's project (`kept_out`: their project was removed; CP11.8); written atomically, a file that does not parse is read as empty and never overwritten |
| `project-icons/<project>-<hash>.png` | `athena_core` `project_data.rs`: project pictures, re-encoded to 64 px from a local file the user picked (2 MB, PNG/JPEG/GIF/WebP/BMP at most); swept when replaced or the project is removed |
| `scratch/<session>/` | `athena_runtime` `create_scratch_session`: the working folder of a thread with no project folder (a folderless project, "No project"); tools, the agent's commands, the Files tab and checkpoints work there; never deleted by us |
| `requests.json` | `athena_runtime::ledger` (model requests per provider, day and purpose; the provider's learned limit) |
| `memory.db` (+ `-wal`, `-shm`) | `athena_memory` (`db.rs`, `sync.rs`): the memory entries, own schema version; a damaged one is moved aside to `memory.db.corrupt-<time>` |
| `index.db` rows for memory | `athena_tools` (`index.rs`): `memory_doc` = the user's own entries (`memory` / `user`, scope `global`) plus the live `project` / `archive` rows of `memory.db` (`project:<n>` / `archive:<n>`, scope `project:<key>` or `global`); a cache, rebuilt from the files and `memory.db`; retrieved per turn under `requests` into the user message's `<context>` block (`preinject.rs`), never the system prompt |
| `memories/notes/<slug>.md` | `athena_memory` (`notes.rs`): the long-form bodies of project and archive entries, linked from the entry as `file:notes/<slug>.md`; deleted when the user removes the entry or resets memory |
| `memories/MEMORY.md`, `memories/USER.md` | `athena_memory`: the exported view of `memory.db`'s `core` entries, re-imported when edited by hand; `*.bak.pre-memory-db.<time>` are the copies made before the first migration (never deleted by us) |
| `skills/` (+ `.usage.json`, `.archive/`) | `athena_tools::skills`, curator |
| `checkpoints/` | `athena_tools::checkpoints`; `checkpoints/edits/<session>.jsonl`: every `write_file` and `patch` of a thread with what the file held before (`checkpoints/edits.rs`), what an edited message puts back; removed with the thread |
| `cuts/` | `athena_core::cuts`: `<session>.json`, the messages a Retry or an edited message takes out of the thread, there only until the new prompt is stored |
| `images/`, `uploads/` | attachments |
| `model-overrides.json` | the user's per-model "takes images" answers (Settings ▸ Models) |
| `themes/` | the user's Zed theme files (read at start, watched) |
| `curator-seen.json`, `taint.json`, `sandbox-labels.json`, `signals/`, `staging/` | the curator's seen jobs, the session taint records, the sandbox's labelled folders, learning signals, writes waiting for review |
| `logs/acp.log` | the editor agent's log (the app logs to stderr) |

API keys are in Windows Credential Manager (`keyring`), never in a file.

## Threading rules

- Async code must not block: wrap filesystem, git (`std::process::Command`), SQLite and other
  blocking calls in `tokio::task::spawn_blocking(move || …).await`. `Store::flush*` and
  `shutdown` wait for the writer thread: from async code always through `spawn_blocking` (as
  `flush_turn` does). `Store::queue` never blocks and may be called anywhere, even under a lock.
  A `Store` read waits for the writer's pending commit, so it counts as blocking too. In
  `athena_core`, the synchronous methods that touch the store or files are called from
  `spawn_blocking` (or `Core::spawn`); in the tools, the skill/memory/`session_search` dispatch,
  the checkpoint before a write, the post-write lint and the hint files all run on the blocking
  pool (the test is `crates/tools/src/blocking_tests.rs`).
- Per-session state is the session actor's (above), not a lock or a map elsewhere. Other shared
  state is `std::sync::Mutex` / `parking_lot::Mutex` held briefly, never across an `.await`.
  Poisoned locks: `lock().unwrap_or_else(|e| e.into_inner())`.
- Long work started from a front end (a turn, a background job) is spawned; the call returns at
  once and progress arrives as `CoreEvent`s.

## Project skills

`tools/src/project_skills.rs` has the rules (read its module doc); the wiring is:

- **Which repository** (`find_root`): the real working folder, then the nearest folder above it with
  `.git`; no repository (or the home folder) means no project skills. `SessionTools::new` takes it
  from the session's folder once (`SessionTools::project_root`); the shell's `cd` doesn't change it,
  a subagent copies its parent's (`inherit_project`, in `delegate.rs`), the curator has none
  (`without_project`). The system prompt (`PromptSource::build`) is built for the folder the session
  has then and is frozen as usual: a model switch or a compaction rebuilds it for the repository
  the session is in then, a workspace move doesn't, and the tools and the index always follow the
  session's *current* repository.
- **What reads it, and only for its own repository**: `SkillStore::*_for(project, ..)` (catalog,
  `find`, `find_any`, `skills_list`, `skill_view`, the index prompt) take the root; the plain
  methods (the Skills screen, the curator, slash commands, bundles, the agentic review's tools) are
  the user's library only. The local index tags rows with a scope and a query names its repository
  (`IndexQuery::project_root`; preinject and the review's related-skills lookup both pass the
  session's). Preinject re-reads a project skill's file through `project_skills::read_skill_md` and
  labels it `scope="project"`.
- **What writes it**: `SkillOp.project` (the session's root, set by `SessionTools` and the review
  from the session, cleared from a model's call) says where names are looked up; `SkillOp.scope` is
  `project` only from the evidence review (`review_once/apply.rs`), never from a model's
  `skill_manage` call. `create` with scope project lands in `<root>/.agents/skills/[category/]name`
  (`write_dir_usable` refuses a non-folder or a link in the path; a refused create removes the
  folders it made); every other action on a project skill works on `.agents/skills` only and
  re-checks that the target resolves inside the skill's folder. Not committed to any git history, not
  in `.usage.json`. A tainted session's project writes stage like any other (the staged op carries
  the root; `FileBase.project` too).
- **Taint**: a project skill's text reaching the model (`skill_view`, `skills_list` does not count;
  the index attaching it) marks the session tainted (`taint::project_skill_source`).
- **The review's scope**: the reply's `scope` (`global` | `project` | null) is validated in
  `contract.rs`; null means `review_once::evidence_scope` (project when the session's file tools
  and terminal `workdir`s only touched that repository, global otherwise, scratch output ignored).

## Skill folders

`tools/src/skill_folders.rs` (read its module doc) holds the outside skill folders: the well-known
ones under the home folder and the user's additions. `athena_core::skills::apply_config` turns the
config record (`skills.folders`, `skills.folders_off`) into `SkillsConfig::external_dirs`, in the
order they win a name. The home folder is `SkillsConfig::home`, set only by the app and the editor
agent (`skill_folders::user_home`), so a test's runtime reads no real folder; a run with
`ATHENA_HOME` looks in none unless `ATHENA_SKILLS_HOME` names one. These skills are `external`:
read-only to `skill_manage`, the review and the curator, read through the project skills' checks,
and they do not taint the session. `skill_manage` also refuses any write that *resolves* into one
of these folders (`skill_folders::in_outside_folder`: links, junctions, short names, `..`), so a
skill or category folder of the user's own library that is a link into `~\.claude\skills` cannot
carry a write there, and a batch never snapshots (and so never restores, which deletes and copies
back) a read-only skill's folder. The walk of a folder is bounded (depth, folders, entries,
skills) because it runs on every catalog look.

## Agents from other folders

`tools/src/agent_files.rs` (read its module doc) reads agent definitions, Markdown with a front
matter, in the forms of Claude Code and OpenCode: the well-known folders under the home folder, the
user's additions and a project's own. The switch and the lists are `agents.*` in the config record;
`athena_core::agents` turns them into `AgentsConfig` for the runtime and into the rows of
**Settings ▸ Agents**. The home folder is set only by the app and the editor agent
(`agent_files::user_home`), so a test's runtime reads no real folder; a run with `ATHENA_HOME` looks
in none unless `ATHENA_AGENTS_HOME` names one. A project's folder is read for a thread only when it is
switched on (or the user added that folder), and what runs from one is tainted like the repository's
skills.

`runtime/src/agents.rs` applies one. A thread started with an agent keeps it, as it was, in
`thread-agents/<session>.json` (copied to a branch, deleted with the thread): its text goes into the
system prompt and its `tools` become a `ToolGate` over the thread's tools, which every turn and child
asks. The gate only refuses; permission mode, switched-off toolsets and path rules are untouched. A
`delegate_task` task may name an agent (`delegate.rs`): the child gets the agent's text and model,
and both gates, its own and the thread's. The list a thread's model sees is fixed when the thread is
made (rule 6).

## Skill outcomes and provenance

- **Outcomes** (`runtime/src/skill_outcomes.rs`, `tools/src/curator.rs`). A skill's record in
  `skills/.usage.json` has `outcomes` (newest 50: `{session, turn, outcome, at}`) and `clean_rate`
  (the share of them that are `clean`). `uses` / `last_used` stay what they were (a whole-skill
  `skill_view` load); a skill the index attached is counted apart, in `attached` / `last_attached`,
  which the curator counts as activity (so a skill attached every turn is not idle) and the Star
  map doesn't (its "learned" filter is `uses > 0`). The rules, in the module doc: a use is
  written `clean` when its turn ends (or `errored` / `corrected` by what the turn shows); a
  `Correction` signal in turn `T` makes turn `T-1`'s uses `corrected`; a rewind of turns
  `T..T+n` makes theirs `undone`; an outcome only gets worse; a cancelled turn is not judged.
  Entries are keyed by (session, turn): the turn numbers are the signals' (renumbered by rewinds,
  so a rewound turn's entries become `undone` before the number is reused).
- **`.usage.json` round trip.** A record keeps fields this version doesn't know (`extra`,
  flattened), an unknown outcome string stays as it is, entries that aren't records are kept, a field
  of the wrong type (`"uses": "3"`, `null`, a BOM) is coerced or dropped alone, never the record;
  an unparseable file is copied once to `.usage.json.corrupt` before the next save replaces it; a
  file that exists but can't be read (locked) is not written at all. Writes go
  through `usage_lock` and a temp file + rename; the runtime does them in `spawn_blocking`.
- **Provenance** (`tools/src/provenance.rs`). `sources:` in the SKILL.md frontmatter, appended as
  a text edit of that block only. `SkillOp.source` is set by our code (review apply, the session's
  `skill_manage` via `SessionTools::skill_source`, staged ops keep it); the model's call can't set
  it (`parse_call` clears it, as `own_hand`). Any write but the user's keeps `sources` as the file had it
  (`keep_sources`: none for a new skill; whatever the writer put there in any form is replaced, and a
  write where that can't be done safely is refused); the editor in the app (`user_write`) may change it.
  A skill the module can't edit safely (no frontmatter, `sources` as a flow list or scalar, YAML
  that doesn't parse) is written without the entry.

## The curator

`runtime/src/curator.rs` is two curators behind one `Runtime::run_curator(Option<CuratorModel>)`.
Every run first does the deterministic pass (idle curator-managed skills go stale, then to the
archive), then, with a model, one of:

- **`budget.curator_mode = loop`** (`balanced`, `tokens`): today's agent loop over the agent-created
  skills with the three skill tools (`consolidate`), unchanged.
- **`per_cluster`** (`requests`; any profile can opt in with `budget.curator_mode`): `curator/`.
  `propose.rs::library` is the user's own skills (not a repository's, an external folder's, a
  bundled one, a pinned one); `select` finds the jobs (`cluster.rs`: Jaccard of 5-word shingles,
  threshold 0.35, single linkage, at most 4 skills a cluster; `is_low_performer`: at least 5 judged
  uses, under half clean, with evidence from `signals/<id>.json`); `per_cluster.rs` runs at most
  `curator_max_requests` of them, one request each (text contract, `contract.rs`, one repair), with
  the governor asked before every job and `gate.rs`'s hourly cap and back-off in front; `contract::judge`
  turns a reply into `edit` + `archive` ops; `propose::deliver` stages them (one item, with a diff;
  `session_id` `curator`) or, with `curator.auto_apply` and only skills the review created
  (`created_by: agent`), applies them through `plan` + `apply_staged`; a skill whose SKILL.md changed
  since the model read it refuses the proposal, and a skill with files besides SKILL.md is never
  archived by a merge.
  `seen.rs` (`curator-seen.json` in the data folder) remembers jobs already judged for 30 days, unless
  their skills changed. Zero jobs means zero requests and no model needed.
- **The core** passes the model (`maintenance::curator_model`: `aux_models.curator`, else the
  review model, else the main one) only when the knob says `per_cluster`; otherwise `None` as before
  (archiving only). The trigger is unchanged: the weekly schedule after two idle hours, or Run now.
- **`SkillOp` `archive`** (tools): moves a library skill to `.archive/` after its text was merged into
  `absorbed_into`; only valid after every other op of a batch, checked (not pinned, not bundled /
  external / project, the absorber exists) for all archives before the first change; a failure after
  an archive went through takes it back out of `.archive` (no duplicate). A model's
  `skill_manage` call can't use it (`parse_call` refuses the action).

## The provider fallback chain

When the main provider cannot serve a request, the turn goes on with the next provider the user
listed. Four small modules, one per layer; the switch itself is in one place,
`InferenceRunner::open_stream` (`crates/agent/src/inference.rs`).

| Layer | File | What it holds |
|---|---|---|
| `athena_llm` | `fallback.rs` | `classify(&ProviderError) -> Option<Trigger>`: the only place that decides which failures switch. Also `daily_limit_in` (the "N of N" of a quota 429) |
| `athena_agent` | `fallback.rs`, `inference.rs` | `FallbackChain` (targets, `FallbackGate`, `FallbackShared`), the walk in `open_stream`, the notice |
| `athena_runtime` | `fallback.rs` | `FallbackModel` (a configured provider + model), the gate (governor, ledger, token estimate), `TurnOptions.fallback` |
| `athena_core` | `fallback.rs` | `fallback_providers` (config record) -> validated `FallbackModel`s |

**Config.** `fallback_providers` in `desktop-config.json`: `[{provider, model}, ...]`, in the order tried,
at most 3 (`MAX_FALLBACKS`). It is the key the Settings ▸ Models page edits. It is global, not per profile or per session: this backend has
no profile layering and a session stores only its own provider and model. Read at every turn
(`Core::turn_options`), so a change applies from the next message. An entry names a provider that is
configured under Settings ▸ Providers; its endpoint and key are that provider's, and nothing else in the entry
is read (a file edited by hand may carry `base_url`, `api_key`... beside it; they are ignored, a key never
travels in the chain). Unusable entries are dropped with a logged warning, never a failed turn: unknown or key-less provider,
a model a fixed model list does not contain, the main model itself, a repeat, the fourth and later. A model that
a discovering provider does not have is not checked (it would cost a network call per turn): the provider
answers "model not found", which moves on.

**What switches** (`classify`; the table is in the module doc): a daily-quota 429 (the "N of N" body, "usage
limit reached", "free-models-per-day", "per day", a Retry-After of an hour or more), our own governor at 0 for
the provider (no request is sent), 5xx or no answer after its tries, and an unknown
model (404, or 400 saying "not a valid model" / "does not exist"). **Never** 401 / 403 (a wrong key is the
user's to fix, and the conversation would leave for a provider the user did not choose for that failure), 400,
422, 413 / context too long (compression handles it), 402, a per-minute 429 (it is waited out), a stream
that broke. `should_retry` no longer retries a daily-quota 429 or a missing model (they would cost
`http_retries` extra requests of the scarce quota before the switch). While a later provider of the chain can
take the request, one that fails gets a single quick try more (`TRIES_BEFORE_FALLBACK`; none when its
`Retry-After` is over 10 s); the last one that can gets all `http_retries` (CP11.14).

**One request, not the session.** The runner is built per turn and keeps the chain position in a `ChainRun`:
after a switch the rest of the TURN stays on the fallback (no flapping between providers mid-turn), and the
next turn starts at the primary again. The primary is skipped without a request only when the governor knows it
is out of requests until its reset: its configured daily limit is used up, or it answered a daily-quota 429
(`Ledger::mark_exhausted`, in memory, until the provider's next reset, honoured by `Governor::check`, so by
`begin_turn` too). An outage or an unknown model is not remembered: the next turn asks the primary once, at the
cost of one failed request (plus its retries) per turn while it is down. The same request is re-issued: same
messages and tools, signed reasoning of another provider dropped as for any provider change
(`finalize_request`), the fallback's model and (known) window, no reasoning-effort params (they are
model-specific). Tool results already executed are not re-run: only the model call moves.

**A response is never delivered twice.** A request moves only before anything of its response reached the
front end: an HTTP error before the stream, or an error as the stream's first item (the runner peeks it). Once a
chunk was delivered, a failing stream stays with its provider: what arrived stays, and the same provider is
asked to go on from it while there are tries (above), else the turn ends with the error. The question is never
asked again on another provider (that would answer twice); only the request to go on, when it fails before its
first chunk, moves like any other.

**Every provider keeps its own limits.** The gate asks `Governor::check(provider, Main)` for each position
before a request goes there, so a switch cannot spend a quota the user capped; a refused fallback is skipped and
the walk continues. The ledger counts a request on the provider that served it (every client is labelled with its
provider id), so a turn that moved shows one request on each. `begin_turn` refuses a turn at 0 only when no
provider of the chain may take it.

**Context length is checked before switching.** Per target, `fit_limit` is the compression threshold of its
window (`Budget::with_compress_at`); the runner estimates the request (`FallbackGate::estimate`, chars / 4).
If it does not fit, the runner asks for compression once per target and turn: it records a `Pending` and returns
an empty `applied` (`Next::Continue`), the agent loop starts another pass, and `AutoCompress` (which reads `FallbackShared`) compresses for that
window, writing the summary on the target's provider instead of the session's (an auxiliary compression model
keeps its own provider, with the target behind it in place of the session model); then the runner re-checks. Still too big: the target is skipped, never sent an over-limit request.
Compression is the one allowed exception to prompt caching. A target with an unknown window is not checked.

**The notice.** `AgentEvent::Status { kind: "fallback", text }` -> `CoreEvent::Status`, a line the thread keeps in the
conversation (as it keeps every status; the notice about untrusted content has a kind of its own, `taint`). Text: which provider could not serve and why,
`switched to B (model) for the rest of this turn`, that the conversation is now sent to B, that its prompt cache
starts empty (the next request reads everything again), and that the next message tries A again. If the whole
chain fails, the error shown is the first provider's own, followed by `Fallback chain: a: ...; b: ...`.

**Who uses the chain.** Only the main turn. The review, curator, titles, compression summaries (except for the
fallback's window, above), the approval judge and `delegate_task` children keep their own providers: the
governor already defers background jobs when quota is low, and a chain for them would send work the user did
not see to another provider. ACP (`athena-acp`) runs the same runtime, so it gets the chain too (the notice
reaches Zed as a thought line, like the compression status). Subagents of a turn run on the primary, or on the model
chosen for them (CP11.23), which has no fallback.
