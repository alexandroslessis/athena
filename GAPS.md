# What Athena is still missing

The live to-do list, rewritten for the single native app on 2026-12-09 (Phase 9, CP9.3). What
exists is in [FEATURES.md](FEATURES.md) and the code; this file lists only what does not, plus the
decisions that wait for the user. The old per-feature ledger is in git history.

**Use case it is ranked for:** a local coding and agent harness on the user's own machine, talking
to an OpenAI-compatible endpoint. Nothing hosted, no accounts.

Effort: **S** = an afternoon, mostly wiring what exists, **M** = a few days of new code, **L** = a
subsystem.

## 1. Open decisions for the user

These came out of the Phase 8 trial. Each has a default that is in place now; say which to change.

| # | Question | Today | Alternative |
|---|---|---|---|
| D1 | A project with no folder | Uses a scratch folder under the data folder | Plain chat with no workspace |
| D2 | The chevron menu on the Push row | Not built (only the main action; the branch row has its list since CP11.3) | A commit action |
| D3 | The editor menu | Picking an editor opens the folder once | Make the pick the new default (as t3code does) |
| D4 | Focus of the delete question | Opens on the confirming button, so Enter deletes | Focus Cancel instead |
| D5 | Backup of `sessions.db` | Copies the file | Also run `PRAGMA integrity_check` on the copy |
| D6 | A thread's picked mode after a restart | The default mode for new threads is in Settings ▸ General (CP11.1, 2026-12-16). A mode picked in the composer is still forgotten when the thread is unloaded (a restart, a move to another project): the thread then starts in the default | Keep the pick per thread in a side file |
| D7 | Window buttons under the settings modal | A click on the dimmed title bar closes the modal first | The buttons act at once |
| D8 | Bundled skills whose main step needs a tool Athena lacks: `baoyu-infographic` (`image_generate`), `product-price-monitor` and `competitor-news-monitor` (`cronjob`, GAPS 3.6) | Bundled as they are | Remove them, or rewrite them for what Athena has |
| D9 | Code with no caller (found 2026-12-10): the CP0.1 spike window (`--spike`, `spike.rs` and `fake.rs`, about 900 lines), `athena_core`'s `gh_auth`, `ship_info`, `pr_list`, `create_pr`, `complete_command`, `dispatch_command`, `subagent_tail`, `drop_questions`, `live_sessions`; from Goose, `athena_llm`'s `ContextLimitResolver` and `Provider::get_context_limit` (a second context-window resolver nothing calls; the window is `athena_core::Core::known_context`'s) and `ModelConfig`'s hand-written `Deserialize` (only its own tests use it); comments that still describe the retired Tauri page and the GPUI-era app (those of the config files, `config.rs`, `providers.rs`, `endpoints.rs`, `model_overrides.rs`, were reworded with the config audit of 2026-12-10) | Kept | Delete them (and reword the comments) |

## 2. Planned follow-up

| # | Item | Effort |
|---|---|---|
| F1 | **Rewrite the ACP gateway onto `athena_core`** (after v0.5): delete `crates/acp/src/gateway/`, `hub.rs`, `transcript.rs`, `commands.rs` and `attachments.rs` (about 2,700 lines) and have the ACP server call the core directly. The 68 tests in `crates/acp/tests/acp.rs` stay as the acceptance test. | L |

## 3. Missing features

| # | Gap | Notes | Effort |
|---|---|---|---|
| 3.1 | **MCP servers cannot be added from the app.** The runtime has an MCP client (`crates/runtime/src/mcp.rs`) but nothing in the core or the native settings configures it. | A Settings page over the config, test and reload | M |
| 3.2 | **No restore UI for checkpoints.** The one thing that restores is sending an edited message again (CP11.17: the files the agent wrote since that message, from the edit log beside the checkpoints). A whole checkpoint cannot be listed or restored: `Runtime::rollback` has no caller and `/rollback` is not a command (the two UI strings that named it were reworded in CP9.4). | A list per thread and a restore action | M |
| 3.3 | No skill hub (browse and install skills from a registry) | Skills are bundled, learned, or in project folders | L |
| 3.4 | No browser automation tool | | L |
| 3.5 | No goals or loops (`/goal`, `/loop`) | | M |
| 3.6 | No scheduled jobs (cron) | | L |
| 3.7 | No voice input or output | | L |
| 3.8 | No language-server integration | | L |
| 3.9 | One window only | | L |
| 3.10 | Settings do not offer git worktrees for a thread | | M |
| 3.11 | The native app has no log file (it logs to stderr; only the editor agent writes `logs\acp.log`) | A rolling file in the data folder | S |
| 3.12 | **Accessibility gaps** (found in Phase 8): message text and tool output have no accessibility text (a screen reader finds the controls, not the conversation: GPUI exposes text only for its `text!` elements and GPUI Kit's markdown makes none); GPUI Kit's folding arrows in the file viewer and the diff view's body cannot be named; borders resize with the pointer only; the rows' active descendant is not verified with Narrator; no high-contrast theme | The largest is the message text: work in GPUI Kit or a text node per message | M-L |
| 3.13 | **`/compact` is not in the editor agent.** The app's message box has it since v0.5.3 (`Core::compact_session`); `athena-acp.exe` (Zed, t3code) does not offer it: its turns run through the gateway's `prompt.submit` and `message.complete`, and a compaction would need a gateway method and its own end of turn. | Comes with F1, when the ACP server calls the core directly | S |
| 3.14 | **A background process's output is not shown live in its card.** `terminal(background=true)` returns at once and `process_manage wait` returns when the wait ends with the new lines; neither relays `tool.progress`, and `process_manage` has a generic card (found in CP10.3: `terminal` and `run_script` stream). | Relay the new lines during a `wait` and draw a `process_manage` card like a command's | S |
| 3.15 | **Outside skill folders are not protected paths.** A skill from `~\.claude\skills` and the like (CP10.12) is read-only to `skill_manage` (by any spelling or link), but the file tools and the terminal treat those folders as any folder outside the workspace: `write_file` / `patch` there ask in every mode except Yolo (as any outside edit), a terminal command that writes there is not path-checked, and running a script from one is not flagged (a project skill's and an agent-written one's are). Left in CP10.12's review: `PolicyContext` does not know the folder list (the session's skill store does), and the user's own skills folder's class (`SelfImprove`) refuses with "use skill_manage", which is wrong here. Loading such a skill does not taint the session either (they are treated as the user's own, like Claude Code does). | A class of their own in `path_policy.rs` fed from `SkillsConfig`; decide whether it asks always (like Persistence: these folders feed every new thread's prompt) | S |
| 3.16 | **Session tabs (CP11.5) leave out some of Zed's tab bar:** back and forward have buttons but no keys; the first tab has no `Alt` key (`Alt+1` is "Show project files"); `Ctrl+Tab` walks the tabs without Zed's switcher list; a tab's status mark does not move (the sidebar's working ring does) | Keys for back and forward (Zed's `Alt+Left`/`Alt+Right` would take over the text fields' word moves), a switcher list | S |
| 3.17 | **A few messages still name an endpoint by its id** (found in CP11.7): the request-limit messages of the governor in a thread ("The daily request limit of openrouter-2 is used up") and the editor agent's, and the account of a failed turn ("… (openrouter-2). Your message was not answered."); the Usage page and Settings show its name. Two endpoints of one name are told apart on the Usage page and in the composer's model picker only, not in Settings' model lists or Daily request limits | Give the governor the endpoint's name with its provider; the host in Settings' lists too | S |
| 3.18 | **An exported thread and the editor agent's history show what an `@` reference attached** (seen in CP11.7's review): a prompt with an `@file` or an attached file reads there with its "--- Attached Context ---" block under it, while the app shows it as typed (`transcript::entries` keeps it; `transcript::shown_prompt` does not) | Read prompts through `shown_prompt` there, and name the attached files | S |
| 3.19 | **Edges of removing a project and of the branch check** (CP11.8). A turn that starts while git is checking out is not held back, and a turn of the editor agent or a program in a terminal is not seen. A thread of a removed project is under No project, but what asks for a folder's project by path does not read that record: when another project holds the same folder, the thread's `@` menu and references, its Python environment and the prompt of a branch of it still count that project's folders. A background process that holds up a removal can be stopped only by asking its thread, until CP11.24. A Python environment picked for a thread in a subfolder of a repository is kept under that subfolder, so it has to be picked again once a project holds the whole repository (added, or made by renaming its automatic group) | One "project of this thread" call in `athena_core` that the runtime uses too (CP11.19 needs the record as well); a gate that turns wait at while a checkout runs; move the picks when a project takes a folder | S-M |
| 3.21 | **A list read that began before a project edit can land after it** (CP11.8's code, found in CP11.9's review by reading, not reproduced): `AppModel::refresh` installs it when no edit is waiting, and the sidebar takes the old project in it for a refusal: a just renamed automatic project may lose its colour and closed state, and the new-thread screen of a just removed project may come back | Drop a list whose read began before the last edit finished | S |
| 3.22 | **Skills in a message, the edges** (CP11.11). Two messages steered into a turn before its next tool result are joined by the runtime (`Runtime::steer`) and stored as one: when one of them loads skills, a reopened thread shows only the first as typed, or the skills' text under it (so before CP11.11 for a leading `/skill`), and a skill loaded by the second has no "Skill loaded" line and is missing from the thread details' list (CP11.12). Copying a selection of a sent message gives its chips as plain `/name`; **Copy message** keeps them. A skill loaded inside a `/plan`, `/init` or `/learn` prompt is not counted as used by the background review | Store each steered message as its own; put the names on the clipboard with a selection | S |
| 3.23 | **An `@` reference in a skill's own text is expanded** (found in CP11.11's review by reading; so for a leading `/skill` since before it). `user_message` in `crates/runtime/src/lib.rs` reads the references of the whole prompt, and a prompt that loads skills holds their text: an `@file:`, `@diff` or `@url:` written in a SKILL.md, also one of an outside folder, is attached or fetched as if the user had typed it, and counts against the limit of references before the user's attached files | Expand only what was typed and the lines of the attached files | S |
| 3.24 | **The queue, the edges** (CP11.13). A steered message that the store cannot append (its writer is gone, so the whole turn fails) has left the queue and is not given back, like a `/steer` text. A steered message with an `@` web address holds the turn's next step while the page is fetched. A queued message is not kept across a restart of the app | Give the text back to the composer when the append fails; a side file for the queue | S |
| 3.25 | **Failed requests that are tried again, the edges** (CP11.14). A reply that was cut off and whose rest began with new thinking is two messages, live and reopened (without thinking between them they are one). A server that has never marked the end of a reply since the app started (no `finish_reason`, `[DONE]` or usage frame) is believed when it closes the response, so a reply that its proxy cut there is taken for whole. Without a fallback chain the governor is asked at the turn's start only, so tries at the edge of a daily limit can pass it by up to the setting, as a turn's own steps can | An endpoint setting for a server without end marks; the governor asked before every request of a turn | S |
| 3.26 | **Editing a sent message, the edges** (CP11.17). *The editor agent does not offer it:* ACP v1 has no request that takes a thread back to a message, so Zed says "Editing previous messages is not available" on our threads (docs/PITFALLS.md); `/undo` and `/retry` are the stand-ins. *Not named and not undone:* what the background review learned from the turns that go. *Files:* only the agent's own `write_file` and `patch` are logged, so what a command wrote is named as the command, not as files; a folder the agent made stays, empty; one file that cannot go back keeps all of them where they are. *An edit not sent* waits for its thread until the app closes (its text and skills; attachments added to it do not) | The agent: when ACP has a truncate request, map its message ids to our rows and call `Core::edit_prompt`. Files: let the user pick which go back. The edit: kept as a draft in `native-ui.json` | M |

## 4. Out of scope

Hosted or server mode, accounts and sign-in, multi-user, a mobile or web front end, messaging
gateways, and model training. See FEATURES.md for the full keep and drop list.
