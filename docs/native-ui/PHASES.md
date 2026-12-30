# Athena's native interface, phase by phase

What each phase of [README.md](README.md) built, up to Phase 11.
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
| 11 | The second backlog (after v0.5.5) | done 2026-12-24 (CP11.1 to CP11.26 built and reviewed; v0.5.12 released 2026-12-24): window 1 done 2026-12-16 (CP11.1 to CP11.5, released as v0.5.6 on 2026-12-17); window 2 done 2026-12-22 (CP11.6 to CP11.10, released as v0.5.8 on 2026-12-22); window 3 done 2026-12-23 (CP11.11 to CP11.16, released as v0.5.9 on 2026-12-23); window 4 done 2026-12-23 (CP11.17 to CP11.20, released as v0.5.10 on 2026-12-23); window 5 done 2026-12-24 (CP11.21 to CP11.23, released as v0.5.11 on 2026-12-24); window 6 done 2026-12-24 (CP11.24 to CP11.26, released as v0.5.12 on 2026-12-24); replanned 2026-12-22 with the user's new list; every question decided |
| 12 | Subagents in the right panel, and a polished interface (after v0.5.12) | ✅ done 2026-12-30 (CP12.1 to CP12.14 built and reviewed); planned 2026-12-24; five windows, released as v0.5.13 to v0.5.15, then windows 4 and 5 together as v0.5.17 (v0.5.16, released on 2026-12-26, is six fixes the user asked for): window 1 done 2026-12-25 (CP12.6, CP12.1 and CP12.2 built and reviewed; released as v0.5.13 on 2026-12-25); window 2 done 2026-12-25 (CP12.3, CP12.4 and CP12.5 built and reviewed; released as v0.5.14 on 2026-12-25); window 3 done 2026-12-26 (CP12.7, CP12.8 and CP12.9 built and reviewed; released as v0.5.15 on 2026-12-26); window 4 done 2026-12-29 (CP12.10 and CP12.11 built and reviewed; not released on its own); window 5 done 2026-12-30 (CP12.12, CP12.13 and CP12.14 built and reviewed; windows 4 and 5 released as v0.5.17 on 2026-12-30) |
| 13 | Visuals, context and control (v0.6.0) | planned 2026-12-30; 15 checkpoints in four windows, one release at the end; starts when Phase 12 is merged |
| 14 | HTML in the conversation (after v0.6.0) | planned 2026-12-30, moved out of Phase 13 the same day; one checkpoint; starts when v0.6.0 is out |

The finished app ships as **v0.5**.

## How the work is run

One orchestrator session per phase hands each checkpoint to a fresh implementer subagent, then to
a fresh reviewer subagent, in a worktree of its own (branch `native/p<N>-<slug>`). The implementer
builds up to the checkpoint and stops without committing; the reviewer reviews, fixes and commits
as `native p<N> cp<x>: ...`; the next checkpoint starts after that commit. The `checkpoint` skill
runs this.

- **Models and effort:** the 5.6 models (Opus 5.6, Sonnet 5.6), and an effort level for each subagent:
  `low`, `medium`, `high` or `xhigh`; **never `max` on any model, and never `xhigh` on an Opus model**
  (user, 2026-12-24; the finished phases' tables show the older rule). The phase's checkpoint table gives both for the
  implementer and the reviewer; the orchestrator passes them as the Agent tool's `model` and `effort`,
  and the commit trailer and the note's headings name the model that did the work. As a rule: a Sonnet
  orchestrator; Sonnet implementers where the plan settles the design; Opus for the turn path,
  concurrency, Win32 and GPUI internals. Review: Opus on `high` where an answer, a thread or the user's
  data can be lost, Opus on `medium` for other work with logic of its own, Sonnet on `high` for look and
  wording. The user may override any of this per run.
- **Visual check:** Sonnet 5.6, effort `medium` (`high` at a release window's last checkpoint). When
  `scripts/native/check.ps1` reports snapshot differences, a subagent looks at the `.diff.png` and
  `.actual.png` crops only and writes a verdict per image ("expected: ..." or "unexpected: ...");
  the reviewer reads the verdicts. A window's or phase's last checkpoint has a visual check of each
  new screen, both themes, against its t3code reference.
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

Tabs for the diff, the files and the terminal (`panel/`, and a terminal module that CP11.6
removed): the diff over GPUI Kit's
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

## Phase 11: The second backlog (after v0.5.5)

The user's list of 2026-12-16, investigated (read-only) against the code at `2edda2b`, Zed at
`dae18d9` and t3code at `b387e3a1` (the local clones beside this repository). Worktree `athena-n11`,
branch `native/p11-backlog`, progress note `phase-11.md` in `docs/native-ui/progress/` (made by the
first checkpoint). As in Phase 10, no checkpoint changes the `sessions.db` schema (rule 4): new data
goes to side files in the data folder, and additive store methods are fine; a checkpoint that finds
it needs a schema change stops and asks.

**Status.** Done 2026-12-24. All six windows are released (window 6 as v0.5.12 on 2026-12-24).
On 2026-12-22 the user gave a new list of 25 items; it was
investigated (read-only) at `60b9d7d`, and the checkpoints not yet started were planned again around
it. Nothing of them had been built: the worktree `athena-n11` held no code beyond `main`. v0.5.7 went
out on its own on 2026-12-17 with the file tree's "Open in default app", so window 2 is v0.5.8.

**Six release windows.** A window's last checkpoint is treated as a phase's last: the visual check of
every screen the window changed, in both themes, the docs, the numbered user checklist, the
`CHANGELOG.md` entry; then merge and release on the user's yes ([docs/RELEASING.md](../RELEASING.md)).
The next window starts from the merged `main`, in the same worktree and branch.

| Window | Release | Checkpoints | Theme |
|---|---|---|---|
| 1 | v0.5.6 (released 2026-12-17) | CP11.1 to CP11.5 | The interface: small fixes, icons, branch and Python env selectors, session tabs |
| 2 | v0.5.8 (released 2026-12-22) | CP11.6 to CP11.10 | Fixes: the terminal pane goes; retry, project removal, provider names; the interface's small faults; the conversation's alignment |
| 3 | v0.5.9 (released 2026-12-23) | CP11.11 to CP11.16 | Every day: "/" and skills, the queue, request retries, the folder menu, the taskbar count |
| 4 | v0.5.10 (released 2026-12-23) | CP11.17 to CP11.20 | Threads: edit and send again, staged changes, imports |
| 5 | v0.5.11 (released 2026-12-24) | CP11.21 to CP11.23 | Subagents: live, able to ask, each on its own model |
| 6 | v0.5.12 (released 2026-12-24) | CP11.24 to CP11.26 | Background work and agents from other folders |

**Order.** Number order, one at a time. What depends on what: CP11.6 goes first because it shrinks the
panel, the keys and the snapshots that the others touch. CP11.10's shared left edge, copy menu and
Details button are used by every later row. CP11.8's "kept out of a folder's project" record is used by
CP11.19. CP11.12 opens skills in CP11.11's preview. CP11.17 needs CP11.7's comparison of messages and
CP11.11's chips. CP11.22 to CP11.26 build on CP11.21's card; CP11.25 uses CP11.13's Steer and
CP11.24's strip; CP11.26 uses CP11.23's panel. If a window must be shortened, CP11.15, CP11.16,
CP11.18, CP11.19 and CP11.20 can move to a later one without breaking another.

**Old numbers.** Notes from before 2026-12-22 use the first plan's numbers: old CP11.6 (edit and
resend) is CP11.17; old CP11.7 (subagents live) is CP11.21 and CP11.22; old CP11.8 (a subagent's
model) is CP11.23; old CP11.9 (background tasks) is CP11.24 and CP11.25; old CP11.10 (agents) is
CP11.26.

| CP | Window | What | Size | Implement (effort) | Review (effort) |
|---|---|---|---|---|---|
| 11.1 | 1 | Small fixes: model picker, no branch line, no "This thread" diff, compact staging text, default mode in Settings (done, reviewed) | S-M | Sonnet | Opus |
| 11.2 | 1 | Icons: the taskbar's gradient; t3code's editor logos (done, reviewed) | S-M | Sonnet | Opus |
| 11.3 | 1 | The branch selector in the thread details (done, reviewed) | M | Sonnet | Opus |
| 11.4 | 1 | The Python environment selector (uv and conda), replicating Zed's (done, reviewed) | L | Opus | Opus |
| 11.5 | 1 | Session tabs at the top (Zed's tab bar; off by default) (done, reviewed) | M | Opus | Opus |
| 11.6 | 2 | Remove the terminal pane and its crates, and the panel's "+" (done, reviewed) | M | Sonnet 5.6 (high) | Opus 5.6 (high) |
| 11.7 | 2 | Retry after a failed first turn; provider names on the usage page (done, reviewed) | S-M | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |
| 11.8 | 2 | Removing a project; no branch switch under a running thread (done, reviewed) | M | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |
| 11.9 | 2 | Small interface fixes: red Stop, picker order, select widths, Python logo, title bar, ignored files (done, reviewed) | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 11.10 | 2 | The conversation: one left edge, short notices, copy anywhere (done, reviewed) | M | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |
| 11.11 | 3 | "/" anywhere, skills as chips with a preview (done, reviewed) | M-L | Opus 5.6 (high) | Opus 5.6 (high) |
| 11.12 | 3 | Skills picked up at once, and shown when loaded (done, reviewed) | M | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |
| 11.13 | 3 | The queue: two lines, and Steer as in Zed (done, reviewed) | S-M | Sonnet 5.6 (high) | Opus 5.6 (high) |
| 11.14 | 3 | Request retries that can be seen and set (done, reviewed) | M-L | Opus 5.6 (high) | Opus 5.6 (xhigh) |
| 11.15 | 3 | The Files tab's folder menu (done, reviewed) | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 11.16 | 3 | The red count on the taskbar (done, reviewed) | M | Opus 5.6 (medium) | Opus 5.6 (high) |
| 11.17 | 4 | Edit a sent message and send it again (Zed's way) (done, reviewed) | L | Opus 5.6 (xhigh) | Opus 5.6 (xhigh) |
| 11.18 | 4 | Staged changes that survive each other (done, reviewed) | M-L | Opus 5.6 (high) | Opus 5.6 (high) |
| 11.19 | 4 | Import threads: the frame, the other agent and its Rust port (done, reviewed) | M | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |
| 11.20 | 4 | Import threads: OpenCode (done, reviewed) | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 11.21 | 5 | Subagents live in the thread (done, reviewed) | L | Opus 5.6 (xhigh) | Opus 5.6 (high) |
| 11.22 | 5 | A subagent's questions and approvals reach the user (done, reviewed) | M | Opus 5.6 (high) | Opus 5.6 (xhigh) |
| 11.23 | 5 | A model and effort for each subagent: the panel (done, reviewed) | M | Opus 5.6 (medium) | Opus 5.6 (high) |
| 11.24 | 6 | Background processes, live, and the strip (done, reviewed) | M | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |
| 11.25 | 6 | Background subagents, and results back to the agent (done, reviewed) | L | Opus 5.6 (xhigh) | Opus 5.6 (xhigh) |
| 11.26 | 6 | Agents from other folders, off by default (done, reviewed) | M-L | Sonnet 5.6 (xhigh) | Opus 5.6 (high) |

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
   command); the app's terminal panel ran it in each new terminal, as Zed's terminals do (until CP11.6
   removed the panel). Once picked it applies wherever the agent runs Python (the user, after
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

### CP11.6: Remove the terminal pane (M)

First, because every later change to the panel, the keys and the snapshots gets smaller. **The
agent's own shell stays**: `crates/tools/src/shell.rs`, `crates/tools/src/process.rs` and the
`terminal` tool are not the terminal pane.

1. Delete the terminal module of the native crate (src/terminal), its gallery story file and
   the core's terminal module, with their tests, stories and snapshots; then what served only
   them: `Tab::Terminal` and its chooser entry (`crates/native/src/panel/mod.rs`), the drawer
   (`crates/native/src/workspace.rs`), the `Backend` methods, the tree menu's "Open in terminal",
   the panel terminal's Python activation in `crates/core/src/python_env/api.rs` (the activation of
   the *agent's* commands stays).
2. Keys: `terminal.toggle` (its three bindings) and the terminal key contexts go from
   `crates/native/src/keymap.rs`. The keys stay free.
3. Crates: `portable-pty` (core) and `alacritty_terminal` (native), and each `windows` feature that
   nothing else uses. `Cargo.lock` loses them; `THIRD_PARTY_NOTICES.md` and `vendor/SOURCES.md`
   follow if they name them.
4. An older `native-ui.json` with a terminal tab or drawer open must load: the entry is dropped,
   every other setting is kept.
5. Docs: `docs/user/panes.md`, `docs/user/shortcuts.md`, `docs/user/getting-started.md`, the
   README, FEATURES, GAPS (3.12 mentions it), TESTING, PITFALLS, ARCHITECTURE, the `athena` skill,
   AGENTS.md's table. This file and the progress notes name deleted paths: reword so
   `scripts/check-docs.ps1` passes.

Tests: an old `native-ui.json` loads; the shortcuts page test; the panel's layout tests without the
tab. **Review focus:** nothing the agent's shell needs was removed (`cargo test -p athena_tools`
and the turn tests); a search for leftovers; `cargo tree` no longer has the two crates.

### CP11.7: Retry after a failed first turn; provider names on the usage page (S-M)

1. **The retry error, reproduced on 2026-12-22.** "Could not retry: This thread changed since it was
   shown" comes back every time for a **command prompt with a file reference**, such as
   `/demo do it @file:README.md`, on the first turn or a later one; plain prompts, prompts with
   `@file` and commands without a file retry fine. Cause: `shown_as` (`crates/core/src/turns.rs`)
   compares what the window shows with the stored message, but ignores the message's `typed` note
   and does not strip the attached context from the typed form, so neither form matches. Fix: one
   function gives the shown form of a stored user message, used both by the timeline
   (`show_typed` in `crates/native/src/model/backend.rs`, which by reading has the same gap when a
   thread is reopened) and by the retry check. Better still, compare by row id, and keep the text
   comparison only as the guard against a compacted or cut thread.
2. It is inferred, not confirmed, that the user's own failing prompt was of this kind. So the test
   covers every shape: plain, multi-line, code block, `@file`, `@folder`, an attached file, an
   image, `/skill`, `/plan`, `/init`, `/learn`, each alone and with a file; the first turn failing
   before any output, with a 404, a 401 and a dropped connection; the model or provider changed
   before the retry; the thread reopened before the retry.
3. The error text loses its run of stray spaces.
4. **Provider names.** An endpoint's id is fixed when it is made (`new_id` in
   `crates/core/src/endpoints.rs` adds `-2`), and the usage page shows the id. Show the endpoint's
   *current name* wherever a person reads it: `QuotaRow` in `crates/core/src/usage.rs`, the usage
   page (`crates/native/src/settings/usage/`), and the three places in Settings ▸ Models that show
   ids (`crates/native/src/settings/pages.rs`). Ids stay the keys in every file; an endpoint that
   was deleted shows its last known name, else its id.

Tests: the table of step 2 against the mock provider; a usage test that swaps two endpoints' names;
two endpoints with the same name are told apart (the host in the row's second line). **Review
focus:** the retry check still refuses a thread that really changed (compacted, or cut in another
window); nothing is deleted when it refuses.

### CP11.8: Removing a project; no branch switch under a running thread (M)

**Why a removed project comes back:** `Core::delete_project` (`crates/core/src/projects.rs`) does
delete it, but its threads still point at a folder in a git repository, so `tree_with` builds an
*automatic* project of the same name, whose menu has only New thread and Copy path. It has nothing
to do with the age of the database.

1. **Remove project** archives its threads (user, 2026-12-22) and then deletes the project, so
   nothing rebuilds it. The question says so: "Remove *name*? Its 12 threads are archived. Nothing
   on disk is touched." A project with a running thread or background work asks to stop it first.
   If archiving fails half-way, the project stays and an error says which thread failed.
2. **An automatic project** gets the full menu: Remove (the same), and Rename and Change icon,
   which turn it into a project of the user's with that folder.
3. **A restored thread** of a removed project goes to No project, not back to a rebuilt automatic
   one. This needs a new additive record in `projects.json` (`crates/core/src/project_data.rs`):
   threads kept out of any folder's project. Moving a thread into a project clears its record.
   CP11.19 uses the same record. A **new** thread started in that folder makes the project again,
   as today.
4. **Branches** (decided 2026-12-17): switching or creating a branch is refused while another
   thread on the same folder is running: "*title* is running in this folder. Stop it or wait, then
   switch." The check is in the core, beside the switch itself, not only in the menu.

Tests: removing user and automatic projects, in and out of git, with archived, pinned and running
threads; a restore; a restart after each; the user's case (a database from before Phase 8); the
branch refusal, including two spellings of one folder. **Review focus:** no thread is ever deleted;
the archive's own rules (the idle sweep brings a swept thread back when used) still hold.

### CP11.9: Small interface fixes (M)

1. **A red Stop button.** `primary_button` in `crates/native/src/thread/composer/view.rs` draws Stop
   in the send button's colour. Use the theme's `error` colours (with a readable foreground in both
   themes), hover included. When there is text to send while a turn runs it is still Queue, in the
   normal colour.
2. **The model picker keeps its order.** `ModelChoices::filter`
   (`crates/native/src/thread/composer/data.rs`) moves the current model to the top. Remove that;
   on opening, the list scrolls to the current model and starts the keyboard there. The test that
   pins "the current one first" changes.
3. **Select buttons as wide as their choice.** `select_trigger` in
   `crates/native/src/settings/render.rs` has a 160 px minimum, which makes the default permission
   mode's button too wide. Every such button hugs its current label (up to today's maximum), right
   edges lined up.
4. **The Python row's icon** becomes the Python logo (user, 2026-12-22): Zed's one-colour outline
   (python.svg among its file icons), copied into `crates/native/assets/icons/` with its
   entry in `vendor/SOURCES.md` and `THIRD_PARTY_NOTICES.md`; replaces `IconName::Package` in
   `crates/native/src/thread/details.rs`.
5. **The title bar** (`crates/native/src/thread/header.rs`), as t3code's `ChatHeader.tsx`: the
   thread's title is one button, lit on hover, its chevron showing on hover, focus or while the menu
   is open; a click opens the menu, a double click still renames. The project's name is a button
   too: muted, full colour with a background on hover; a click starts a new thread in that project,
   as t3code's does, with a tooltip saying so. Nothing shifts when a chevron appears.
6. **Ignored files are hidden in the file tree** along with dot-files, until the eye is on
   (`crates/native/src/panel/fs.rs`, `crates/native/src/panel/files.rs`); shown, they stay dimmed.
   `@` in the composer still finds both. A file the agent or a link opens is shown even when the
   tree hides it. Tooltip and `docs/user/panes.md`: "Show hidden and ignored files".

Tests: layout assertions (the title's box does not move on hover; select widths per label; Stop's
colour token); picker order and scroll; the tree with a `.gitignore`, a nested one and an ignored
folder; an `@` search that finds an ignored file. Stories in both themes. **Review focus:** the
title's click and double click do not fight; keyboard access to all of it.

### CP11.10: The conversation: one left edge, short notices, copy anywhere (M) — window 2's last

1. **One left edge.** Measured in the approved snapshots, against the main text's left edge (x = 24):
   "Working for…" is about 3 px in, the tool rows' icon about 6, the footer's Retry about 7, while
   thinking and notices sit on it. The paddings are scattered over
   `crates/native/src/thread/view.rs` and `crates/native/src/thread/cards.rs`. One shared inset for
   every row, with hover backgrounds reaching outside the edge instead of pushing content in.
   Nested rows use one shared indent.
2. **Short notices.** In YOLO the notice "ran after reading untrusted content: …" lists every
   source (`Taint::warning` in `crates/tools/src/taint.rs`, sent by `crates/runtime/src/ops.rs` as
   a plain status). It gets a status kind of its own, the approval panel's short form (`short_reason`)
   and the same **Details** button that opens the full text; repeats in one turn for the same
   sources collapse into one row with a count. The model's own view of the warning does not change.
3. **Select and copy everywhere.** Command, output and diff bodies can be selected already
   (`crates/native/src/select.rs`); check every other body: generic tool cards, arguments, thinking,
   notices, errors, subagent lines, the approval panel's details. Each is selectable and has a
   right-click menu with **Copy** (the selection, else the whole block) and **Copy all**.

Tests: **a layout assertion over a story holding every kind of row: each row's first glyph or icon
starts at the text's left edge**; the notice's collapse; selection and Copy per kind of body.
**Review focus:** the hot path (a long thread does not rebuild rows while streaming); selecting text
does not toggle a card.

**Then release v0.5.8** (window protocol above).

### CP11.11: "/" anywhere, skills as chips (M-L)

1. **The menu opens on a "/" anywhere** that starts a word (at the start, or after a space or a new
   line), never inside a path or a URL (`a/b`, `https://`). `trigger` in
   `crates/native/src/thread/composer/mention.rs` only looks at the text's start today. In the middle
   of a message it offers skills only; built-in commands (`/plan`, `/compact`, `/init`...) stay at the
   start, where they mean the whole message.
2. **Picking closes the menu.** Today the caret after a picked name gives `Trigger::Arguments`,
   which keeps the drawer open. The argument hint becomes ghost text after the chip.
3. **A picked skill is a chip**, as files and folders are: a `Skill` kind beside `ChipKind`'s File
   and Folder, with its icon, removed by one Backspace, kept in drafts, in the queue and in the sent
   bubble. A name typed by hand becomes a chip at the following space, if there is such a skill.
4. **Clicking the chip**, in the composer or in a sent message, opens the skill's `SKILL.md` as a
   markdown preview in the right pane, read-only for bundled and outside skills. This goes through a
   typed core call, because the file is usually outside the project.
5. **The core** (`crates/core/src/commands.rs`) loads each skill named by a chip, several per
   message; the text keeps `/name` where it was written. Only a chip or a leading `/name` loads a
   skill: a pasted text with "/something" in it does not.

Tests: the trigger table (start, middle, new line, path, URL, after punctuation); chip keyboard and
clipboard round trip; two skills in one message; retry of such a message (CP11.7's table); the
preview. Stories in both themes. **Review focus:** the stored message and its `typed` note, so
retry, edit, copy and reopening all show the same thing.

### CP11.12: Skills picked up at once, and shown when loaded (M)

**Found:** a project's skills are checked before each turn (`sync_project` in
`crates/tools/src/index.rs`), and Athena's own changes are seen at once. By reading, a skill added by
another program to the user's folder or an outside folder is only seen after a restart, and the
composer reads its list once per thread. The implementer confirms both with a failing test first.

1. The same cheap check (names, sizes, times) for the user's folder and every outside folder that is
   on, before each turn and when the "/" menu opens, off the async workers. The composer's list is
   refreshed each time the menu opens, showing the old list until the new one is there.
2. The list of skills in the system prompt stays frozen for a thread (rule 6). A new skill still
   reaches a running thread through retrieval, "/" and `skill_view`.
3. **"Skill loaded: *name*"** in the conversation: a compact row with the skill's icon whenever a
   skill's text enters the conversation: attached automatically (`attached_skills` in
   `crates/runtime/src/lib.rs`), by "/", or by the agent's `skill_view` (which has only a generic
   card today). Several at once share a row. A click opens the preview of CP11.11. It needs a typed
   `CoreEvent`.
4. **The thread details** get a "Skills" row with the count; opened, it lists the thread's loaded
   skills and how each came in (automatically, by you, by the agent). It is read back from the
   stored messages, so a reopened thread has it too; no schema change. After a compaction, a skill
   whose text is gone is no longer listed.

Tests: a skill added, changed and deleted in each kind of folder between two turns of one runtime; a
turn test that the system prompt does not change; the event; the details list live and after a
reload. **Review focus:** the check's cost with hundreds of skills; no duplicate rows.

### CP11.13: The queue: two lines, and Steer as in Zed (S-M)

1. A queued message shows **two lines** at most, then an ellipsis; a click unfolds it
   (`queue_strip` in `crates/native/src/thread/composer/view.rs` folds at about seven today).
2. **Steer**, as Zed's per-message toggle (`render_queue_steer_button` in its thread_view.rs and
   `message_queue.rs`): on, the message goes in at the agent's next step; off, it waits for the turn
   to end. Order is kept: only the message at the front can go in early. Tooltip as in Zed: what on
   and off do.
3. **Send now** exists and already does what Steer should do. Read Zed's two buttons side by side
   and give Athena the same pair with the same meanings; the difference goes in the user guide in one
   sentence.
4. A setting "Steer queued messages by default", off, in Settings ▸ General.

Tests: runtime turn tests (steer on at the next step; off waits; two queued, the second steered;
toggled while a tool runs; Stop with a steered message waiting: it stays in the queue); the strip's
layout. **Review focus:** a message is never sent twice or lost at the moment a turn ends.

### CP11.14: Request retries that can be seen and set (M-L)

**Found:** retries exist but are silent: `crates/llm/src/retry.rs` retries the first request three
times (1 s doubling, up to 30 s), never a stream that breaks midway; the `http_retries` knob
(`crates/runtime/src/budget.rs`) is not in Settings. Zed (its agent crate's `thread.rs`, the retry
strategy and the turn's error branch) makes up to 4 tries, 5 s apart and doubling, retries broken
streams too, and shows the last error with "Retrying. Next attempt in N seconds (Attempt X of Y)."

1. Classify errors as Zed does. Retried: rate limits, overload, 5xx, timeouts, dropped connections,
   streams that end early. Never: a wrong key, an unknown model, a refused or too long request, a
   used-up quota (today's rule). A server's `Retry-After` wins over the computed wait.
2. **One place retries**, so limits never multiply: the provider layer reports, the turn loop
   decides. For a stream that broke midway, follow Zed's handling of the text already received. In
   any case nothing is shown twice, and **a tool call that already ran never runs again**.
3. **The row** at the end of the conversation: the error in one line, the countdown, "Attempt 2 of
   4", **Retry now** and Stop. It is a typed `CoreEvent`; when a try works the row goes; when all
   fail the turn ends with the last error and the usual Retry. Stop during the wait ends the turn at
   once.
4. Settings ▸ General: "Retry failed requests", 0 (off) to 10, default 4, over the existing key.
   Side jobs (titles, review, curator) and subagents use the same limit; a subagent's retry shows on
   its card, side jobs stay silent.
5. The editor agent sends the wait as a status line.

Tests, with the mock provider: 429 with and without `Retry-After`, 500 twice then fine, 401, a
stream broken before any text, after text, after a complete tool call; Stop and Retry now during a
wait; 0 tries; usage counted once. Stories for the row. **Review focus:** the broken stream cases,
and that the request governor's counts stay right.

### CP11.15: The Files tab's folder menu (M)

1. The panel's **Files** tab (`tab_strip` in `crates/native/src/panel/mod.rs`) becomes a split
   button like "Open in" in the thread details: its main part does what it does today, its
   chevron opens a menu of the project's folders, primary first, the current one ticked, each with
   its path when names repeat. One folder: no chevron.
2. Picking a folder shows that folder's tree. The choice is per thread, starts at the primary
   folder, and is kept in `native-ui.json`; a folder taken out of the project falls back to the
   primary one.
3. Everything in the panel follows the shown folder: the tree, find, preview, new file and folder,
   rename, delete, Reveal, Open in editor. `project_root` in
   `crates/native/src/panel/backend.rs` is the one place that answers "which folder", and it accepts
   only the project's own folders. A file link in the conversation opens in the folder it belongs to
   and switches the tree there.
4. The folder the agent works in does not change; the menu's tooltip says so.

Tests: two and three folders, one missing on disk, two with the same name; writes land in the shown
folder; the path check refuses anything outside it; keyboard. Stories in both themes. **Review
focus:** the path policy, folder by folder.

### CP11.16: The red count on the taskbar (M) — window 3's last

1. A red badge with a number on Athena's taskbar icon: the threads that finished, failed or wait for
   an answer and have not been looked at. `ITaskbarList3::SetOverlayIcon`, with a small icon drawn
   for the number ("9+" above nine) at the taskbar's scale, and an accessible description
   ("3 threads need you").
2. **It stays** until each thread is opened or its question answered (user, 2026-12-22): the count is
   exactly the sidebar's unread, failed and waiting marks (`crates/native/src/model/mod.rs`), from one
   function, so the two cannot disagree. Focusing the window alone changes nothing; the thread on
   screen in the focused window never counts. A thread with two reasons counts once.
3. It is set again when Explorer restarts (`TaskbarButtonCreated`), and after a restart of Athena if
   the marks are kept.
4. Settings ▸ General ▸ Notifications: "Show a count on the taskbar icon", on. Toasts and flashing
   (`crates/native/src/notify.rs`) stay as they are.

Tests: the count as a pure function over thread states; the drawn icon as a snapshot (1, 9, 9+, at
100, 150 and 200 %); the Windows call behind a trait. The user checks the real taskbar. **Review
focus:** COM threading, icon handles freed.

**Then release v0.5.9.**

### CP11.17: Edit a sent message and send it again (L)

Zed's way (agent_ui's `thread_view.rs`, `editing_message`). Much of it exists: retry already cuts a
thread before a message (`Truncate::BeforeRow`, `cut` and `undo_cut` in `crates/core/src/turns.rs`;
`Runtime::rewind` in `crates/runtime/src/lib.rs`; `Core::rewind_to_row` in
`crates/core/src/sessions.rs`). Build on that, not beside it.

1. **A pencil button** beside Retry under each user message, older ones too. It turns the bubble into
   an editor in place, with its text, chips and attachments. As Zed shows it: the focus colour's
   border while editing, a dashed border when it loses focus, and at its top right an X (cancel) and
   a Return button with the tooltip "Editing will restart the thread from this point." Esc cancels,
   Enter sends, Shift+Enter is a new line. Everything below is dimmed while editing. The model, the
   effort and the mode are the composer's current ones.
2. **Sending cuts the thread** before that message (Q1) and starts a turn with the new text. Unchanged
   text sends too. If the turn cannot start, the cut is undone, as retry does.
3. **The files** the agent changed since are put back from the checkpoints
   (`crates/tools/src/checkpoints.rs`) when those are on. When they are off, or a file was changed by
   something else since, nothing is reverted and a question first names the files that stay as they
   are. Memory written, skills staged, commands run and processes started are not undone; the
   question names them when there are any.
4. **Not offered** while a turn runs, and for a message before a compaction (what came before it is a
   summary now); the tooltip says why.
5. Find, the navigator, the skills list (CP11.12) and the details' numbers follow the cut. Usage rows
   stay: they are what was spent. Branches keep their own copies.
6. Rule 6 holds: only the end is cut, so the cached beginning stays valid.
7. The editor agent offers the same when the client can ask for it; if that is more than a day, it
   goes to GAPS.md.

Tests: runtime turn tests (the provider sees the cut history; files restored; checkpoints off; a file
changed by hand since; a turn that cannot start puts everything back); every message shape of CP11.7's
table; the editor's keys; its stories (focused, not focused, with attachments), both themes. **Review
focus:** data loss. Each path that deletes messages or writes files is checked for what happens when
the next step fails.

### CP11.18: Staged changes that survive each other (M-L)

**Found:** each staged skill change holds a fingerprint of the whole file (`FileBase` in
`crates/tools/src/skill_manage.rs`), so applying one makes every other change to that file stale, even
when they touch different paragraphs. Running the curator again is needed only for real conflicts.

1. **Most cases need no model.** When a file changed since a change was staged, plan the change again
   on the current text: a `patch` whose old text is still there exactly once goes on; a new file
   whose path is still free goes on. The page shows the **new** diff with a note "Updated to the
   current text". It is applied only from the diff the user is looking at: if the file changes again
   between showing and clicking, the diff is shown again first.
2. **A real conflict** (the old text is gone or changed; a whole-file rewrite) says so in a sentence
   and offers **Adapt**: a side job gives the model the staged change, its reason and the current
   file, and puts a *new staged change* in its place, with a fresh diff to review. It is never
   applied on its own. It keeps the original's taint and source, so a change that came from untrusted
   content is still marked. "Already in the file" is an allowed answer and offers Discard.
3. **By skill:** changes to one skill are grouped, in order, with **Apply all** (stops at the first
   conflict and says what was applied) and **Discard all**.
4. **Memory:** an entry is pinned on its own, so this problem should be rare there; the same rules
   apply to two changes of the same entry.
5. The staged item's file format changes only by additions; items staged by an older version still
   open.

Tests: two patches in different paragraphs, both orders; overlapping ones; a rewrite then a patch; a
file deleted since; Apply all with a conflict in the middle; Adapt with the mock model (a good answer,
an unusable one, a failed request); taint kept. **Review focus:** no text reaches a skill or memory
that the user did not see as a diff.

### CP11.19: Import threads, part one: the frame and the other agent (M)

*The two sources of this checkpoint are named in the app but not here, because of the names check:
"the other agent" is the Python one Athena is inspired by, "its Rust port" the user's earlier
project.* The label needs one narrow entry in `scripts/check-names.allow` (a `path | pattern | why`
line for the importer's module and one for the user guide's page); the user asked for this label.

1. **Settings ▸ General ▸ Import threads**: pick a source, then a file or a folder (the usual places
   are looked in first, but a file picker is always there: on the user's machine they are not in the
   usual places). Then a list of what was found (title, date, messages, folder) with checkboxes,
   ticked except those imported already; Import, with progress and Cancel.
2. **An importer** in `athena_core` is a trait: read a source into Athena's own message types, never
   write to it. It copies the database (with its `-wal` file) to a temporary folder and opens the
   copy read-only.
3. **Threads arrive in No project** (the record of CP11.8), with their title, their own dates and
   model name; the folder they ran in is kept for information. The user moves them. Messages keep
   text, thinking, tool calls and results; a tool Athena does not know shows as a generic card.
   Attachments that still exist are kept as references, others are named in the text.
4. **Continuing** an imported thread works: the history sent to a provider is always valid (each tool
   call has its result). It gets Athena's system prompt, not the old one.
5. **Again and again:** a side file records source and original id, so a second import skips or
   updates nothing by itself.
6. The two sources: the other agent's `state.db` (tables `sessions` and `messages`; archived ones and
   those with a parent, which are subagents, are unticked at first; compacted and inactive messages
   are left out), and its Rust port's `sessions.db`, which appears to have Athena's own tables.
7. Additive store methods only (created and updated dates on insert). No schema change (rule 4).

Tests: small made-up databases built by the tests, in several versions of each schema: missing
columns, broken JSON, a tool call with no result, an empty thread, 5,000 messages; Cancel leaves no
half thread; a second import; a turn after an import against the mock provider. **Review focus:**
nothing is ever written to the source; content from an import is data.

### CP11.20: Import threads, part two: OpenCode (M) — window 4's last

1. OpenCode's `opencode.db` (`~/.local/share/opencode/` as a rule; tables `session`, `message` and
   `part`, the last two with JSON bodies) and the older layout of JSON files in its `storage` folder.
   Also the file its own `opencode export` writes, the safest way in when the layout has changed.
2. Its format is internal and changes between versions: the importer reads the fields it knows, skips
   unknown parts, and says how many were skipped. A version it cannot read gives a clear message that
   points to `opencode export`.
3. The user has no OpenCode data on this machine as far as was found: the implementer writes the
   importer from OpenCode's published source, notes the version it was read from, and lists in the
   note what could not be tried on real data.

Tests: made-up data in the three forms; subagent sessions (with a parent) unticked at first; parts of
unknown kinds. **Review focus:** as CP11.19.

**Then release v0.5.10** (the updater compares numbers, so 0.5.10 comes after 0.5.9; the release
check confirms it with the installed 0.5.9).

### CP11.21: Subagents live in the thread (L)

What exists: `delegate_task` (`crates/runtime/src/delegate.rs`) runs children in parallel and returns
their summaries; their activity arrives as `subagent.*` events
(`crates/runtime/src/subagents.rs`) and shows as progress lines under one card.

1. **A card per subagent**, like a live tool call: goal, model, timer, number of tools, state. Opened,
   it shows the subagent's own timeline live, inside the same thread: streaming text, thinking and the
   thread's own tool cards with live output, in one bounded, scrolling area. **Stop** and a
   **Message** field to steer it (both exist in the core). It closes when done, the summary as its
   last row. The rows, their left edge and Copy are CP11.10's.
2. **Kept:** each child's events go to a side file in the data folder, so a reopened thread shows it
   as it was. Bounded: the tail, and no full tool output past a size. Deleting or cutting the thread
   (CP11.17) deletes them.
3. The parent model still gets the summary only.

Tests: event-to-card model tests; three at once; a reload; a child that fails, is stopped, or whose
parent is stopped; stories for each state in both themes; a live check script with the mock model,
listed in `scripts/perf/README.md`. t3code: `BackgroundWorkDetails.tsx`. **Review focus:** the hot path
with several streaming children; events in the wrong order or after the end.

### CP11.22: A subagent's questions and approvals reach the user (M)

Today `ChildBridge` drops a child's questions and denies each command that needs approval, and
`clarify` is blocked for children.

1. `ChildBridge` passes questions and approvals to the parent's bridge, labelled with the subagent
   ("Subagent 2 · *goal* wants to run …"). The composer's drawer
   (`crates/native/src/thread/composer/panel.rs`) shows them as the parent's own, one after another
   when several ask, with "1 of 3". The asking card shows "Waiting for you" and jumps to the drawer.
2. The user answers, not the orchestrator model (Q2). `clarify` leaves `BLOCKED_TOOLS`;
   `delegate_task` and `memory` stay blocked for children.
3. A child follows the parent's permission mode, also when it changes mid-way. "Always allow" given to
   a child counts as given in the thread. A child's taint marks its approvals as the parent's does.
4. `prompts/tools/delegate_task.json` stops saying that children cannot ask (new threads only,
   rule 6). A waiting child counts for the sidebar's mark and the taskbar (CP11.16). In the editor
   agent they go out as its normal permission requests.

Tests: runtime turn tests (an approval allowed, denied, always allowed; a question; two children
asking at once; the parent stopped while one waits; the child stopped); the drawer's stories. t3code:
`ChildThreadApprovals.tsx`. **Review focus:** an answer never reaches the wrong child; no deadlock
while the parent waits on children who wait on the user; no approval is granted that the parent's mode
would have asked for.

### CP11.23: A model and effort for each subagent (M) — window 5's last

Replaces the earlier decision Q3 ("no composer control"): the user asked on 2026-12-22 for a panel.

1. **The panel**, in the composer's drawer like the questions of `clarify`, before subagents start:
   one row per subagent with its goal, a **model** menu (every configured provider, the composer's
   own picker) and an **effort** menu (that model's efforts); "Use for all"; **Start** (Enter) and
   **Don't start** (Esc), which tells the agent the user declined. The rows are filled in with the
   agent's choice, else the default, so Enter accepts.
2. **When:** Settings ▸ General ▸ "Choose models before subagents start", **on by default**. Off, or
   in YOLO, or in the editor agent, they start on the agent's choice or the default without asking.
   While it waits, the thread counts as waiting for the user.
3. **The default:** "Subagent model" in the same place: "Same as the thread", or one model and effort.
4. **The tool:** each task of `delegate_task` takes optional `model` (`provider/model`) and `effort`,
   so "use the cheap model for the search" works; its description lists the configured models, built
   once per thread (rule 6). An unknown one is refused with the list, so the agent can correct it. The
   order: the user's pick, the tool's argument, the default, the thread's.
5. The card shows model and effort. Usage is counted under the child's own provider, with that
   provider's limits.
6. A subagent working in another folder gets only a Python environment picked for that folder
   (decided 2026-12-17).

Tests: children on two different endpoints at once (the mock provider twice); an effort in the
request; a refused model; each way the panel is skipped; Don't start; a provider deleted meanwhile; the
panel's keyboard and stories with one, three and eight rows. **Review focus:** the request goes to the
right provider with the right key.

**Then release v0.5.11.**

### CP11.24: Background processes, live (M)

1. A command started with `terminal(background=true)` (`crates/tools/src/process.rs`) keeps its card
   **live** after the call returns: rolling output, state, Stop, and the exit code at the end (GAPS
   3.14 closes). Output reaches the window at a bounded rate.
2. **The strip** above the composer: "2 running in background"; opened, a list with each one's name,
   time, Stop, and a jump to its card. `crates/core/src/delegation.rs` already lists them.
3. Closing the app with processes running asks as it does today (the implementer states what that is
   in the note); after a restart a card shows its last output and "ended when Athena closed".

Tests: a process that prints, one that floods, one that exits at once, one that is stopped; two
threads; stories of the card and the strip in both themes; the live check script. **Review focus:**
no process is left running by Stop; memory with a flooding process.

### CP11.25: Background subagents, and results back to the agent (L)

1. `delegate_task` takes `background: true`: the call returns at once with the subagents' ids and the
   turn goes on. Their cards are CP11.21's; they are in CP11.24's strip. Questions, approvals and the
   model panel work as for others.
2. **The result returns to the agent.** Today a finished process only makes
   `CoreEvent::ProcessFinished`, which nothing reads. A finished background job (a subagent, or a
   process started with `notify_on_complete`) is queued for its thread and given to the agent **at
   its next step** if a turn is running (the way of CP11.13's Steer), else at the start of the next
   turn. It is added to the new message, so nothing past changes (rule 6).
3. **An idle thread wakes** and starts a turn with the note (Q5): Settings ▸ General ▸ "Wake the agent
   when background work finishes", on. Several that finish together make one turn. It wakes for work
   the agent started, never for the end of a job the user stopped, and at most a set number of times
   in a row without a message from the user.
4. The queue is kept in a side file, so closing the thread or the app loses no result.
5. The conversation shows the note as a compact row ("Background task finished: *name*") that jumps to
   the card. The schemas (`delegate_task.json`, `terminal.json`, `process_manage.json` in
   `prompts/tools/`) say how it works (new threads only).

Tests: runtime turn tests (finishing during a step, between steps, at the moment the turn ends, while
idle, while the app is closed; two together; the wake switched off; the limit; Stop); a live check.
**Review focus:** races at the turn's end; a result is delivered exactly once; no endless loop of
wakes.

### CP11.26: Agents from other folders (M-L) — window 6's last

Like the outside skill folders, for agent definitions: Markdown with a front matter (`name`,
`description`, a prompt, optional `model`, `tools`), in Claude Code's and OpenCode's forms. None is
bundled, and a thread has no agent by default.

1. **Settings ▸ Agents:** "Use agents from other folders", **off by default**. On, it lists the known
   folders that exist (Q4: `~/.claude/agents`, `~/.config/opencode/agent`, `~/.agents/agents`, and the
   project's .claude/agents, .opencode/agent and .agents/agents), each with its count and a switch,
   and folders the user adds. Read-only, as in `crates/tools/src/skill_folders.rs`. The implementer
   checks both products' current documentation for the folder names and the format, and picks changes
   up as CP11.12 does.
2. **As the thread's agent:** a new thread's composer has an agent picker ("No agent", then `build`,
   `plan`, `orchestrator`...), hidden when there are none. The agent's text goes into the system
   prompt, its `model` becomes the thread's if it is configured here, its `tools` narrow the toolset
   (Claude Code's `Read`, `Edit`, `Bash`... mapped; names not known are listed on the page). Fixed
   once the first message is sent (rule 6); the details card shows it.
3. **As a subagent:** a task of `delegate_task` takes `agent`; the child gets its prompt, tools and
   model; the panel of CP11.23 shows the agent and its model filled in, and the user's pick wins. The
   tool's description lists them by name and description (new threads only).
4. OpenCode's `mode` (primary, subagent, all) decides where an agent is offered. Other front matter
   (permissions, temperature) is ignored, and the page says so.
5. **An agent file can narrow what is allowed, never widen it**: tools, permission mode and path rules
   stay the thread's. A project's agents come with the repository, so they are used only when that
   folder is switched on.

Tests: both formats, broken front matter; a clash of names (the project's wins); a thread with an
agent (its prompt and its tools in the request); a child with one; a file changed or deleted after the
thread started; the picker and the page in both themes. The user guide's skills page gets an agents
section, and the `athena` skill names the folders. **Review focus:** step 5.

**Then release v0.5.12, and Phase 11 is done.**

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
  folder (CP11.23).
- 2026-12-17: switching branches is also to be blocked while another thread on the same folder is
  running (CP11.8).
- 2026-12-17: the file tree's menu gets Zed's "Open in default app" (`Ctrl+Shift+Enter`), for
  0.5.7, outside the checkpoints; programs and scripts run as in Zed, with no question
  (progress/phase-11.md, "Open in default app").

- The Q lines above use the first plan's numbers (see "Old numbers").
- 2026-12-22, with the new list:
  - **Subagent models:** a panel with a model and an effort menu per subagent before they start; a
    setting, on by default, and never in YOLO. This replaces Q3's "no composer control" (CP11.23).
  - **Removing a project** archives its threads (CP11.8).
  - **The taskbar count** goes down as each thread is opened or answered, not when the window gets
    focus (CP11.16).
  - **The Python row's icon** is the Python logo, Zed's outline (CP11.9).
  - The terminal pane is removed (CP11.6). Imported threads go to No project (CP11.19, CP11.20).
  - Models: the 5.6 models, an effort for each implementer and reviewer, `xhigh` at most.
- Planner's choices, 2026-12-22, open to the user's change: staged changes are brought up to date
  without a model where the text still matches, and "Adapt" uses one only for real conflicts
  (CP11.18); request retries default to 4, as Zed's (CP11.14); an import has one narrow entry in the
  names check's allow-list, for the label the user asked for (CP11.19).

### Open questions for Phase 11 (for the user)

None: all answered (decisions above).

---

## Phase 12: Subagents in the right panel, and a polished interface (after v0.5.12)

**Planned 2026-12-24; window 1 (CP12.6, CP12.1, CP12.2) and window 2 (CP12.3, CP12.4, CP12.5) done 2026-12-25; window 3 (CP12.7, CP12.8, CP12.9) done 2026-12-26; window 4 (CP12.10, CP12.11) done 2026-12-29; window 5 (CP12.12, CP12.13, CP12.14) done 2026-12-30.** The user wants t3code's interface for
subagents and background work: a subagent opens in the right panel, not in the conversation, and has a
simple composer there. Studied in t3code's source at `10f00c468` and in the user's running t3code
(screenshots: `subagents-*.png` and `background-line-details.png` in
[reference/t3code](reference/t3code/README.md)). No schema change (rule 4).

The subagents are the start of a wider polish (user, 2026-12-24: "I want Athena's UI to be flawless"):
CP12.6 to CP12.14, from going through both apps state by state the same day, then through every state of
this repository's own build with fake data (the gallery's stories, and the app with `--fixture`). That
second look added flaws 24 to 68 and the improvements that go beyond t3code (CP12.12, CP12.13). **The
diff page is left out for now** (user).

### What t3code does

| Where | What | Source (`apps/web/src/`) |
|---|---|---|
| Conversation | One line per subagent: icon, title, the start of its result, time, ring or tick. A click opens it in the panel | `components/chat/V2LifecycleRow.tsx` |
| Panel, list | Icon with a state dot, title, model, preview, state and time; Stop on hover; "1 working · 1 done · 2 subagents" at the bottom | `components/chat/ThreadSubagentsPanel.tsx` |
| Panel, one subagent | Header (back, title, "Running · 24s", red Stop), its task folded in a bubble, then the thread's own timeline | `components/chat/SideThreadPane.tsx` |
| Its bottom | The full composer for subagents t3code started; a read-only bar for a provider's own (OpenCode's) | `ProviderSubagentBar.tsx`, `packages/client-runtime/src/sideThread.ts` |
| End of the conversation | "Waiting on 1 subagent and 1 command · Details · Stop"; Details lists them, a command with its live output | `ThreadActivityBanners.tsx`, `BackgroundWorkDetails.tsx` |
| Approvals | Above the main composer and in the subagent's pane; "Needs approval" on its row | `ChildThreadApprovals.tsx` |

A message to a running subagent steers it; one to a subagent that has ended starts it again with its
history, and the main agent is told what came of it.

### Where Athena is

Most of the engine exists: the live log and its file (CP11.21), Stop and steer, approvals under the
child's name (CP11.22), background children and results given back once (CP11.25), live command output
(CP11.24). What is missing:

- The timeline is drawn inside the conversation (`thread/subagent_view.rs`), its state held by the
  tool call's row.
- The panel has two fixed tabs (`panel/mod.rs`, `Tab::ALL`).
- **A child's conversation is dropped when it ends** (`delegate.rs`, `run_child`: `persist: false`).
  The kept log is shortened, so it can be shown but not continued from.
- A message that arrives after a child's last step is not read (`Subagents::end` hands it back).
- **Results are told once per subagent id** (`runtime/src/background.rs`, `untold`): a second result
  of the same subagent would be dropped silently.
- **An ended log takes no more steps** (`SubagentLog::apply` answers `Old`).
- A subagent has a goal and no short title.
- `delegate_task` waits for its subagents unless it is given `background: true`, so the turn, and the
  main composer, are taken until the last one ends.

### Checkpoints

| CP | Window | What | Size | Implement (effort) | Review (effort) |
|---|---|---|---|---|---|
| 12.1 | 1 | The Subagents tab: list and detail; one line in the conversation; titles | L | Opus 5.6 (high) | Opus 5.6 (high) |
| 12.2 | 1 | The pane's composer; approvals in both places | M | Opus 5.6 (high) | Opus 5.6 (high) |
| 12.3 | 2 | A subagent that has ended continues | L | Opus 5.6 (high) | Opus 5.6 (high) |
| 12.4 | 2 | The background line at the end of the conversation; details card, sidebar | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 12.5 | 2 | Subagents run in the background by default | M | Opus 5.6 (high) | Opus 5.6 (high) |
| 12.6 | 1 | The flaws found | L | Opus 5.6 (high) | Opus 5.6 (high) |
| 12.7 | 3 | Sidebar, title bar, text weights; the contrast check | M | Sonnet 5.6 (high) | Sonnet 5.6 (high) |
| 12.8 | 3 | The conversation and the thread details card | L | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 12.9 | 3 | The message box: model picker, `/` and `@` menus | L | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 12.10 | 4 | The new-thread screen, the palette, menus | M | Sonnet 5.6 (medium) | Sonnet 5.6 (high) |
| 12.11 | 4 | Settings, Usage, Files, dialogs and wording | L | Sonnet 5.6 (high) | Sonnet 5.6 (high) |
| 12.12 | 5 | Beyond t3code: the agent's work, easier to read and use | L | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 12.13 | 5 | Beyond t3code: find your way, undo a slip | L | Sonnet 5.6 (high) | Opus 5.6 (high) |
| 12.14 | 5 | Every screen in every state | L | Sonnet 5.6 (high) | Opus 5.6 (medium) |

Window 1 is v0.5.13, window 2 v0.5.14, window 3 v0.5.15; windows 4 and 5 ship together as v0.5.17 (user,
2026-12-29).
v0.5.16 goes out between windows 3 and 4 with two fixes outside the checkpoints (user, 2026-12-26; "Fixes in
v0.5.16" below). In number order, but for 12.6, which needs none of the others: it is built first and ships with window 1. 12.2 and 12.3 build on 12.1's pane;
12.5 comes after 12.4, whose line is what shows that work goes on once the turn is over.

Models and efforts were lowered from 12.4 on (user, 2026-12-25, to spare the weekly limit). Opus stays on `high` for
12.5 (each result told once, on the turn path) and for the review of 12.13 (Undo must not lose anything). The looks at
every image in 12.14 are Sonnet's, on `high`.

### CP12.1: The Subagents tab (L, built and reviewed)

1. **State leaves the row.** What a subagent's card holds (`ChildRun`) moves to a model of the thread,
   keyed by call and task, so the pane and the row read the same one. Only the open subagent has rows
   parsed; the others cost their log.
2. **The tab.** `Tab::Subagents`, third in the strip, shown in a thread that has had a subagent, with
   a dot while one runs or waits. It opens on the **list**, newest first; a click shows the **detail**
   in its place, the back arrow returns. The thread remembers which it showed.
3. **The detail:** t3code's header; the task (goal and context) folded in a bubble; then today's
   timeline (`subagent_view.rs`, `rows`) at the panel's full height, following its end until the
   reader scrolls up.
4. **The conversation** keeps one line per subagent: icon, title, "Waiting for you" or the start of
   the answer, tools and time, ring, tick, "Failed" or "Stopped". A click opens the pane. The card's
   opened body, its Message and its Stop go; until 12.2 the pane has them. The strip above the
   composer and the "Background task finished" line lead to the pane too.
5. **A title:** `delegate_task` takes an optional `title` (three to five words), used on the row, the
   list, the models panel and in approvals. New threads only (rule 6); without one, the goal's first
   line.
6. The command palette gets "Show subagents". The panel never opens by itself.

Tests: list and detail for each state, both themes, at the panel's narrowest; three streaming at once
with one open; a thread switch and a reload; a thread from before the logs. **Review focus:** the hot
path, and that nothing the card showed is lost.

### CP12.2: The composer in the pane, and approvals in both places (M, built and reviewed)

1. **The composer:** a growing text field, Send, and a red Stop while it runs and the field is empty.
   `Enter` sends, `Shift+Enter` breaks the line. The subagent's model and effort are shown, not
   changed. No attachments, `/`, `@` or mode. A draft is kept per subagent.
2. **While it runs** a message goes in at its next step, as now, and shows as "Steer".
3. **No message is lost at the end:** one that comes during the last step makes the child go on with
   it, where today it is noted as unread. A child the call waits for goes on inside the call.
4. **Approvals and questions** show in the pane too: the same request drawn twice, under one prompt
   id, so an answer in either place clears both. The five-minute limit is counted as now.
5. While a request waits, a message in the pane declines it and tells the subagent what to do instead;
   the field says so ("Send a message to decline and redirect").
6. Until 12.3, a subagent that has ended shows a read-only bar: model, effort, "Completed in 27s".

Tests: runtime turn tests for a message during the last step, joined and in the background; an answer
in each place; two answers at the same moment; keys and focus between the two composers. **Review
focus:** an answer never reaches the wrong child; step 3's race.

**Then release v0.5.13.**

### CP12.3: A subagent that has ended continues (L, built and reviewed)

1. **Kept:** beside its log, a child's conversation goes to a side file, whole: messages, system
   prompt as sent, provider, model, effort, agent, folder and taint. Written after each step. It lives
   as the log does: deleted with the thread, cut with its call, copied to a branch.
2. **Continue:** one core call takes a message for a subagent named by call and task, and answers
   *steered*, *started* or *refused* with the reason. Started: the child is rebuilt from the file, the
   message added, and it runs as a background child (its places, its Stop, `Asker::background`), with
   the thread's mode as it is now and a new step budget. The old prompt and messages are sent
   unchanged, so the provider's cache still holds.
3. **The log goes on:** a new change opens it again and counts the run, so the timeline continues under
   the message, and the row shows the state of the newest run.
4. **The main agent is told** through the existing results path. Each run is a job of its own (the
   subagent's id and the run's number), so the second result is told and none twice. The note says the
   user wrote to the subagent, with that message. Waking follows the existing setting and limits; a
   run you stopped wakes nobody.
5. **Refused, with the reason in the pane:** its provider is gone; no free place among the background
   children; its folder is gone; it ended before this version (nothing was kept).

Tests: turn tests for continue after completed, failed, stopped and a restart; twice in a row; while
the main agent works and while it is idle; both told exactly once, in order; a cut, a branch and a
delete meanwhile; a crash between steps; two windows' processes on one data folder; a live check with
the mock model. **Review focus:** exactly-once with several runs; one run at a time per subagent; the
request goes to the right provider with the right key; taint is never lost on the way back.

### CP12.4: The background line, the details card, the sidebar (M, built and reviewed)

1. **The line** replaces the strip above the composer: after the last message, plain, scrolling with
   the conversation: "Waiting on 1 subagent and 1 command" and their names; "Running" instead of
   "Waiting on" while the agent works. **Details** opens the list in place: a subagent's row opens its
   pane, a command shows its live output (`ProcessSnapshot::tail`), each with its own Stop. The
   line's **Stop** ends all it lists, and not the agent's turn.
2. A request that waits gets its own line above it: "2 subagents need approval", which leads to it.
3. **The thread details card** lists the subagents with their state and time, a click opens the pane.
   **The sidebar's row** shows how many run.
4. Commands keep their card in the conversation and do not go to the panel.

Tests: the line's words for each mix; Details with one and with eight; the end of the thread stays
pinned while the line grows; the sidebar's count.

### CP12.5: Subagents run in the background by default (M, built and reviewed) — window 2's last

1. **The default:** `delegate_task` returns at once unless it is given `background: false`, for a
   result the agent's very next step needs. The agent says what it started and ends its turn, or goes
   on with something else; the main composer is free. The editor agent still waits for them, as it
   cannot show them.
2. **The words and the behaviour change together.** The description (`prompts/tools/delegate_task.json`)
   says the new default. The implementer first finds out whether a thread from before the update still
   sends the old description; if so, a call without `background` still waits there (rule 6).
3. **Who relied on waiting:** the `athena-tools-guide` skill, and the bundled skills that delegate
   (`requesting-code-review`, `simplify-code`, `spike`, `systematic-debugging`,
   `test-driven-development`): each is read, and says `background: false` where its next step uses the
   result.
4. **One wake for a call:** an idle agent is woken when the last subagent of a call has ended, with all
   its results, not once for each. While it works it is told of each at its next step, as now. The
   limit of five wakes in a row stays. With waking switched off, the results wait for your next
   message, and the background line says so.
5. **The thread is not finished yet:** when the turn ends with subagents still running, its sidebar
   row says "Waiting", and the "turn finished" notification comes after the turn that reports the
   results. Without such a turn (waking is off, the limit is reached, you stopped them) it comes when
   the last subagent ends.
6. **Stop** in the main composer ends the agent's turn, not the subagents; the background line's Stop
   ends them. Retry, edit and branch switching stay blocked while they run, and the refusal names them.

Tests: turn tests for the default, for `background: false` and for a thread from before; three
subagents that end apart make one wake, also when one fails or is stopped; a message from the user
between two ends; waking off; the limit; Athena closed while they run; the notification comes once; a
live check with the mock model. For the phase: the visual check of every changed screen against the
reference images, both themes; the user guide's "Subagents" and "When background work ends";
`GAPS.md` 3.29 and 3.30; the `athena` skill; the user checklist. **Review focus:** exactly-once when a
call's results are held back for the others; no result waits for a subagent that never ends.

**Then release v0.5.14.**

### What the comparison found

Seen in Athena 0.5.12 (the user's app and theme, "Default Dark") beside t3code, in the snapshots, or in
the code. "Fixed in" names the checkpoint. Flaws 24 to 68 are from this repository's build with fake data
at `50081d9`: "Story" is a snapshot story, "Mock app" the running app with `--fixture`. Not looked at: the
diff page, 100% and 150% display scale, text sizes other than the stories'.

| # | Flaw | Where seen | Fixed in |
|---|---|---|---|
| 1 | The header and the details card say +1,038 for a folder whose diff panel says +2.9k: `repo_status` runs `git status` without `--untracked-files=all`, so files in new folders are not counted (`crates/core/src/git.rs`) | App, code | 12.6 |
| 2 | The palette's rows are 20 px high, not the 32 px they ask for: they may shrink in the list (`palette.rs`, no `flex_shrink_0`) | App, code | 12.6 |
| 3 | The palette's list does not follow the arrow keys: nothing scrolls to the selected row | Code | 12.6 |
| 4 | A tooltip stays over the menu its own button opened (model picker, permissions, sidebar filter), and over Settings | App | 12.6 |
| 5 | Threads started from t3code are titled `<t3_code_instructions>`: the title is the first line of the prompt, which that editor wraps (`provisional_title`, `crates/core/src/turns.rs`) | App, code | 12.6 |
| 6 | A failed subagent does not say why: opened, it shows its task only | App (a thread from the editor agent) | 12.6 |
| 7 | A real click on Maximize did nothing, twice; a double click on the title bar worked. Not explained: it may come from the simulated mouse, so it is checked by hand first. **Struck 2026-12-24:** the user clicked Maximize with a real mouse and the window maximized | App | struck |
| 8 | In the renamed title's field the text sits lower than the text beside it | Snapshot `thread-header` | 12.6 |
| 9 | A thread opened for the first time shows an empty page for a moment | App | 12.8 |
| 10 | "No project" has a speech bubble in the sidebar and an "NP" monogram in the header | App | 12.7 |
| 11 | The model is named in the title bar and in the message box | App | 12.7 |
| 12 | "Details: no room" at a window 1282 px wide | App | 12.8 |
| 13 | "Suggested: Python...cture; uv)": the cut takes the part that matters | App | 12.8 |
| 14 | "Skills loaded" has the brightest colour of the page | App | 12.8 |
| 15 | `-0` is red in the header and grey in the details card | App, snapshots | 12.7 |
| 16 | `/` lists 48 skills and the commands by name together, each skill with "[what to do with it]" | App | 12.9 |
| 17 | `@` shows the same command sign for file, folder, address and log, and terse notes ("git log") | App | 12.9 |
| 18 | The model picker shows raw names and repeats the provider on each row | App | 12.9 |
| 19 | The message box's text starts 7 px right of the paperclip under it; in t3code they line up | App | 12.9 |
| 20 | The hint is cut without an ellipsis in a narrow window ("type a message to queu") | Snapshot `composer-asks` | 12.9 |
| 21 | Every palette action has the same sign, a Mac's command key; the first entry of the palette is "Open command palette" | App | 12.10 |
| 22 | Menu icons almost touch their words; t3code leaves a clear gap | App, snapshot `thread-details` | 12.10 |
| 23 | On the welcome screen the "New endpoint" note touches the line under it | Snapshot `welcome` | 12.11 |
| 24 | A switch that is off can hardly be seen: its track has a contrast of about 1.07:1 with the card in both themes (measured; 3:1 is the usual least for a control) | Story `settings`, `athena-skills`, `athena-agents` | 12.6 |
| 25 | Settings ▸ Sandbox shows neither Off nor Low as chosen until one is picked: `defaults()` in `crates/core/src/config.rs` has no `terminal.sandbox`, though it acts as off | Mock app, code | 12.6 |
| 26 | In the file finder the highlight is as wide as the file's name, not the row (`panel/finder.rs`) | Story `file-finder` | 12.6 |
| 27 | A black strip stands behind the scrollbar of a long message in the message box, dark theme only | Story `composer` | 12.6 |
| 28 | A code block's language touches the left edge of its label in some blocks; in others it has its 8 px | Story `thread-navigator` | 12.6 |
| 29 | The palette finds any text that holds the letters in order: "tog" finds "Quick question about regex" (`palette.rs`, `fuzzy`, no lowest score) | Story, code | 12.6 |
| 30 | "A commands run in the sandbox may write here" | Mock app, code | 12.6 |
| 31 | The find bar covers the first message | Story `thread-find` | 12.6 |
| 32 | Light theme: the selected row is fainter than a row under the pointer. Dark: the hover of an icon button hardly shows | Story `list-row`, `sidebar`, `settings` | 12.7 |
| 33 | The chosen part of a two or three way choice is faint | Story `settings` | 12.7 |
| 34 | A tab cut at the edge has no ellipsis | Story `tab-bar` | 12.7 |
| 35 | "No project" without threads does not say "No threads yet", as other groups do | Story `sidebar` | 12.7 |
| 36 | Project signs are the first and the last letter (AA athena, EE engine), hard to recognise; a new project without a name shows "PT" | Mock app, story `project-dialog` | 12.7 |
| 37 | Paths and commands break after a slash or colon: "/ tmp", "C: \Users" | Story `thread-skills`, `welcome` | 12.8 |
| 38 | When a sent message is edited its text jumps and the bubble gets wider; cancel and send are tiny signs without words | Story | 12.8 |
| 39 | A read file shows `1\|# Notes`: the raw separator, not a column of line numbers | Story `thread-tools-lookup` | 12.8 |
| 40 | Fetched pages end in empty lines | Story `thread-tools-lookup` | 12.8 |
| 41 | A command is shown twice, in its row and in its card; its folder stands between command and output without a label; Python has the shell's `$` | Story `thread-tools-command`, `thread-live-output` | 12.8 |
| 42 | The agent's to-do list is shown as raw JSON | Story `thread-tools-agent` | 12.12 |
| 43 | "Compacting context" stays beside "compaction complete" when it is over | Story `thread-activity` | 12.8 |
| 44 | The reason in a retry notice is cut ("the model is overloa") | Story | 12.8 |
| 45 | The details card shows git's and PowerShell's error text as it came | Story `branch-selector`, `python-selector` | 12.8 |
| 46 | A cut in the middle leaves a gap after the ellipsis | Story `thread-details` | 12.8 |
| 47 | Attachments, text and paperclip start on three different lines | Story `composer` | 12.9 |
| 48 | Approval of a long change: "31 more lines" and "more of this change is left out than is counted here" contradict each other; "Agent says" shows raw backticks | Story `composer-asks` | 12.9 |
| 49 | The buttons of queued messages stand at a different place on every row | Story `composer` | 12.9 |
| 50 | The permission menu shows five signs, and names only the chosen one | Story | 12.9 |
| 51 | In a narrow window the model's name loses its useful end ("openrouter/ai..."); the picker is mostly empty with few models | Story | 12.9 |
| 52 | Searching the palette for "dark" finds nothing, though "Cycle theme" is there: actions have no other words to be found by | Mock app | 12.10 |
| 53 | In Settings the section headings stand 4 px right of the page title and the cards; text in fields starts 21 px in, in the project dialog 11 px | Story `settings` | 12.11 |
| 54 | The page title scrolls away and the close button then lies over the content | Story `settings` | 12.11 |
| 55 | Red filled buttons on every row (Memory, Archived threads, Staging), and a red "Archive" for a skill, which can be undone; Providers has a quiet "Remove" | Story | 12.11 |
| 56 | Settings ▸ Tools names each tool twice: "web_search, web_extract (web_search, web_extract)"; the note for all toolsets stands in the first one's row | Mock app, code | 12.11 |
| 57 | Staging: a 70 px hole above "What applying does"; names from inside ("skill: patch", "add, remove memory", `/dev/null`) | Story `athena-staging` | 12.11 |
| 58 | Explanations look like settings that have lost their control ("When changes count", "What applying does") | Story | 12.11 |
| 59 | A memory of several lines says its first line twice; "Blocked: content matches threat pattern(s): prompt_injection." does not say what to do | Story `athena-memory` | 12.11 |
| 60 | Usage: six numbers in four columns leave a hole; an error has no "Try again"; a share of 1% has the same bar as one of 5% | Story `usage` | 12.11 |
| 61 | Settings' list has 12 entries under one another without groups; in a low window the last ones are hidden and nothing says so | Mock app, story | 12.11 |
| 62 | On the Skills page the folders come before the skills | Story `athena-skills` | 12.11 |
| 63 | "Make default" stands greyed on the endpoint that is the default | Story `settings` | 12.11 |
| 64 | Confirm dialogs differ in title size, wording, quotes, button side and colour | Stories | 12.11 |
| 65 | "Give the project a name." appears at the bottom, and the field is not marked | Story `project-dialog` | 12.11 |
| 66 | A file of 12 lines shows a line 13; "224 bytes - 12 lines" where the rest of the app uses "·"; a skill's header is shown as code | Story, code | 12.11 |
| 67 | "also deletes the 1 later turn", "Applied 1 operation(s).", "18 message(s)"; "Colour" in Settings, "Color" in the project menu | Stories, code | 12.11 |
| 68 | At text size 20 a button's text almost touches its edge; the welcome screen's bottom row is not in line with the page in a narrow window | Story | 12.11 |

### CP12.6: The flaws found (L, built and reviewed), ships with window 1

Flaws 1 to 8 and 24 to 31, each with a test that fails before the fix.

- **1:** one count for the header, the card and the panel, so they cannot disagree. A file too large to
  read is not counted, and the card's tooltip says so. The cost of listing every new file is measured on
  a folder with thousands of them.
- **2 and 3:** the layout test asserts the row's height with more rows than fit, and the selected row
  in view after 30 presses of the down key. Every other list that scrolls is checked for both.
- **4:** opening a menu, a popover or a modal hides the tooltip and keeps it away until the pointer
  leaves the button: in `design/tooltip.rs`, not at each button.
- **5:** a wrapper block at the start of a prompt is skipped for the title and for the title model.
  Threads that already have such a title show their first real line instead; nothing is stored anew.
- **6:** the row and the pane say the reason. The implementer first finds where it is lost.
- **7:** struck. The user clicked Maximize with a real mouse on 2026-12-24 and it maximized, so nothing is
  changed.
- **24:** the track gets a token of its own with 3:1 against every surface it stands on, in each theme
  Athena ships. An imported theme that is too faint gets a border.
- **25:** a default of "off" in `defaults()`. Every other choice in Settings is checked for the same: none
  may show nothing.
- **26:** the row fills the list; the click area with it.
- **28:** first find why only some blocks lose the padding. The empty strip above the code goes too if it
  is the same cause.
- **29:** a word matches at the start of a word, or as letters close together; scattered letters no longer
  count. The file finder keeps its own rule.
- **31:** the conversation moves down by the bar's height.

**Review focus:** the count in an odd repository (no commit, a subfolder, ignored files); 5 never cuts
a user's own words.

### CP12.7: Sidebar, title bar, text weights, the contrast check (M, built and reviewed)

1. **The sidebar keeps its project groups**, one line per thread. Polished: icons, times and status on one
   right edge in each state (hover, selected, working, failed, waiting, pinned); the gap between
   groups; long titles; an empty project.
2. **"No project"** has one sign everywhere.
3. **The title bar** loses the model's name. Project, title, branch with its changes, Settings and Usage
   stay where they are. `-0` is grey everywhere.
4. **Weights:** medium for thread titles, buttons, chips, menu rows and row labels; answers and
   messages stay normal. As tokens in `design/tokens.rs`, so alike things cannot differ again.
5. **States:** hover, selected and chosen are three steps that grow in strength, the same in both themes
   (flaws 32, 33). Flaws 34 to 36 with them.
6. **A contrast check** that runs with the tests: every text colour against each surface it is used on
   (4.5:1), every control and state (3:1), in each theme Athena ships. What fails and stays is on a list
   with its reason. It keeps flaws like 24 from coming back.

### CP12.8: The conversation and the thread details card (L, built and reviewed)

1. **Under an answer:** icons for copy, retry, branch and the time, on hover and on keyboard focus, with
   the token line in the time's tooltip. They keep their place, so nothing moves. A failed or stopped
   turn keeps a visible Retry.
2. **The details card opens at any width:** beside the text where it fits, as now; else its button opens
   it over the conversation until a click elsewhere or `Esc`. "No room" goes.
3. **Its rows:** the Python row says name and version first and keeps the rest for the tooltip.
4. **Opening a thread:** the old one stays until the new one can be drawn, so there is no empty page. If
   that takes longer than 150 ms, the page changes and says it is loading.
5. **Quiet lines:** "Skills loaded" in the muted colour, lit on hover; one gap between a tool row and the
   text around it.
6. **Tool cards** (flaws 37, 39 to 41): a command once, in the row while closed and in the card while open;
   its folder labelled, and only when it is not the thread's; line numbers in a gutter; no empty lines at
   the end; no break inside a path or a command where it fits on the next line.
7. **Editing a message** keeps its place, width and text position; "Cancel" and "Send" are words (38).
8. **Notices** (43 to 46): the gap after an ellipsis goes; one compaction line that changes when it is done; a reason is never cut, it
   wraps; an error in the details card says in a sentence what to do, with git's own text under "Details".

### CP12.9: The message box (L, built and reviewed) — window 3's last

1. **Model picker:** Favourites (a star on each row) and Recent on top, then the others under their
   provider's name. The endpoint's readable name where it gives one, with the raw name in the tooltip
   and found by the search. Favourites and recents live in `native-ui.json`. The effort column stays.
   The same list is used for subagents and in Settings.
2. **`/`:** Commands first, then Skills, with headings; skills used recently first. The hint about what to
   write shows only after a skill is picked. A search still covers both, best match first.
3. **`@`:** an icon and a plain note for each kind ("A file", "The last commits").
4. **Edges:** attachments, text, hint and paperclip start on one line (flaws 19, 47); a hint that does not
   fit ends in an ellipsis. Queued messages have their buttons in one column (49).
5. **Permissions:** each mode with its name and one line on what it asks (50).
6. **A narrow window** cuts the provider's part of a model's name, not the end (51).
7. **Approval of a long change** (48): one line, "Showing 40 of 71 lines", or "Showing the first 40 lines"
   when the rest is not known, and "Open whole change" where Athena has it.

**Then release v0.5.15.**

### Fixes in v0.5.16 (outside the checkpoints; user, 2026-12-26)

1. **A background command's card stays folded** when it starts and while it runs; only a click unfolds it. A
   command the agent waits for still opens by itself on its output (CP10.3).
2. **Skills and Subagents in the thread details** are split rows with a pop-up list, as the branch and the
   Python environment are, with the same actions as before (`thread/item_menu.rs`).
3. **The Diff tab is a list, or one file.** The accordion of diffs under the list, the divider and the
   remembered height (v0.5.2) are gone; a file opens in the list's place with a way back, inline
   first, side by side by a button (`panel/diff.rs`).
4. **The Diff tab has the Files tab's folder menu,** with a choice of its own per thread (`diff_folders` in
   `native-ui.json`), starting at the agent's folder. Another folder's list holds only what changed in it.
5. **No "Athena" at the top left,** in the sidebar and in the title bar.
6. **A quieter icon gradient:** the top goes from `#2d2d2e` (Zed's, Q2) to `#1f1f20`; the user picked it
   from two darker variants and a lighter one.

**The rule from it:** any row of the thread details with things under it is such a row (`thread/selector.rs`)
with such a list; nothing unfolds inside the card. It holds for window 5 too: the to-do list (CP12.12, step 1).

### CP12.10: The new-thread screen, the palette, menus (M) — window 4

1. **New thread:** a row under the message box with the folder and the branch. The folder opens the
   project list, the branch the branch list. The mode stays in the message box. The details card opens
   from its button.
2. **The palette:** an icon of its own for each action; "New thread in ..." first, no entry for the
   palette itself; recent threads before anything is typed; a line of keys at the bottom. Actions are also
   found by other words: "dark", "light" and "theme" find Cycle theme (flaw 52).
3. **Menus:** one gap between icon and word, one row height, one place for the shortcut
   (`design/menu.rs`).

### CP12.11: Settings, Usage, Files, dialogs and wording (L)

Flaws 23 and 53 to 68.

1. **Settings' frame:** title and close button stay in place while the page scrolls; title, headings and
   cards on one left edge; one inset for text in every field. The list in groups (App, Models, Agent,
   Data), with a fade where more lies below.
2. **Rows:** an explanation is a line of text under its heading, not a row. Tools named once, in words, with
   the tool names in the tooltip. Skills before their folders. No greyed "Make default" on the default.
3. **Destructive actions:** quiet on a row, red only in the dialog that asks. What can be undone is never red.
4. **One confirm dialog** (`design/`), used everywhere: title as a question, what is lost, Cancel and the
   verb at the right. An error stands under its field, and the field is marked.
5. **Staging and Memory** in the user's words: "Change to the skill release-checklist", "Two changes to
   memory"; diffs without git's header lines. A blocked memory says why and what to change.
6. **Usage:** the six numbers in a grid without a hole at each width; "Try again" on an error; bars true
   to their share.
7. **Files:** no line number past the last line; a skill's header as a small table; "·" as everywhere.
8. **Wording:** one helper for plurals, "Colour" everywhere, straight quotes. A test finds "(s)" in the
   interface's text. Messages the model reads are not changed (rule 6).

**Not released on its own:** it goes out with window 5 as v0.5.17 (user, 2026-12-29).

### CP12.12: Beyond t3code: the agent's work, easier to read and use (L, built and reviewed) — window 5

Proposals of the planner, open to the user. "t3code" says what it has of each.

1. **The to-do list as a checklist** (flaw 42): the tool's card shows the steps with their state, and the
   latest list stands in the details card as a row, "3 of 7", that opens the steps as a pop-up list (the rule
   of "Fixes in v0.5.16"). Then further than t3code, which has the second
   part: while a turn runs, the step at work is named in the "Working for" line.
2. **Addresses in a command's output** can be clicked, and a background command that prints a local address
   gets "Open" in the background line. t3code lists found servers in a panel; Athena needs only the
   address in the output. Only `http` and `https`, opened in the browser on a click, never by itself.
3. **Long blocks:** code and output over about 20 lines are folded with "Show all 214 lines"; a switch for
   line wrap beside Copy, remembered.
4. **Errors in plain words** in the conversation: what happened, what Athena did (retried, moved to the
   fallback), what the user can do, as a button where there is one ("Open Providers", "Retry"). The raw
   text under "Details", with Copy.

**Review focus:** a page or a tool cannot make a dangerous link; a folded block is found by Find in thread.

### CP12.13: Beyond t3code: find your way, undo a slip (L, built and reviewed)

Proposals too.

1. **The next thread that needs you:** a key and a palette action go to the next thread that waits for an
   answer, then to failed, then to finished ones. The sidebar's top shows their number, and a click does
   the same. t3code has keys for threads 1 to 9 only.
2. **The palette searches what was said:** thread text under a heading "In threads", with the line found; a
   pick opens the thread at that place. The store's search index exists (`crates/store/src/search.rs`):
   a new `athena_core` call, no schema change. It runs off the interface's thread, after a short pause in
   typing.
3. **The context meter by the message box:** a small ring from 70% on, its numbers in the tooltip, and
   "Compact now" on a click.
4. **Undo instead of a question** for what can be brought back: archiving a thread or a skill, removing a
   project from the list, discarding a queued message. A toast says what happened, with "Undo" for 8
   seconds. What cannot be brought back still asks first.
5. **Usage by day as a chart:** the last 30 days as bars, days without calls in their place, cost and tokens
   to choose from; the table stays under it.
6. **File tree:** new and changed files are marked as in the diff (colour and letter), folders with a dot.
7. **The start page** lists the five last threads and "New thread", not only "Pick a thread to continue".

**Review focus:** Undo after a restart, after a second action, and when the thread began to run.

### CP12.14: Every screen in every state (L, built and reviewed) — window 5's last

The last look, once the rest is in. A list of every screen and its states (empty, loading, full, too long,
failed, waiting, disabled, hover, focus, selected) in both themes, at three window widths and at text
sizes 12, 14 and 18. The gallery gets a story for each state that has none. A fresh reviewer looks at each
image beside t3code's and writes down every flaw in alignment, spacing, colour, wording and cut text.
Each is fixed, or listed in `GAPS.md` with the reason. Settings, Usage, the Files tab, the welcome screen
and toasts are in it; the diff page is not.

Two helps are built first:

- **An alignment check** over the element dump: in each story, left edges, row heights and gaps that differ
  by 1 to 4 px from their neighbours' are listed. It would have found flaws 19, 47 and 53.
- **A replay that is true to a turn:** with `--fixture --dev` a sent message is not shown and there is no
  Stop button while the turn plays (the fake backend says nothing runs). Not a flaw of the app, but such
  a run cannot be judged by eye.

Rendered at 100% and 150% display scale too, which the look of 2026-12-24 left out.

Done when a second fresh reviewer finds nothing new. The user guide and its shortcuts page, the
`athena` skill and the user checklist follow the changed screens in the checkpoint that changes them.

**Then release v0.5.17** (windows 4 and 5 together).

### Decisions for Phase 12 (user, 2026-12-24)

- Never `xhigh` effort on an Opus model, never `max` on any model.
- Sonnet, or a lower effort, wherever the difficulty allows it (2026-12-25).
- One Subagents tab, the list then the detail, and not t3code's tab for each subagent.
- A message to a subagent that has ended continues it, also after a restart.
- The main agent is told the new result, and may be woken for it by the existing setting.
- The panel does not open by itself.
- The composer is text only.
- The background line moves to the end of the conversation, as in t3code.
- A command's output is read under Details, not in the panel.
- Approvals and questions can be answered in both places.
- Subagents run in the background by default, and the main agent's turn ends meanwhile, as in t3code
  (CP12.5).
- A wider polish follows the subagents (CP12.6 to CP12.14); the diff page is left out for now.
- The plan takes in what a look at every state with fake data finds, and improvements beyond t3code. Which
  of those in CP12.12 and CP12.13 are wanted was the user's to say (said on 2026-12-29: all of them).
- The sidebar keeps its project groups, not t3code's list by time.
- Under an answer: icons on hover. A failed turn keeps its Retry.
- The details card opens over the conversation where it does not fit beside it.
- The model picker gets favourites, recents and readable names, not t3code's provider column.
- The model's name leaves the title bar; Settings and Usage stay at the top right.
- Medium weight for titles and controls, normal for messages and answers.
- `/` lists commands first, then skills; no `$` for skills.
- The new-thread screen gets a row with folder and branch.
- Every row of the thread details with things under it is a split row with a chevron and a pop-up list, like the
  branch's and the Python environment's (2026-12-26).
- A background command's card opens on a click only (2026-12-26).
- v0.5.16 is those two fixes; window 4 ships as v0.5.17 and window 5 as v0.5.18 (2026-12-26; changed on
  2026-12-29, below).
- Every proposal of CP12.12 and CP12.13 is wanted (2026-12-29).
- Window 4 is built but not released: windows 4 and 5 ship together as v0.5.17 when window 5 is done, and there
  is no v0.5.18 (2026-12-29).

### Planner's choices, open to the user's change

- Left out of t3code's design: "Open in main view", the hover cards, stopping everything on Stop.
- The panel of models before subagents start (CP11.23) stays, above the main composer.
- The agent can still ask to wait (`background: false`), as with `mode: "wait"` in t3code.
- One wake for all subagents of a call (CP12.5, step 4). t3code wakes its agent at the end of each
  (`OrchestratorMcpService.ts`, `completionWake`), which can give a turn that only says the others
  still run.
- A message in the pane while a request waits declines it (CP12.2, step 5), as t3code does.
- What a continued subagent changes in files is undone with its original call.
- A continued subagent's conversation is kept as long as its thread, with no limit by age.
- The flaws (CP12.6) ship with window 1, before the rest of the polish.
- The token line under an answer moves into a tooltip (CP12.8, step 1).
- Project signs become the first two letters, or the first of two words (AT athena, SR scratch-repo), not
  t3code's first and last (CP12.7). The names of the signs' tests change with it.
- The first improvements to drop, if window 5 is too much: the start page, the file tree's marks, the
  usage chart.

## Phase 13: Visuals, context and control (v0.6.0)

**Planned 2026-12-30.** The user's list of 18 points for **one release, v0.6.0**; only the HTML half of point 5 comes later, as
[Phase 14](#phase-14-html-in-the-conversation-after-v060) (user, 2026-12-30). The windows below are places
to stop, try the app and merge into `main`; nothing is released before the last checkpoint. It starts from `main` once
Phase 12 is merged (CP12.14 and v0.5.17): several points change what CP12.10 to CP12.14 built. Read against
t3code `b96074c89`, Zed `a83ce671` and OpenCode `7c9f1257`, all of 2026-12-29. No schema change (rule 4).

### The user's list, and where each point went

| # | Point | CP |
|---|---|---|
| 1 | File tree coloured by git status, as in Zed | 13.6 |
| 2 | Live Markdown in the message box, as in Zed | 13.7 |
| 3 | Thicker `Esc` and Enter hints on the approval buttons | 13.1 |
| 4 | Tokens of one turn under its answer, adding up to the context meter; an honest tok/s | 13.2 |
| 5 | SVG and HTML in the conversation, and a `visualize` tool | 13.12; HTML: 14.1 |
| 6 | The agent reads and changes Athena; MCP | 13.13, 13.14 |
| 7 | Preview of attached files in the right panel | 13.6 |
| 8 | A click on a turn's file or "Open diff" opens the right diff | 13.3 |
| 9 | Subagents and Skills rows as single buttons | 13.1 |
| 10 | Files and Diff buttons show their two halves when selected too | 13.1 |
| 11 | Remove a skill from a thread | 13.11 |
| 12 | "Open in editor" opens the folder chosen in the Files tab | 13.1 |
| 13 | Git actions under Push | 13.8 |
| 14 | Questions numbered, answered with Send | 13.4 |
| 15 | The right panel reaches the top, in the conversation's colour | 13.5 |
| 16 | A project's name from its folder; own monograms | 13.1 |
| 17 | See everything the model is given; edit the system prompt | 13.9, 13.10 |
| 18 | Agent and permissions under the message box | 13.5 |

### What the look at the code found

- **Tokens (4).** `Usage` in `crates/native/src/thread/work.rs` adds up the whole prompt of every request of a turn, so
  one turn with ten tool calls counts the conversation ten times. The numbers live only while the turn is on
  screen: a reopened thread has none. So the sum could never be the meter, whatever the label said. Leaving
  out cached tokens does not repair it: providers report caching differently, or not at all, and drop caches.
- **tok/s (4).** `seconds` in `CoreEvent::Usage` runs from the start of the request (`crates/core/src/turns.rs`): the
  connection and the wait for the first token are in it.
- **Diffs (8).** `turn_context` in `crates/native/src/thread/model.rs` always takes the newest turn, whichever block was
  clicked. "Open diff" sends no path, and no path means the agent's own folder (`crates/native/src/panel/folders.rs`). In
  another repository the turn's starting commit is dropped, so the diff shows all uncommitted work there.
- **Questions (14).** `CoreBridge::clarify` asks a call's questions one by one as separate requests; the interface is
  never told how many there are.
- **Message box (2).** GPUI Kit colours text only in its code editor, not in the text area that carries our skill and file
  chips. 1.2.0 is the same, so upgrading from 0.10.0 does not help.
- **HTML (5).** A WebView2 window lies above everything GPUI draws: menus and dialogs would open behind it (Phase 14).
- **MCP (6).** The runtime has a client (`crates/runtime/src/mcp.rs`); nothing in the app configures it (GAPS 3.1).
- **System prompt (17).** The user's `SOUL.md` already replaces the identity (`crates/prompts/src/system.rs`), and no
  screen says so. `/context` prints estimates by group, without the text.

### Checkpoints

| CP | Window | What | Size | Implement (effort) | Review (effort) |
|---|---|---|---|---|---|
| 13.1 | 1 | Small interface fixes | M | Sonnet 5.6 (medium) | Sonnet 5.6 (high) |
| 13.2 | 1 | The tokens of a turn, and tok/s | M-L | Opus 5.6 (high) | Opus 5.6 (high) |
| 13.3 | 1 | A turn's files open the right diff | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 13.4 | 1 | Questions: how many, and Send | S-M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 13.5 | 2 | The right panel to the top; agent and permissions under the message box | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 13.6 | 2 | Attached files in the panel; the file tree's colours | M | Sonnet 5.6 (high) | Sonnet 5.6 (high) |
| 13.7 | 2 | Live Markdown in the message box | L | Opus 5.6 (high) | Opus 5.6 (high) |
| 13.8 | 2 | Git actions | M-L | Sonnet 5.6 (high) | Opus 5.6 (high) |
| 13.9 | 3 | The context window: everything the model is given | M-L | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 13.10 | 3 | Editing the system prompt | M | Sonnet 5.6 (high) | Opus 5.6 (high) |
| 13.11 | 3 | Removing a skill from a thread | M | Opus 5.6 (high) | Opus 5.6 (high) |
| 13.12 | 4 | `visualize`, and SVG in the conversation | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 13.13 | 4 | The agent reads and changes Athena | L | Opus 5.6 (high) | Opus 5.6 (high) |
| 13.14 | 4 | Settings for MCP servers | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |
| 13.15 | 4 | Everything together; release v0.6.0 | M | Sonnet 5.6 (high) | Opus 5.6 (medium) |

In number order, with these ties: 13.10 and 13.11 build on 13.9, 13.11 also on 13.2. A second lane
is possible for 13.8 and 13.14, which share few files with the others.

### CP13.1: Small interface fixes (M) — window 1

1. **Key hints (3).** The approval buttons draw `Esc` and `↵` as 60% text in the smallest size (`Button::hint`). They
   become key caps with medium weight, and Enter an icon with the stroke of the other icons. Every button with a
   hint gets it: approvals, questions, dialogs. Contrast at least 4.5:1 on the primary button as well.
2. **Subagents and Skills rows (9)** in the thread details: one button, one highlight; the chevron stays as a sign. To-dos the
   same, being the same row. Rows whose halves do different things (branch, Python, Open in, Push) stay split.
3. **Files and Diff buttons (10).** On a selected button the half under the pointer gets a third, stronger fill, a token of
   its own. Same rule for every split button that can be selected.
4. **"Open in editor" (12)** opens the folder chosen in the Files tab's menu, for all entries of that menu, the shortcut and
   the palette. With no choice made: the primary folder. The tooltip names the folder.
5. **New project (16).** With an empty name, the primary folder's name is used, and shown as the field's placeholder as soon as
   there is a folder. Without either, the dialog still asks for a name.
6. **Monogram (16).** The icon choices get "Letters": one or two characters (letters, digits or one emoji), kept with
   the project's icon. Empty is today's automatic one.

Tests: layout and snapshots of each in both themes; a project with no name and two folders; letters in Greek and an
emoji. **Review focus:** the third fill can be told apart in both themes; names that are only a drive (`C:\`).

### CP13.2: The tokens of a turn, and tok/s (M-L)

The rule, in one sentence: **a turn's number is what it added to the context: the meter after it minus the meter before
it.** So the numbers add up to the meter by definition, with any provider and any cache.

1. **One meter.** Its value is the last main request's input plus its output, without reasoning that is not sent back.
   Thread details, the ring, `/context` and the turn numbers all read it from one function in `athena_core`. Subagents,
   titles, reviews and other side calls never move it.
2. **A list of steps per thread,** in a side file (`turn-usage.json`): turn, compaction, removed skill (13.11) or changed
   prompt (13.10), each with the meter after it. A turn's number is the difference to the step before. Written when a turn ends in
   any way (finished, stopped, failed), so a restart changes nothing.
3. **What is shown.** Under the answer: `3.1k tokens · 48 tok/s`, always readable and nothing else about tokens. The
   tooltip has the exact number, tokens written, time, and for the first turn how much of it is system prompt and tools. "N sent in
   total over K requests" goes everywhere.
4. **When the context shrinks,** the notice says so: "Context compacted · −60k". The sum still holds.
5. **Special cases:** editing a sent message (CP11.17) removes the steps of the turns it removes. Threads from before v0.6.0 start
   with one step, "earlier turns", and old answers show no number. A provider that reports no usage gets an estimate, marked "about". After
   a change of model the next number may be off or negative, since models count differently; the tooltip says so.
6. **tok/s:** for each request the time from its first token to its last, measured where the stream is read
   (`crates/llm`, `InferenceStats`), reasoning and tool calls included. A turn's rate is all its written tokens over the
   sum of those times. Waiting, retries, tools and approvals are not in it. An answer that came in one piece has no rate and counts
   on neither side. The Usage page and `generation-stats.json` use the same measure.

Tests: a property test over random turns, compactions, edits and failures: **sum of steps = meter**, also after a reload; a
mock provider that waits 3 s and then streams 100 tokens in 2 s gives 50 tok/s, also with a tool call of 5 s; providers that
report cached tokens inside, beside and not at all. A live check script with the mock (`scripts/perf/`). **Review
focus:** find a path that moves the meter without a step. This has been "fixed" several times: the review tries it on a
real thread of ten turns or more and writes both columns into the note.

### CP13.3: A turn's files open the right diff (M)

1. `OpenDiffTab` carries the turn that was clicked, its files, and the folder. `turn_context` no longer guesses the newest.
2. **A click on a file** opens its folder in the Diff tab, on that turn, scrolled to the file.
3. **"Open diff"** opens the folder that holds the turn's files. When they lie in several folders, the block lists them
   under each folder's name, and each has its own "Open diff".
4. **The starting commit per repository** is kept for each folder a turn changed, so another repository shows the turn's
   changes and not all uncommitted work. A turn without one says "Showing all uncommitted changes".
5. A file outside every folder of the project opens in the Files tab. A file changed again by a later turn says so.

Tests: three turns, a click on each; two repositories; a worktree; a folder inside another; a deleted and a renamed file; a
reload in between. **Review focus:** no click may show another turn's changes without saying it.

### CP13.4: Questions: how many, and Send (S-M)

1. The questions of one call reach the interface together. The title reads "Question 2 of 3"; a single question has no number.
2. **Choosing only selects.** Click, digit and Space mark an answer; Send, or Enter, confirms it and goes to the next. On the last
   question Send sends them all. Back returns to an earlier one with its answer kept.
3. Skip answers one question with nothing. `Esc` keeps its meaning (`Escape` twice from the text field).
4. Answers go to the agent as a list, not as text split at commas: today a choice with a comma in it becomes two.
5. The same in the subagent's pane. The editor agent still gets one question at a time.

Tests: five questions with keyboard only; back and change; choices with commas; the panel closed and the thread switched
halfway; the time limit. **Review focus:** no answer lost, none sent twice.

### CP13.5: The right panel to the top; agent and permissions under the message box (M) — window 2

1. **The panel (15)** starts at the window's top edge, as the sidebar does, with its left border over the whole height and the
   conversation's background colour. Its tabs are in the title bar's row (40 px, as now); the free part of that row moves
   the window.
2. **The buttons,** as in t3code (`ChatView.tsx`, `PanelLayoutControls.tsx`): with the panel open, thread details, Usage and Settings
   stand at the right end of the conversation's header, left of the panel. The panel's own toggle stays at the far right, beside
   the caption buttons, so it is in the same place open and closed. The move follows the panel's animation.
3. The session tabs and the title end where the panel begins. In a narrow window the header's buttons stay and the
   title is cut.
4. **Under the message box (18)** is a row without a frame: agent at the left, permissions at the right, in small muted text as
   t3code's `ComposerContextPermissions.tsx`. On the new-thread screen it is the row of CP12.10: folder, branch and agent
   left, permissions right. In the box remain attach, context ring, model and Send.
5. The menus open upwards; shortcuts are unchanged. The subagent's pane shows its model there and has no permissions.

Tests: layout at three widths, panel open, closed and at its limits, sidebar open and closed; text size 18. **Review
focus:** dragging, snapping and double click on the title bar; no button inside a drag area (see the header of
`crates/native/src/titlebar.rs`). Checklist for the user: Windows' snap layouts with the panel open.

### CP13.6: Attached files in the panel; the file tree's colours (M)

1. **A click on an attachment (7)** opens it in the right panel, in the message box and in sent messages: text and code,
   Markdown, SVG, and pictures (PNG, JPEG, GIF, WebP, BMP, ICO). It is the Files tab's view with the file's name and "Attached",
   without a place in the tree. A pasted picture and a file from outside the project work too.
2. **Any other kind** (PDF, Office, archives, sound, video) asks: "Athena cannot show this file. Open it in the default app?" with
   Open and Cancel. For programs and scripts that Windows would run, the button is "Show in folder" and nothing is started.
3. Chips get hover, focus and Enter; the x stays its own button. A file that has gone says so.
4. **Names in the file tree (1)** take the colour of their state, as in Zed (`entry_git_aware_label_color` in
   Zed's `editor` crate, `items.rs`): conflict, deleted, modified, new or untracked, ignored (dimmed). A folder has the strongest state inside it.
   CP12.13's letters and dots stay. The selected row keeps the colour. Colours come from the theme's tokens, also for imported Zed
   themes, with the contrast check.

Tests: each kind of file; a file of 50 MB; a `.lnk`, `.bat` and `.exe`; a repository in the middle of a merge. **Review
focus:** the read of an attachment only opens files the user attached, not any path in a message.

### CP13.7: Live Markdown in the message box (L)

As in Zed's agent message editor: **the marks stay and the text is styled while typing.** What is seen is what is sent.

1. **Styled:** headings (weight, not size), bold, italic, strikethrough, inline code, links, quotes, list marks, and fenced code with
   the colours of its language. Marks are muted.
2. **How:** GPUI Kit's text area gets a list of styled ranges from us. The first step decides between a small change to a copy of
   `gpui-base` 0.10.0 (recorded in `vendor/SOURCES.md`, rule 1) and drawing in our own element, and writes the reason in
   the note. An upgrade of the Kit is not part of this.
3. **Unchanged:** skill and file chips, `/` and `@`, ghost text, undo, IME, screen reader, copy and paste, drafts. Line height does not
   move while typing.
4. **Continue a list:** `Shift+Enter` in a list starts the next item; on an empty item it ends the list.
5. The same in the editor of a sent message and in the subagent's pane. Settings gets a switch, on by default.
6. Parsing is incremental or off the thread; with 100,000 characters pasted, a key press stays within a frame (a frame
   test like the big diff's).

Tests: chips inside bold and code; half-typed marks; Greek with IME; undo over a chip; a paste of 100,000 characters. **Review
focus:** the text sent is byte for byte the text typed; caret and selection beside chips.

### CP13.8: Git actions (M-L) — window 2's last

1. **The Push row** becomes a split row: the left half does the most useful thing now, the chevron opens the list **Commit…, Push,
   Pull, Fetch**. The main action follows t3code's order (`GitActionsControl.logic.ts`): changes: Commit; ahead: Push; behind:
   Pull; else Fetch. An action that is not possible is greyed and its tooltip says why.
2. **Commit…** opens a dialog: branch, files with check boxes and line counts, a message, "Commit" and "Commit and push".
   "Write a message" fills the field from the changes with the title model; nothing is generated without the click. Hooks run; their
   output is shown when they fail.
3. **Pull** only fast-forwards. If the branches have parted it says so and offers "Ask Athena", which puts a request in the message
   box. No merge, rebase, force push or stash by itself.
4. **Fetch** is new in `athena_core`, like pull: off the UI thread, with a time limit, Cancel, and no hidden password prompt
   (`GIT_TERMINAL_PROMPT=0`; Git Credential Manager's window may open). Credentials are masked in errors.
5. **Folders:** the actions are for the folder the thread details show; a project with several repositories names it in the dialog
   and the toast.
6. A push asks once more only on the default branch. The two-click "Click again to push" goes. While a turn runs in the folder, Commit
   warns and Pull waits.

Pull requests are not in the list. Tests against local bare repositories: every state, a rejected push, a failing hook, a
detached head, no remote, a new branch. **Review focus:** nothing uncommitted can be lost; only ticked files are committed, with
what was staged before left as it was. GAPS D2 is closed.

### CP13.9: The context window: everything the model is given (M-L) — window 3

OpenCode's **Raw** window, without the overview tab before it
([reference/opencode](reference/opencode/README.md)).

1. **Opening it:** a click on the Context row in the thread details or on the ring by the message box, "Show context" in the
   palette, and `/context`. "Compact now", which the ring opened since CP12.13, is a button in the window and on the row.
2. **At the top:** filters All, System, Tools, Messages; "25 parts · 20k of 200k"; a bar with every part by its share, in the
   colour of its kind. Hover names a part, a click selects it.
3. **The list:** groups with count and sum.
   - *System:* identity, each guidance, each context file (`AGENTS.md`…), skills list, memory, environment.
   - *Tools:* one row per tool, not OpenCode's single block; MCP tools under their server.
   - *Messages:* each message, thought and tool call. One row holds a call's input and output and counts both.
     A loaded skill's text is a row of its own.
4. **The right side:** name, where it comes from ("from `AGENTS.md`", "loaded by the agent"), tokens, previous and next, Copy;
   then the exact text. Tool calls have All, Input, Output. Pictures are shown. A switch between plain text and rendered Markdown.
5. **Search** over names and text, with the arrow keys walking the list.
6. **True to the request:** the parts come from the code that builds the request, not from a second copy of it. What a compaction
   removed is not there. Before the first message it shows what the thread would start with.
7. Tokens of a part are estimates ("about"); the total is the meter's (13.2). The difference is shown as "not assigned", never
   spread over the parts.
8. Texts are fetched when selected; the list is virtual. A running turn updates it without moving the selection.

A new typed call in `athena_core` gives the list, a second one a part's text. Tests: **the parts put together are the
request the mock provider received**, for a thread with skills, pictures, a compaction and a subagent; 3,000 messages. **Review
focus:** that test, and that no provider key can appear.

### CP13.10: Editing the system prompt (M)

1. **Where:** Edit on a part in the context window, and a page "System prompt" in the settings (group Agent). The page lists the parts
   in their order with tokens and "Changed".
2. **What:** the identity and Athena's guidance texts, each on its own, and a field "Your own instructions" that is added after them. That
   field comes first on the page: it is enough for most wishes and survives updates.
3. **Not editable, with the reason beside it:** texts the app itself depends on (the marks for steering and background results, the
   rules of plan mode), and what is made anew each time (tools, skills, memory, environment). These link to the place where they are
   changed. Approvals and the sandbox are code, not prompt: no edit weakens them, and the page says so.
4. **Kept** as Markdown files in the data folder; the existing `SOUL.md` is the identity's. Each part has "Reset to Athena's text" and shows the
   difference. When an update changes the original of an edited part, the page says so and shows both.
5. **Which threads:** new ones. An open thread whose prompt is older says so in the context window, with **"Use in this
   thread"**. It asks first: "The next reply reads the conversation (about 84k tokens) once without the cache." It waits
   for the turn to end and is a step of 13.2.
6. The agent cannot change these files or this page (13.13).

This is the second exception to rule 6, on the user's click only; `AGENTS.md` is changed with it. Tests: an old thread's prompt
stays byte for byte until the click; an empty identity; a reset; the file changed outside the app. **Review focus:** the cache of
threads that did not ask for the change; prompts of subagents.

### CP13.11: Removing a skill from a thread (M) — window 3's last

1. **An x** on each row of the Skills list in the thread details, on hover and keyboard focus, with its own highlight. Also "Remove"
   on a skill's row in the context window.
2. **It asks:** "Remove the skill *release-checklist* from this thread? Its text (about 2.9k tokens) is taken out of the
   conversation. The next reply reads the conversation once without the cache." Cancel, Remove. The skill itself is not deleted, and the
   dialog says so.
3. **The text goes at once** (user, 2026-12-30): wherever it stands in the conversation (attached by the index, named by the user, read
   with `skill_view`) a line takes its place: "The user removed this skill from the thread. It was not needed: do not
   follow it or load it again unless asked." Tool calls keep their results, or providers refuse the conversation.
4. **It stays away:** the index does not attach it again in this thread and `skill_view` answers with that line. When the user names it
   (`/name`), it is back. Kept per thread in a side file.
5. **In the conversation** a notice like the compaction's: "Skill release-checklist removed · −2.9k". The meter falls
   at once by the estimate and is exact after the next reply (a step of 13.2).
6. **While a turn runs** it is removed when the turn ends, and the row says so.
7. **Learning:** the removal is a signal for the review and the curator (`crates/runtime/src/signals.rs`): this skill did not fit this
   request. One removal changes no skill by itself.

This is the third exception to rule 6, on the user's click only. Tests: all three ways in, twice in one thread, a skill in a
`/plan`, after a compaction, after editing an earlier message, reload, a failed save. **Review focus:** `replace_messages`
must not lose or reorder anything; the thread as the user reads it is unchanged but for the notice.

### CP13.12: `visualize`, and SVG in the conversation (M) — window 4

1. **The tool** `visualize`: `title`, and an SVG as `content` or `path`. New threads only (rule 6). Not for
   subagents or the editor agent. Allowed in plan mode, since it changes nothing; a path follows the path policy.
2. **In the conversation** it is shown at full text width above the reply, without a tool card around it: the title, and on hover
   Copy, Save as…, Source, and Open in the panel.
3. **SVG** is drawn by Athena itself (`resvg`, already in `Cargo.lock`), without scripts and outside references as in the file view
   (`svg_without_references`), sharp at every scale and theme.
4. **Theme:** the tool's description gives the model names for the colours (background, text, muted, border, six chart
   colours), as t3code does (`packages/shared/src/htmlRender.ts`). The picture follows a change of theme.
5. **Its answer to the model** has the size drawn and any error, so it can repair a broken drawing, and says not to describe what the
   user already sees.
6. **The nudge:** a short guidance in the system prompt, only when the tool is there: use it unasked when a picture says it better
   (structure, flow, comparison, numbers over time, a layout), not for what two sentences or a table say.
7. **Fenced blocks in a reply:** a complete `svg` block is shown as a picture with a switch to its source. An `html` block stays
   code, as today.
8. HTML is left out, and the tool's description says so. Phase 14 adds it as a second kind.

Tests: a broken and a huge SVG, one with a script and an outside picture; both themes; a reload; a thread with 50 of them. **Review
focus:** limits on size and memory. A check with a real model on ten prompts: how often it draws, and whether it should have.

### CP13.13: The agent reads and changes Athena (L)

Built-in tools over `athena_core`, not an MCP server: same process, typed, and approvals as for any tool. They
are found through `tool_search`, so they cost no context until used.

1. **Read, without asking:** the threads (title, project, state, date), one thread's messages in pages, the projects, the settings.
   `session_search` stays for searching.
2. **Change, with a question:** a new thread (project, model, first message), a message to a thread, stop, rename, archive and bring
   back, move to a project; a setting. The question shows what changes, "Default model: A → B", in words from the settings page.
   Yolo does not ask, plan mode refuses, the others ask.
3. **Settings the agent may touch are a list of permitted ones.** Each setting in the schema says "change", "read" or "never", and a new
   one is "never" until someone decides; a test checks that each has a value. **Never, in any mode:** provider keys and addresses,
   MCP servers, permissions, sandbox, allowed commands, trusted folders, the system prompt, and the review's own switches.
4. **No runaways:** a thread made by the agent cannot make or message threads itself, never has more permissions than its maker, and is
   marked "Started by …". At most five in a turn. Deleting is not offered.
5. **Text from another thread is data:** if that thread had read outside content, this one counts as having read it too (taint).
6. **On screen:** a row in the conversation, "Renamed thread …", with a link; the sidebar and settings follow at once.
7. The seam is a trait in the runtime that the core implements, as `UserBridge` is. The bundled `athena` skill describes the tools.

Tests: a turn test for each tool and mode; every "never" setting tried; a message to a running, archived and removed thread. **Review
focus:** ways around the list (a file edit of the config, a second thread, an imported setting).

### CP13.14: Settings for MCP servers (M)

1. **A page "MCP servers"** (group Agent): each server with its state (connected, connecting, off, failed with the reason) and number of
   tools; Add, Edit, on and off, Reconnect, Remove.
2. **Add:** a command with arguments, folder and variables, or an address with headers; or paste the usual JSON (`parse_servers`).
   "Test" connects and lists the tools before saving. Before a command runs the first time, the dialog shows it whole.
3. **Tools** can be switched off one by one. "Trust results" explains what it does and is off.
4. **Secrets** in variables and headers are masked, never logged and not in the agent's reach.
5. New tools reach new threads (rule 6); the page says so. A server that fails does not hold up a turn.

Tests with a small server in the test folder, over stdio and HTTP: crash, slow start, two servers with the same tool
name. **Review focus:** child processes end with the app. GAPS 3.1 is closed.

### CP13.15: Everything together; release v0.6.0 (M) — the phase's last

1. Every new screen in every state, as in CP12.14: both themes, three widths, text sizes 12, 14 and 18, at 100% and 150%, by a
   fresh reviewer beside the t3code, Zed and OpenCode references.
2. **One long thread by hand** with the live build and a real model: a visual, a question with three parts, a removed skill, a
   changed prompt, a compaction, a restart; after each step the turn numbers are added up and compared with the meter.
3. The user guide (a new page for visuals and one for the context window and system prompt; modes, settings, shortcuts, panes),
   `FEATURES.md`, `GAPS.md`, `docs/ARCHITECTURE.md`, `docs/PITFALLS.md`, the module table, the `athena` skill, `AGENTS.md` (rule 6 and
   the status), `THIRD_PARTY_NOTICES.md`.

**Then release v0.6.0**, when the user says so.

### Decisions for Phase 13 (user, 2026-12-30)

- Everything ships in one release, v0.6.0, except HTML in the conversation, which moves to Phase 14.
- The context viewer is OpenCode's Raw window, opened directly; no overview tab.
- Edits of the system prompt reach new threads; an open thread has a button for it that says what it costs.
- A turn's tokens are what it added to the context, first turn with system prompt and tools; compaction has its own line.
- The agent reads threads and settings freely and asks before changes; keys, permissions and the sandbox are out of its reach.
- MCP: a settings page for outside servers. Athena is not an MCP server itself.
- Markdown in the message box as in Zed, with the marks visible.
- Removing a skill takes its text out at once, after a question.
- Subagents and Skills in the thread details are single buttons. This changes the decision of 2026-12-26 for them.

### Planner's choices, open to the user's change

- To-dos follow Subagents and Skills as a single button.
- The token line is always readable under an answer; CP12.8 had moved it into a tooltip.
- With files in several folders, a turn's block has one "Open diff" for each folder.
- Pull only fast-forwards; no pull requests in the menu, though t3code has them.
- Send confirms one question at a time, and the last Send sends them all.
- Deleting threads is not offered to the agent, not even with a question.
- If the release gets too large, the first to leave: 13.14.

## Phase 14: HTML in the conversation (after v0.6.0)

**Planned 2026-12-30**, first as part of Phase 13 and moved out of v0.6.0 the same day (user). It builds on CP13.12: `visualize`, its place
in the conversation and its theme colours are there, for SVG only. It is a phase of its own because it needs a
browser engine inside Athena, the one thing in the list that may not work as wanted.

| CP | Window | What | Size | Implement (effort) | Review (effort) |
|---|---|---|---|---|---|
| 14.1 | 1 | HTML in the conversation | L | Opus 5.6 (high) | Opus 5.6 (high) |

### CP14.1: HTML in the conversation (L)

A sharp **picture in the conversation, live on a click** (user, 2026-12-30). The engine is WebView2, which Windows 11 has, through
the crate `webview2-com`.

1. **The proof first** (two days at most): a hidden WebView2 draws a page in Athena's process and gives a
   picture at 100% and 150%, 728 px wide and up to 4,000 px high; a live one sits over the timeline, follows its place and closes. The
   note says what it costs in memory and time. If the live view in the conversation does not hold up, live is in the right panel only; if
   the picture fails, the user decides.
2. **The picture:** drawn off screen, one page at a time, kept in the data folder by content, width, scale and theme, with a limit on
   the folder's size. While it is made, a placeholder of the right height, so the conversation does not jump.
3. **Live:** a click makes it interactive in place; `Esc`, a click elsewhere, scrolling it out of view, or any menu or dialog that
   would open over it turns it back into a picture. "Open in the panel" shows it large and live. One live view at a time.
4. **Closed in:** no network, no file access, no navigation, no downloads, no permissions, no new windows, no bridge to Athena, and a
   profile of its own that keeps nothing. A link opens in the browser under the thread's link rules, on a real click. The
   tool's description says that everything has to be inside the page.
5. **A page that hangs** is stopped after a time limit without holding up Athena; errors in its console go into the tool's answer.
6. **Without WebView2:** the source, with "Open in browser".

Tests: the closed doors one by one with a hostile page (fetch, form, `window.open`, `file://`, endless loop, endless
height); live view with scrolling, resizing, theme change, two screens with different scales. **Review focus:** the closed doors, and
that no process is left behind.

It also adds `html` as a second kind of `visualize` (new threads only, rule 6) and "Show" on an `html` block in a reply. With it go
the user guide's page on visuals, the size of the installer, and a start on a machine without WebView2. The release number is
decided when it is done.

### Decisions for Phase 14 (user, 2026-12-30)

- HTML is a picture in the conversation and live on a click.
- It is not part of v0.6.0.

### Planner's choices, open to the user's change

- No network: a page that loads a chart library from the web will not work, and the model is told so.
- `html` blocks in a reply stay code until "Show" is clicked; only `visualize` shows a page by itself.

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
- 2026-12-22: Phase 11's unstarted checkpoints replanned with the user's new list: five more windows,
  v0.5.8 to v0.5.12 (CP11.6 to CP11.26). v0.5.7 had shipped "Open in default app" on its own.
- 2026-12-30: Phase 13 planned from the user's list of 18 points, for v0.6.0 (Phase 13's decisions);
  HTML in the conversation is moved out of it, to Phase 14.
