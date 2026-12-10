# Athena's native interface, phase by phase

What each phase of [README.md](README.md) built, the last being Phase 9. Checkpoint by
checkpoint history is in the git log (`native p<N> cp<x>: ...`), and the phase's working note is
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
| 9 | Athena: rename, one app, docs, user guide, installer | done 2026-12-10 (CP9.1 to CP9.5 built and reviewed; not merged, not released: v0.5.0 proposed) |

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

---

## Decisions (user)

- 2026-11-17: GPUI stays the framework; Zed themes keep working. Structure and look follow t3code.
  Depend on Zed as little as possible (GPUI only, through GPUI Kit). Visual checks favour text over
  screenshots. The finished app ships as v0.5.
- 2026-12-09: the Phase 9 decisions above (Athena, clean break, one app, the ACP agent kept, a
  standalone NSIS installer).
