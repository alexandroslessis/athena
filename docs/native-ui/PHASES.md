# Athena's native interface, phase by phase

What each phase of [README.md](README.md) built, up to Phase 10, and the draft plan of Phase 11.
Checkpoint by checkpoint history is in the git log (`native p<N> cp<x>: ...`), and the phase's working note is
`docs/native-ui/progress/phase-<N>.md` while the phase is open. Read README.md first, then
[AGENTS.md](../../AGENTS.md), [docs/ARCHITECTURE.md](../ARCHITECTURE.md),
[docs/TESTING.md](../TESTING.md) and [docs/PITFALLS.md](../PITFALLS.md).

## Phase map

| # | Phase | Status |
|---|---|---|
| 0 | Spike and dev loop | done 2026-11-18 |
| 1 | `athena_core`: the application layer | done 2026-11-18 |
| 2 | Design system and app frame | done 2026-11-19 |
| 3 | Sidebar | done 2026-11-19 |
| 4 | Thread view | done 2026-11-24 |
| 5 | Composer | done 2026-11-25 |
| 6 | Right panel: diff, files, terminal | done 2026-11-25 |
| 7 | Athena screens: settings, memory, skills, staging, usage | done 2026-12-01 |
| 8 | First run, polish, accessibility, the user's trial | done 2026-12-09 (trial ended: "these are fine, leave as is") |
| 9 | Athena: rename, one app, docs, user guide, installer | done 2026-12-10 (CP9.1 to CP9.5 built and reviewed; released as v0.5.0) |
| 10 | The backlog from real use (after v0.5.3) | done 2026-12-16 (CP10.1 to CP10.12 built and reviewed; CP10.1 to CP10.7 released as v0.5.4, CP10.8 to CP10.12 as v0.5.5) |
| 11 | The second backlog (after v0.5.5) | window 1 done 2026-12-16 (CP11.1 to CP11.5 built and reviewed, for v0.5.6); window 2 (CP11.6 to CP11.10, v0.5.7) to do; every question decided (Q3, Q4, Q6, Q7 on 2026-12-17) |

The finished app ships as **v0.5**.

## How the work is run

One orchestrator session per phase hands each checkpoint to a fresh implementer subagent, then to
a fresh reviewer subagent, in a worktree of its own (branch `native/p<N>-<slug>`). The implementer
builds up to the checkpoint and stops without committing; the reviewer reviews, fixes and commits
as `native p<N> cp<x>: ...`; the next checkpoint starts after that commit. The `checkpoint` skill
runs this.

- **Models:** a Sonnet orchestrator; Sonnet implementers for most work; Opus for design-heavy,
  GPUI or Win32-internals and concurrency work; Opus for review; Haiku for small mechanical work
  and for the visual check. The user may override any of this per run.
- **Visual check:** when `scripts/native/check.ps1` reports snapshot differences, a subagent looks
  at the `.diff.png` and `.actual.png` crops only and writes a verdict per image ("expected: ..." or
  "unexpected: ..."); the reviewer reads the verdicts. A phase's last checkpoint has a visual check
  of each new screen, both themes, against its t3code reference.
- **Every checkpoint that adds UI** adds layout assertions, a gallery story with approved snapshots,
  and ends with a numbered checklist for the user.
- **Never touch the user's app or data.** Build with `CARGO_TARGET_DIR=target/claude`; the app
  under test runs with `ATHENA_HOME=target/native-test`; captures are of that instance only.
- **Views never call the runtime**; they call `athena_core` through the app's models.
- Sizes: S about a day, M two to four days, L a week or more (agent-days, rough).

## Phase 0: Spike and dev loop

Proved on this machine that GPUI Kit does what the plan needs (a virtual list pinned to the bottom
while text streams, markdown with highlighted code, text selection, a multiline input with Windows
IME, resizable panes, a Zed theme mapped onto Kit's) and built the checking tools before any real
screen: the element dump (`--features dev`, `.probe()`), layout assertion helpers
(`crates/native/src/testing.rs`), off-screen image capture through GPUI's headless wgpu renderer,
the snapshot harness, the gallery binary and `scripts/native/check.ps1`.

## Phase 1: `athena_core`

Extracted the backend's application layer into `crates/core`: `Core`, a typed event stream
(`CoreEvent`), approvals and questions (the runtime's `UserBridge`), sessions and turns with a
typed queue behind a running turn, `/` command dispatch, the cross-instance lock, then the
workspace features (git review, files, terminal sessions, attachments, path completion, export)
and the settings side (providers, endpoints, auxiliary models, fallbacks, profiles, toolsets,
skills, maintenance and the curator, staging, learning, usage and the request ledger).
`Core::start` is the one call a front end makes after `Core::new`.

## Phase 2: Design system and app frame

Themes and tokens (`theme/`, `design/tokens.rs`: Zed theme JSON read by our own code and mapped onto
t3code's tokens, light and dark following the system, Inter and Consolas), then the design layer
(`design/`: buttons, icon buttons, list rows, panels, badges, kbd, tooltips, toasts, empty states)
and the frame: custom title bar with the Windows caption buttons, resizable and remembered panes,
command palette, one keymap table, `native-ui.json` for UI state.

## Phase 3: Sidebar

Projects and their threads (`sidebar/`): folder headers with monograms and colours, thread rows
with status marks and times, search and filter, pinned threads, rename, archive and delete, the
project dialog, empty states, full keyboard control.

## Phase 4: Thread view

The conversation (`thread/`): a virtual timeline with streaming and a bottom-pinned scroll,
incremental markdown with highlighted code, copy buttons, command cards and file edit cards with
diffs, work groups and the changed-files card, and the header (breadcrumb, rename, git and model
chips).

## Phase 5: Composer

The input card (`thread/composer/`): sending, the queue behind a running turn, stop, model, effort
and mode menus, drafts kept per thread, `@` mentions and `/` commands with their drawer,
attachments, and the approval and question drawer with the taskbar flash and toast of a waiting
thread.

## Phase 6: Right panel

Tabs for the diff, the files and the terminal (`panel/`, `terminal/`): the diff over GPUI Kit's
diff view with scopes and revert, the file tree with `.gitignore` rules, file and picture views and
the `Ctrl+P` finder, and a terminal on `alacritty_terminal` with our own renderer, per-thread
groups and a drawer.

## Phase 7: Athena screens

Settings as data (`settings/`: pages, rows and controls, what each config key accepts, the editor
setting) and the pages that are ours: Memory, Skills, Staging and Review results
(`settings/athena/`), and Usage (`settings/usage/`, over `athena_core::usage`).

## Phase 8: First run, polish, accessibility, the trial

The welcome page for a first run, AccessKit names and focus rings on every control, scaling checks,
and the installer of the time, released as a preview in v0.4.5. The user's trial of real work
found 39 things, built and reviewed in nine checkpoints: the thread details card, projects as
containers, the timeline (scrolling, folded long prompts, message navigator, retry), tool cards and
activity indicators, selection and context menus, composer and attachments (drops, vision facts,
streamed copies), the diff pane (list first, only opened files' hunks), Settings as t3code's large
modal with text size and density, and last the icons, sidebar dividers, a smooth motion layer, the
card's room and one cached model list. The trial ended on 2026-12-09.

## Phase 9: Athena (rename, one app, docs, user guide, installer)

Decided by the user on 2026-12-09, after the trial:

- The product is called **Athena**: code, crates, binaries, data folders, environment variables,
  prompts, skills, docs, icons and installer. The original project's name stays only in the
  licence attributions (`THIRD_PARTY_NOTICES.md`, the licence texts) and one acknowledgement
  paragraph in the front README. `scripts/check-names.ps1` (with an allow-list,
  `scripts/check-names.allow`) pins this.
- Clean break for data: no migration. Athena starts empty under its own names
  (`%APPDATA%\athena`, `ATHENA_*`, `.athena` in projects).
- Athena is the GPUI app only. The Tauri app, its page server and gateway, the GPUI-era app, the
  vendored Zed, the importer and everything that followed the original project's commits are gone
  (git history keeps them). No dependency on the original project or on Zed: `gpui-kit` and
  `gpui-pre*` stay as ordinary pinned crates.io dependencies.
- **Kept, the user's decision:** the ACP agent (using Athena from Zed or t3code), in its own small
  crate `crates/acp`, binary `athena-acp`. Rewriting it onto `athena_core`'s typed calls (it still
  drives a trimmed in-process gateway of 13 methods) is a checkpoint of its own after v0.5, with
  `crates/acp/tests/acp.rs` unchanged as the acceptance test.
- The repository is renamed `athena` (folder and GitHub); the user does the GitHub rename, the last
  checkpoint prepares everything else.

### CP9.1: Retire the Tauri app and the old code (built and reviewed)

Moved the ACP agent into `crates/acp`, deleted the Tauri app, the GPUI-era app and its crates,
the vendored Zed and the async-task fork, the pinned original commit and its port map, the scripts that
built from or checked the original project, and the live checks that drove the page; the lock file
went from 1,250 to 959 packages with no kept package changing version. The installer was the Tauri
bundle, so there was none until CP9.5.

### CP9.2: Athena, the rename (built and reviewed)

Crates `athena_*`, binaries `athena`, `athena-gallery` and `athena-acp`, data in `%APPDATA%\athena`,
`ATHENA_*` variables, `.athena` folders, application id `com.athena.app` (`Athena.LocalAgent` since
CP9.5); the importer, the original project's prompts and the skills about operating it deleted; the prompts and skills
re-read for claims that no longer hold; the icon pack turned into the app icon and the in-app mark;
48 snapshots accepted. The names check is in `scripts/native/check.ps1`; `-Strict` ignores the
allow-list's `TEMPORARY:` entries (the docs until CP9.3, `CHANGELOG.md` until CP9.5) and must
pass at the end of CP9.5 (since CP9.5 there are none).

### CP9.3: Docs of the repository (built and reviewed)

1. `README.md`: a human-readable front page: what Athena is (a local agent app, Rust backend,
   native GPUI interface, for the user's own machine and any OpenAI-compatible endpoint), what it
   can do, how to install or build it, where the data lives, a short tour, the status (v0.5,
   Windows, GPUI only), and an acknowledgement paragraph: heavily inspired by the original agent
   project (agent design, skills, memory), with code adapted from Goose (providers and the loop)
   and Zed's GPUI (through GPUI Kit), all under their licences.
2. `AGENTS.md` and the pointer in `CLAUDE.md` rewritten for one app; `docs/ARCHITECTURE.md`,
   `CONVENTIONS.md`, `WORKFLOW.md`, `TESTING.md`, `PITFALLS.md`, `RELEASING.md` and
   `INSTALLER-TUTORIAL.md` brought up to date; `GAPS.md` and `FEATURES.md` rewritten for what Athena
   is now and what is missing.
3. Stale planning material removed; this folder (README, PHASES, the t3code reference) condensed to
   what exists. `scripts/check-docs.ps1` checks that nothing points at a missing file.

### CP9.4: User docs and the Athena skill (S-M, built and reviewed)

1. `docs/user/`, brief but explanatory, with pictures only where text cannot say it (taken from our
   own test instance): getting started and first run; setting up a provider (OpenAI-compatible
   endpoints: Ollama, LM Studio, llama.cpp, OpenRouter) and a model; changing a provider's
   settings; modes and permissions; projects and threads; skills (use, create, edit); memory; the
   diff and files panes; the terminal; settings, text size and themes; keyboard shortcuts; using
   Athena from an editor over ACP; data folders, backup and troubleshooting. Every setting or
   action the docs name must exist (the reviewer checks the quoted labels against the code).
2. The **Athena skill**, bundled like the other skills and installed into the user's skills folder
   on first run: a skill an agent can use to configure and modify Athena. Read the original
   project's equivalent once for its shape (it is in the user's clone of that project), then write
   Athena's own from the code: where config and data live, how to add a provider, a skill, a memory
   entry, a tool, a theme; how the crates fit together; how to build, test and check; the
   conventions. It points at `docs/user/` and `docs/ARCHITECTURE.md` rather than repeating them,
   and contains no trace of the old name.

### CP9.5: Release readiness and the repo rename (S, built and reviewed)

1. The whole-phase pass: `scripts/check-names.ps1 -Strict` clean (no `TEMPORARY:` entry left in
   `scripts/check-names.allow`), the docs link check, `cargo build --workspace --locked`, every test
   suite, `scripts/native/check.ps1`, the native live checks and the a11y check.
2. **The installer is written here** (the user's decision, 2026-12-09; CP9.1 left none): a
   standalone NSIS script, adapted from the old Tauri template
   (`git show 1e1ba8f:crates/desktop/nsis/installer.nsi`) without Tauri's include files and
   `nsis_tauri_utils` plugin: a per-user install (no admin) of the app and the ACP binary
   (`athena.exe`, `athena-acp.exe`) and the notices, Start menu and desktop shortcuts carrying the
   application id (`crates/native/src/app_id.rs`; the id `com.athena.app` is generic, decide before
   the installer registers it), the "Installed apps" entry, and an uninstaller.
   `scripts/build-installer.ps1` builds the release exes and runs `makensis`; it first checks that
   `makensis` is found (on `PATH`, or under `%LOCALAPPDATA%\tauri\NSIS\` where Tauri's CLI left NSIS 3
   on this machine) and, if not, stops and says how to get it (`winget install NSIS.NSIS`, or
   https://nsis.sourceforge.io). A test replaces the one CP9.1 deleted from `app_id.rs`: the script
   registers the same application id and every file it names exists. `scripts/release.ps1` then
   works again (its installer path follows the script's output name). The installer is built into
   `target/claude`, installed to a scratch folder and started once to confirm shortcuts, icon and
   data folder name (not released).
3. The release version is proposed (0.5.0) and `CHANGELOG.md` written; nothing is tagged or
   published without the user's yes.
4. The condensed record: the Phase 9 note (`docs/native-ui/progress/phase-9.md`) is cut down to
   what a later reader needs, and the docs are brought up to date.
5. The repository rename, prepared and not done by an agent: a short note in `docs/` (deleted
   after) with the exact steps for the user: close the app and the worktrees, rename the GitHub
   repository to `athena` (`gh repo rename athena`), update the remote, rename the local folder
   and the worktrees, and what else on the machine names the old folder (shortcuts, `target`
   folders, the coding assistant's memory folder). Nothing in the repository refers to the old
   folder name.
6. The phase's last checkpoint: a visual check looks at every screen that shows the name or the icon
   (both themes), the whole-phase user checklist is written, and the user decides about the
   release.

## Phase 10: The backlog from real use (after v0.5.3)

The user's list of fixes and features from daily use, collected 2026-12-15 and investigated
(read-only) against the code at `76e8c66`. Worktree `athena-n10`, branch `native/p10-backlog`,
progress note `phase-10.md` in `docs/native-ui/progress/` (made by the first checkpoint). No
checkpoint changes the `sessions.db` schema (rule 4): new data goes to side files or is derived
from what the store already holds; a checkpoint that finds it needs a schema change stops and asks.

**Already done, not in this phase:** the queued message folding like a sent one, and `/compact` in
the app's message box (both v0.5.3, `c341bb6`). `/compact` in the editor agent stays GAPS 3.13,
with F1.

**Four release windows, all 0.5.x** (the user, 2026-12-15: the phase need not fit one week's token
allowance; ship as features land). Each window is three checkpoints and ends in a release:

| Window | Release | Checkpoints | Theme |
|---|---|---|---|
| 1 | v0.5.4 | CP10.1 to CP10.3 | The bugs from real use: context numbers, the project move, live output |
| 2 | v0.5.4 (merged with window 1, the user's decision; no separate v0.5.5) | CP10.4 to CP10.6 | Long threads and approvals; the update button (later windows install through it) |
| 3 | v0.5.5 (the next number, window 2 having gone into v0.5.4; CP10.7 went out early, in v0.5.4) | CP10.7 to CP10.9 | Find, thread details speed, sidebar polish |
| 4 | v0.5.5 (merged with window 3, the user's decision of 2026-12-16; no separate v0.5.6) | CP10.10 to CP10.12 | Files and skills: `@` mentions, the file tree, skill folders |

A window's last checkpoint is treated as a phase's last (the checkpoint skill): a Sonnet visual
check of every screen it changed, both themes; the reviewer brings the docs up to date (rule 9:
FEATURES.md, GAPS.md, `docs/user/`, the `athena` skill), writes the window's numbered user
checklist into the progress note and a `CHANGELOG.md` entry. Then the orchestrator asks the user
to merge the branch into main (fast-forward; the branch goes on for the next window), and the
release itself (`scripts/bump-version.ps1`, `scripts/release.ps1`) waits for the user's yes, as
always. A window can stop early and ship what is done: each checkpoint is whole on its own.

**Order.** The checkpoints run in number order, one at a time in the phase's worktree (the
skill's gate: CP10.x starts after CP10.x-1's review). Dependencies within that order: CP10.7 (find)
uses CP10.4's jump to unloaded messages; CP10.8 edits `thread/details.rs` after CP10.1; CP10.9
edits the sidebar after CP10.2. The update button comes in window 2 so that the later releases
(0.5.5) can be installed with it, and its own install path is tried on a real release once.

| CP | Window | What | Size | Implement / review |
|---|---|---|---|---|
| 10.1 | 1 | Context window, token numbers, requests row, tokens per second (done, reviewed) | M | Sonnet / Opus |
| 10.2 | 1 | A thread stays in the project it was started in (done, reviewed) | S-M | Sonnet / Opus |
| 10.3 | 1 | Live output of running commands (done, reviewed) | M | Sonnet / Opus |
| 10.4 | 2 | The message navigator over the whole thread; compaction shown in the timeline (done, reviewed) | M | Opus / Opus |
| 10.5 | 2 | Approval explanations in Auto mode: short and templated (done, reviewed) | S | Sonnet / Opus |
| 10.6 | 2 | Check for updates (done, reviewed) | M | Sonnet / Opus |
| 10.7 | 3 | Ctrl+F: find in the thread (done, reviewed) | M | Opus / Opus |
| 10.8 | 3 | Thread details: open faster; the editor logos (PyCharm) (done, reviewed) | M | Sonnet / Opus |
| 10.9 | 3 | Sidebar and title bar polish: buttons, ages, row highlight, the alpha mark (done, reviewed) | S-M | Sonnet / Opus |
| 10.10 | 4 | `@` mentions over every file of every project folder (done, reviewed) | S | Sonnet / Opus |
| 10.11 | 4 | File tree: hidden files and the right-click menu (done, reviewed) | M | Sonnet / Opus |
| 10.12 | 4 | Skills from other folders (`~/.agents/skills` and others) (done, reviewed) | S | Sonnet / Opus |

### CP10.1: Context window, token numbers, requests row, tokens per second (M)

What the user saw: after about 220k tokens with `glm-5.3-flash` (1M window, found correctly), they
set the provider's request limit to 800 in Settings; on closing Settings the context meter's window
dropped to 256k and showed the context full, the agent kept working with no visible compaction, and
setting the window to 1M by hand then showed 750k used, 15 seconds later. Separately, a turn's
footer said "6.3m in, 76k out over 37 requests" while the thread details said "231.1k".

Root causes found:

- **The 256k:** `crates/native/src/settings/backend.rs` (`apply`) calls
  `Core::forget_model_facts` after `Op::EndpointLimit` (and after saving, deleting or activating an
  endpoint). That empties the whole model-facts cache (`crates/core/src/settings.rs`), so
  `Core::known_context` returns `None` until something asks the provider again: the meter
  (`usage_snapshot` in `crates/core/src/usage.rs`) falls back to `FALLBACK_CONTEXT` (256k), and
  every later turn's `TurnOptions::context_length` is `None`, so the runtime compresses against its
  own `DEFAULT_CONTEXT_LENGTH` of 128k (`crates/runtime/src/compress.rs`). A daily limit says
  nothing about a model's window.
- **The 750k:** not yet explained. The meter clamps `used` to the window (`used.min(context_max)`
  in `usage_snapshot`), so the 256k display hid the real figure; with the window then 128k, the
  runtime should have compacted. The implementer reproduces it in a core test first (a mock
  provider whose prompt sizes grow, a limit change between turns) and finds where 750k came from
  (`note_context` in `crates/core/src/turns.rs` takes every `AgentEvent::Usage`: check whether
  compression's or another side request's usage reaches it, and whether compaction failed silently
  under the 128k window) before fixing it.
- **The two numbers** are different things by design (CP8.2 finding 17, v0.5.1): the footer adds up
  every request's whole prompt (`thread/work.rs`, `Usage::label`), the meter is the last request's
  prompt against the window (`thread/details.rs`, `context_tooltip`). The labels do not say so
  plainly enough.

Steps:

1. Settings no longer empties the whole cache: `EndpointLimit` forgets nothing; saving an endpoint
   forgets only that provider's facts, and only when its address or window changed; after a forget
   the facts are asked again in the background (`model_facts`) and the meter shows the last known
   window until the answer comes, never the 256k fallback for a model whose window was known.
2. The 750k: reproduced, explained in the progress note, fixed. The meter never shows a number that
   was not one request's prompt of this session's own loop, and does not clamp silently: above the
   window it says so ("over the window") rather than showing a full bar of a smaller number.
3. The footer's words say what is added up: "6.3M sent in total over 37 requests, 76k out" (the
   exact words decided in the review against t3code's footer), its tooltip as today; the meter's
   tooltip keeps "last request".
4. A **Requests** row in the thread details, under the context row: "100 requests", the session's
   model requests from the store's usage totals (`usage_totals(id).calls`; subagents and side jobs
   counted or not, said in the tooltip), refreshed with the meter. No maximum, no bar.
5. **Tokens per second** in the turn's footer ("… · 100 tok/s"): the turn's output tokens over its
   generation time. `CoreEvent::Usage` gets the call's seconds (an additive field; the core already
   computes them for `note_generation`); a turn with no timing shows none.

Tests: core tests for each root cause (a limit change keeps the window; the 750k case); `work.rs`
label tests with the new words and tok/s; a details layout assertion and story for the Requests
row; `cargo test -p athena_core`, `cargo test -p athena_runtime --test turns`,
`scripts/native/check.ps1`. Docs: the user guide's thread details and usage pages.

Review focus: no turn's options change mid-turn (rule 6); nothing in the meter path blocks an async
worker (rule 5); the footer and the meter agree on a one-request turn.

### CP10.2: A thread stays in the project it was started in (S-M)

What the user saw: two projects with the same primary folder; a thread started in one moved to the
other once its first message was sent.

Root cause: the sidebar places a session by `projects.json` membership first, else by folder
(`project_for_path` in `crates/store/src/projects.rs`, the project with the longest folder holding
the session's folder; with two equal folders, whichever `max_by_key` keeps). Membership is recorded
only for scratch sessions and branches (`crates/core/src/sessions.rs`), so a thread of a project
with a folder is placed by folder alone. The runtime does the same when it names the project's
other folders in the system prompt (`project_for_path` in `crates/runtime/src/lib.rs`), so that
thread's prompt can name the wrong project's folders too.

Steps:

1. Creating a session from a project's draft records its membership (`ProjectData::set_member`,
   `crates/core/src/project_data.rs`) for every project, not only folderless ones; moving a thread
   to another project updates it; deleting a project prunes it (already so).
2. The runtime's prompt uses the session's recorded project when there is one, folder matching
   otherwise. The prompt is built once per session, so this is not a rule 6 change.
3. Threads made before this (no membership) keep today's placement; nothing is migrated.

Tests: core tests (two projects with one folder; a thread made in the second stays there across a
reload; the prompt names the second's folders); a sidebar test placing it. Docs: the user guide's
projects page (a folder can be in two projects; a thread stays where it was started).

### CP10.3: Live output of running commands (M)

What the user saw: a request to run a PowerShell script counting to 60 with a one-second sleep
showed only the tool call's JSON, then after a minute the whole output at once. They want a live
view of the terminal while a long script runs.

What exists: the `terminal` tool streams (`crates/tools/src/shell.rs`: each chunk masked and sent as
`AgentEvent::ToolProgress`, at most every 500 ms), the core passes it on as
`CoreEvent::ToolProgress`, and the card takes it only for a command card
(`ToolCard::progress` in `thread/tools.rs` fills `Detail::Command`). Likely causes, to confirm by
reproducing first: the call went through another tool (`run_script`, `crates/tools/src/script.rs`,
which has no live output, or a background process) whose card shows its arguments; and child
processes that buffer when their output is a pipe (Python without `-u`, some PowerShell hosts).

Steps:

1. Reproduce with the mock model (`scripts/perf/mock_llm.py`) asking for each tool that runs
   things (`terminal`, `run_script`, a background process), and write down which show output live.
2. Every tool that runs a process streams the same way (`run_script` gets the shell's chunk relay);
   children get `PYTHONUNBUFFERED=1` and the PowerShell host's output flushed per line.
3. A running command's card opens on its live output by default: the last lines (about 12, then it
   scrolls inside), ANSI colours (`thread/ansi.rs`), following the end unless the user scrolled up;
   it closes to the usual card when the call ends, unless the user opened it.
4. A live check: `scripts/perf/` gets a check that runs a counting command against the mock model
   and asserts the card's output grows before the call ends (listed in `scripts/perf/README.md`).

Review focus: secrets still masked in the relay; the throttle holds with fast output; the timeline
does not re-measure every row on each progress event.

### CP10.4: The message navigator over the whole thread; compaction shown in the timeline (M)

What the user saw: in a long session (it had a compaction) the navigator's lines at the left
disappeared; scrolling up brought them back a few at a time, all of them at the top. Also: is a
compaction visible, and the icon beside "Compacting context" should change.

Root cause: the navigator (`thread/navigator.rs`) draws one mark per user message among the rows
loaded so far, and history loads in pages, newest first (`thread/model.rs`, `PAGE`,
`load_older`). A compaction makes it worse: the `compacted` status sets `live.rewritten`, the thread
reloads its newest page, and the older rows (and their marks) are gone until scrolled back. The
compaction itself is shown, as a notice row from `CoreEvent::Status` (`crates/core/src/stream.rs`:
"🗜️ Compacting context — …", then "✓ Context compaction complete"), but only live: it is not in the
history, so it disappears with that reload or a reopen.

Steps:

1. A core call returns the thread's user messages as a light index (position and first words), read
   blocking off the UI thread; the navigator draws from it, so every mark shows from the start.
2. A jump to a message that is not loaded loads older pages until it is, then scrolls to it
   (`ThreadModel::scroll_to_row` grows into a jump by message). CP10.7 uses this.
3. A compaction leaves a lasting divider in the timeline ("Context compacted: 231k to 40k tokens",
   with the time), derived from what the store already holds (the summary message compression
   writes), not a new table. The live notice uses a Lucide icon of ours (e.g. `fold-vertical` or
   `minimize-2`, decided with the visual check) instead of the emoji, which goes from the status
   text (the ACP agent's text keeps a plain word).

Tests: navigator tests over an index longer than the loaded rows; a model test that jumps to an
unloaded message; a core test that a compacted thread's history shows the divider; stories and
snapshots for the divider and the new notice, both themes. Docs: the user guide's thread page.

### CP10.5: Approval explanations in Auto mode: short and templated (S)

What the user saw: in Auto mode, the explanation in an approval request is too long and sometimes
hard to understand. There is no example at hand (Q8): the implementer makes its own with the mock
model (`scripts/perf/mock_llm.py`), a few commands of each flagged kind in Auto mode, and puts the
before and after texts in the progress note.

What exists: the approval drawer (`thread/composer/panel.rs`) shows `approval.reason`, from
`CommandApproval`'s description (`crates/core/src/questions.rs`), built in the tools' approval
policy (`crates/tools/src/approval.rs`: the flagged pattern's description, and in Auto the smart
reviewer, whose prompt asks for one word, so it adds no text of its own). The implementer first
finds exactly what goes into the shown text in Auto mode (flagged kinds joined, taint notes, the
model's own words) and collects real examples, then:

1. A template for what the user reads: one line saying what the command does ("Deletes the
   `build` folder"), one line why it was stopped ("Flagged: recursive delete"), at most about 160
   characters, the full detail behind a "Details" toggle.
2. Where the model writes part of it (a tool argument), its schema in `prompts/tools/` gets the
   template and a length limit. A schema change reaches only new sessions (rule 6).

Tests: approval tests on the built text (length, template, nothing lost behind "Details"); the
drawer's story with a long reason. Docs: the user guide's modes and permissions page.

### CP10.6: Check for updates (M)

The user's ask: no automatic checks; a "Check for updates" button that downloads the latest
installer from GitHub and asks before installing it.

Steps:

1. A typed core call asks GitHub's API for the latest release of `alexandroslessis/athena`
   (`releases/latest`, `reqwest`, already in the lock file), compares its tag with the running
   version, and returns the release notes and the installer asset (`Athena_<version>_x64-setup.exe`,
   the name `scripts/release.ps1` publishes) with its SHA-256 file.
2. Settings (General or an About section) has "Check for updates": "Athena is up to date", or "0.5.6
   is available" with its notes and "Download"; the download shows progress, goes into the data
   folder (`updates/`), and is checked against the release's SHA-256 file (a mismatch deletes it).
3. "Install and restart" asks once more, then starts the installer and closes Athena. The installer
   (`installer/athena.nsi`) must cope with a running Athena: it waits for it to exit (or closes it)
   before replacing the files; that is part of this checkpoint and tested with a scratch install
   into `target/claude`.
4. Nothing runs on its own: no check at start, no timer.

Review focus: HTTPS only and only from that repository's release; the hash check (it proves the file
is the published one, not who built it: the installers are not signed, which the user accepts,
decision Q7; the repository is public, so the API call needs no sign-in); a failed
download leaves nothing behind; the user's data folder is never touched by the update. Tests:
core tests against a wiremock GitHub (newer, same, older, missing asset, bad hash). Docs: the
user guide (updating), `docs/RELEASING.md` (the asset names the button relies on), CHANGELOG.

### CP10.7: Ctrl+F, find in the thread (M)

The user's ask: Ctrl+F in a thread searches it as one continuous text, reasoning and tool calls
left out.

Steps:

1. A find bar over the timeline (Ctrl+F; Enter and Shift+Enter, F3 and Shift+F3 for next and
   previous, Esc closes), with "3 of 17" and case sensitivity as a toggle, in the look of the
   panel's finder; the key goes into `crates/native/src/keymap.rs` (the shortcuts page is checked
   against it).
2. The search runs in the core over the whole transcript (user and assistant text; not reasoning,
   tool calls or tool output), off the UI thread, so unloaded pages are found too; a result jumps
   with CP10.4's jump.
3. The matches are highlighted in the message text. GPUI Kit's markdown may not take a highlight
   range: the implementer checks first; if it does not, the fallback (the matched message
   flashes and the match line is shown in the find bar) is written down and the review decides.

Tests: core search tests (case, across messages, excluded kinds); find bar layout assertions and a
story; a keyboard test; `scripts/native/check.ps1`. Docs: the user guide's shortcuts and thread
pages.

### CP10.8: Thread details, faster; the editor logos (M)

What the user saw: opening an existing thread, the context meter shows at once and the "Open in"
row and the git rows 1 to 2 seconds later. In "Open in", PyCharm has no logo (t3code shows it).

Root causes found: the header's data (`header_info` in `crates/native/src/model/backend.rs`) is
one read of the store record and `git_state`, which runs `git::repo_status` and, with changes,
`git_review::review_list` (several git processes, slow on Windows); the card waits for all of it.
The logos: `logo()` in `thread/details.rs` knows Zed, VS Code, VS Code Insiders and File
Explorer; every other editor `crates/core/src/editors.rs` finds (PyCharm, the other JetBrains IDEs,
Cursor...) falls back to a code glyph.

Steps:

1. Two stages: the folder, model and editor rows come from the record at once; git follows. The
   last git state of each folder is kept for the app's run and shown, marked as refreshing, until
   the new one arrives; the editor detection runs once per app run, not per thread.
2. Logos for every editor `editors.rs` finds (decision Q3): the installed program's own icon,
   read from its `.exe` through the Windows shell (a typed `athena_core` call, blocking work off
   the async workers), cached as a small PNG in the data folder and keyed by the program's path and
   modified time, drawn in its own colours (`img`, not the one-colour icon mask). Nothing is
   bundled; an editor whose icon cannot be read keeps the code glyph. The bundled Zed, VS Code and
   File Explorer logos stay as the fallback for those.

Tests: a model test that the card's first frame has the folder and editor rows with git pending;
editor logo tests for each known editor; stories, both themes. A timing check against the user's
1 to 2 seconds is reported in the progress note (not a perf investigation).

### CP10.9: Sidebar and title bar polish (S-M)

1. **Settings and Usage** move from the sidebar's bottom bar (`sidebar/render.rs`) to the top
   right, beside the thread details button (`thread/header.rs`), after a thin divider; the sidebar
   bar keeps what else it has. Ctrl+, unchanged.
2. **Ages** (`relative_time` in `sidebar/data.rs`): after 30 days months, after 12 months years.
   "m" already means minutes, so months are `2mo` and years `1y` (decision Q1).
3. **The row highlight**: the selected and hovered row's left side is rounded and its right side
   square, as if cut off. Find what clips it (the row's fill against the list's right padding or the
   scrollbar's gutter, or a child drawn over it) and round both sides as t3code does.
4. **The app icon** (decision Q2: the app icon only; the welcome page's one-colour mark,
   `brand_mark` in `design/icons.rs`, stays as it is): the alpha glyph on a gradient background in
   Zed's app icon colours (read from Zed's icon and written down as hex values in the script; the
   colours only, none of Zed's artwork), the glyph a little smaller and optically centred.
   `scripts/make-app-icon.py` makes it from the SVGs in `assets/athena/`; the result is
   `crates/native/assets/athena/athena.ico` (the window, the taskbar, the Start menu and the
   installer use it). The progress note shows the new icon at 16, 32 and 256 px for the user.

Tests: `relative_time` cases at 29, 30, 31 days, 11 and 12 months; layout assertions for the moved
buttons and the row's corners; snapshots, both themes. Docs: the user guide's sidebar and settings
pages and the `athena` skill where it names the buttons.

### CP10.10: `@` mentions over every file of every project folder (S)

What the user asked: `@` should not skip what `.gitignore` ignores, and should look across all the
project's folders.

What exists: `crates/core/src/paths.rs` (`complete`) searches only the session's own folder
(`complete_path` in `crates/native/src/model/backend.rs`), lists files through `git ls-files`
where it can, skips dot-folders and a fixed list of folders (`EXCLUDED`: `.git`, `node_modules`,
`target`, `__pycache__`, `.venv` and others), and stops at 20,000 files.

Steps:

1. The search covers each of the thread's project's folders; with more than one, a result shows its
   folder and its text is the reference the runtime expands (checked with the runtime's `@`
   expansion in `crates/tools/src/references.rs`).
2. Ignored files are found too, ranked after tracked ones. Folders that can hold hundreds of
   thousands of files (`node_modules`, `target`, `.venv`) are entered only when the typed path goes
   into them (decision Q5); `.git` never.
3. The listing stays cached and bounded; a project of several large folders still answers within
   the composer's debounce (reported, not tuned).

Tests: path completion tests with an ignored file, a second folder, a typed path into an excluded
folder. Docs: the user guide's composer page.

### CP10.11: File tree, hidden files and the right-click menu (M)

1. **Hidden files**, as Zed's project panel: by default the tree leaves out dot-files and
   dot-folders (decision Q4: dot-files only; e.g. `.ruff_cache` goes, `__pycache__` stays and is
   dimmed as git-ignored entries are today), and a toolbar toggle "Show hidden files" brings them
   back; the choice is kept in `native-ui.json`. The listing (`panel/fs.rs`, `list_dir`) reads every
   entry as now; the tree (`panel/tree.rs`, `panel/files.rs`) filters.
2. **A right-click menu** on the tree, through the app's menu layer (`crates/native/src/menu.rs`),
   with as many of Zed's project panel items as fit what Athena has: New File, New Folder; Reveal in
   File Explorer; Open in Terminal (the panel's terminal at that folder); Open in editor; Copy Path,
   Copy Relative Path; Cut, Copy, Paste, Duplicate; Rename; Delete (to the Recycle Bin, after a
   question); Mention in the message (`@` reference); Collapse All. Not offered: Zed's items that
   need what Athena lacks (Find in Folder until there is project search, Compare, git staging).
3. The writes (new, rename, paste, duplicate, delete) are new typed `athena_core` calls through the
   same path policy as the file viewer (inside the project's folders, no links followed out), and
   the tree refreshes after each.

Tests: core tests for each write and its refusals (outside the folder, a name taken, a link);
tree filter tests; menu tests for which items show on a file, a folder, an ignored entry; stories
and snapshots. Docs: the user guide's files page; FEATURES.md.

### CP10.12: Skills from other folders (S)

What exists: `SkillsConfig::external_dirs` (`crates/tools/src/skills.rs`), read-only skill folders
the catalog already reads, with no way to set them in the app. Project skills (a repository's
`.agents/skills`, `.athena/skills`, `.claude/skills`) are found already; folders in the home
folder are not.

Steps:

1. Settings ▸ Skills gets a "Skill folders" list: add a folder (picker), remove one, each with its
   skill count. The well-known folders (`~/.agents/skills`, `~/.claude/skills` and the like) are
   on by default when they exist (decision Q6): listed with the user's own additions, each can be
   switched off. The list of well-known folders is one constant, named in the user guide.
2. Skills from these folders show in the Skills page marked with their folder, are read-only (as
   now), and lose to a skill of the same name in the user's own folder (the catalog's order).
3. The skill index is in the system prompt: a change applies from the next session (rule 6), and
   the page says so.

Tests: core and skills tests (a folder added, a name clash, a folder that disappears); the page's
story. Docs: the user guide's skills page and the `athena` skill.

### Decisions for Phase 10 (user, 2026-12-15)

- **Q1** (CP10.9) Ages past 30 days are `2mo`, past 12 months `1y`.
- **Q2** (CP10.9) The gradient is for the app icon only, in Zed's app icon colours.
- **Q3** (CP10.8) Editor logos are read from each installed editor's program.
- **Q4** (CP10.11) The file tree hides dot-files and dot-folders only.
- **Q5** (CP10.10) `@` enters `node_modules`, `target` and `.venv` only when the typed path does.
- **Q6** (CP10.12) Well-known skill folders in the home folder are on by default.
- **Q7** (CP10.6) The repository is public; unsigned installers are acceptable for the update
  button.
- **Q8** (CP10.5) No example of a too-long approval explanation; the implementer makes its own.

---

## Phase 11: The second backlog (after v0.5.5) — draft

The user's list of 2026-12-16, investigated (read-only) against the code at `2edda2b`, Zed at
`dae18d9` and t3code at `b387e3a1` (the local clones beside this repository). Worktree `athena-n11`,
branch `native/p11-backlog`, progress note `phase-11.md` in `docs/native-ui/progress/` (made by the
first checkpoint). As in Phase 10, no checkpoint changes the `sessions.db` schema (rule 4): new data
goes to side files in the data folder, and additive store methods are fine; a checkpoint that finds
it needs a schema change stops and asks.

**Status: draft, revised 2026-12-16.** The user answered Q1, Q2, Q5 and Q8 (decisions at the end)
and asked for CP11.4 to replicate Zed's Python environments as closely as possible. Q3, Q4, Q6 and
Q7 were answered on 2026-12-17 (decisions at the end).

**Two release windows**, run as Phase 10's were (a window's last checkpoint is treated as a phase's
last: the visual check of every screen it changed, both themes, the docs, the user checklist, the
`CHANGELOG.md` entry; then merge and release on the user's yes):

| Window | Release | Checkpoints | Theme |
|---|---|---|---|
| 1 | v0.5.6 (done 2026-12-16: built and reviewed; the release waits for the user's yes) | CP11.1 to CP11.5 | The interface: small fixes, icons, branch and Python env selectors, session tabs |
| 2 | v0.5.7 | CP11.6 to CP11.10 | The agent: edit and resend, live subagents, their models, background tasks, agents from other folders |

**Order.** Number order, one at a time. Dependencies within it: CP11.1 removes the branch line under
the composer before CP11.3 moves the branch into the details card; CP11.4 reuses CP11.3's selector
row; CP11.8, CP11.9 and CP11.10 build on CP11.7's subagent card and its `delegate_task` changes;
CP11.10 uses CP11.8's per-task model. CP11.6 (edit and resend) stands alone and opens window 2
because it is the riskiest change to the turn path.

| CP | Window | What | Size | Implement / review |
|---|---|---|---|---|
| 11.1 | 1 | Small fixes: model picker, no branch line, no "This thread" diff, compact staging text, default mode in Settings (done, reviewed) | S-M | Sonnet / Opus |
| 11.2 | 1 | Icons: the taskbar's gradient; t3code's editor logos (done, reviewed) | S-M | Sonnet / Opus |
| 11.3 | 1 | The branch selector in the thread details (done, reviewed) | M | Sonnet / Opus |
| 11.4 | 1 | The Python environment selector (uv and conda), replicating Zed's (done, reviewed) | L | Opus / Opus |
| 11.5 | 1 | Session tabs at the top (Zed's tab bar; off by default) (done, reviewed) | M | Opus / Opus |
| 11.6 | 2 | Edit a sent message and resend from there (Zed's way) | L | Opus / Opus |
| 11.7 | 2 | Subagents live in the thread; their questions and approvals reach the user | L | Opus / Opus |
| 11.8 | 2 | A subagent's model and effort, from any provider | S-M | Sonnet / Opus |
| 11.9 | 2 | Background tasks: background subagents and processes, live, and their results back to the agent | M-L | Opus / Opus |
| 11.10 | 2 | Agents from other folders (`build`, `plan`...), off by default | M | Sonnet / Opus |

### CP11.1: Small fixes (S-M)

1. **The model picker.** Today picking a model closes the popup and picking an effort keeps it open
   (`pick_model` and `pick_effort` in `crates/native/src/thread/composer/view.rs`; the comment cites
   t3code's effort list beside the models). Reversed, as the user asked: a model keeps the popup open
   (so the effort can be chosen next), an effort closes it. Keyboard: Enter on a model behaves the
   same as a click.
2. **No branch under the composer.** The branch line (`branch_line` in `composer/view.rs`, its
   reading and `HEAD` watch in `branch.rs` of `thread/composer/`) goes. The watch is
   kept only if CP11.3's selector needs it to refresh (the implementer moves it to the thread model
   then, else deletes it); the layout tests and stories that show the line change with it.
3. **No "This thread" in the diff panel.** `Scope::Thread` (`crates/native/src/panel/data.rs`) goes
   with everything that serves only it: its branch in `crates/native/src/panel/backend.rs` (the
   `Runtime::changes` call and its revert), its empty text in `crates/native/src/panel/diff.rs`, its
   tests, its stories and snapshots. In the runtime, `Runtime::changes` and `Runtime::revert_file`
   (`changes.rs` of the runtime) go too if nothing else calls them (only the panel does at
   `2edda2b`; the implementer checks the ACP agent and the curator again). A thread's saved
   `native-ui.json` scope of "thread" falls back to Working tree. The user guide's diff page.
4. **The staging text, compact.** A staged row (`staged_row` in
   `crates/native/src/settings/athena/pages.rs`) says "Held because this turn read C:\...\a\b.md,
   C:\...\c.md · thread "…" · 2h ago" and repeats the full paths in "Read in that turn". New form:
   one line, "Read a web page · thread "…" · 2h", sources by file name or host only (the full path
   or URL in the tooltip), at most three then "and 4 more"; the "Read in that turn" note goes; the
   empty page's and "What applying does" texts shortened to one sentence each. The reason text comes
   from `Taint::reason` (`crates/tools/src/taint.rs`), which approvals also use: a separate short
   form for staging, the approval text unchanged.
5. **The default mode in Settings.** `approvals.mode` exists (`crates/native/src/settings/schema.rs`:
   manual, smart, off) but no Settings page shows it, and it covers three of the composer's five
   modes (`Mode` in `crates/native/src/thread/composer/data.rs`). Settings ▸ General gets "Default
   mode for new threads" with all five, in the composer's order and words. *Changed by the user's
   decision "Mode words" below:* the key takes exactly the composer's mode ids, `manual`,
   `accept_edits`, `plan`, `auto`, `yolo` (`crates/tools/src/approval.rs` maps them); a file from
   before is converted once (`config_version` 2: `manual` to `accept_edits`, `smart` to `auto`,
   `off` to `yolo`), and `smart` and `off` are still read as Auto and YOLO but never written. A
   thread's own mode still wins; the setting applies to threads started afterwards.
   `docs/user/modes-and-approvals.md`.

Tests: the picker's close behaviour (click and keyboard); a composer layout assertion with no branch
line; the diff panel's scope list; the staged row's text (long paths, many sources); the schema and
the approval policy for the two new values. Snapshots of each, both themes.

### CP11.2: Icons (S-M)

1. **The taskbar icon has no gradient.** CP10.9 made the gradient (`scripts/make-app-icon.py`,
   seven sizes, 16 to 256) into `crates/native/assets/athena/athena.ico`, embedded as resource 1 by
   `crates/native/build.rs`. Find which of these is the cause before changing anything, and write it
   in the progress note: (a) the frame the taskbar uses (24 or 32 px at 100%, 40 or 48 at 150 to
   200%) does not have the gradient or it is too faint to see at that size (extract every frame of
   the `.ico` and look); (b) GPUI loads the big and small class icons at sizes that pick another
   frame; (c) the user's taskbar shows a pinned shortcut or the Windows icon cache from before
   0.5.5 (then the fix is a note in the user guide and the installer's shortcut refresh, not the
   icon). If (a), the small frames get a stronger gradient (the same two colours, less distance) or
   a flat fill of the mid colour.
2. **The editor logos, as t3code does it.** t3code bundles its own logos as SVG components (its
   web app's `components/Icons.tsx`: Zed, VS Code, VS Code Insiders, VSCodium, Cursor, Trae, Kiro,
   Antigravity, File Explorer; `components/JetBrainsIcons.tsx`: PyCharm, IntelliJ IDEA, WebStorm,
   Rider, CLion, GoLand, RustRover, PhpStorm, RubyMine, DataGrip, DataSpell, Aqua), the same picture
   in the button and in the menu. Athena reads each program's own `.exe` icon (CP10.8,
   `editor_icons.rs` of `athena_core`) and falls back to bundled logos, and the details button and its
   menu do not draw the same thing for Zed (`logo` and `editor_icon` in
   `crates/native/src/thread/details.rs`). Replicated: t3code's SVGs copied into
   `crates/native/assets/` (one file per editor, MIT, recorded in `vendor/SOURCES.md` and
   `THIRD_PARTY_NOTICES.md`), drawn in their own colours, one function choosing the logo for both
   the button and the menu. The `.exe` icon reading goes (the module, its cache folder in the data
   folder is deleted on start once, the tests), which reverses CP10.8's decision Q3 (Phase 11's
   decision Q8). An editor t3code has no logo for keeps the code glyph.

Tests: an icon test over each frame of the `.ico` (the gradient's two ends differ by at least a set
amount at every size); a details test that the button and the menu row of each editor use the same
logo; stories of the menu with every editor, both themes.

### CP11.3: The branch selector in the thread details (M)

The branch row of the details card (today text only, no chevron: the header of `details.rs`) becomes
a split row like "Open in": the branch name with ahead and behind, the double hover and a chevron.
The menu follows Zed's branch picker (Zed: git_ui's branch_picker.rs):

1. A filter field on top; the local branches, then the remote ones (Zed's All / Local / Remote
   filter as a toggle), most recently committed first, each with its last commit's subject and age;
   the current branch marked.
2. Enter or a click checks the branch out (`git switch`; a remote branch makes a local tracking
   branch, as Zed does). With uncommitted changes git decides, as in Zed: a checkout git refuses
   shows git's message in the row and changes nothing (no stash, no force).
3. A filter text that names no branch offers "Create branch <name>" from the current `HEAD`, and,
   as Zed's button beside it, "from <default branch>". Delete (Zed's Ctrl+Shift+Backspace on a row)
   is offered for local branches other than the current one, with Zed's force-delete only after a
   second confirm.
4. The calls are new typed `athena_core` calls in `crates/core/src/git.rs` (list with dates,
   switch, create, delete), blocking work off the async workers (rule 5), every git call with
   `GIT_TIMEOUT`. A turn running in the thread disables the switch (the agent's files would change
   under it); the row says why.
5. After a switch, the card, the diff panel and the file tree refresh (the thread model's header
   read; the `HEAD` watch kept from CP11.1 if it moved there).

Tests: core tests on a scratch repository (list order, switch, refused switch with a conflicting
change, create, create from default, delete, remote tracking); menu tests (filter, create entry,
disabled during a turn); stories, both themes. The user guide's thread details page.

### CP11.4: The Python environment selector, as Zed has it (L)

The user's direction: replicate Zed's implementation as closely as possible, written into this app,
not loaded from Zed (rule 1). Zed's pieces, read at `dae18d9`, and what each becomes here:

| Zed | What it does | Here |
|---|---|---|
| languages' python.rs, `PythonToolchainProvider::list` | Runs Microsoft's python-environment-tools ("pet") locators over the worktree root and every folder between it and the subproject, then sorts and names what they report | A new `athena_core` module with the same steps, the same sort and the same names |
| pet's locators (pet, pet-conda, pet-virtualenv, pet-fs, pet-core), git dependencies pinned at `ecd5ad65` | Find and identify environments | The uv, venv and conda locators **copied** from pet at that revision (MIT), trimmed to Windows and to those kinds, recorded in `vendor/SOURCES.md` and `THIRD_PARTY_NOTICES.md` with their licence headers. pet is not on crates.io and is not a dependency |
| `activation_script` | The commands a terminal runs to activate the toolchain | The same commands, run in the agent's shell and in the app's terminals |
| toolchain_selector's `ToolchainSelector` and `AddToolchainState` | The picker, and adding an environment by path with a scope | The menu of the details card's Python row, with "Add Virtual Environment" |
| active_toolchain.rs | Shows the active toolchain and picks a default when there is none | The Python row's label and its default choice |
| workspace's persistence.rs (`set_toolchain`, the user toolchains) | Keeps the choice per workspace, worktree root and subproject path, and the added environments with their scope | A side file in the data folder (rule 4), keyed the same way |

The steps follow that table:

1. **Where.** A project whose primary folder holds Python (a `.py` file, `pyproject.toml`,
   `requirements*.txt` or `uv.lock` at its top level, or a tracked `.py` anywhere in it, from the
   listing CP10.10 caches) gets a "Python" row in the details card, under the branch: CP11.3's split
   row, showing the active environment's name as Zed's status bar does ("Python 3.12.4 (.venv; uv)").
   The **subproject** is Zed's: the nearest folder holding `pyproject.toml` (Zed's manifest name for
   Python) between the thread's folder and the project's primary folder, else the primary folder.
2. **Finding environments** (pet's locators, copied): uv and uv workspace environments (a venv
   whose `pyvenv.cfg` has a `uv` line; a workspace by its root `pyproject.toml`), plain venvs and
   virtualenvs (the same locator finds them; left in, as Zed shows them), and conda (pet-conda's
   search: `CONDA_PREFIX`, conda on the `PATH`, the usual install folders such as `~/miniconda3`,
   `~/anaconda3` and `~/miniforge3`, `~/.conda/environments.txt`, the `envs_dirs` of `.condarc`;
   an environment is a folder with `conda-meta`). The workspace folders given to the locators are
   the subproject and its parents up to the project root, as Zed's `list` does. Other kinds Zed
   knows (Poetry, Pipenv, pyenv, pixi, the global installs) are out of scope (the user's "uv and
   conda"); the kind list keeps Zed's order so they can be added later.
3. **Order and names**, exactly as Zed's: sorted by (a) the name declared in the root's `.venv`
   file when it is a file, (b) how near the environment's project is to the subproject, (c) Zed's
   `ENV_PRIORITY_LIST` (uv workspace, uv, ..., venv, virtualenv, ..., conda), (d) a conda
   environment under `CONDA_PREFIX` first, (e) the executable's path; duplicates dropped. Named
   "Python <version> (<name>; <kind>)" with Zed's kind labels ("uv (Workspace)", "uv", "venv",
   "virtualenv", "Conda").
4. **The menu**, as Zed's picker: a filter field with Zed's placeholder ("Select a virtual
   environment for the project root…", or for the subproject's path); the environments the user
   added first, with their scope, then the found ones; each row the name and, muted beneath, the
   interpreter's path relative to the project; the active one selected; a trash button on added
   ones. At the bottom "Add Virtual Environment" (Zed's AddToolchain): pick an interpreter or a
   folder, it is resolved (pet's resolve, copied), then a name and Zed's three scopes (Global:
   "Available in all of your projects on this machine", Project, Subproject).
5. **The default choice**, as Zed's active_toolchain.rs **but only with the user's consent** (the
   user, after the checkpoint, 2026-12-16; it overrides Zed here): with nothing picked for the
   subproject, the first added environment of a Project or Subproject scope is active (the user
   added it for this project); a Global one is active only where it is picked. The first found
   one is only **suggested**: the row shows it as "Suggested: …", muted, not active, and nothing
   of it runs until the user picks it (picking that row is a pick). Only the user's picks are
   written to the side file, never a suggestion. Nothing found and nothing added: the row says
   "No virtual environment" and the menu offers only Add.
6. **Activation**, Zed's `activation_script`, for the shells this app runs (PowerShell, and `cmd`
   if the terminal panel offers it): for a uv or venv environment, `. <prefix>\Scripts\activate.ps1`
   (`activate.bat` for cmd); for conda, `<manager> activate <name>` with the manager from the
   environment (`conda`, `mamba`, or `micromamba` after its PowerShell hook, as Zed does), and no
   activation when the name cannot be quoted safely (Zed's rule: never fall back to `base`). The
   agent's persistent shell (`crates/tools/src/shell.rs`) runs it at session start and again when
   the choice changes (before the next command, so mid-turn nothing changes under a running
   command); the app's terminal panel (`crates/native/src/terminal/`) runs it in each new terminal,
   as Zed's terminals do. Once picked it applies wherever the agent runs Python (the user, after
   the checkpoint): background processes run the activation at their start, `run_script` scripts
   start with the variables it sets (its folders first on `PATH`, `VIRTUAL_ENV` or `CONDA_PREFIX`;
   nothing of the environment runs first) and its Python scripts run on the environment's
   interpreter (the user: "python scripts should use the env I picked"; with nothing picked,
   uv's system Python as before, never a repository's `.venv`), subagents inherit their parent's;
   the approvals and the `low` sandbox apply as before. The system prompt is not touched (rule 6); the next turn's environment
   note names the environment in one line.
7. **Known limits**, carried over from Zed and written into the user guide: activating a venv in
   PowerShell needs scripts allowed (the agent's shell already starts with its own execution policy:
   the implementer checks), and `conda activate` needs conda's PowerShell hook (`conda init
   powershell`); when activation fails, the row shows a warning with the shell's message.

Tests: the copied locators' own tests brought over where they cover Windows; core tests on scratch
folders (a uv project, a uv workspace member, a plain venv, a fake conda install with
`environments.txt` and `conda-meta`, a root `.venv` file naming an environment, `CONDA_PREFIX`) for
the list, its order and its names against Zed's rules; nothing activated without a pick in a
project with a `.venv`, a pick kept per subproject; added environments by scope; the activation
reaching background processes, `run_script` and subagents; a shell test that after activation `python` and `VIRTUAL_ENV` are the chosen ones; the
row's visibility rule; the menu's and the add flow's stories, both themes. The user guide's thread
details page.

### CP11.5: Session tabs at the top (M)

A tab bar over the thread, as Zed's pane tab bar (Zed: workspace's pane.rs, ui's tab.rs and
tab_bar.rs), off by default: Settings ▸ General ▸ "Show threads as tabs", kept in `native-ui.json`
(`crates/native/src/ui_state.rs`).

1. **A tab** is an open thread: its title, the status dot the sidebar shows (running, waiting for
   you, unread), a close button on hover or on the active tab; middle-click closes. Closing a tab
   closes nothing else: the thread stays in the sidebar.
2. **Zed's preview tab**: a click in the sidebar opens the thread in the preview tab (title in
   italics), replacing the previous preview; sending a message, double-clicking the tab or the
   sidebar row makes it a kept tab. With tabs off, the app behaves exactly as now.
3. Zed's bar: back and forward on the left, the tabs scrolling sideways when they do not fit, a `+`
   (new thread in the current project) on the right; drag to reorder; a right-click menu with Close,
   Close Others, Close to the Right, Close All, Pin (pinned tabs first, no close button).
4. Keys, as Zed's: Ctrl+Tab and Ctrl+Shift+Tab (the most recent order), Ctrl+W close, Ctrl+Shift+T
   reopen the last closed, Alt+1 to Alt+9; in `crates/native/src/keymap.rs` and the shortcuts page
   (checked against it). A key the app already uses is not taken over (the implementer lists any
   clash for the review).
5. The open tabs and their order are kept in `native-ui.json` and come back on start.

Tests: tab model tests (preview replace, keep on send, close order, reopen, pin); keyboard tests;
layout assertions (the bar's height and the thread's top with tabs on and off, the title bar
unchanged); stories with many tabs, both themes. The user guide's sidebar and settings pages.

### CP11.6: Edit a sent message and resend (L)

Zed's way (agent_ui's thread_view.rs `editing_message`, acp_thread's `rewind`): any user message of
the thread, the newest or an older one, can be clicked to edit in place (it becomes a small
composer with its text and attachments); Esc cancels; sending it **rewinds** the thread to before
that message, removing it and everything after, rejects the file edits made since, then sends the
edited text as a new turn.

1. **The rewind in the runtime and the store**: a new store method deletes a session's messages
   from a given message on (additive, no schema change; usage rows stay, they are what was spent);
   the runtime's session reloads its conversation from the store. Rule 6: this rewrites history on
   purpose and only by cutting the end off, so the cached prefix before the edited message stays
   valid; the system prompt is untouched.
2. **The files**: the edits the thread made after that message are undone from the checkpoints
   (`crates/tools/src/checkpoints.rs`) when checkpoints are on, as Zed's action log rejects them;
   when they are off, or a file changed outside the agent since, nothing is reverted and a question
   says so before sending ("3 files the agent changed after this message will stay as they are").
   Memory written, skills staged, commands run and background processes are not undone: the
   question names them when there are any.
3. **Refused while a turn runs** (the edit button is hidden until it ends or is stopped), and for a
   message before a compaction divider (CP10.4: what came before it is a summary now).
4. The timeline drops the removed rows at once; the navigator, find and the details card's numbers
   follow. A thread's branches (`crates/core/src/branch.rs`) keep their own copies.
5. The editor agent (ACP) offers the same through its `truncate` support when the client asks
   (Zed calls it); if that turns out larger than a day, it moves to GAPS.md instead.

Tests: store and runtime turn tests (rewind then a new turn: the provider sees the cut history; a
rewind past an edit restores the file; checkpoints off; refused during a turn and before a
compaction); thread model tests; the inline editor's story, both themes. The user guide's thread
page.

### CP11.7: Subagents live in the thread (L)

What exists: `delegate_task` (`crates/runtime/src/delegate.rs`) runs children in parallel and
returns only their summaries; their activity reaches the thread as `subagent.*` events
(`crates/runtime/src/subagents.rs`) and shows as progress lines under the delegate card
(`crates/native/src/thread/tools.rs`, `subagent` in `crates/native/src/thread/model.rs`). Children
cannot ask anything: `ChildBridge` drops their questions and denies every command needing approval,
and `clarify` is blocked for them.

1. **A subagent card** like a live tool call: one per task, under the delegate card, with the goal,
   the model, a running timer, the tool count and the status; open, it shows the subagent's own
   timeline live, its text streaming and its tool calls as the same tool cards the thread uses
   (CP10.3's live output included), indented. Stop (exists: interrupt) and a "Message" field to
   steer it (exists: steer) on the card. Closed by default when the subagent ends; the summary is the
   card's last row.
2. **Kept for later**: a child's events go to a side file per subagent in the data folder (rule 4),
   so a reopened thread shows each subagent's timeline as it was. Bounded (the tail and the tool
   calls, no full tool outputs past a size).
3. **Questions and approvals reach the user** in the parent thread: `ChildBridge` forwards
   `clarify` and `approve_command` to the parent session's bridge, labelled with the subagent ("Subagent
   2 · <goal>: wants to run …"); the composer's drawer (`crates/native/src/thread/composer/panel.rs`)
   shows them as it shows the parent's, queued when several ask at once. `clarify` leaves
   `BLOCKED_TOOLS`; `delegate_task` and `memory` stay blocked for children. In Yolo or Auto the
   approval follows the parent's mode, as the parent's own commands do.
4. `prompts/tools/delegate_task.json` stops saying children cannot ask; the schema change reaches
   new sessions only (rule 6).

Tests: runtime turn tests (a child's approval reaches the parent's bridge and its answer the child;
a clarify; two children asking at once); event-to-card model tests; a reload test from the side
file; stories (running, waiting for the user, done, failed), both themes. A live check script with
the mock model (listed in `scripts/perf/README.md`).

### CP11.8: A subagent's model and effort, from any provider (S-M)

The user's question: can the model be set by asking the orchestrator, or does it need a control?
**Asking is enough**, once `delegate_task` takes it, and that is what this checkpoint does; the one
control added is a default in Settings, not in the composer (Q3).

1. Each task of `delegate_task` takes optional `model` (`provider/model`, any configured endpoint,
   `crates/core/src/endpoints.rs`) and `effort`. Unknown or unconfigured ones are refused with the
   list of what is configured, so the model can correct itself. A child with neither inherits the
   parent's, as now.
2. The parent's prompt learns what it may pick from: the tool's description lists the configured
   models by name (built once per session, rule 6), so "use the cheap model for the search" works.
3. Settings ▸ Agents (or General) gets "Subagent model": "Same as the thread" (default) or one
   model and effort; the tool's argument wins over it.
4. The subagent card (CP11.7) shows the model and effort; usage is counted per model as today.

Tests: runtime tests (a child on another endpoint, an effort reaching the request, a refused
model); the setting; the card's label. The user guide's providers and models page.

### CP11.9: Background tasks (M-L)

Two kinds, both shown like live tool calls (Q7):

1. **Background processes** (`terminal(background=true)`, `crates/tools/src/process.rs`): the call's
   card stays live after the call returns, with the process's rolling output (CP10.3's view), its
   state and Stop; it ends with the exit code.
2. **Background subagents**: `delegate_task` gets `background: true`; the call returns at once with
   the subagents' ids and the turn goes on; each child runs with CP11.7's card, which lives in a
   "Background" strip.
3. **The strip** above the composer: "2 running in background", opening a list of the thread's
   processes and background subagents (`crates/core/src/delegation.rs` already lists both), each
   with Stop and a jump to its card.
4. **Results back to the agent.** Today a finished background process only becomes a
   `CoreEvent::ProcessFinished` that nothing in the app reads; the agent is never told. A finished
   background job (a process started with `notify_on_complete`, or a background subagent) is queued
   for its session and delivered as a note at the start of the next turn (appended to that turn's
   user message, so no past message changes, rule 6). An idle thread is woken with a turn carrying
   only the note (Q5; Settings switch "Wake the agent when background work finishes", on by
   default). A thread that is closed keeps the queue in a side file.
5. `prompts/tools/delegate_task.json`, `terminal.json` and `process_manage.json` describe the
   background behaviour (new sessions only).

Tests: runtime turn tests (a background child finishes during the turn, after it, while the thread
is idle; the note's form); process card tests; the strip's model and story, both themes; a live
check with the mock model.

### CP11.10: Agents from other folders (M)

Like CP10.12's skill folders, for agent definitions (Markdown with a front matter: `name`,
`description`, a prompt body, optional `model`, `tools`; Claude Code's and OpenCode's formats).
Nothing is bundled (the user: no built-in agents).

1. Settings ▸ Agents: "Use agents from other folders", **off by default**. On, it lists the
   well-known folders that exist (Q4: `~/.claude/agents`, `~/.config/opencode/agent`,
   `~/.agents/agents`, and in the project its .claude/agents, .opencode/agent and .agents/agents folders),
   each with its count and a switch, plus folders the user adds; read-only, as skill folders are
   (the folder list beside `WELL_KNOWN_FOLDERS` in `crates/tools/src/skill_folders.rs`).
2. **As the thread's agent**: the composer gets an agent picker beside the mode on a new thread
   ("Default", then each agent). The agent's body goes into the system prompt, its `model` (if
   configured here) becomes the thread's model, its `tools` filter the toolset by the names Athena
   knows (Claude Code's `Read`, `Edit`, `Bash`... mapped; unknown names listed on the page). Fixed
   once the first message is sent (rule 6); the details card shows it.
3. **As a subagent type**: `delegate_task` tasks take `agent: <name>`; the child gets that agent's
   prompt, tools and model (CP11.8's override wins). The tool's description lists the agents by
   name and description (new sessions only).
4. An agent's `mode` (OpenCode: primary, subagent, all) decides where it is offered; other front
   matter (permissions, temperature) is ignored and the page says so.

Tests: parsing both formats; the folder list (off, on, a folder switched off, a name clash: the
project's wins); a runtime test of a thread with an agent (its prompt, its tool filter) and of a
child with one; the picker's and the page's stories, both themes. The user guide's skills page
gets an agents section, and the `athena` skill names the folders.

### Decisions for Phase 11 (user, 2026-12-16)

- **Q1** (CP11.6) Edit and resend cuts the thread at the edited message, as Zed does (later
  messages deleted, file edits since reverted from checkpoints); no branch is made.
- **Q2** (CP11.7) A subagent's questions and approvals are answered by the user in the parent
  thread's drawer, not by the orchestrator model.
- **Q5** (CP11.9) A thread whose background work finishes while it is idle starts a turn on its own
  to report it (a setting, on by default).
- **Q8** (CP11.2) The `.exe` icon reading of CP10.8 is dropped for t3code's bundled logos.
- **Mode words** (CP11.1, later the same day): "the config and composer terminology should be the
  same". `approvals.mode` holds the composer's mode ids (`manual`, `accept_edits`, `plan`, `auto`,
  `yolo`), replacing step 5's `accept-edits` and the old words; older files are converted once.
- **Python environments** (CP11.4): replicate Zed's implementation as closely as possible, written
  into this app (pet's locators copied, not depended on), not loaded from Zed.
- 2026-12-17 (all the assumed answers accepted): **Q3** (CP11.8) yes, a tool argument for the
  orchestrator plus a Settings default, no composer control. **Q4** (CP11.10) yes, the listed
  folders, and agents usable both as a thread's agent and as a subagent type. **Q6** (CP11.5) as
  built (Zed's preview tab). **Q7** (CP11.9) yes, background subagents and background processes.
- 2026-12-17: a subagent working in another folder gets only a Python environment picked for that
  folder (window 2).
- 2026-12-17: switching branches is also to be blocked while another thread on the same folder is
  running (to be done in window 2, not yet).
- 2026-12-17: the file tree's menu gets Zed's "Open in default app" (`Ctrl+Shift+Enter`), for
  0.5.7, outside the checkpoints; programs and scripts run as in Zed, with no question
  (progress/phase-11.md, "Open in default app").

### Open questions for Phase 11 (for the user)

None: all answered (decisions above).

---

## Decisions (user)

- 2026-11-17: GPUI stays the framework; Zed themes keep working. Structure and look follow t3code.
  Depend on Zed as little as possible (GPUI only, through GPUI Kit). Visual checks favour text over
  screenshots. The finished app ships as v0.5.
- 2026-12-09: the Phase 9 decisions above (Athena, clean break, one app, the ACP agent kept, a
  standalone NSIS installer).
- 2026-12-15: Phase 10 ships in four release windows, all 0.5.x (v0.5.4 to v0.5.7), three
  checkpoints each, rather than one v0.6.0 at the end; Q1 to Q8 answered (Phase 10's decisions).
- 2026-12-15 (later): windows 1 and 2 ship together as v0.5.4 (CP10.1 to CP10.6); v0.5.5 is not
  released on its own. The later windows keep their order; their release numbers move up by one
  when they ship.
- 2026-12-16: windows 3 and 4 ship together as v0.5.5 (CP10.8 to CP10.12; CP10.7 already went out
  in v0.5.4); there is no separate v0.5.6.
- 2026-12-16 (later): Phase 11 drafted in two release windows, v0.5.6 (CP11.1 to CP11.5) and
  v0.5.7 (CP11.6 to CP11.10); its Q1, Q2, Q5 and Q8 answered, and CP11.4 to replicate Zed's Python
  environments (Phase 11's decisions).
