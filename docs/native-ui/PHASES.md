# Hermes native, phase by phase

The implementation plan for [README.md](README.md). Read that first, then `AGENTS.md`,
`docs/ARCHITECTURE.md`, `docs/TESTING.md` and `docs/PITFALLS.md`.

Each phase ends in something the user can try, with tests green and docs true. Phases split into
**checkpoints**, run like the backend phases ([docs/backend/PHASES.md](../backend/PHASES.md), *How
the work is run*): one model implements up to the checkpoint and stops without committing; a fresh
reviewer reviews, fixes and commits as `native p<N> cp<x>: ...`. Don't start a checkpoint before the
previous one is committed. Within a checkpoint, do the steps in order. Which model does what is in
*How the work is run* below; the `checkpoint` skill reads it from there.

When the whole plan is done, the app ships as **v0.5**.

Rules that matter most here:
- **Before Phase 0, the user confirms the rule changes** in README.md (*Rule changes*), and
  `AGENTS.md` is updated to match.
- **Never touch the user's app or data.** Build with `CARGO_TARGET_DIR=target/claude`. The native
  app under test runs with `HERMES_RS_HOME=target/native-test`; captures are of that instance only.
- **The Tauri app keeps working** through every phase: `cargo test -p hermes-desktop`, the ACP
  tests and the `scripts/perf/*-check.mjs` live checks stay green.
- **`crates/app` keeps building** until Phase 9 removes it (ground rule: `cargo build --workspace`).
- **Views never call the runtime.** They call `hermes_core` through the app's models.
- **No Zed code in `crates/native` or `hermes_core`.** GPUI only through `gpui-kit`.
- **Cite t3code** in the header of each module that copies a layout:
  `//! t3code: \`apps/web/src/components/Sidebar.tsx\` (thread rows, status dots)`.
- **Every checkpoint that adds UI** adds layout assertions, gallery entries and approved snapshots,
  and ends with a numbered checklist for the user.

Sizes: S ≈ a day, M ≈ 2–4 days, L ≈ a week or more (agent-days, rough).

---

## Phase map

| # | Phase | Size | Depends on |
|---|---|---|---|
| 0 | Spike and dev loop: GPUI Kit on Windows, layout dump, snapshots, gallery — ✅ 2026-11-18 | M | — |
| 1 | `hermes_core`: the backend's application layer, extracted from `crates/desktop` — ✅ 2026-11-18 | L | — |
| 2 | Design system and app frame: themes, tokens, design layer, window, palette, keymap — ✅ 2026-11-19 | M–L | 0 |
| 3 | Sidebar: projects and threads — ✅ 2026-11-19 | M | 1 (CP1.1), 2 |
| 4 | Thread view: timeline, markdown, tool calls, streaming — ✅ 2026-11-24 | L | 3 |
| 5 | Composer: input, mentions, commands, attachments, model, approvals, questions — ✅ 2026-11-25 | L | 4 |
| 6 | Right panel: diff, files, terminal — ✅ 2026-11-25 | L | 1, 4 |
| 7 | Hermes screens: settings, memory, skills, staging, usage, import — ✅ 2026-12-01 | L | 1, 2 |
| 8 | First run, polish, accessibility, installer — CP8.1 built, reviewed and released (v0.4.5) 2026-12-01; the user's trial found 39 things, built and reviewed as CP8.2 to CP8.9 (2026-12-09, `native/p8-trial`, not merged); open for the trial | M | 3–7 |
| 9 | Athena: retire the Tauri app and the old code, rename, docs, user docs and skill (CP9.1 to CP9.5, user's decision 2026-12-09) | S–M | 8 + user's decision |

Phases 0 and 1 are independent and can run at the same time (different crates). Phases 6 and 7
can run in parallel once 4 is done.

---

## How the work is run: models, checkpoints, sessions

Same protocol as the backend plan (orchestrator, implementer, reviewer, progress notes, lanes;
[docs/backend/PHASES.md](../backend/PHASES.md), *How the work is run*), run by the same
`checkpoint` skill with these differences:

| | Backend plan | This plan |
|---|---|---|
| Worktree | `..\hermes-rs-p<N>` | `..\hermes-rs-n<N>` |
| Branch | `backend/p<N>-<slug>` | `native/p<N>-<slug>` |
| Progress note | `docs/backend/progress/phase-<N>.md` | `docs/native-ui/progress/phase-<N>.md` |
| Commit | `backend p<N> cp<x>: …` | `native p<N> cp<x>: …` |
| Tests at a checkpoint | the checkpoint's | the checkpoint's, plus `scripts/native/check.ps1` (from CP0.2 on) |

### Why mix models (what it saves and what it doesn't)

Choosing a cheaper model doesn't use fewer tokens; it makes each token cheaper (Sonnet 5.5 is
half Opus 5.5's price per token, Haiku 5.5 a fraction of Sonnet's; plan usage limits weigh models
the same way). What uses fewer tokens is structure:

- **Fresh subagents with small contexts** instead of one long session that carries everything it
  ever read. Each implementer and reviewer starts from the plan, the progress note and the diff.
- **A thin orchestrator.** It lives for a whole phase, so it is the session whose context grows
  longest: it reads only reports of under 300 words, never diffs or code. That is why it runs on
  Sonnet: long-lived and routine.
- **Precise checkpoints.** Files, steps and tests named in the plan mean less exploring.
- **Text before images** (README, *The dev loop*).

Where a cheap model backfires: hard work done by a weaker implementer comes back with problems the
Opus reviewer then rewrites, paying for the work twice. So hard checkpoints are implemented by
Opus, and the reviewer is a fresh Opus by default.

### Roles and models

- **Orchestrator: Sonnet 5.5.** The session the user talks to; runs the `checkpoint` skill.
- **Implementer:** per the table below. Sonnet for most; **Opus** where the work is design-heavy,
  touches GPUI or Win32 internals, or is concurrency; **Haiku** only for small, mechanical
  checkpoints with tests that pin the result.
- **Reviewer:** a fresh **Opus** subagent, except where the table says Sonnet (small checkpoints
  implemented by Haiku).
- **Visual check: Haiku 5.5**, between implementer and reviewer, on any checkpoint whose
  `check.ps1` reports snapshot differences. It looks at the `*.diff.png` / `*.actual.png` crops
  only and writes a verdict per image ("expected: new hover colour", "unexpected: label clipped")
  under the checkpoint in the progress note. The reviewer reads the verdicts, not the images, unless
  one says "unexpected". At a phase's **last** checkpoint, a **Sonnet** visual check looks at each
  new screen once (cropped, both themes) against its t3code reference.

| Checkpoint | Implement | Review | Why |
|---|---|---|---|
| CP0.1 GPUI Kit spike | **Opus** | Opus | Unknown API, a go/no-go verdict |
| CP0.2 Dev loop | **Opus** | Opus | Element tree internals, Windows capture |
| CP1.1 Core, sessions, turns, events | **Opus** | Opus | Concurrency, event plumbing, three front ends |
| CP1.2 Workspace features | Sonnet | Opus | Mechanical moves behind CP1.1's pattern |
| CP1.3 Settings and Hermes features | Sonnet | Opus | Same |
| CP2.1 Themes and tokens | Sonnet | Opus | Data mapping |
| CP2.2 Design layer and frame | Sonnet | Opus | Components on GPUI Kit; title bar is the risky part |
| CP3.1 Sidebar (Phase 3 is one checkpoint) | Sonnet | Opus | |
| CP4.1 Timeline and markdown | **Opus** | Opus | Virtual list, streaming, incremental markdown: the hardest view |
| CP4.2 Tool calls and work log | Sonnet | Opus | |
| CP4.3 Header | Sonnet | Opus | |
| CP5.1 Input and sending | Sonnet | Opus | |
| CP5.2 Mentions, commands, attachments | Sonnet | Opus | |
| CP5.3 Approvals and questions | Sonnet | Opus | |
| CP6.1 Diff | Sonnet | Opus | |
| CP6.2 Files | Sonnet | Opus | |
| CP6.3 Terminal | **Opus** | Opus | Emulator state, PTY, renderer |
| CP7.1 Settings | Sonnet | Opus | |
| CP7.2 Memory, skills, staging | Sonnet | Opus | |
| CP7.3 Usage | Haiku | Sonnet | One page over existing core calls and design components |
| CP8.1 First run, polish, accessibility | Sonnet | Opus | Done |
| CP8.2 Top-right box, token numbers, keys, frame | Sonnet | Opus | Done |
| CP8.2.5 The details card, as t3code has it | Sonnet | Opus | User follow-up, small |
| CP8.3 Projects as containers | **Opus** | Opus | New data model beside a frozen schema, shared with the Tauri app |
| CP8.4 Timeline: scrolling, folding, navigator, retry | **Opus** | Opus | The virtual list's anchoring; a core call that deletes messages |
| CP8.5 Tool cards and activity indicators | Sonnet | Opus | |
| CP8.6 Selection, copy and context menus | Sonnet | Opus | |
| CP8.7 Composer and attachments | Sonnet | Opus | |
| CP8.8 The diff pane | **Opus** | Opus | Lazy loading and performance, ideas read from Zed's checkout |
| CP8.9 Settings modal, font size, cleanups | Sonnet | Opus | Last of the batch: Sonnet visual check, docs |
| CP8.10 Trial follow-ups: icons, sidebar lines, smooth motion, the card's room, cached models | **Opus** | Opus | Six findings after the batch; the motion layer is the risky part. Done (reviewed 2026-12-09) |
| CP9.1 Retire the Tauri app and the old code | **Opus** | Opus | The ACP agent and anything `hermes_core` still takes from `crates/desktop` must be moved first; deletions pinned by `cargo build --workspace --locked` |
| CP9.2 Athena: the rename | Sonnet | Opus | Mechanical but wide (crates, binaries, data folders, prompts); a "no Hermes left" gate pins it; the icon pack |
| CP9.3 Docs of the repository | Sonnet | Opus | README, AGENTS.md, ARCHITECTURE, the stale plans removed |
| CP9.4 User docs and the Athena skill | Sonnet | Opus | `docs/user/` and a bundled skill so agents can configure and modify Athena |
| CP9.5 Release readiness and the repo rename | Sonnet | Opus | Last of the phase: Sonnet visual check of every screen, whole-phase checklist, v0.5.0 proposed; the user renames the folder and the GitHub repo |

The user may override any of these per run ("implement CP4.2 with Opus").

---

## Phase 0 — Spike and dev loop

**Goal:** prove GPUI Kit does what this plan needs on this machine, and build the checking tools
before any real screen exists.

### CP0.1 — GPUI Kit spike (M)

1. Add `crates/native` (package `hermes-native`, binary `hermes-native`) with `gpui-kit` pinned
   exactly (`=`) to the current release. Record the version and the GPUI snapshot it pins (the
   `gpui-pre` description names the Zed commit) in `vendor/SOURCES.md` under a new *GPUI Kit*
   section.
2. `cargo build --workspace`: check both GPUI copies (vendored for `crates/app`, GPUI Kit's) build
   and link together. If Cargo refuses (a duplicate `links` key), stop and report: the fallback
   (`crates/app` out of `default-members`) is the user's call.
3. A throwaway window with, on fake data:
   - a **virtual list** of 2,000 messages of mixed heights, scrolling smoothly, pinned to the
     bottom while new text streams into the last one (a timer appending words);
   - **markdown** with headings, lists, tables, links and fenced code in 4 languages, highlighted;
   - **text selection** inside a message and inside a code block, and copy;
   - a **multiline text input** with Windows IME (test with the Windows emoji panel, `Win+.`, and
     a Japanese or Greek IME if installed), undo, and paste;
   - a **resizable** three-pane layout (sidebar, main, right panel);
   - a **Zed theme** file (one from `vendor/zed/assets/themes/`) mapped onto GPUI Kit's theme by
     hand, enough to see the mapping is possible.
4. Measure cold start to first frame and idle memory; note them in
   `docs/native-ui/progress/phase-0.md`.

**Done:** a written verdict in `progress/phase-0.md`: each item above works, works with a workaround
(which), or doesn't. If markdown selection, IME or the virtual list doesn't work, stop: the user
decides whether to continue on GPUI.

### CP0.2 — The dev loop (M)

1. **Element dump.** A debug feature (`--features dev`) that walks the rendered frame and writes
   each named element (`debug_selector` / `id`) with its bounds, background and text colour, and
   state (hovered, focused, disabled) as compact text. Find what GPUI Kit's UI-test support
   already gives and use that first.
2. **Layout assertion helpers** for tests (`crates/native/src/testing.rs`): `same_row(a, b)`,
   `same_height(..)`, `inside(child, parent)`, `no_overflow(id)`, `color_of(id) == token`. Usable
   from `#[gpui::test]` tests with fixture data.
3. **Image capture.** Decide how (README, *The dev loop*): off-screen rendering if GPUI Kit's test
   support has it, else an off-screen window of our own instance captured with Windows Graphics
   Capture or `PrintWindow`. Output: PNG of one element's bounds (a crop), not the window.
4. **Snapshot harness.** `cargo test -p hermes-native --features snapshots` renders each registered
   gallery story, compares with `crates/native/snapshots/<name>.png` (a per-pixel threshold), and on
   a difference writes `<name>.actual.png` and `<name>.diff.png` into `target/claude/snapshots/`.
   `UPDATE_SNAPSHOTS=1` accepts the new image.
5. **Gallery binary** `hermes-native-gallery`: a story list on the left, the story on the right,
   theme and light/dark switches. Stories register with one macro so the snapshot harness finds
   them.
6. **`scripts/native/check.ps1`**: build, tests, snapshots; prints only failures and the paths of
   diff images.
7. Docs: `docs/TESTING.md` gets a *Native UI* section (the three kinds of check, how to accept a
   snapshot, how a subagent reviews diff images); `docs/PITFALLS.md` anything surprising from the
   spike.

**Done:** a sample story (a button in its five states) with a layout test, a snapshot, and a
deliberately broken variant that the harness catches.

---

## Phase 1 — `hermes_core`

**Goal:** one UI-agnostic crate that every front end calls: the Tauri gateway, the ACP agent and the
native app. A pure refactor for the existing front ends: no protocol change.

Approach for every module: split it into **logic** (typed inputs and outputs, Rust errors) that
moves to `crates/core` (package `hermes_core`), and **shape** (Hermes's JSON field names, JSON-RPC
errors) that stays in `crates/desktop`. Unit tests move with the logic; the gateway keeps its
protocol tests. Header lines citing Hermes stay with the logic and the `PORTING.md` rows point at the
new paths.

### CP1.1 — Core, sessions, turns, events, questions (L)

1. `crates/core`: `Core { runtime, handle, ... }` built from `RuntimeConfig`, owning what
   `Gateway` owns today that isn't protocol (side stores, the hub's pending questions).
2. **Events:** `Core::subscribe() -> Receiver<CoreEvent>` with typed events for a session's
   stream (text and reasoning deltas, tool call start/progress/end, turn end, error, title,
   usage), approvals and questions (`ApprovalRequested`, `ClarifyRequested`, `Settled`), background
   processes, review and curator results. Built from `RuntimeEvent` and `hub.rs`.
3. **Questions:** the `UserBridge` implementation moves here; answers by `Core::answer_approval` /
   `answer_clarify`. The gateway turns events into `approval.request` etc. as today.
4. **Sessions and turns:** list (with project grouping and status), create, resume, rename, delete,
   archive, branch, move to project, submit a prompt (with the queue behind a running turn), cancel,
   `/` command dispatch. From `gateway/sessions.rs`, `gateway/turn.rs`, `branch.rs`, `archive.rs`,
   `workspace.rs`, `projects.rs`, `gateway/projects.rs`, `transcript.rs` (the stored-message reading;
   Hermes's `TranscriptMessage` shape stays in desktop).
5. **Cross-app lock:** a lock file in the data folder taken by whichever app starts first
   (desktop, native, ACP excepted since it runs beside the desktop app today: check how they share
   now and keep that working). The second app shows "Hermes is already open" and exits.

**Done:** `cargo test -p hermes_core -p hermes-desktop`, `cargo test -p hermes_runtime --test turns`,
the ACP tests and all live checks green; `crates/desktop` lost the moved logic.

### CP1.2 — Workspace features (M)

Git review and git reads (`git_review.rs`, `git.rs`), files (`files.rs`, `open_file.rs`), terminal
(`terminal.rs`: PTY sessions as a typed API with output as events), attachments (`attachments.rs`,
`gateway/attachments.rs`), `@` path completion (`paths.rs`), the command catalog (`commands.rs`,
`gateway/slash.rs` minus the shapes), export (`export.rs`), background processes and subagents
(`gateway/delegation.rs`).

**Carried over from CP1.1 (reviewed 2026-11-18; do these first, and implement them with Opus:
it is CP1.1's concurrency work).** CP1.1 left the turn in the gateway (progress note, "What stayed
and why"). Phases 4 and 5 cannot start without:

1. **Turns in core:** `Core::submit(session, SubmitTurn { text, images, ... }) -> Started | Queued`
   with a typed queue (list, remove, steer, redirect), the turn's event loop (`gateway/turn.rs`
   `submit` / `run_queued`, the title, the heartbeat) running in core and publishing the stream
   events itself, plus `TurnStarted` and a `TurnEnded` carrying the persisted rows and the error
   text. Today only the gateway's loop publishes the stream: a front end with a `Core` and no
   `Gateway` sees no `TextDelta` at all. The gateway keeps the admission gate, `message.start`,
   `session.info` and `message.complete` as frames built from those events (the queue items keep
   the page's params beside the typed fields, or `PageState::queue` becomes typed).
2. **`/` command dispatch from Rust:** `Core::run_command(session, command, args) -> outcome`
   (what `gateway/slash.rs` does minus its JSON), with the catalog above.

Done for these: the RPC-table fixture unchanged, `queue-check`, `stop-check`, `coding-commands-check`
green, and a core test that submits, queues behind a running turn and cancels against the mock
provider with no `Gateway`.

**Status (CP1.2 implementer, 2026-11-18):** both done. `hermes_core::turns` (`Core::submit`,
`SubmitTurn`, the typed queue: `queue`, `remove_queued`, `steer_queued`, `replace_queued`,
`redirect`; the loop with title and heartbeat; `TurnStarted`, `TurnEnded { end: TurnEnd }`,
`QueueChanged`, `Idle`, `Subagent` events). The page's frames that need the store come from the
gateway's `TurnHooks` (`gateway/turn.rs` `PageTurn`), not from the events (a listener must not
block). `Core::run_command` / `dispatch_command` with the catalog in `hermes_core::commands`; what
needs Settings (context windows, a session's provider, `/import-hermes`) is a `CommandEnv` until
CP1.3. Tests: `crates/core/src/turns/tests.rs`. Details and doubts: `progress/phase-1.md`, CP1.2.

### CP1.3 — Settings and Hermes features (M)

Providers and endpoints (`providers.rs`, `endpoints.rs`), auxiliary models, fallbacks, profiles
(`aux_models.rs`, `fallback.rs`, `profiles.rs`), settings (`gateway/settings.rs` logic), toolsets,
skills, maintenance and curator (`toolsets.rs`, `skills.rs`, `maintenance.rs`), staging
(`staging.rs`), learning (`learning.rs`), usage and the request ledger (`gateway/usage.rs`), import
from Hermes (`hermes_import.rs`).

**Status (CP1.3 implementer, 2026-11-18):** done. The logic of every module listed is in
`hermes_core` (`config`, `providers`, `endpoints`, `aux_models`, `fallback`, `profiles`,
`settings`, `usage`, `toolsets`, `skills`, `maintenance` with the curator's `CuratorStarted` /
`CuratorFinished` events, `staging`, `learning`, `hermes_import`); `crates/desktop` keeps Hermes's
JSON, statuses and RPC errors. `CoreCommands` is the `CommandEnv` over the core's own Settings, so
`Core::run_command` needs no gateway. Details and doubts: `progress/phase-1.md`, CP1.3.

**Reviewed 2026-11-18 (Opus):** accepted. `Core::start(background)` added: the one call a front end
makes after `Core::new` (Settings on the runtime, the auto-archive sweep, the scheduled curator,
the switched-off skills); the gateway uses it, so the native app (Phase 3) calls it the same way.

**Done for Phase 1:** `docs/ARCHITECTURE.md` shows `hermes_core` between the front ends and the
runtime; `PORTING.md` paths updated; no behaviour change visible in the Tauri app (the user's
checklist: a short pass over the main screens).

---

## Phase 2 — Design system and app frame

### Reference screenshots from t3code (user-supplied, 2026-11-18)

The user will provide screenshots of t3code so the design matches the original as closely as
possible. They are the visual ground truth for Phase 2, and later phases reuse them.

- **Where:** `docs/native-ui/reference/t3code/`, committed. Names say what and which theme:
  `<screen-or-component>-<light|dark>[-<state>].png` (e.g. `sidebar-dark.png`,
  `button-variants-light.png`, `titlebar-dark-maximised.png`; no theme suffix means dark). Whoever
  adds a file adds a line to `reference/t3code/README.md` saying what it shows.
- **The set is partial, by the user's choice** (2026-11-18: dark theme, frame, sidebar, thread,
  panels, composer model picker; see the folder's `README.md` for the list and what is not
  covered). The orchestrator does not ask the user for more. **A subagent that needs a screenshot
  that is missing takes it itself** from t3code (installed; source in `C:\Users\alexandros\repos\t3code`; the user allows
  using their instance and data, 2026-11-18, but nothing they'd notice may stay changed: put
  settings back, don't create or delete threads/projects; close only what the agent started), crops to the element, saves it in `reference/t3code/` with the naming rule and adds a
  row to the folder's `README.md`. This covers the light theme, button variants and sizes, title
  bar, command palette, toast, tooltip, badge, kbd and empty states. Where t3code itself can't be
  run, the implementer says so in the progress note and works from its source.
- **CP2.1 (tokens):** the implementer reads the t3code CSS values first (`index.css`) and uses
  the screenshots to *check* them (sample a few pixel colours per token, background, border,
  muted text, accent, from the images), recording any token whose screenshot colour differs from
  the CSS in the progress note. Font choice (step 4) is judged against the screenshots too.
- **CP2.2 (components, frame):** each design component and the frame gets its screenshot named in
  its module header next to the t3code source line, and a gallery story with the same states and
  the same size as the reference (same window width, same scale), so the two can be compared side
  by side.
- **Checking:** the implementer reads only the text (CSS, source) plus the *few* screenshots its
  checkpoint names. The **visual check** (Sonnet at CP2.1 and CP2.2) compares each new snapshot
  crop with its reference screenshot and reports per image `matches | differs: <what, where>`
  (spacing, size, radius, colour, weight, alignment). `differs` lines are fixed or explained by the
  reviewer; they are not accepted as baselines silently. Keeps the "text before images" rule: only
  those pairs are looked at, cropped.
- **Not pixel-perfect by design:** differences from fonts, text rendering and the platform's
  anti-aliasing are expected; layout, spacing, sizes, radii and colours should match.

### CP2.1 — Themes and tokens (M)

1. `design/tokens.rs`: the token set, named after t3code's CSS variables (`background`,
   `foreground`, `card`, `popover`, `primary`, `muted`, `muted_foreground`, `accent`, `border`,
   `input`, `ring`, `sidebar*`, `message_surface`, `success`, `warning`, `error`, `info`), spacing
   (4px grid), radii (`sm`, `md`, `lg` = 8px, `xl`), control heights (20/24/28/32/36), font sizes.
2. Default light and dark themes from t3code's `index.css` (`:root`, `.dark`) values, converted
   to sRGB.
3. `theme/zed.rs`: serde structs for Zed's theme family JSON (only the fields we map), and the
   mapping onto our tokens (and through them onto GPUI Kit's theme). Bundled themes in
   `crates/native/assets/themes/` with their licence files; a user folder
   (`<data>/themes/`) read at start and on change.
4. Fonts: an interface font and a monospace font with open licences bundled, or the Windows
   system fonts (Segoe UI Variable, Cascadia Mono). Decide in the checkpoint from the spike's
   rendering; record the decision.

### CP2.2 — Design layer and frame (M)

1. `design/`: `Button` (t3code's variants: default, outline, ghost, ghost-muted, destructive; its
   sizes), `IconButton`, `ListRow` (leading icon, label, trailing meta, selected and hover states),
   `SectionHeader`, `Panel`, `Badge`, `Kbd`, `Tooltip`, `Toast`, `EmptyState`, `MiddleTruncate`
   (paths). Each wraps GPUI Kit's component where one exists and is a gallery story with its states.
2. Window frame: custom title bar matching t3code's chrome (Windows caption buttons, snap layouts
   on hover of maximise), DPI changes, minimum size, window position and size remembered.
3. `workspace.rs`: sidebar (resizable, collapsible), main area, right panel (resizable, closed by
   default), bottom drawer, all sizes in `native-ui.json`.
4. `keymap.rs` + actions + `palette.rs`: the command palette (fuzzy over actions, threads and
   projects; `Ctrl+K` and `Ctrl+Shift+P`), t3code's default shortcuts where they don't clash with
   Windows.
5. Toasts (bottom right, stacked, auto-dismiss) for core events that have no other place.

**Done:** the empty app frame with palette and themes; all design components in the gallery with
snapshots; layout tests for the frame at three window sizes.

---

## Phase 3 — Sidebar (M)

`sidebar/`, from t3code's `Sidebar.tsx` and `components/sidebar/*`:

1. Projects as collapsible folder headers (name, folder path on hover, new-thread button), threads
   under them sorted by last activity, a "No project" group last.
2. Thread rows: title (middle-truncated), relative time, status (running spinner, waiting for
   approval, unread, error), hover actions (rename, archive, delete with confirmation), context
   menu, keyboard navigation (up/down, Enter, F2 rename, Delete).
3. Pinned threads at the top; filter box (`Ctrl+F` in the sidebar) by title.
4. Add project (folder picker), rename, remove; drag a thread onto a project (move to project).
5. Footer: settings, usage, theme toggle.
6. Empty states: `NoProjectsHero` (add a folder) and `NoActiveThreadState`.

**Done:** sidebar against a fixture store and against the real core with the user's data copied
into `target/native-test`; layout tests (row heights, alignment of status dots); snapshots of each
row state.

---

## Phase 4 — Thread view (L)

`thread/`, from t3code's `ChatView.tsx`, `chat/ChatCanvas.tsx`, `ChatMarkdown.tsx`,
`CommandBlock.tsx`.

### CP4.1 — Timeline and markdown (L)

1. Virtual list of turns; history loads from the core, newest at the bottom, older pages on scroll.
2. User messages (t3code's message surface, attachments as thumbnails), assistant messages as
   markdown: GPUI Kit's markdown view, extended where needed (code block header with language and
   copy button, GitHub-style alerts, file links that open in the right panel, tables that scroll
   horizontally).
3. Streaming: deltas append to the last block only; incremental markdown parsing of the tail;
   bottom pinning with a "jump to latest" button when the user scrolled up.
4. Reasoning blocks collapsed by default with their duration.
5. Selection inside messages and code; copy message (as markdown); copy code.

**Status (CP4.1, 2026-11-19):** built and reviewed (Opus); mouse selection in a real window awaits the user's check. `crates/native/src/thread/`; details, measurements and doubts in `progress/phase-4.md`.

### CP4.2 — Tool calls and the work log (M)

1. Tool call cards: command (the command, exit code, collapsible output with ANSI colours),
   file edit (path, +/− counts, inline mini diff, open in the diff tab), file read and search
   (compact one-liners), web fetch, delegate/subagent (nested, collapsible), memory and skill
   writes (with a link to the screen), errors.
2. t3code's grouping: consecutive tool calls fold into one "worked for 1m 12s, 8 steps" row while
   a turn runs and after it ends; expandable.
3. Turn footer: changed files of the turn (`ChangedFilesTree`), usage of the turn, retry and
   branch-from-here actions.

**Status (CP4.2, 2026-11-24):** built; details, deviations and the reviewer's list in `progress/phase-4.md`. Cards are `thread/tools.rs` + `cards.rs`, groups and the footer `work.rs`; the recorded fixture holds a call of every tool kind.

### CP4.3 — Header (S)

Thread title (editable), project and folder, git branch and status (from core git reads), model
in use, right panel toggles, the thread's actions menu (export, branch, archive).

**Status (CP4.3, 2026-11-24):** ✅ built and reviewed; Phase 4 is done. The header is the title bar's middle
(`thread/header.rs`, `header_data.rs`); see `progress/phase-4.md` for what covers each Done item. The live
turn is `scripts/perf/native-thread-check.ps1` (our `hermes-native --dev --dev-send` on a seeded synthetic
folder against `mock_llm.py`: the streamed reply and the same reply read back from the store).

**Done:** a recorded fixture session (every event kind, from a mock provider run) replays in the
gallery; timeline layout tests; snapshots of every card kind; a live turn against the mock
provider in `scripts/perf/` streams correctly in our instance.

---

## Phase 5 — Composer (L)

`thread/composer/`, from t3code's `chat/ChatComposer.tsx` and `chat/Composer*`.

### CP5.1 — Input and sending (M)

**Status (CP5.1, 2026-11-24):** built and reviewed (Opus), committed on `native/p5-composer`, not merged; `thread/composer/`, details and the reviewer's list in `progress/phase-5.md`.

1. Multiline input (GPUI Kit's), grows to a maximum height then scrolls; Enter sends,
   Shift+Enter newline; IME; undo; draft kept per thread in `native-ui.json`.
2. Send and stop; while a turn runs, sending queues (shown above the input, removable).
3. Footer controls: model and effort picker (the core's model list), mode picker (our Manual, Auto
   and Plan modes), context usage indicator.

### CP5.2 — Mentions, commands, attachments (M)

**Status (CP5.2, 2026-11-24):** built and reviewed (Opus), committed on `native/p5-composer`, not merged; `thread/composer/{mention,suggest,attach,strip}.rs`, details and the reviewer's list in `progress/phase-5.md`.

1. `@` path completion (the core's completion), inserted as an inline chip.
2. `/` command menu from our catalog, with arguments; commands that answer locally (`/usage`,
   `/diff`) show their answer in the timeline as today.
3. Attachments: paste an image, drop files, pick files; thumbnails strip; size limits from the
   core.

### CP5.3 — Approvals and questions (M)

**Status (CP5.3, 2026-11-25):** built and reviewed (Opus), committed on `native/p5-composer`, not merged; `thread/composer/{ask,panel}.rs`, `notify.rs`, details, the review and the Phase 5 user checklist in `progress/phase-5.md`. **Phase 5 done.**

1. A pending approval replaces the composer's top with t3code's approval panel: the command (or
   edit), why it was flagged, the four choices (once, session, always, deny) with shortcuts.
2. Clarify questions: the choices as buttons, free text when allowed.
3. Sidebar status and a Windows notification when a background thread waits for the user.

**Done:** layout tests and snapshots for each composer state; a mock-provider turn that asks for an
approval and a question, answered from the composer in our instance.

---

## Phase 6 — Right panel (L)

`panel/`, from t3code's `RightPanelTabs.tsx`, `DiffPanel.tsx`, `components/diffs/*`,
`components/files/*`, `ThreadTerminalDrawer.tsx`.

### CP6.1 — Diff (M)

**Status (CP6.1, 2026-11-25):** built, reviewed and committed (40e2b96) on `native/p6-panel`; `panel/`, details and the reviewer's list in `progress/phase-6.md`. The diff is GPUI Kit's own diff view fed by `hermes_core::git_review::review_patch`; `hermes_core::git` kills a hung `git` after 30 s.

Changed files tree (status letters, +/− counts), unified diff with syntax highlighting, scope
switch (this turn, this thread, working tree against `HEAD`), revert a file or a hunk where the core
supports it, open in editor.

### CP6.2 — Files (M)

**Status (CP6.2, 2026-11-25):** built, reviewed (path rules hardened for Windows) and committed on `native/p6-panel`; `panel/files.rs`, `tree.rs`, `viewer.rs`, `finder.rs`, `fs.rs`, details and the reviewer's list in `progress/phase-6.md`. Files is a tab that is always open; a file link opens it there (the CP6.1 placeholder is gone).

Project file tree (lazy, `.gitignore` aware, fuzzy file finder `Ctrl+P`), read-only file view with
highlighting and line numbers, images, markdown preview; "Open in editor" (the user's configured
editor: Zed, VS Code, or the system default).

### CP6.3 — Terminal (L)

**Status (CP6.3, 2026-11-25):** built, reviewed (escape-sequence input hardened: OSC 52 and OSC 8 refused, bracketed paste strips every ESC; process-tree kill safe from recycled ids; light ANSI palette made readable) and committed on `native/p6-panel` (Phase 6 done, not merged into `main`); `terminal/`, details, numbers, the reserved-keys decision and the Phase 6 user checklist in `progress/phase-6.md`. `hermes_core::terminal` kills a shell's descendants on close and at quit.

The core's PTY sessions rendered by our terminal view over `alacritty_terminal`: colours from the
theme, selection and copy, paste, scrollback, resize, links. Shown as a right panel tab and as
t3code's bottom drawer, several terminals per thread.

**Done:** snapshots of each panel with fixture repos; the terminal passes a scripted session
(colours, a full-screen program like `less` or `vim` if present, resize).

---

## Phase 7 — Hermes screens (L)

`settings/` and feature screens, laid out like t3code's settings (a left list of sections, a
scrolling page of rows with label, description and control).

### CP7.1 — Settings (M)

**Status (CP7.1, 2026-11-26):** built and reviewed (Opus 5.5), committed on `native/p7-screens` (not merged); `settings/`, details, deviations and the review in `progress/phase-7.md`. Fonts and density are left for Phase 8 (reason in the review).

General, Appearance (theme, fonts, density), Providers and endpoints, Models (default, auxiliary
models, fallbacks), Budget and request limits, Tools and toolsets, Sandbox, Keybindings
(read-only list first), Archived threads, Maintenance (curator schedule, run now), Data (folder,
export, import from Hermes), About.

### CP7.2 — Memory, skills, staging (M)

**Status (CP7.2, 2026-12-01):** ✅ built and reviewed (Opus), committed on `native/p7-screens` (not merged);
`settings/hermes/`, details, deviations and the review in `progress/phase-7.md`.

Memory (MEMORY.md and USER.md entries by tier, notes, edit and delete as the user), Skills (list,
search, enable, view a skill, curator status per skill), Staging (writes waiting for the user:
review the diff, apply, discard), review results (what the background review learned, linked from
the toasts).

### CP7.3 — Usage (S)

**Status (CP7.3, 2026-12-01):** ✅ built (Haiku) and reviewed (Sonnet 5.5), committed on `native/p7-screens` (not
merged); `settings/usage/`, details, the review and the Phase 7 user checklist in `progress/phase-7.md`. **Phase 7
done.** Left out: t3code's daily chart, shares by token type, period / metric toggles and price overrides (the page
has no cost by purpose: the ledger keeps no prices); fonts and density (CP7.1) move to Phase 8; review results are
this run's only.

The request ledger and costs, t3code's usage page layout: per day, per model, per purpose (main
turn, review, curator, side jobs).

---

## Phase 8 — First run, polish, accessibility, installer (M)

**Status (CP8.1, 2026-12-01):** steps 1 to 5 built and reviewed (Opus 5.5), merged 2026-12-01, released in v0.4.5 as a preview; details,
measurements, deferred items, the review and the user checklist in `progress/phase-8.md`. **Phase 8 is not
done:** the user's trial is pending; it ends when the user has used the app for real work for a few days and what
they hit is worked through.

1. First run: no endpoint configured → the endpoint setup (t3code's welcome page layout); no
   project → add a folder.
2. Accessibility: GPUI Kit's AccessKit support switched on; every control named; full keyboard
   navigation (Tab order, focus rings from the `ring` token); check with Narrator.
3. Polish pass over every screen in the gallery with the subagent review, both themes, at 100%,
   150% and 200% scaling.
4. Start-up and memory against the Tauri app's numbers (the user asked for no performance work for
   now: measure and report only).
5. Installer: `docs/RELEASING.md` and the installer script ship `hermes-native.exe` beside the
   Tauri app (both installed, the user picks).

**Done:** the user uses it for real work for a few days; a list of what they hit becomes the last
checkpoint's work.

### The trial list becomes CP8.2 to CP8.9 (planned 2026-12-01)

The user used v0.4.5 on another machine for real work and sent 39 findings and requests. They are
grouped below by the code they touch, so each checkpoint is one coherent change that one implementer
can hold in their head. The numbers in brackets are the finding's number in the table at the end of
this section. Every checkpoint is run like the others: a fresh implementer, a Haiku visual check
where snapshots change, a fresh Opus reviewer, an entry in `progress/phase-8.md` (append under the
checkpoint's heading), a commit `native p8 cp8.<n>: …`, and a numbered checklist for the user.
Worktree `..\hermes-rs-n8`, branch `native/p8-trial` (cut from `main`); merging and releasing wait for
the user's yes, per checkpoint or after several.

Rules for all of them:
- Fix what the user described, in the shape of t3code where it has the thing (screenshots in
  `reference/t3code/`; the implementer may take more from the installed t3code under the README's
  rules). Where the finding is a guess ("I believe", "if it's a bug"), investigate first, write the
  cause in the note, then fix or report why not.
- The protocol rules do not apply (no page), but **the shared store schema stays frozen** (ground
  rule 6): new per-project or per-session data goes in a side file in the data folder, and the Tauri
  app must still open the data afterwards.
- "Study Zed" means read the Zed checkout at `C:\Users\alexandros\repos\zed` (pulled to the latest
  `main`, dae18d9 of 2026-12-08, on the user's request; an implementer who needs newer code runs
  `git pull --ff-only` there first; otherwise read-only; `vendor/zed`
  holds only the few crates the frozen GPUI app builds) for how it solves the problem, and write our
  own code; no Zed code is copied into `crates/native` or `hermes_core` (README, *Rules*).
- Each checkpoint adds layout assertions or tests for what it fixes (a hover state, a fold, a
  keybinding) and updates the snapshots it intends to change; never `-Update` blindly.
- The user's earlier "no performance work" stands, except where a finding asks for it (the diff
  pane, CP8.8, and the scroll bugs, CP8.4).

### CP8.2 — Top-right box, token numbers, keys, frame (M)

The thread header and the frame's loose ends.
- [4] A box at the top right of the thread like t3code's: context window, open in editor (Zed), diff
  toggle, and the rest t3code shows there (`ChatHeader.tsx`, `app-thread-dark.png`). The context
  meter leaves the composer and lives here.
- [17] The numbers disagree: after a turn the footer said "243k in, 7.8k out" while the meter said
  25.1k tokens (permission mode Auto). Find what each counts (prompt size of the last request, sum of
  all requests of the turn, cached tokens, compression), say which is right for "context used", and
  make both honest and labelled. This feeds the header box, so it comes first.
- [1] Remove the theme picker from the bottom left of the sidebar (the theme stays in Settings).
- [22] No highlight when the pointer is over a pane's border; the border still drags.
- [21] Zed's **JetBrains keymap** as the default key bindings (read `assets/keymaps/linux/jetbrains.json` and `default-windows.json` in the Zed checkout):
  `Ctrl+`` toggles the terminal, `Alt+1` the file tree, and so on, for every action we have. The
  Keybindings page and the palette show the new keys; a test lists keys that clash.
Check: layout tests for the box, a keymap test, `check.ps1`.

**Built and reviewed 2026-12-01** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.2* and its review (Push now confirms with a second click and pushes only to an existing upstream).

### CP8.2.5 — The details card, as t3code has it (S–M)

A follow-up the user asked for on 2026-12-01 after using CP8.2 (merged or not, it builds on
`thread/details.rs`). Reference: the six screenshots in `reference/t3code/` named
`details-*` (the user's own grey-theme capture of our card, and t3code's dark card in five states) and
t3code's source (`apps/web`: the thread details card, its split "Open in" button, git actions
control, the changes row and its tooltip; find them with `grep -rn "Open in" apps/web/src`). Replicate as
close as possible.
- **Never over the text.** The card must not overlap the thread's text column. It is shown only when
  the space to the right of the text column (the column's max width centred in the thread area, plus its
  margin) fits the card and its margin; with no room it hides by itself, and reappears by itself when
  panes are resized and there is room again. This replaces the fixed 1320 px rule. The title-bar toggle
  stays as a manual "hide" (t3code has it); a manual hide survives resizing. A layout test resizes the
  window and the right panel across the threshold both ways.
- **Hover shapes.** A row is **one long rounded rectangle** over the whole row, chevron included:
  hovering anywhere lightens the whole rectangle a little, and the part under the pointer (the label
  area or the chevron area) is lighter still. Applies to the editor, branch, Push / Commit and Changes
  rows. The split "Open in …" button is the same shape: label part and chevron part inside one rounded
  rectangle, each part highlighting on hover, not a separate small rounded box around the chevron.
- **Open in Zed.** The button reads "Open in <editor>" with that editor's **icon** (Zed's logo for Zed;
  t3code's `Icons` for the others; icons we copy come with their licence in `licenses/`), not
  "Open in editor". The editor is the first detected one, or the one the user chose. Its chevron has a
  tooltip "Choose editor" and opens a menu listing the detected editors, each with its icon and, for the
  default one, its shortcut (`Ctrl+O`), and **File Explorer** (folder icon). The menu is our own
  (themed, hover as above).
- **Tooltips as t3code's.** Hovering the branch row, the Push (t3code: Commit) row and the Changes row
  shows t3code's tooltips (see `details-changes-hover`, `details-commit-hover`): the Changes tooltip is a
  small table (Code, Tests, Generated, Total; green additions, red deletions) over the diff stat, and
  the Changes row's secondary text reads "Uncommitted" (the working tree's changes; our card is not
  comparing with origin/main, so the old "vs origin/main" label goes). Find in t3code's source how
  it sorts files into Code, Tests and Generated and port the rule (our own code, cite the file).
- Keep what CP8.2's review fixed: Push's two-click confirmation, its disabled reasons, the context
  bar. A "Commit" row is out of scope (we have no commit action): if t3code shows it where we show
  Push, keep Push and say so in the note.
Check: layout tests for the hover shapes (the highlighted rectangle spans the row), the resize
rule, the editor menu entries; snapshots of the card in both themes with a hovered row and an open
menu; `check.ps1`.

**Built 2026-12-01** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.2.5*.

### CP8.3 — Projects as containers (L)

- [5] "New project" creates an **empty project** that can hold sessions. Folders are added later with
  the project's edit button (several folders per project), and the project can have an **icon** (a
  picture the user picks, or a glyph). A session in a project without a folder works as a plain chat:
  tools that need a folder say so. Open design questions the implementer settles and writes down: where
  folders and icon are stored (a side file such as `projects.json`, not the frozen schema), what the
  working directory of a session is when a project has several folders, how the Tauri app sees such a
  project (it must not break; it may show the first folder).
- [28] Hover highlight on every button and row in the sidebar's projects and sessions.
- [29] Renaming a session must look editable: copy the look of Zed's file rename in its project panel
  (`crates/project_panel` in the Zed checkout; an inset field with a border and a selected name, Escape to cancel, Enter to accept, the same in
  the title bar's rename).
Check: core tests for the project container and its persistence, a restart test, the Tauri app still
opens a data folder written by it.

**Built 2026-12-02** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.3*.

### CP8.4 — Timeline: scrolling, folding, navigator, retry (L)

The thread view's virtual list is the risky part: bugs here are the most annoying ones.
- [33] Scrolling a session with open tool calls or thinking blocks jumps to the top or bottom or skips
  turns, more often with long prompts. Reproduce it with a fixture (long prompts, open and closing
  blocks while scrolled up, streaming at the bottom), fix the cause (height estimates, anchor
  correction when a row above changes size), and keep a regression test. Fold **long user prompts**
  into a block past 10 lines, with "Show more" and "Show less".
- [23] The **message navigator** at the left of the thread: a thin column of marks, one per user
  message, hover for the first words, click to jump (t3code and the Tauri page both have it).
- [37] A **Retry** button on each user prompt: it deletes every response after that prompt (messages,
  tool cards, the turn footers, in the store too) and sends the prompt again as a new turn; the thread
  shows exactly that. Not a `/retry` command. No "restore files" (t3code's extra), no file revert.
  Needs a `hermes_core` call that truncates a session after a message; the store schema stays, rows
  are deleted. Not offered while a turn runs.
- [14] The "Scroll to end" button is transparent: give it its ground and border from the theme.
- [35] Over that button the cursor is a caret (the text under it is selectable): it is a pointer.
- [30] A turn that edited nothing still shows a "changed files" card (the working-tree changes, not
  the turn's). The card shows the **turn's** changes only, and nothing when there are none.
Check: a long-scroll test with fixtures, a retry test with a real core, layout tests, `check.ps1`.

**Built 2026-12-02** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.4*.

### CP8.5 — Tool cards and activity indicators (M)

- [12] A long command line in a tool card leaks out of the card: wrap or clip with an ellipsis and
  show the whole text on expand.
- [13] **Live tool output.** A running command's output is shown as it arrives, not at the end. Look
  at the runtime's events first (`hermes_core` events for tool progress); add the missing additive
  event if there is none, and show it in the card (capped, with the tail visible).
- [11] The ring that shows a running tool call turns.
- [9] "Thinking" has a shine (shimmer) animation, as in t3code.
- [36] A visible sign that the model is still producing a reply (a quiet pulse or dots under the last
  message, until the turn ends), also when no text arrives for a while.
- [10] Optional, skip if it needs more than a flag in the turn state: the "Working Xs" timer stops
  while the agent waits for the user (an approval or a question).
- [31] The language tag of a code block ("python", "rust") gets padding.
Animations pause when the window is hidden and respect Windows' "Show animations" setting; they must
not keep the GPU busy at idle (check `first-frame` and idle CPU did not regress).

**Built and reviewed 2026-12-02** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.5* and its review (one shared animation clock at 12 frames a second, long diff lines wrap and output lines end in an ellipsis).

### CP8.6 — Selection, copy and context menus (M)

- [16] The contents of tool calls (command, output) can be selected and copied.
- [19] Right-click on selected text anywhere shows our own small menu with **Copy**; right-click on a
  message adds **Copy message** (the message's text as markdown).
- [20] The file preview's right-click menu is the editor widget's own Windows-styled one with "Go to
  Definition", "Show Code Actions" and more. Replace it with our menu in the app's theme, with only what
  works: Copy, Select all, Open in editor, Copy path. Hover colours of the menu match our menus.
- [32] A **Copy contents** button beside "Copy path" in the file preview copies the whole file (a
  large-file limit with a message, not a freeze).
- [18] The copy buttons (end of message and elsewhere) change colour while pressed, as they do on hover.
Check: tests for the menu items per target, a clipboard test, layout tests for the menu.

**Built and reviewed 2026-12-02** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.6* and its review (a selection whose text left the screen is dropped, the menu closes on the wheel and when the focus leaves, a pressed button keeps its label readable in every theme; a message selection still ends when its row leaves the screen, a GPUI Kit limit).

### CP8.7 — Composer and attachments (M)

- [6] Panes are see-through where they should not be: the composer's top border shows behind the
  model picker. Find every popover and overlay that lacks a ground (the "Scroll to end" one is CP8.4),
  fix the bug cases, and use the theme's colour for the ones that are meant to blend.
- [7] The permissions picker's description follows a fast pointer wrongly (landing on "Yolo" still
  shows "Accept edits"): the description follows the item under the pointer now, also after fast
  moves and with the keyboard.
- [39] The **git branch** under the composer, as in t3code's footer (current branch, a detached HEAD
  shown as such; nothing when the folder is not a repository).
- [15] A vision model reports "the current model has no vision support" when an image is attached:
  find how the app decides (the model list's capability flag, the endpoint's metadata) and why it is
  wrong for the user's model; allow a per-model override in Settings ▸ Models if the endpoint does not
  say.
- [38] Drag and drop **anywhere in the thread** attaches the file (not only on the composer), with a
  drop target shown while dragging; the limit rises to **1 GB**, and a big file is never read into
  memory whole (stream or pass the path; find how the runtime uses an attachment first and report if
  1 GB is not sensible for a model request); attachments that are not pictures (PDF, text) show in the
  sent user message as a chip with name and size, as pictures show a thumbnail.
Check: tests for the picker description, the branch line, the vision decision and the size rule; a real
drag and drop is a hand check.

**Built and reviewed 2026-12-08** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.7* and its review (a copy's final name is claimed before the rename, so two copies of one name never replace each other; a send still copying when its thread is left and opened again keeps its progress line, Stop and Send held off; `.hermes/attachments` stays unignored by git, the user's decision).

### CP8.8 — The diff pane (M)

- [25, 34] The diff opens **all collapsed** and fast, also for a large diff and for a single README
  with +100 lines. Study Zed's git diff view (the Zed checkout: `crates/git_ui` project diff,
  `crates/buffer_diff`) for how it avoids work, then load and highlight **only expanded files**, compute stats
  without reading hunks, keep the work off the UI thread (ground rule 7) and show the file list first.
  Measure the open time before and after on a fixture of 200 files and report the numbers.
- [25] A click anywhere on a file's row expands or collapses it; the arrow is removed; the whole row is
  highlighted on hover.
- [24] The active scope ("This turn", "This thread", "Working tree") is highlighted in the switcher.
Check: a test that a collapsed file's hunks are not computed, the timing in the note, layout tests.

**Built and reviewed 2026-12-08** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.8* and its review (a load of hunks started against a list that is then replaced is dropped; the revert confirmation waits for the file's hunks, so it is always for the blob the user saw).

### CP8.9 — Settings: modal, usage button, font size, cleanups (S–M)

- [3] Settings open as t3code's **large modal** (user, 2026-12-01: "large modal is fine, just replicate
  t3code"; this replaces the floating-window wish of the same day). t3code's `AppRouteModal.tsx` is the
  reference: the Settings and Usage routes open in a centred panel over a dimmed backdrop (at most
  80 rem by 60 rem, rounded corners, a border and a deep shadow, padded from the window edge), with a
  close button at the top right ("Close (Esc)" tooltip); **Esc, the close button and a click on the
  backdrop** close it (a text selection that ends on the backdrop does not), focus is trapped inside while
  it is open and goes back sensibly on close. Not movable, not a separate window. Every opener works: the
  sidebar's settings button, the palette, deep links (the usage button opens it at Usage), the toasts'
  "open review results". It remembers the last section. Below a narrow window width it fills the window
  (as t3code does under `sm`). Read `AppRouteModal.tsx` and the existing modal layer (`Modal`, the
  question card, the palette) before building; the dev loop's layout dump and snapshots must see it.
- [2] The usage button at the bottom left opens the usage page (it says "comes in phase 7").
- [8] A **font size setting** (and density, deferred since CP7.1) in Appearance: the UI and the code
  font scale, applied at once, kept in `native-ui.json`; layout tests at the smallest and largest
  step.
- [26] Sandbox settings has the old approvals choice (Manual / Smart / Off) beside the composer's new
  mode picker: keep only the composer's modes (the setting is removed from the page, and the old
  value is mapped once, so nobody loses their choice).
- [27] Maintenance ▸ Skill curator ▸ "Last run": a readable format ("2 hours ago", "yesterday 14:05"),
  with the exact time on hover.
**Built and reviewed 2026-12-09** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.9* and its review (a custom editor command typed just before closing is still kept; the keys for the window behind do nothing while the modal is open; tool output rows grow with the text size; the close button is level with the title; "Last run" never says "just now" for a time far ahead). `approvals.mode` is not mapped: it stays the default mode a session starts in and the Tauri page still sets it; whether the composer's pick should become that default is the user's decision. The batch's whole checklist, the open decisions and the proposed version are at the end of *CP8.9* in the note.

This is the last checkpoint of this batch: the **Sonnet visual check** looks at every changed screen
(both themes), `docs/native-ui/README.md`, `AGENTS.md` and the Phase 8 note are brought up to date,
the user's checklist is rewritten for the whole batch, and the version for the next release is
proposed (not changed). The phase stays open: the trial goes on, and further findings become CP8.10 and
on. *(Superseded 2026-12-09: CP8.9 is the last checkpoint of the original batch of 39 findings
only; the user's next findings are CP8.10, below.)*

### CP8.10 — Trial follow-ups: icons, sidebar lines, smooth motion, the card's room, cached models (M)

Six findings from the user after the batch (2026-12-09), in their words where quoted:

1. "The new thread and editor project icons are too similar, change one": the project row's edit
   button becomes a gear (`Settings`), as t3code's project settings button and our own row menu's
   "Edit project…"; new thread keeps t3code's square pen.
2. "The search bar at the sessions panel has this gradient covering the first project, add a bit
   more space or even better a small divider": a 1 px line in the sidebar's border colour under
   the search, 8 px of room above the first row, and the list's top fade only once it is scrolled.
3. "Add a divider between pinned and unpinned projects/sessions": the same line between the pinned
   threads and the folders, only when both are there (projects themselves cannot be pinned here).
4. "Animations are not very fluid. Thinking shine seems ok, but rotating rings and dots are not":
   the ring at 60 frames a second and the dots at 30 on an eased pulse, without the cost CP8.5's
   whole-window redraw would have at that rate: the timeline's rings and dots are painted by a
   layer of the thread view (`design/motion.rs`, `layer`/`painter`), and the timeline, the
   sidebar and the right panel are reused from the last frame while things move (`embed`, GPUI's
   cached views); the fast paces follow the display's frames (Windows' timers fire on a 15.6 ms
   grid). The CP8.5 guarantees stay: nothing drawn moving when hidden, minimized or with
   animations off, one clock, nothing at idle. CPU measured before and after.
5. "Move chat to the left when left panel is hidden and thread details block is shown": with the
   sidebar hidden the text column, the composer and the scroll button move left (down to the
   navigator's gutter) to make room for the card, so the card shows from a 1088 px area instead of
   1344; never over the text.
6. "Model picker in the composer seems to reload all models every time it's opened. Just load the
   models once in the beginning and re-use it": one list for the app (`model/models.rs`), read at
   start-up off the UI thread, reused by every picker and the settings screen, read again in the
   background every ten minutes and when an endpoint is saved, removed or made active; a failed
   read keeps the list; opening a menu never reaches the network.

Tests: the layer and the reuse (`motion.rs`), the timeline leaving its rings to the layer
(`activity.rs`), the dividers in both themes (`sidebar/tests.rs`), the card at 1100 px with the
sidebar hidden (`header_tests.rs`), the composer's place (`wiring_tests.rs`), the model list with a
counting fixture (`model/models.rs`); snapshots of the changed sidebar and thread stories.

**Built and reviewed 2026-12-09** (branch `native/p8-trial`, not merged): see `progress/phase-8.md`, *CP8.10* and its
review (the `--dump`/F12 layout dump now waits for the refreshed frame; a reused composer starts centred; the ring
stays at 60 frames a second, reasoning in the review; a down endpoint is not a failed read for the core, so the
picker shows only its configured models until the next read). The user's checklist is at the end of the review.

### Where each finding went

| # | Finding | CP |
|---|---|---|
| 1 | Remove the theme picker (bottom left) | 8.2 |
| 2 | Usage button does not open usage | 8.9 |
| 3 | Settings as t3code's large modal (backdrop, close button, Esc) | 8.9 |
| 4 | Top-right box with context, editor, diff; token count moves | 8.2 |
| 5 | New project is an empty container, folders and icon later | 8.3 |
| 6 | Transparent panes (composer border behind the picker) | 8.7 |
| 7 | Permissions picker hover shows the wrong description | 8.7 |
| 8 | Font size setting | 8.9 |
| 9 | Shine on "Thinking" | 8.5 |
| 10 | "Working Xs" stops while waiting for the user (optional) | 8.5 |
| 11 | Tool call loading ring not animated | 8.5 |
| 12 | Long tool call lines leak out | 8.5 |
| 13 | No live tool output | 8.5 |
| 14 | "Scroll to end" is transparent | 8.4 |
| 15 | Vision model reported as having no vision | 8.7 |
| 16 | Tool call contents not selectable | 8.6 |
| 17 | Footer tokens (243k / 7.8k) and meter (25.1k) disagree | 8.2 |
| 18 | Copy button has no pressed colour | 8.6 |
| 19 | Right-click Copy, Copy message | 8.6 |
| 20 | File preview's Windows context menu | 8.6 |
| 21 | Zed JetBrains keybindings | 8.2 |
| 22 | Pane border highlights on hover | 8.2 |
| 23 | Message navigator on the left | 8.4 |
| 24 | Diff scope switcher shows the active one | 8.8 |
| 25 | Diff collapsed on open, whole row clickable, lazy | 8.8 |
| 26 | Sandbox page's duplicate approvals | 8.9 |
| 27 | Curator "Last run" format | 8.9 |
| 28 | Hover highlight in projects and sessions | 8.3 |
| 29 | Rename session looks editable (Zed's rename) | 8.3 |
| 30 | Changed-files card after a turn without edits | 8.4 |
| 31 | Padding on code block language tags | 8.5 |
| 32 | Copy contents in the file preview | 8.6 |
| 33 | Scroll bugs; fold long prompts | 8.4 |
| 34 | Diff slow to open | 8.8 |
| 35 | Cursor over the scroll button | 8.4 |
| 36 | A sign that the model is still generating | 8.5 |
| 37 | Retry on each user prompt | 8.4 |
| 38 | Drop anywhere, 1 GB, non-picture attachments shown | 8.7 |
| 39 | Git branch under the composer | 8.7 |

Order: 8.2 first (its token numbers feed the header box and are the most likely wrong answer on
screen), then 8.4 and 8.3 (the two largest and riskiest), then 8.5 to 8.9. They share
`crates/native` and the thread and sidebar files, so they run one after another in the one worktree.

---

## Phase 9 — Switch over and retire (S–M)

Only on the user's decision, after Phase 8. The end of this phase is the **v0.5** release.

### The phase as the user decided it (2026-12-09)

The user's trial of Phase 8 ended ("these are fine, leave as is") and Phase 9 starts, changed from
the plan before it:

- The product is renamed **Athena**. Every reference to "Hermes" goes: code, crates, binaries, data
  folders, environment variables, prompts, skills, docs, icons, installer. The exceptions: the
  **license attribution** (`THIRD_PARTY_NOTICES.md`, the license texts: the notices of the MIT code
  we copied must stay) and a note in the main README that Athena is heavily inspired by NousResearch's
  Hermes Agent. A "no Hermes left" check (a script with an explicit allow-list) pins this.
- **Clean break** for data: no migration. Athena starts empty under its own names
  (`%APPDATA%\athena`, `ATHENA_*`, `.athena` in projects); the user moves anything by hand.
- The **Tauri app is dropped completely** (page server, gateway, patches, plugin, webapp build, the
  pinned Hermes commit and the scripts that follow Hermes). Athena is the GPUI app only.
- **No dependency on Hermes or Zed**, no script that checks their commits or copies from them
  (`PORTING.md`, `HERMES_COMMIT`, `hermes-update-report.mjs`, `extract_hermes_prompts.py`,
  `vendor_zed.py`, `vendor/zed`, ...). The `gpui-kit` / `gpui-pre*` crates stay (the one dependency
  exception in AGENTS.md), as ordinary pinned crates.io dependencies.
- **Code for other tools goes** as far as possible: the GPUI-era app, the Hermes importer, the
  Hermes-frontend contract tests and checks, the planned opencode plugin. **Kept, the user's
  decision: the ACP agent** (using Athena from Zed or t3code), moved into its own small crate and
  renamed `athena-acp`.
- The repository is renamed **`athena`** (folder and GitHub; the user does the GitHub rename, the
  last checkpoint prepares everything else).
- A proper human-readable `README.md`, user docs (`docs/user/`: set up a provider, change provider
  settings, skills, memory, projects and so on) and a bundled **Athena skill** so an agent can
  configure and modify Athena (the equivalent of Hermes's `hermes-agent` skill).
- Icons: `C:\Users\alexandros\Downloads\athena-alpha-svg-pack` (SVGs 16 to 512 px and a master,
  white glyph on black, 64x64 viewBox).

### CP9.1 — Retire the Tauri app and the old code (M)

**Status (2026-12-09):** steps 1, 2 and 4 **built and reviewed** (Opus 5.5; `progress/phase-9.md`, CP9.1). Step 3's
installer is **deferred to CP9.5 by the user's decision** (2026-12-09): the only installer was Tauri's NSIS bundle, so
there is no installer build until CP9.5 writes a standalone NSIS one; `build-installer.ps1` explains and exits 1,
`release.ps1` stops there, `bump-version.ps1` works.

**Follow-ups from CP9.1 (review, 2026-12-09):**
- *Hermes-specific code left for CP9.2 to delete or rename* (the user wants no dependency on Hermes): the Hermes
  importer (`crates/core/src/hermes_import.rs`; `/import-hermes` in `crates/core/src/commands.rs`; the native
  Settings import page: `crates/native/src/settings/backend.rs` `scan_import`/`Op::ImportAll`, `api.rs`
  `ImportScan`, `mod.rs`, `pages.rs`, `fixture.rs`, `tests.rs`, any snapshot of the page) is **deleted**, not renamed (it reads
  the original Hermes's data: `HERMES_HOME`, `%LOCALAPPDATA%\hermes`, `~\.hermes`); `prompts/hermes/` (extracted
  from Hermes) and `skills/` + `assets/skills/` (from Hermes: `skills/SOURCE.md`,
  `assets/skills/LICENSE-hermes`; the Hermes-operating skills `autonomous-ai-agents/hermes-agent` and
  `hermes-tools-guide` are dropped); the `.hermes` project folders and `HERMES_*` variables (step 2);
  `crates/memory/src/threats.rs`'s `~/.hermes/.env` pattern; the `//! Hermes: <file>` port headers in about 65
  modules and the `tui_gateway` / `hermes_cli` names in `crates/acp`'s comments (reworded or dropped: they cite a
  source nobody follows any more; the licence attribution stays in `THIRD_PARTY_NOTICES.md`).
- *The ACP gateway onto the core: a checkpoint of its own after Phase 9 (not CP9.2).* `crates/acp` still drives the
  page's gateway in-process (`Gateway::call("prompt.submit")` ...) and translates its `tui_gateway` event frames
  (`acp/translate.rs`). Rewriting `acp/server.rs` (1,234 lines) and `acp/translate.rs` (846) straight onto
  `hermes_core`'s typed calls and `CoreEvent`s would delete `gateway/`, `hub.rs`, `transcript.rs`, `commands.rs`
  and `attachments.rs` (about 2,700 more lines). It does not belong in CP9.2: the rename changes names, not
  behaviour, and the "no Hermes left" check is satisfied by rewording comments (the method and event names
  carry no "hermes"); the frames are now an internal format with no Hermes code behind them, so nothing depends
  on Hermes; and the rewrite is behaviour work on an agent the user relies on, guarded by 68 black-box tests,
  which should not land in the release phase right before v0.5. So: after v0.5, as its own checkpoint (the 68
  tests in `crates/acp/tests/acp.rs` unchanged as the acceptance test).

1. Find what `crates/core`, `crates/native`, `crates/runtime` and the other crates still take from
   `crates/desktop` (shared types, the ACP agent in `src/acp` and `src/bin/hermes-acp.rs`).
   Move the ACP agent into a new crate `crates/acp` (binary `hermes-acp` for now: the rename is
   CP9.2) and whatever else is still needed into the crate that owns it. Their tests move with them
   and pass.
2. Delete `crates/desktop` (page server, gateway, REST, patches, plugin, webapp build, NSIS, icons,
   `tauri*.conf.json`, its tests and the Hermes importer), `crates/app`, `vendor/zed`,
   `vendor/async-task`, `crates/markdown`, `crates/highlight`, `crates/themes` (each only if
   nothing in `crates/native` still needs it: say so in the note), `HERMES_COMMIT`, `PORTING.md`,
   `scripts/build-hermes-webapp.ps1`, `scripts/contract.mjs`, `scripts/hermes-update-report.mjs`,
   `scripts/extract_hermes_prompts.py`, `scripts/vendor_zed.py`, the `scripts/perf` live checks that
   drive the Tauri page, `tools/node` if nothing native needs it, `count.ps1`, and `installer/` if
   the native installer does not use it; the Zed block of `vendor/SOURCES.md`, the
   `[patch.crates-io]` entry and the workspace members for what is gone; the dependencies in
   `Cargo.toml` and `Cargo.lock` that only those crates used.
3. `scripts/build-installer.ps1`, `scripts/release.ps1` and `scripts/bump-version.ps1` keep working
   for the one app (no Tauri bundle: the installer holds `hermes-native.exe` and `hermes-acp.exe`;
   use the installer tool the native installer already uses).
4. `cargo build --workspace --locked` and every test suite pass; `scripts/native/check.ps1`, the
   native live checks and the a11y check pass; the ACP tests pass. Docs that name deleted things
   are fully rewritten in CP9.3; here only fix what would mislead a reader of this checkpoint.

### CP9.2 — Athena: the rename (M)

**Status (2026-12-09):** **built and reviewed** (Sonnet 5.5, review Opus 5.5; `progress/phase-9.md`, CP9.2). The
docs, `README.md`, `AGENTS.md`, `GAPS.md`, `PLAN.md`, `FEATURES.md` (CP9.3) and `CHANGELOG.md` (CP9.5) are on the
names check's allow-list as `TEMPORARY:` entries; `scripts/check-names.ps1 -Strict` ignores those and must pass by
the end of CP9.5.

1. Names: crates `hermes_*` to `athena_*` (package, directory, paths in every `Cargo.toml`),
   `hermes-native` to `athena` (the app binary `athena.exe`), `hermes-native-gallery` to
   `athena-gallery`, `hermes-acp` to `athena-acp`, `hermes_testdir` to `athena_testdir`, the
   application id (`app_id.rs`), window titles, the About page, the installer's names and
   shortcuts, script names.
2. Data and configuration, clean break: `%APPDATA%\hermes-rs` to `%APPDATA%\athena`,
   `HERMES_RS_HOME` and every `HERMES_*` variable to `ATHENA_*`, `.hermes` folders (attachments,
   skills, memory) to `.athena`, config and side file names. No migration code.
3. Text the model sees: the prompts and tool descriptions in `prompts/` name the agent Athena;
   re-check every prompt for sentences that only made sense for the Hermes product (a word-for-word
   rename must not leave a wrong claim). Bundled skills (`skills/`, `assets/skills`): rename the
   references; drop any skill about operating the Hermes app itself (replaced by the Athena skill
   in CP9.4).
4. Icons: from the pack in the Downloads folder, make the app icon (`.ico` with 16 to 256 px for the
   exe, installer and taskbar), the in-app logo and the first-run page mark. The SVGs go under
   `assets/`. Generate the `.ico` with a script kept in `scripts/` (no Hermes tooling).
5. **The "no Hermes left" check**: `scripts/check-names.ps1` searches the tracked files (contents and
   file names), case-insensitively, for `hermes` and `nous` against an explicit allow-list
   (`scripts/check-names.allow`: `THIRD_PARTY_NOTICES.md`, the license texts under `licenses/`, and
   the one README paragraph, each with a pattern); it exits non-zero on any other hit. It runs at
   the end of `scripts/native/check.ps1`.
6. Tests and snapshots that contain the old name are updated; the name appears in snapshots only
   where the UI shows it (title bar, About, welcome page): the reviewer accepts those.

### CP9.3 — Docs of the repository (S–M)

1. `README.md`: a proper, human-readable front page: what Athena is (a local agent app, Rust
   backend, native GPUI interface, for the user's own machine and any OpenAI-compatible endpoint),
   what it can do, how to install or build it, where the data lives, a short tour, the status (v0.5,
   Windows, GPUI only) and an acknowledgement paragraph: heavily inspired by NousResearch's Hermes
   Agent (agent design, skills, memory), with code adapted from Goose (providers and the loop) and
   Zed's GPUI (through GPUI Kit), all under their licenses.
2. `AGENTS.md` (and `CLAUDE.md`'s pointer) rewritten for one app: rules about the Tauri page and the
   Hermes frontend, "port Hermes" and "cite the source" go; "copy, never depend" stays as a general
   rule for new code; commands, crate list and "where things are" true. `docs/ARCHITECTURE.md`,
   `CONVENTIONS.md`, `WORKFLOW.md`, `TESTING.md`, `PITFALLS.md`, `RELEASING.md` and
   `INSTALLER-TUTORIAL.md` brought up to date; `GAPS.md` and `FEATURES.md` rewritten for what Athena
   is now and what is missing (what the trial left as is stays listed).
3. Stale planning material is removed or moved under `docs/history/` with one line saying it is
   history (`PLAN.md`, `docs/backend/`, `docs/opencode/` (the opencode plugin is dropped), progress
   notes); `docs/native-ui/` and `docs/acp/` stay as far as they describe what exists. Nothing
   points at a deleted file (a link check script).

### CP9.4 — User docs and the Athena skill (S–M)

1. `docs/user/`, brief but explanatory, with pictures only where text cannot say it (taken from our
   own test instance): getting started and first run; setting up a provider (OpenAI-compatible
   endpoints: Ollama, LM Studio, llama.cpp, OpenRouter) and a model; changing a provider's
   settings; modes and permissions; projects and threads; skills (use, create, edit); memory; the
   diff and files panes; the terminal; settings, text size and themes; keyboard shortcuts; using
   Athena from an editor over ACP; data folders, backup and troubleshooting. Every setting or
   action the docs name must exist (the reviewer checks the quoted labels against the code).
2. The **Athena skill** (bundled like the other skills and installed into the user's skills folder
   on first run): the equivalent of Hermes's `hermes-agent` skill. Read that skill in
   `C:\Users\alexandros\repos\hermes-agent` once for its shape, then write Athena's own from the
   code: where config and data live, how to add a provider, a skill, a memory entry, a tool, a
   theme; how the crates fit together; how to build, test and check; the conventions. It points at
   `docs/user/` and `docs/ARCHITECTURE.md` rather than repeating them, and contains no "Hermes".

### CP9.5 — Release readiness and the repo rename (S)

1. The whole-phase pass: `scripts/check-names.ps1 -Strict` clean (no `TEMPORARY:` entry left in
   `scripts/check-names.allow`), the docs link check, `cargo build
   --workspace --locked`, every test suite, `scripts/native/check.ps1`, the native live checks and
   the a11y check; the installer built into `target/claude` (not released), installed to a scratch
   folder and started once to confirm shortcuts, icon and data folder name. **The installer is
   written here** (the user's decision, 2026-12-09; CP9.1 left none): a standalone NSIS script,
   adapted from the old Tauri template (`git show 1e1ba8f:crates/desktop/nsis/installer.nsi`)
   without Tauri's include files and `nsis_tauri_utils` plugin: a per-user install (no admin) of
   the app and the ACP binary (`athena.exe`, `athena-acp.exe` after CP9.2) and the notices, Start
   menu and desktop shortcuts carrying the application id (`app_id.rs`), the "Installed apps"
   entry, and an uninstaller. `scripts/build-installer.ps1` builds the release exes and runs
   `makensis`; it first checks that `makensis` is found (on `PATH`, or under
   `%LOCALAPPDATA%\tauri\NSIS\` where Tauri's CLI left NSIS 3 on this machine) and, if not, stops
   and says how to get it (`winget install NSIS.NSIS`, or https://nsis.sourceforge.io). A test
   replaces the one CP9.1 deleted from `app_id.rs`: the script registers the same application id
   and every file it names exists. `release.ps1` then works again (its installer path follows the
   script's output name). The release version
   proposed (0.5.0) and `CHANGELOG.md` written (not tagged, not published).
   proposed (0.5.0) and `CHANGELOG.md` written (not tagged, not published).
2. The repository rename, prepared and not done by an agent: `docs/RENAMING.md` (deleted after) with
   the exact steps for the user: close the app and the worktrees, rename the GitHub repository to
   `athena` (`gh repo rename athena`), update the remote, rename the folder `hermes-rs` to `athena`
   and the worktrees, and what else on the machine names the old folder (shortcuts, `target`
   folders, the coding assistant's memory folder). Nothing in the repo refers to the old folder name.
3. The phase's last checkpoint: the Sonnet visual check looks at every screen that shows the name or
   the icon (both themes), the docs are brought up to date, the whole-phase user checklist is
   written, and the user decides about the release.

---

## Decisions (user, 2026-11-17)

- GPUI stays the framework; Zed themes should keep working.
- Structure and look follow t3code: "what if t3code was built by the Zed team".
- Depend on Zed as little as possible, entirely if possible (here: GPUI only, through GPUI Kit).
- Visual checks favour text (layout dumps, snapshot diffs) over screenshots, to keep tokens down.
- The three rule changes in README.md are approved (written into AGENTS.md).
- A Sonnet orchestrator, Sonnet implementers, Opus for hard checkpoints and for review, Haiku for
  small mechanical work and visual triage (the table in *How the work is run*).
- The finished app ships as v0.5.

Later (not needed before Phase 0): whether text selection across messages is needed (revisit after
CP4.1); whether the Tauri app is retired or kept as a fallback (decide at CP9.1).
