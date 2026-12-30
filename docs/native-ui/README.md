# Athena's native interface

The design doc of the interface as built: `crates/native`, package `athena`, binary `athena.exe`,
with `athena-gallery.exe` beside it (every component and screen on fake data). It is the only
interface of Athena: one Rust process, GPUI on Windows, over the application layer
`crates/core` (`athena_core`). Read it before changing the code, and keep it true.

| File | What it is |
|---|---|
| [README.md](README.md) | This file: goal, decisions, architecture, what came from t3code, the dev loop |
| [PHASES.md](PHASES.md) | What each phase built, and Phase 9 (Athena: rename, one app, docs, user guide, installer) |
| [reference/t3code/README.md](reference/t3code/README.md) | The t3code screenshots the look was measured against |

Read [AGENTS.md](../../AGENTS.md) first; its ground rules apply here. Status (2026-12-11): Phases 0
to 9 are built (the user's trial of Phase 8 ended: "these are fine, leave as is"; Phase 9 made it
Athena), and the app shipped as **v0.5.0** on 2026-12-10, followed by **v0.5.1** the same day (text sizes,
a context window per model) and **v0.5.2** on 2026-12-11 (scrolling, the diff divider, Auto by
default, editor detection, menus, turn notifications, the Delta theme; see
[CHANGELOG.md](../../CHANGELOG.md)). Phase 10 (the backlog from real use) shipped as v0.5.4 and
v0.5.5; Phase 11's first window (CP11.1 to CP11.5) shipped in v0.5.6, its second (CP11.6 to CP11.10)
in v0.5.8, and its third (CP11.11 to CP11.16) came out as v0.5.9 (2026-12-23);
its fourth (CP11.17 to CP11.20) came out as v0.5.10 (2026-12-23);
its fifth (CP11.21 to CP11.23) came out as v0.5.11 (2026-12-24);
its sixth and last (CP11.24 to CP11.26) came out as v0.5.12 on 2026-12-24.
Phase 12 (subagents in the right panel, and a polished interface) is done (2026-12-30): its first window
(CP12.6, CP12.1, CP12.2) came out as v0.5.13 on 2026-12-25; its second (CP12.3, CP12.4, CP12.5) came
out as v0.5.14 on 2026-12-25; its third (CP12.7, CP12.8, CP12.9) came
out as v0.5.15 on 2026-12-26. v0.5.16 (2026-12-26) is six fixes outside the checkpoints (PHASES.md, "Fixes in
v0.5.16"); its fourth window (CP12.10, CP12.11) and its fifth and last (CP12.12 to CP12.14) came
out together as v0.5.17 on 2026-12-30.

## The goal

"What if t3code had been built by the Zed team." A native Windows app in Rust:

- **t3code's structure:** projects and their threads in a left sidebar, the conversation in the
  middle, a composer at the bottom, a right panel with tabs (diff, files), a command
  palette, settings in a large modal with its own navigation. Same density and restraint, same
  shadcn-style controls (zinc neutrals, 8 px radius, Lucide icons).
- **Zed's qualities:** instant (no spinner for anything local, no layout shift, smooth scrolling of
  long conversations), keyboard-first (every action has a name, a keybinding and a palette entry),
  excellent text (crisp, selectable, real highlighted code), themes in Zed's JSON format.
- **Athena's own features** as first-class screens: memory, skills, the curator and review, staging
  (writes waiting for the user), budgets, provider fallbacks, usage and the request ledger.

It is built for a local coding and agent harness on the user's own machine, against an
OpenAI-compatible endpoint. Nothing hosted, no accounts.

## Decisions

| Decision | Choice | Why |
|---|---|---|
| UI framework | **GPUI**, through **GPUI Kit** (`gpui-kit` / `gpui-component`, Apache-2.0) | GPUI is built for an editor: text, long lists and highlighting are its strength. GPUI Kit adds inputs, virtual lists, tables, resizable panels, menus, popovers, markdown with highlighted code, themes, AccessKit accessibility and UI test support, in the shadcn look t3code uses. |
| Dependencies | `gpui-kit` and the GPUI snapshot crates it pins (`gpui-pre*`) from crates.io, pinned to exact versions (`=x.y.z`) and upgraded on purpose; no other Zed code anywhere | The one exception to "copy, never depend" (AGENTS.md); the pins are recorded in `vendor/SOURCES.md`. |
| Layout and behaviour | t3code's (MIT, `apps/web/src`), copied as structure, sizes and tokens, never as code | The closest existing app to the use case. |
| Backend access | **In process**, through `athena_core`: typed calls and one event stream, no JSON, no protocol | Views never call the runtime. |
| Data | One data folder, `%APPDATA%\athena`; `sessions.db` schema frozen; new data in side files (`native-ui.json`, `projects.json`, ...) | Changing the schema is a decision of its own (AGENTS.md). |
| Platform | Windows only | Nothing here is tested elsewhere. |

Other choices that hold across the app: fuzzy matching is a crates.io matcher; logging is `tracing`; Inter is bundled and
Consolas is used for code (`theme/fonts.rs`; Inter's variable build, one family for every weight); text and controls keep their contrast in
every shipped theme (`theme/contrast_tests.rs`); themes are Zed theme JSON files read by our own
code (`theme/zed.rs`) and mapped onto t3code's tokens (`design/tokens.rs`), with t3code's light and
the bundled Delta as the light and dark defaults (t3code's dark until v0.5.2) and the user's folder
`<data>/themes/` watched while the app runs.

## Architecture

```
athena.exe
  main thread: GPUI app, one window, Workspace view
    app frame (title bar, palette, keymap, toasts)   app.rs workspace.rs titlebar.rs palette.rs keymap.rs
    session tabs over the thread (off by default)  tabs/  workspace_tabs.rs
    Sidebar (projects, threads)                      sidebar/
    ThreadView (timeline, header, details card)      thread/
    Composer (input, menus, approvals, questions)    thread/composer/
    RightPanel (tabs: diff, files, subagents)        panel/
    Settings modal and first-run welcome page        settings/  onboarding.rs
    design layer over GPUI Kit                       design/  theme/
         | calls (async, on the tokio runtime)        ^ typed events (channel)
         v                                            |
    app model: the one place that calls the core     model/
         |
  tokio runtime: athena_core::Core
    sessions, turns, approvals and questions, git review, files, attachments,
    settings, skills, memory, staging, curator, usage, commands, export
         |
    athena_runtime, athena_tools, athena_memory, athena_store, athena_prompts, athena_llm, athena_agent
```

- **`athena_core`** (`crates/core`) is the application layer: logic with typed inputs and outputs,
  Rust errors, and `Core::subscribe()` for the typed `CoreEvent` stream. It also owns the lock that
  stops two instances using one data folder. `Core::start` is the one call a front end makes after
  `Core::new` (background jobs, the curator, the auto-archive sweep).
- **`crates/native/src/model/`** is the only code that calls `athena_core` (`backend.rs`), or a
  fake with `--fixture` (`fixture.rs`). Views read entities and send operations through it; the
  same seam in each screen (`panel/backend.rs`, `settings/backend.rs`) has a fixture twin, which is
  what the layout tests and the gallery run on.
- **Threads.** GPUI owns the main thread and its executor; the runtime needs tokio. `Core` holds a
  tokio handle: views call it through the model and get results back through GPUI's `cx.spawn`.
  Runtime events arrive on one channel that a GPUI task drains into the models. File, git,
  SQLite and process work from an async path goes through `spawn_blocking` (AGENTS.md).
- **State.** One GPUI entity per concern (the thread list, one per open thread, the panel, the
  settings screen). UI state that survives a restart (sidebar width, open tabs, collapsed projects,
  drafts, theme, text size and density) is the side file `native-ui.json` (`ui_state.rs`), written
  debounced.
- **Design layer** (`crates/native/src/design/`): buttons, icon buttons, list rows, panels, badges,
  kbd, tooltips, toasts, empty states, tokens (`tokens.rs`: colours, radius, the control sizes
  20/24/28/32 px, text size and density), accessibility names and focus rings (`a11y.rs`), motion
  (`motion.rs`: use it for any animation; things stay still when hidden, with Windows' "Show
  animations" off, and in snapshots), the shape every menu and list shares (`menu.rs`: 28 px rows,
  corners concentric with the menu's; GPUI Kit's menu is copied in `kit_menu/` so its rows follow
  it), the mouse wheel's rules (`scroll.rs`: an overlay occludes, a
  scroll area inside another uses `scroll_area`) and the drag handle between two parts
  (`resize.rs`), the one question asked before something is done (`confirm.rs`), a text field's
  box (`field.rs`), and the "Details" toggle (`details.rs`) that the approval panel, the note
  about untrusted content and a failed turn put the rest behind. Views use these components with the token scale,
  so most misalignment cannot happen.

### The Zed half, concretely

- Every user-visible action is a GPUI `action!` with a name; the palette lists them with their
  keybindings; keybindings live in one table (`keymap.rs`).
- No loading state for local data: lists render from what the core already has; only model calls
  show progress.
- The timeline is a virtual list with variable heights (`thread/scroller.rs`); streaming appends
  without re-laying out earlier messages; the scroll stays pinned to the bottom unless the user
  scrolls up.
- Monospace for code, paths and commands; text selects inside every message, code block and tool
  card; every message and code block has a copy button. Selection does not span messages.
- Panels resize with exact handles and remember their size; nothing jumps when a panel opens.

## What came from t3code

Layout, sizes, colours and behaviour were read from t3code (`apps/web/src` in its repository) and
rewritten in Rust; no code is copied. A native module that follows a t3code file cites it in its
header (`//! t3code: \`apps/web/src/components/Sidebar.tsx\` (...)`). Paths below are relative to
`apps/web/src`.

| Screen | t3code source | Native module |
|---|---|---|
| App frame, sidebar layout | `components/AppSidebarLayout.tsx`, `components/ui/sidebar.tsx` | `workspace.rs`, `titlebar.rs` |
| Sidebar | `components/Sidebar.tsx`, `components/sidebar/SidebarThreadRow.tsx`, `components/sidebar/SidebarProjectFolderHeader.tsx`, `components/ThreadStatusIndicators.tsx` | `sidebar/` |
| Thread header | `components/chat/ChatHeader.tsx`, `components/BranchToolbar.tsx`, `components/GitActionsControl.tsx` | `thread/header.rs`, `thread/header_data.rs`, `thread/head.rs` (the `HEAD` watch) |
| Thread details card | `components/chat/ThreadDetailsCard.tsx`, `components/chat/ThreadDetailsPanel.tsx`, `components/chat/ThreadDetailsUsage.tsx`, `components/chat/OpenInPicker.tsx` | `thread/details.rs`, `thread/details_tip.rs`, `thread/change_kinds.rs`, `thread/selector.rs` (the split row and its popover), `thread/branch_menu.rs` (the branch list; Zed's branch picker, not t3code's), `thread/python_menu.rs` (the Python environment list; Zed's toolchain selector), `thread/new_thread.rs` (CP12.10: the new-thread screen's folder and branch row and its card; `components/BranchToolbar.tsx`), `thread/item_menu.rs` (v0.5.16: the list of the skills and of the subagents). **Any row with things under it is a split row with such a list** (user, 2026-12-26): nothing unfolds inside the card. Its Subagents part: `components/chat/ThreadRelationshipsControl.tsx` |
| Timeline, markdown, tool cards | `components/ChatView.tsx`, `components/chat/ChatCanvas.tsx`, `components/ChatMarkdown.tsx`, `components/CommandBlock.tsx`, `components/chat/WorkLog.tsx`, `components/chat/TimelineWorkGroupRows.tsx`, `components/chat/ChangedFilesTree.tsx` | `thread/` (`view.rs`, `model.rs`, `markdown.rs`, `skill_chip.rs` (the skills of a sent message as chips, and the "Skill loaded" line), `tools.rs`, `work.rs`, `cards.rs`, `turn_actions.rs` (CP12.8: what stands under an answer; `components/chat/TimelineAssistantRows.tsx`), `edge.rs` (the one left edge every row starts on), `delegations.rs`, `subagent.rs`, `model/subagents.rs` (the thread's subagents: which there are, what each did, the core's events), `subagent_row.rs` (the line of each; `components/chat/V2LifecycleRow.tsx`), `subagent_view.rs` (the timeline of one, for the right panel; `components/chat/SideThreadPane.tsx`), `retry.rs` (the row of a failed request that is tried again; no t3code source), `model/processes.rs` (CP11.24: background commands told to their cards), `now.rs`, `now_details.rs` (CP12.4: the line under the last message that names what runs, with its Details, and the line of the requests that wait; `components/chat/ThreadNow.tsx`, `components/chat/ThreadActivityBanners.tsx`, `components/chat/BackgroundWorkDetails.tsx`), `background_line.rs` (CP11.25: the line that says the agent was told of a background job; `components/chat/WorkLog.tsx`), `model/editing.rs` (a sent message edited in place: which one, and what the rows do; Zed's behaviour, no t3code source), `ansi.rs`, `diff.rs`, `scroller.rs`, `blocks.rs` (CP12.12: long code and output folded, the line wrap switches; `components/chat/MarkdownCodeBlock.tsx`, none for the fold), `links.rs` (CP12.12: the addresses in a command's output; `terminal-links.ts`), `todo.rs` (CP12.12: the to-do list's steps and marks; `components/PlanSidebar.tsx`), `failure.rs` (CP12.12: a failed turn in plain words; no t3code source)) |
| Message navigator | `components/chat/TimelineMinimap.tsx`, `components/chat/MessagesTimeline.logic.ts`, `components/chat/timelineMinimapItems.ts` | `thread/navigator.rs` |
| Session tabs over the thread | none (t3code has none; Zed's pane tab bar and preview tab, behaviour only) | `tabs/` (`model.rs` the open tabs, `bar.rs` the bar, `tests.rs`), `workspace_tabs.rs` (the workspace's side) |
| Find in the thread (`Ctrl+F`) | none (t3code has none; the look of the file finder) | `thread/find.rs` (the search: `athena_core`'s `find.rs`) |
| Right-click menus, selection | `components/ui/menu.tsx` | `menu.rs`, `select.rs`, `design/menu.rs` (the shape of every menu), `design/kit_menu/` |
| Moving things (ring, shine, dots) | `index.css`, `lib/visibleAnimation.ts` | `design/motion.rs` |
| Composer | `components/chat/ChatComposer.tsx`, `components/chat/ComposerCommandMenu.tsx`, `components/chat/ComposerBanner.tsx`, `components/chat/ComposerAttachmentStrip.tsx`, `components/chat/ComposerPendingUserInputPanel.tsx`, `components/chat/ChildThreadApprovals.tsx`, `components/ContextChip.tsx` | `thread/composer/` (`view.rs`, `model.rs`, `mention.rs`, `suggest.rs`, `attach.rs`, `strip.rs`, `drop.rs`, `ask.rs`, `panel.rs`, `models.rs` (the panel of subagents' models; no t3code source), `child.rs` and `model/child.rs` (the same view and model as a subagent's composer in the right panel; `packages/client-runtime/src/sideThread.ts`); `editor.rs` and `model/edit.rs`: the same view and model as a sent message's editor), `notify.rs` |
| Count on the taskbar icon | none (t3code sets no badge) | `taskbar/` (`icon.rs` the picture, `os.rs` the Windows calls); what counts: `sidebar/data.rs` `need_you` |
| Right panel, diff, files, subagents | `components/RightPanelTabs.tsx`, `components/chat/ThreadSubagentsPanel.tsx`, `components/chat/SideThreadPane.tsx`, `rightPanelStore.ts`, `components/DiffPanel.tsx`, `components/diffs/DiffFileTree.tsx`, `components/files/FilePreviewPanel.tsx`, `components/files/ProjectFilePicker.tsx` | `panel/` (`mod.rs`, `diff.rs`, `files.rs`, `folders.rs`, `tree.rs`, `viewer.rs`, `finder.rs`, `fs.rs`, `subagents.rs` (the Subagents tab: the list, and one subagent with its composer or, once it has ended, a bar: `components/chat/ProviderSubagentBar.tsx`)) |
| Command palette | `components/CommandPalette.tsx` | `palette.rs` |
| Settings, usage | `components/AppRouteModal.tsx`, `routes/_chat.settings.tsx`, `components/settings/SettingsSidebarNav.tsx`, `components/settings/settingsLayout.tsx`, `components/usage/` | `settings/` (`mod.rs`, `pages.rs`, `spec.rs`, `render.rs`; `settings/usage/`; About's update row: `updates.rs`, its state in `model/update.rs`; Import threads: `import.rs`, its run in `model/import.rs`) |
| Empty and first-run states | `components/NoProjectsHero.tsx`, `components/NoActiveThreadState.tsx`, `components/onboarding/` | `onboarding.rs`, `sidebar/empty.rs` |
| The question before something is done, a text field's box | `components/ui/alert-dialog.tsx`, `components/ui/input.tsx` | `design/confirm.rs` (CP12.11: settings, sidebar, the Diff and Files bars, the branch list, Retry and Send anyway), `design/field.rs` (settings' fields and the project dialog's name) |
| Tokens | `index.css`, `components/ui/button.tsx` | `design/tokens.rs` |

**What Athena keeps from t3code:** the frame, sidebar, thread view, composer, right panel tabs,
command palette, settings modal, usage page, toasts and shortcuts, the control
sizes, `--radius: 0.5rem`, the zinc palette as the default light and dark theme, Lucide icons.

**What it leaves out:** other providers and accounts, pull requests and issues, the browser and
device panels, voice, share links, worktree-per-thread environments, and the user's own terminal
(t3code's drawer and tab were built in CP6.3 and removed in CP11.6).

**What it adds** (no t3code counterpart): the Memory, Skills, Agents, Staging and Review results
pages (`settings/athena/`), a new thread's agent in the composer (CP11.26), budgets and the request ledger, fallbacks, auxiliary models, toolsets and
the sandbox in the settings pages, and the `/` commands from `athena_core`'s catalog.

## The dev loop

Most of the pain in an earlier GPUI app was round trips: change, rebuild, look, repeat. Checks run
cheapest first, and images are small, rare and looked at by a subagent (about one token per 750
pixels: a 400x200 crop is about 100, a full window about 2,800).

1. **Layout assertions** (text, every change). The `dev` feature compiles in the element dump:
   `.probe()` names an element, and a test asserts on the dump of the last frame through
   `crates/native/src/testing.rs`: same row, same height, inside, no overflow, colour, hovered or
   focused state. They run in `cargo test -p athena`.
2. **Image snapshots.** `athena-gallery` registers each component and screen as a story
   (`crates/native/src/gallery/mod.rs`); the snapshot tests render each story off-screen (GPUI's
   headless wgpu renderer with the real DirectWrite text, no window), crop it, and compare with the
   baselines in `crates/native/snapshots/`. A difference writes `.actual.png` and `.diff.png` into
   `target/claude/snapshots/`; only those are looked at. `check.ps1 -Update` accepts them.
   For a look at every screen and state at once there is `scripts/native/renders.ps1`, with the
   alignment check over the element dump (`dev/align.rs`; docs/TESTING.md, "Renders for a looker").
3. **A subagent looks at the images** and answers in text ("row 3: icon 2px below the label"), so
   images never enter the orchestrating session. A diff is accepted only after a verdict of
   "expected: what changed and why".
4. **The user's checklist**, numbered, at the end of a UI-affecting change: what only a person can
   judge (feel of hover, scrolling, animation, the title bar's snap layouts, DPI changes).

```powershell
powershell -NoProfile -File scripts/native/check.ps1            # build, layout tests, snapshots, names and docs checks
powershell -NoProfile -File scripts/native/check.ps1 -Update    # accept the rendered snapshots
powershell -NoProfile -File scripts/native/a11y-check.ps1       # Windows UI Automation names of our own instance
```

- The scripts build into `target/claude`, never the user's `target/debug`, and run with
  `ATHENA_HOME=target/native-test`. Captures and dumps are of **our own instance only**, never the
  user's app or `%APPDATA%`; only stop processes whose path is under `target\claude`.
- `athena.exe --fixture` runs the app on the fake backend (no data folder needed). With `--dev` a
  sent message plays the recorded turn (`model/replay.rs`): the message is shown, **Stop** ends the
  turn, and a queued message runs after it. `--dev`,
  `--dev-provider`, `--dev-send` and `--dev-answer` drive a turn against a mock provider;
  `--theme`, `--quit-after` and `--no-stream` do what they say. A build with `--features dev`
  writes the element dump with `--dump <file>` (half a second after start) or F12
  (`layout-dump.txt` in the data folder).
- `crates/native/fixtures/` holds a turn recorded from the real core, used by the thread stories.

More: [docs/TESTING.md](../TESTING.md) section 6 (how to write a layout check, a story, how to
accept and review a snapshot, what cannot be tested headlessly) and
[docs/PITFALLS.md](../PITFALLS.md) ("Native UI": GPUI and GPUI Kit surprises, most of what goes
wrong is in it). The architecture of the other crates is in
[docs/ARCHITECTURE.md](../ARCHITECTURE.md).

## Risks that remain

| Risk | What we do |
|---|---|
| GPUI Kit or GPUI changes its API | Exact pins; an upgrade is its own commit, with the gallery and snapshots as the check |
| Windows-specific GPUI behaviour (IME, DPI, the custom title bar, focus) | Layout tests where headless allows it; the rest is on the user's checklist |
| Selecting text across messages | Not built: selection works within a message; copy buttons per message and per thread |
| The headless renderer breaks with a GPUI update | Fall back to capturing our own on-screen instance |
