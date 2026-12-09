# Phase 8 progress

Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-polish

## CP8.1 — First run, polish, accessibility, installer
Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-polish   Model: Sonnet 5.5 (subagent)
Cut from `main` at 534c390. Uncommitted. **Phase 8 is not done**: its criterion is the user using the app for real work
for a few days, and what they hit becomes the last checkpoint's work.

### Files
New:
- `crates/native/src/onboarding.rs`, `onboarding/tests.rs`: the welcome page and its tests.
- `design/a11y.rs`: `AccessibleExt::{control, named}`, the focus ring, `Modal`.
- `app_id.rs`: the AppUserModelID.
- `a11y_tests.rs`, `keyboard_tests.rs`, `scale_tests.rs`; `gallery/welcome.rs`.
- `crates/desktop/tauri.native.conf.json`, `scripts/build-installer.ps1`, `scripts/native/a11y-check.ps1`,
  `licenses/ISC-lucide.txt`.

Edited: `crates/native/src` (settings, sidebar, panel, terminal, thread, workspace, app, main, notify, titlebar,
ui_state, design, dev, gallery, testing), `crates/desktop/nsis/installer.nsi`, `scripts/release.ps1`,
`THIRD_PARTY_NOTICES.md`, docs (AGENTS, ARCHITECTURE, TESTING §6, PITFALLS, RELEASING, INSTALLER-TUTORIAL, native-ui
README and PHASES). **No file of `hermes_core`, the runtime, the store or the Tauri backend's Rust code changed**;
`Cargo.lock` unchanged; no version change.

### 1. First run
- With no endpoint in `config.json`, once the core is up the main area shows **Welcome to Hermes** (t3code's
  `WelcomePage.tsx`: title, bands with a label column, actions at the foot): *Model* = the very rows and form of
  Settings ▸ Providers (the new-endpoint form already open), *Projects* = the user's folders and "Add folder" (the
  system folder dialog). It is a mode of `SettingsView`, so the API key is handled exactly as CP7.1's (masked field,
  sent once, Windows Credential Manager, shown back as the core's mask). "Start" is disabled until an endpoint exists;
  "Start without a model" skips. Either sets `welcome_done` in `native-ui.json`. Escape never skips. Opening Settings
  or picking a thread closes it for this run. `--dev` / `--dev-provider` runs never show it.
- The first endpoint saved from the page becomes the default. With no model typed, the server is asked which to start
  with (`endpoints::activate`, in `settings/backend.rs`).
- No project and no thread: the existing "What should we work on?" hero with "Add project".
- Tests: `onboarding::tests` (6), four over a real `Core` on an **empty** `hermes_testdir` folder with a wiremock
  server (form refusal, save, default model from the server, add a folder, Start, not shown again; skip leads to the
  hero; a configured folder never sees it; Settings replaces it), two over the fixture (three window sizes, names).

### 2. Accessibility and keyboard
- **GPUI Kit's AccessKit support needs no switch**: `gpui-pre` builds the tree whenever assistive technology asks the
  window for it (it is off only for an app made "inaccessible", which ours is not). What was missing was ours: `div`s
  with click handlers had no role, so they were not in the tree. About 35 of them now use `control` (role, name, Tab
  stop, focus ring in the `ring` token, drawn inset) or `named` (a list entry whose keys are handled elsewhere); every
  text field has a name; the caption buttons are named.
- Lists: the sidebar, the files tree and the settings' section list are one Tab stop each (arrow keys inside). The
  sidebar's hover buttons (rename, archive, delete, new thread in a project) are not Tab stops (F2, Del, Ctrl+N).
- Modal only: the questions (sidebar and settings), the palette and the finder trap the focus; closing a question
  gives the keyboard to the sidebar / settings screen, closing the palette with Escape to where it was.
- Terminal: Tab goes to the shell; **F6 / Shift+F6** leave it and come back. Settings editors (memory, SKILL.md):
  **Tab inserts two spaces**, Shift+Tab and F6 leave. The message box: Tab accepts a suggestion, otherwise moves on;
  Shift+Tab goes back (it used to keep the focus).
- **Bugs found by the keyboard tests and fixed**: Enter on any button inside the sidebar opened the row under the cursor
  instead of pressing the button (Del and F2 likewise acted on the row); with a delete question open, Enter on Cancel
  would have deleted. The files tree took Enter and Space from its toolbar buttons the same way.
- Tests: `a11y_tests` (the walk over every gallery story and state: every control observed has a name; the source
  check: every click handler is on a control or says why; two tests of the checks themselves), `keyboard_tests` (5),
  `settings::hermes` editor test updated (Tab indents, F6 and Shift+Tab leave).
- **UI Automation, our own instance** (`scripts/native/a11y-check.ps1`, fixture): ok. Windows sees the window with 115 elements after the
  script opens a thread through UI Automation itself (the row's Select): 81 buttons, 20 tree items, 2 tabs, the tree
  "Projects and threads", the edit "Message", the caption buttons by name; no control without a name. It also shows the
  gap below: the 8 text elements have no text.

### 3. Scaling and polish
- `scale_tests` (2): every story and state drawn at 100% and 150% has no cut label that 200% (the baselines' factor)
  does not have, except the composer chips, which drop their label to a clipped second line by design; the frame with
  panel and drawer open and every settings section fit a maximised 1920 x 1080 screen at 100, 150 and 200%.
- Pictures at 100% and 150% of every story in both themes (artefacts, not baselines):
  `target/claude/snapshots/scale-100/`, `scale-150/` (`--ignored other_scales`). 110 sheets per factor. The implementer looked at a
  sample only (app frame at 100% light, welcome at 150% dark, settings at 150% light, tool cards at 100% dark) and saw
  nothing clipped or overlapping; **the rest have not been looked at**.
- Polish done: `Color::fade` for the translucent dark tokens (`border`, `muted`, `accent`) that other modules set with
  `with_alpha` (light grey borders around thumbnails, the terminal list and toolbar, the `/command` card, the surface
  chooser's and terminal list's hover); the command card keeps `border` and `muted` whole on dark so it is still seen.

### Deferred items from earlier checkpoints

| Item | From | State |
|---|---|---|
| `with_alpha` on translucent tokens outside Settings | CP7.1 review | **Done** (`Color::fade`) |
| Tab / indent in the editors | CP7.2, CP7.3 | **Done** (see above) |
| Toast headed "Windows PowerShell" | CP5.3 | **Done** for an installed app (`app_id.rs` + installer); builds from `target/` keep it. Not seen on a real install: user step |
| Tab order never walked | CP7.1 | **Done** (headless); real keyboard is on the checklist |
| Section list not following the arrow keys | CP7.2 | Was fixed in CP7.3 |
| Fonts and density settings | CP7.1 | **Left.** Every size is a `px` constant used directly by each module; a setting needs the tokens to become a scale read at render, which touches every module and layout baseline of Phases 2 to 6. Windows' display scaling works; its "text size" setting is not read |
| Turn fold grouping as t3code (whole turn under one "Worked for", tool groups inside) | CP4.2 | **Left.** Structural: the reasoning row owns a live `TextViewState`; changes the timeline model |
| File icons and middle truncation in the changed-files tree; virtualised group list and tree (caps at 150 / 250) | CP4.2 | **Left.** Needs an icon set / a nested virtual list |
| Branch name's middle cut can show only its tail | CP4.3 | **Left.** `MiddleTruncate`'s behaviour, tightest case only |
| Code block wrap toggle, language label at the left | CP4.1 | **Left.** Needs a GPUI Kit change |
| Sidebar's flat "card rows" as an alternative to folders | Phase 3 | **Left.** A second row style and a setting; a product choice |
| Terminal scrollbar in the scrolled state | CP6.3 | **Left.** Needs our own scrollbar in the renderer; the "N lines below" pill and Shift+PageUp cover it |
| Terminal split panes, rename | CP6.3 | **Left.** Features, not polish |
| Staged diffs unvirtualised; no bulk apply | CP7.2 | **Left.** Bulk apply needs a core operation |
| Usage chart, token-type shares, period toggles, price overrides | CP7.3 | **Left.** Features |

### Accessibility gaps left
- **Message text is not read.** The thread's markdown, the tool cards' output and most labels are painted text without
  accessibility nodes (GPUI exposes text only for elements made with its `text!` macro; Kit's markdown view makes
  none). A screen reader finds the controls (including "Copy message") but not the conversation. This is the largest
  gap and needs work in GPUI Kit or a per-message text node of ours.
- The terminal's contents are not exposed (a name only).
- GPUI Kit's own, no way to name from here: the folding arrows in the file viewer's gutter (nameless buttons, exempted
  in the walk) and the body of its diff view (a Tab stop with no role, allowed in the keyboard test).
- Borders are resized with the pointer only (double click resets); no keyboard resize.
- The sidebar's and tree's rows tell a screen reader the selected row through AccessKit's active descendant; not
  verified with Narrator.
- No high-contrast theme, no reduced-motion setting.

### Measurements (measure and report only)
Release builds of this tree under `target\claude\release` (built by `build-installer.ps1`), this machine, 5 runs each,
20 s idle before memory is read; process tree summed. Native: its own empty folder `target\perf\native-home` with the
mock endpoint in `config.json`, times from `Start-Process` (script polled every 10 ms) and the app's own
`first-frame-ms` (from the start of `run`). Tauri: `scripts/perf/perf.ps1` (`HERMES_PERF_EXE` = that build, data in
`target\perf\home`, port 47810, its own WebView2 profile); run 1 with `-Cold`. The mock server was not running (idle
only). The script was a one-off in the session's scratch folder.

| | Native (`hermes-native`) | Tauri (`hermes-desktop` + WebView2) |
|---|---|---|
| First run (native: empty data folder; Tauri: empty WebView2 profile) | window 719 ms, first frame 797 ms (in-process 325) | first paint 2387 ms (server up 746, first page call 1798) |
| Later runs, median of 4 | window 281 ms, first frame 307 ms (in-process 284) | first paint 728 ms (server up 86, first page call 702) |
| Later runs, range | frame 293 to 367 ms | first paint 713 to 769 ms |
| Idle working set | 72 MB (78 on the first run), 1 process | 501 to 516 MB, 7 processes (the app 37 to 39 MB, WebView2 the rest) |
| Idle private memory | 91 to 92 MB | 273 to 282 MB |

Read with care: "first frame" and "first paint" are not the same event (neither says the thread list has been read);
summed working sets count pages shared between WebView2's processes more than once, so private memory is the fairer
column; both folders had no threads; the native binary is 59 MB, `hermes-desktop.exe` 42 MB (plus the webapp and the
installed WebView2). No performance work was done.

### 5. Installer
- `scripts/build-installer.ps1` (new; `release.ps1` now calls it): builds `hermes-native` in release, stages it in
  `target\native-bundle\`, runs Tauri's bundler with `tauri.native.conf.json`.
- `nsis/installer.nsi`: shortcut **Hermes (native)** with AppUserModelID `com.hermes-rs.native`; the registry entry that
  names that id "Hermes" (so the toast is headed "Hermes"); asks to close a running native app; uninstall removes
  program, notices, shortcut and key; everything is skipped when the bundle has no native exe. `/NS` and updates are
  honoured. Data folder untouched.
- The bundle adds `notices\` (third-party notices, licence texts, Inter OFL, theme licences) and `hermes.ico`.
  `THIRD_PARTY_NOTICES.md` has a section for GPUI Kit, GPUI, alacritty_terminal and vte, AccessKit, syntect, Lucide,
  Inter, One and Ayu. It lists the main components, not every crate in `Cargo.lock`.
- **Built here, not run and not installed:** `target\claude\release\bundle\nsis\Hermes_0.4.0_x64-setup.exe`, 47.9 MB
  (Tauri CLI 2.12.5 from the npm cache, `-TauriCli`; the frontend's `dist-webapp` copied from the main checkout and
  removed after). The generated `installer.nsi` was read: `File` lines for the native exe and notices, the shortcut and
  registry code, the matching deletes. **No install, upgrade, uninstall, shortcut or toast has been exercised.** The
  template was copied from tauri-cli 2.12.4; 2.12.5 built it without complaint, its template changes were not compared.
  It is a test build with version 0.4.0, the same number as the published release: do not publish it as is.

- **Version**: not changed. For v0.5 (Phase 9) propose `scripts/bump-version.ps1` also set
  `crates/native/Cargo.toml` and its `Cargo.lock` entry (today it knows only the Tauri app's three places; the native
  About page shows its own package version, 0.4.0).

### Tests (all `CARGO_TARGET_DIR=target/claude`)
- `scripts/native/check.ps1` (no `-Update`, the final native run): **"native check: all ok"**. In it
  `cargo test -p hermes-native`: **732 passed, 2 ignored** (Phase 3's seed helpers), then the snapshot comparison.
- `cargo test -p hermes-native --features snapshots --lib other_scales -- --ignored`: 1 passed (writes the pictures;
  run before the last small changes: the focus return of the questions and the caption buttons' names, neither paints).
- `cargo test -p hermes_core`: 166 passed. `cargo test -p hermes-desktop`: **not run** (no Rust of that crate or of a
  shared crate changed; only the installer template, an overlay config and docs).
- `cargo build --workspace --locked`: ok. `scripts/perf/native-thread-check.ps1`: ok (1,200 characters streamed and
  stored). `scripts/perf/native-approval-check.ps1`: ok (question, then command allowed and denied).
- `scripts/native/a11y-check.ps1`: ok.
- `scripts/clean-test-temp.ps1`: dry run 21 folders, removed; then 5 younger ones with `-OlderThanMinutes 0` (no cargo
  or Hermes process running); last dry run 0. No process of ours left. `tools\node`, `target\perf` and the copied
  `target\hermes-src` removed from the worktree.
- Not run: clippy, rustfmt (new files are not rustfmt-checked).

### Snapshots (against `git HEAD`)
New: `crates/native/snapshots/welcome-t3-light.png`, `welcome-t3-dark.png`.
Changed (dark only, each looked at; the `fade` change): `composer-attachments-t3-dark.png` (thumbnail borders),
`composer-commands-t3-dark.png` (the `/usage` card), `terminal-t3-dark.png` (toolbar pill, terminal list),
`panel-terminal-t3-dark.png` (toolbar pill). No other baseline differs. Accepted by copying the reviewed
`.actual.png` files, not with `-Update`.

### Deviations
- The welcome page has two bands (model, projects), not t3code's agents / projects / phone; no history import there
  (Settings ▸ Data has it).
- Native notifications use our application id only when `uninstall.exe` lies beside the program (no registry read).
- `main.rs` is a window program in release builds (`windows_subsystem`), so no console opens from the Start menu;
  redirected output still arrives.
- `hermes-native` prints `first-frame-ms=<n>` on stderr (as `--spike` did), used for the measurements.
- A `control` takes the focus when clicked, as Kit's buttons do (a tool card's header, a tree row).

### For the reviewer
1. **Not reviewed by anyone yet**, and large: about 35 click sites changed. Look first at
   `design/a11y.rs`, `onboarding.rs`, the `keys_are_ours` change in `sidebar/view.rs`, and `installer.nsi`.
2. **Focus behaviour changed with the mouse too**: a `control` takes the focus when clicked. A click on a tool card's
   header, a diff or tree row, a terminal toolbar button or a menu row now moves the keyboard off the message box.
   Check the terminal toolbar and the composer's menus with a real pointer. `named` rows do not take focus.
3. `keys_are_ours`: the sidebar's keys now act only with the list, the question card itself or its text fields
   focused. After a click on one of its buttons (they are focusable), arrows do nothing until the list is clicked.
4. A delete question opens with the card focused, where Enter still accepts (as before). Consider focusing Cancel.
5. `Modal::sync` and the palette/finder focus traps are exercised headless only; the finder has no keyboard test.
   A question opened while the settings' select list or a Kit popover is open was not tried.
6. The a11y walk sees only observed elements (Kit controls and `.probe()`d ones). The source check covers the rest
   but is textual: it accepts `.control(` / `.named(` within the same builder chain by line heuristics, and
   `// a11y:` excuses. It does not see `on_mouse_up`, `on_drag` or key handlers.
7. Naming choices to check: the sidebar row's name is the title only (not its status, time or "unread"); the ask
   panel's choices claim RadioButton / CheckBox; tool cards use the card title (a command line) as their name, which
   Narrator reads whole.
8. `Dump` now reads "focused" from the painted ring for GPUI-made focus handles (`ProbeFacts::ring`): any inset shadow
   of 2 px counts. `.probe()` moved before `track_focus` on the sidebar, files panel, settings nav and terminal.
9. `scale_tests` compares against 200% (what the baselines use) and excludes chip labels. It does not check vertical
   clipping inside a story, and the 150%/100% pictures were only sampled: a visual pass over
   `target/claude/snapshots/scale-*` is still worth doing. The brief's "polish pass over every gallery screen with a
   subagent review" was therefore only partly done.
10. First run: `check_first_run` asks `SettingsApi::read` once. A config whose providers are unreadable reads as "no
    endpoint" and shows the page; saving there writes `config.json` the same way Settings does (check
    `endpoints::save` on a corrupt file: it is the core's behaviour, unchanged). Choosing "Start" with an unreachable
    server and no model leaves an empty default model.
11. Every `endpoints::list` reads Windows Credential Manager for a key by endpoint id (CP1.3's design). The first-run
    real-core tests use unlikely ids (`welcome-test-*`) and never type a key.
12. NSIS: `NativeWasInstalled` / update-mode shortcut logic and `CheckIfAppIsRunning` for the second exe are untested.
    The uninstaller deletes the AUMID key also when no native app was installed (harmless).
13. `bump-version.ps1` does not bump `hermes-native`; version unchanged here.

### User checklist (the Phase 8 trial)
Phase 8 ends with your trial. Everything below that touches your real data, credentials or installed programs is yours
to run; no automated check did it. Commands are PowerShell.

**A. Before the first run on your real data**
1. Close the Tauri app (and Zed, if it runs `hermes-acp.exe`). Check Task Manager shows no `hermes-desktop`,
   `hermes-native` or `hermes-acp`.
2. Back up the data folder (API keys are in Windows Credential Manager and are not part of it):
   `Copy-Item -Recurse "$env:APPDATA\hermes-rs" "$env:APPDATA\hermes-rs.backup-before-native"`
3. Build from this worktree (or from `main` once merged), in a **new** PowerShell window (so neither
   `CARGO_TARGET_DIR` nor `HERMES_RS_HOME` is set):
   `cd C:\Users\alexandros\repos\hermes-rs-n8; cargo build --release -p hermes-native --bin hermes-native`.
   This builds into the worktree's own `target\release`, not your main checkout's (where the Tauri app runs from)
   and not `target\claude` (agents stop processes they find there, which would close your app mid-turn).
4. In that window run `.\target\release\hermes-native.exe`. Your threads and projects appear; no welcome page (you
   have an endpoint). If the Tauri app is still open it says "Hermes is already open" and exits: close the other one
   first.
5. **To go back:** close it and start the Tauri app: both read the same folder. If something looks wrong in your data:
   close both, `Rename-Item "$env:APPDATA\hermes-rs" hermes-rs.after-native`, then
   `Copy-Item -Recurse "$env:APPDATA\hermes-rs.backup-before-native" "$env:APPDATA\hermes-rs"` (what you did since the
   backup is then only in `hermes-rs.after-native`). Build the Tauri app from the same commit if you update it.

**B. First run, on an empty folder (your data untouched)**
6. `$env:HERMES_RS_HOME="$env:TEMP\hermes-first-run"; .\target\release\hermes-native.exe`: the welcome page
   (title bar "Welcome") with the endpoint form open, and "Start without a model" / "Start" at the foot of the
   window. Give the endpoint a name you do **not** use in your real setup: API keys are kept in Windows Credential
   Manager by the endpoint's name for every data folder alike, so a key typed here under a real name replaces the
   real one, and deleting the endpoint here deletes that key. Best type no key (a local server needs none).
   "Test connection", save, "Add folder", "Start". Restart: no welcome page. Close it, delete the folder,
   `Remove-Item Env:HERMES_RS_HOME`. (A key you did type stays in Credential Manager ▸ Windows Credentials,
   under the endpoint's name: remove it there.)
7. Start it again on a second empty folder and press "Start without a model": "What should we work on?" appears.
   Also try Escape on the page (it does not skip), and Settings from the sidebar (the page gives way, and comes back
   at the next start until passed).

**C. What to try over a few days** (note anything that is wrong, slow, missing or annoying: that list is the next
checkpoint)
8. Real turns: long answers while scrolling up; approvals and questions, also with the window in the background;
   stop and queue; switch model and mode mid-thread; attach an image.
9. The diff tab after a turn (revert only in a repository you can afford), Files, `Ctrl+P`, "Open in editor".
10. The terminal: your shell, a long-running command, `vim` / `less`, resize, close the app while something runs.
11. Settings, memory, skills, staging, usage (the Phase 7 checklist).
12. Sidebar: rename, archive, delete, move between projects, filter.

**D. Keyboard**
13. Without the mouse: Tab and Shift+Tab through the window (a blue ring shows where you are); Enter or Space presses.
    In the sidebar and the files tree, Tab to the list, then arrows, Enter, F2, Del.
14. `Ctrl+J`: in the terminal Tab goes to the shell; F6 leaves, Shift+F6 returns. In a memory editor Tab indents and F6
    or Shift+Tab leaves. In the message box Tab accepts a suggestion, otherwise moves on.
15. Delete a thread from the keyboard: the question holds the focus; Tab to Cancel and press Enter (nothing is
    deleted). Escape also cancels.

**E. Narrator** (hand only)
16. Win+Ctrl+Enter starts and stops Narrator. Start the app, then Narrator.
17. Tab through the window: each stop is announced with a name and a kind ("Toggle sidebar, button"). Note any "no
    name", "group" or silence.
18. In the sidebar list press the arrows: is the highlighted thread read? Same in Files and in Settings' section list.
19. Open the palette (`Ctrl+K`) and type: are results read as you move? Open a question: is its title read?
20. Scan mode (Caps Lock+Space) over a thread: expected today is that **message text is not read** (known gap).

**F. Display scaling** (hand only)
21. Settings ▸ System ▸ Display: 100%, 150%, 200% (and, with two screens, drag the window between them). At each: the
    title bar and its buttons, sidebar, a thread, the composer's footer, right panel, drawer, settings, the welcome
    page. Nothing cut or overlapping; text sharp; snap layouts on hovering maximise.

**G. Installer** (hand only; it installs over your current Hermes)
22. Back up the data folder as in step 2, and keep the installer of the version you have now (v0.4.0 from the
    GitHub release) to go back with. Use the v0.4.5 setup from the GitHub release, or build it:
    `powershell -File scripts\build-installer.ps1` (needs the frontend built: `scripts\build-hermes-webapp.ps1`).
23. Close every Hermes window (Tauri app, native app, Zed's `hermes-acp`). With your current version installed, run
    the new setup. It installs into the same folder (`%LOCALAPPDATA%\Hermes`). Start menu has **Hermes** and
    **Hermes (native)**; both start; starting the second while the first runs says "Hermes is already open". No
    console window opens beside the native app. Settings ▸ Apps shows one "Hermes".
    Run the setup once more while the native app is open: it offers to close it first.
24. In the native app start a turn that asks for approval, switch to another window: the taskbar flashes and the
    notification is headed **Hermes**; clicking it opens the thread. Pin it to the taskbar and restart.
25. `%LOCALAPPDATA%\Hermes\notices` holds the licences.
26. Uninstall (leave "Delete the application data" unticked; ticked, it deletes the WebView2 profile
    `%APPDATA%\com.hermes-rs.desktop` and `%LOCALAPPDATA%\com.hermes-rs.desktop`, never `%APPDATA%\hermes-rs`): both
    programs and both shortcuts go; `%APPDATA%\hermes-rs` stays. Install again.
27. **To go back** to the Tauri-only install: uninstall as in step 26, then run the v0.4.0 setup you kept. (Installing
    the old setup over the new one without uninstalling leaves `hermes-native.exe` and its shortcut behind: the old
    installer does not know them.)

**H. Known not to work** (no need to report these; they are listed under "Accessibility gaps left" and "Deferred
items")
- Narrator does not read the conversation's text (messages, tool output) or the terminal's contents; it reads the
  controls.
- No font size or density setting (CP8.9 added both, in Settings ▸ Appearance); Windows' "Text size" setting is not
  followed (display scaling is).
- Borders between panes resize with the mouse only.
- Notifications are headed "Windows PowerShell" when the app runs from `target\`; "Hermes" only once installed.
- A selected thread row with its hover buttons shown cuts the title without an ellipsis; text fields show only the
  caret (no ring) when reached with Tab; a few icons are blank (the `/init`-style built-in command rows, the
  `/usage` card's header).
- The terminal has no scrollbar when scrolled up (the "N lines below" pill and Shift+PageUp instead), no split panes.

### Released as 0.4.5 (2026-12-01)
The user asked for this branch to be released as v0.4.5: merged into `main`, both apps' version raised (the notes
above that say 0.4.0 describe the build before that). The native app ships as a preview beside the Tauri app; Phase 8
stays open until the trial below.

### Visual check (Sonnet 5.5, 2026-12-01)

No code changed, no snapshot accepted. `<S>` =
`C:\Users\ALEXAN~1\AppData\Local\Temp\claude\27b2cb05ce638374\cd4aa9ac-2faa-4b23-9783-2cfc3ad927f8\scratchpad\vc`
(temporary); gallery pictures are `crates/native/snapshots/` (200%) and `target/claude/snapshots/scale-{100,150}/`
(no source file is newer than them).

**Looked at**
- Every gallery story except `button-ghost-muted`, as tiled crops, in at least one theme and scale: all `welcome`
  states (100% both themes, 150% in part, 200% new baselines both themes); frame, sidebar, thread, tool cards, composer,
  menus, approvals and questions, diff, files, terminal, settings, memory, skills, staging, review results, usage,
  palette, finder, toasts, title bar, header, empty states, small components; 100%, 150% and 200% samples.
- Own instance (`target/claude/debug/hermes-native.exe`, data `target\native-test\vc-*`, removed afterwards;
  `PrintWindow` of that process only; posted keys; this monitor is 100%): first run on an empty folder (dark and light,
  welcome, its foot, "Start without a model" to the hero); fixture Tab walk (sidebar, header, composer, right panel,
  settings, delete question) in both themes in part.
- t3code references `app-thread-dark`, `app-terminal-open`, `composer-model-picker`. No new t3code screenshot (there is
  none of a welcome page; none taken).

**Changed baselines: all four intended and correct** (`with_alpha` to `fade`): `composer-attachments-t3-dark` (light
grey thumbnail outlines gone), `composer-commands-t3-dark` (`/usage` card faint, still visible),
`terminal-t3-dark` and `panel-terminal-t3-dark` (toolbar pill and list borders faint, as `app-terminal-open.png`).
Side effect, low: in the dark terminal list the active row's ground is now barely visible; the white label carries it.

**Welcome baselines:** nothing clipped or overlapping at 100, 150 (sampled) or 200%, in either theme.

No clipping or overlap from scaling was found in what was viewed. Findings, most severe first:

1. **Medium (CP8.1 promise).** Composer: after the paperclip's ring, the next two Tab stops show nothing (mode and
   model chips by tab order). Dark, live 100%: `<S>\live\z2.png`, `fx-3.png`, `fx-4.png`. Code: `chip` and the send /
   stop button are bare `base::Button`s with no focus style (`thread/composer/view.rs` about 974 and 1605); send/stop
   was disabled in the walk, so code only for it.
2. **Medium.** Welcome page: the title bar reads **"Settings"** (both themes, live): `<S>\live\first-l-1.png`,
   `wl-1.png`. `workspace.rs` `topbar_title` returns it for any settings view, the welcome one included.
3. **Low to medium (new ring).** Sidebar list focus ring is broken on its left and right edges where the list's top and
   bottom scroll fades paint over it (both themes, live 100%): `<S>\live\ring.png`, `z3.png`, `fl-2.png`.
4. **Low to medium.** First run: "Start without a model" and "Start" are below the fold at 1100x780, 800x600 and in the
   900x820 story (the endpoint form is long). No gallery picture shows the `new` state's foot, so no baseline covers it.
   Live foot looked right: `<S>\live\first-l-2.png`, `wl-2.png`, `first-w-4.png`.
5. **Low.** Text fields focused by Tab show only a caret, no ring or border change (welcome Name and Base URL, settings
   search; dark, live): `<S>\live\z1.png`, `gst.png`.
6. **Low.** A sidebar row showing its action buttons cuts the title mid-word with no ellipsis ("Fix the sidebar wic";
   light, live): `<S>\live\dq-1.png`.
7. **Low, pre-existing.** The composer card's border is drawn across the model picker and the permissions popover (both
   themes, 100/150/200%): `composer-menus-t3-{light,dark}.png`, `<S>\pop.png`. Gallery only.
8. **Low, pre-existing.** `IconName::Terminal` is in neither icon bundle: blank space where the icon belongs in the
   `/usage` output card's header and built-in command rows such as `/init` (`composer-commands-*`, all scales).
   `IconName::Image` (`strip.rs:141`) is missing too (code only).
9. **Low, pre-existing.** Dark composer with long text: the scrollbar track is a pure black block on the grey card
   (`composer-t3-dark.png`, third state; `<S>\pop.png`).
10. **Low, pre-existing.** File finder: the selected row's ground hugs its text instead of spanning the list
    (`file-finder-*.png`; the palette's spans).
11. Developer flag only: `--theme "Default Light"` with no remembered theme still came up dark (the follow-system
    observer in `app.rs` appears to re-apply).

**Not verified:** every state in both themes at all three scales (sampled, mostly as downscaled montages at 150 and
200%, so 1 px defects there could be missed); real windows at 150 or 200% DPI and moving between monitors; hover,
scrolling, animation; palette, finder, terminal (F6) and editor focus live; welcome after saving an endpoint or adding
a folder in the real app (fixture story only); Narrator; installer, shortcut, toast. `check.ps1` was not re-run.

### Review (Claude Opus 5.5, 2026-12-01)

Read: the whole diff and every new file; the generated `installer.nsi` and Tauri's `utils.nsh` of the test build
already in `target\claude\release\nsis\x64` (no installer was built, run or installed in this review). Verdict: sound
after the fixes below.

**Fixed**
1. **Data loss, first run (serious).** A `config.json` that exists but does not parse (a hand edit gone wrong) reads
   as "no endpoint" in the core (`Settings::load` falls back to the default), so an *existing* user got the welcome
   page, and saving an endpoint there writes a fresh `config.json` over theirs (`endpoints::save` starts from an
   empty map when the file does not parse). `Workspace::check_first_run` now shows the page only when the file is
   absent or a JSON object (`onboarding::config_unreadable`, read on the background executor). Test
   `a_config_that_does_not_parse_is_never_written_over_by_the_page` (real core: no page, file byte-for-byte
   unchanged). Settings ▸ Providers keeps the core's behaviour on such a file (unchanged, pre-existing; noted below).
2. **Welcome page's title bar read "Settings"** (visual check 2): `topbar_title` says "Welcome" for it; asserted in
   two onboarding tests.
3. **Welcome "Start" / "Start without a model" below the fold** (visual check 4): the actions are a bar pinned at the
   foot of the page (top border, same column width); only the bands scroll (`welcome-scroll`, which `no_overflow`
   treats as vertically scrolling). The layout test now checks both buttons inside the window at 640x480,
   1100x700 and 1920x1080 (the old real-core tests used 1700 px tall windows, which hid this). Baselines
   `welcome-t3-{light,dark}.png` re-accepted after looking at them: the bar shows in all three states, nothing else
   moved.
4. **No focus ring on the composer's mode/model chips and the send/stop button** (visual check 1): both now draw the
   `design::a11y` ring when reached by keyboard; the send button's ground is the ring colour (`primary`), so its ring
   is drawn in the icon's colour (`message_action_foreground`). No baseline changes (rings are keyboard-only).
5. **Sidebar focus ring cut by the scroll fades** (visual check 3): the fades stop `RING_WIDTH` short of both sides.
   No baseline changes.
6. rustfmt: the files that were rustfmt-clean at `HEAD` and became unformatted, and the new files, were formatted
   (`palette`, `panel/finder`, `sidebar/render`, `terminal/{group,view}`, `thread/{header,view}`, `onboarding`,
   the three new test modules). Files already unformatted at `HEAD` (`workspace.rs`, `settings/render.rs`, ...) were
   left as they were.
7. The checklist: builds for the trial go into the worktree's `target\release`, not `target\claude` (agents stop
   processes there); the Credential Manager warning made precise (keys are kept by endpoint id for every data folder;
   deleting a test endpoint deletes that key); the installer's real dialog names ("Already Installed",
   "Add/Reinstall components", "Delete the application data" and what that box deletes); how to go back from the
   installer; a section **H. Known not to work**.

**Checked, no change needed**
- Installer: per-user (`installMode: currentUser`, so `SHCTX` = HKCU, `$SMPROGRAMS` the user's). The native exe,
  `hermes.ico` and the notices are bundle resources, so the template's own resource loops install and delete exactly
  those files (seen in the generated script); the uninstaller deletes only those, the shortcut when it still points
  at this install, and `HKCU\Software\Classes\AppUserModelId\com.hermes-rs.native`. "Delete the application data"
  removes `%APPDATA%\com.hermes-rs.desktop` and `%LOCALAPPDATA%\com.hermes-rs.desktop` (Tauri's, the bundle id),
  never `%APPDATA%\hermes-rs`. `HermesSetLnkAppUserModelId` is Tauri's macro with the id as a parameter (compared line
  by line). Paths with spaces are quoted by NSIS's own argument handling. Both exes are checked for running before
  install and uninstall (Restart Manager on the exact path). Upgrade over a Tauri-only install: same product and
  folder; the native shortcut is created because no native exe was there. The overlay merges `bundle.resources` as an
  object (RFC 7396), so the webapp resource stays (seen in the generated script). `cargo build` / `cargo test` of
  `hermes-desktop` do not read the overlay (run here); a plain `tauri build` without it was not run, and the
  template's native parts act only when `hermes-native.exe` is in the install folder.
- **Nothing system-wide at app start or in tests.** `app_id::set_for_this_process` is
  `SetCurrentProcessExplicitAppUserModelID` (this process only); the app never writes the registry, Start menu or file
  associations; a toast uses our id only when `uninstall.exe` lies beside the exe. `app_id` tests read repository
  files and write one empty file in a `hermes_testdir` folder. One system store *is* touched by tests, by the core
  and not new here: `endpoints::list`/`save` read (and on delete remove) Windows Credential Manager entries by
  endpoint id; the onboarding tests use `welcome-test-*` ids and never store a key.
- Secrets: the API key goes only through the CP7.1 form (masked, sent once, the core's mask shown back); nothing new
  logs, formats or puts it in a URL; `first-frame-ms` carries a number only.
- Keyboard: `keys_are_ours` and the files tree's `TreeActivate` pass Enter/Del on to a focused button; the approval
  panel is unchanged apart from names (held keys are still swallowed by the panel, and a new request moves the focus
  to the panel container, not to a button); F6 / Shift+F6 and the editors' Tab are covered by tests.
- Measurements: described honestly (what each number is, which events, caveats on summed working sets); not
  re-measured in this review.

**Left (with why)**
- A delete question opens with the card focused and Enter accepts, as before CP8.1: the two-step Del then Enter is
  the design; Escape and Cancel decline. Focusing Cancel instead is a product choice for the user.
- Settings ▸ Providers on an unparseable `config.json` still writes a new file on save (core behaviour, Phase 1).
  Worth a core fix (refuse to write over a file that does not parse) in the follow-up checkpoint.
- Visual check 5 to 11: text fields show only a caret when reached with Tab (Kit's input), the hover-row title cut
  without an ellipsis, the composer card border across popovers, the missing `Terminal` / `Image` icons in the icon
  bundle, the black scrollbar track, the finder's short selection ground, `--theme` with no remembered theme: small,
  mostly pre-existing, not in this checkpoint's risk; listed in the checklist's section H where a user would see them.
- `THIRD_PARTY_NOTICES.md` names the main components, not every crate in `Cargo.lock` (MIT notices of smaller crates
  such as syntect's are not copied into `notices\`). A generated full list (e.g. `cargo about`) is needed before
  v0.5 is published.
- Installing an older Tauri-only setup over this install without uninstalling leaves the native exe, shortcut and
  AUMID key behind (the old installer does not know them); written in the checklist (step 27).
- `cargo clippy -p hermes-native` cannot run: it stops on 6 `redundant_clone` errors in `hermes_tools`, a crate this
  checkpoint does not touch (pre-existing).

**Results** (`CARGO_TARGET_DIR=target/claude`)
- `scripts/native/check.ps1` (final run, no `-Update`): **native check: all ok**; in it `cargo test -p hermes-native`
  733 passed, 2 ignored (one new test).
- `cargo test -p hermes_core`: 166 passed. `cargo test -p hermes-desktop`: 130 + 68 passed (it needs Hermes's built
  frontend in `target\hermes-src`: the `dist-webapp` folder was copied from the main checkout for the run and
  removed after). `cargo build --workspace --locked`: ok.
- `scripts/perf/native-thread-check.ps1`: ok (1,200 characters streamed and stored). `native-approval-check.ps1`: ok
  (question answered, command denied). `scripts/native/a11y-check.ps1`: ok (115 elements, a thread opened through
  UI Automation, no nameless control).
- `cargo clippy -p hermes-native --all-targets`: does not reach our crate (pre-existing errors in `hermes_tools`).
- `scripts/clean-test-temp.ps1`: dry run 12 test folders (4.3 MB), removed, last dry run 0. No process of ours left.

**Not verified:** the installer (not built, run, installed, upgraded or uninstalled in this review); shortcut, AUMID and
toast heading on a real install; Narrator; real 150% / 200% DPI windows; the composer and sidebar rings and the
pinned welcome foot on a live window (headless tests and the gallery only); the measurements (not re-taken). All of
these are on the user's checklist above.

### CP8.2 — Top-right box, token numbers, keys, frame
Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: Sonnet 5.5 (subagent)
Uncommitted. Findings [4], [17], [1], [22], [21] of the user's trial.

#### [17] The two numbers: what each counts (investigated first)
- **"243k in, 7.8k out" (the turn footer)** adds up every model request of the turn. Each request sends the whole
  conversation again (system prompt, history, tool results so far), and the provider reports that whole prompt as the
  request's input tokens (cached tokens are a part of it, not extra). A turn of ten requests over a conversation of about
  24k tokens is therefore "243k in". It is what the turn *cost in tokens*, and it is correct as a sum.
- **"25.1k" (the context meter)** is the size of the *last* request's prompt against the model's window: what the next request
  starts from. That is the right number for "how full is the context". So the user was right that 25.1k is the context, and
  the footer was not wrong, only unlabelled: nothing said "all requests".
- **One real inaccuracy found in the meter, fixed.** The meter read the store's *last usage row* of the session. The
  background review and subagents record their calls under the same session id (their prompts are not the conversation's: the
  review sends the conversation plus its instructions, a subagent only its goal), so after a turn the meter could show a review
  row's size. `Core::note_context` now remembers the turn loop's own last request in memory as each `Usage` event arrives, and
  `usage_snapshot` prefers it (the store's last row stays the fallback after a restart). Test
  `hermes_core settings_tests::the_context_is_the_last_prompt_not_the_sum_of_a_turns_requests` (ten rows, then a bigger review row:
  the context stays at the loop's 25,100 while the store's last row says 31,000). Compression needs nothing: the next request's
  smaller prompt is what the meter then shows. The meter now also reads again at every request's `Usage` event (before, at the
  turn's end only).
- **Labels.** The footer reads "243k in, 7.8k out over 10 requests" (when more than one request), with a tooltip: "All 10 requests
  of this turn added up: 243k input tokens (cached ones included), 7.8k output tokens. Each request sends the whole conversation
  again, so the input counts it once per request. How full the context is now is in the thread details." The card's context row
  tooltip: "Context 25.1k / 200k (13%). The size of the last request's prompt against the model's window: what the next request
  starts from, not a sum of the turn's requests." Tests in `work.rs` and `header_tests.rs`.
- I could not read the user's own thread, so "25.1k is the last request of a ten-request turn" is the reading that fits the
  numbers (243k / 10 = 24.3k per request), not something measured on their data.

#### What was built
- **Thread details card** (`thread/details.rs`, gallery story `thread-details`; t3code `ThreadDetailsCard.tsx` and friends): a
  280 px glass card 12 px from the top right of the thread area. Rows: **Open in <editor>** (the Settings editor: "Zed", "VS Code",
  "Explorer", or "editor" for Automatic) with a menu arrow to open the folder in another editor once; the **branch** (with commits
  ahead/behind); **Push** (new `Backend::git_push`; a toast says how it went and git is read again; *changed in review:* core
  `git_review::push_upstream`, enabled only with an upstream and commits ahead, a second click confirms); **Changes vs origin/main +N -M** (branch commits plus working tree against the merge base with
  the trunk, `model::backend::base_changes`; "vs HEAD" when there is no trunk), which opens the diff tab; **Context** bar and
  `27k / 200k`, moved out of the composer's footer. Sections leave when empty; no folder and no context means no box.
- **Left out, and why:** "Add project script" (this app has no project scripts); the branch picker chevron (the branch row is
  read only); servers, automations, pull requests.
- **Placement and toggle:** an overlay in the thread area. Shown by default when the area is wide enough to keep the 736 px
  message lane clear of it (1320 px or more); otherwise only when the user turns it on (new "Thread details" button, first of the
  title bar's toggles; palette command "Toggle thread details"; the choice is `details` in `native-ui.json`). While the card is
  shown the title bar's git chip is hidden (no duplicate); with the card hidden the chip is as before.
- **Header data:** `GitSummary` gained `vs_base`; `HeaderInfo` is read exactly as before (background, at open, turn end, window
  activation). Two additive `Backend` methods (`open_folder`, `git_push`) with fixture implementations.
- **[1]** theme button removed from the sidebar footer (with `toggle_theme` and `SidebarEvent::ToggleTheme`).
- **[22]** the pane borders' hover fill removed (cursor and dragging unchanged).
- **[21]** `keymap.rs` (table in its module header) is now Zed's JetBrains keymap over its Windows defaults, mapped onto our
  actions; a command can have several keys (the first is shown). Terminal pass-through updated. New commands: Show project files,
  Show changes, Toggle thread details. `keymap::bind_all` registers everything; test
  `no_two_actions_share_a_key_in_the_same_context` runs it in a headless app and fails on a clash in one key context (Kit's own
  bindings included). The Keybindings page lists "also ..." keys in each row's description; the palette and tooltips show the first.

#### Keys that changed
| Command | Before | Now (the first is shown) |
|---|---|---|
| Show all actions | Ctrl+Shift+P | **Ctrl+Shift+A**, Ctrl+Shift+P |
| Toggle terminal drawer | Ctrl+J | **Ctrl+`**, **Alt+F12**, Ctrl+J |
| Go to file | Ctrl+P | **Ctrl+Shift+N**, **Ctrl+E**, Ctrl+P |
| Open settings | Ctrl+, | **Ctrl+Alt+S**, Ctrl+, |
| Show project files (new) | | **Alt+1**, Ctrl+Shift+E (pressed again it closes the panel) |
| Show changes (new) | | **Alt+0**, Ctrl+Shift+G (pressed again it closes the panel) |
| Toggle thread details (new) | | no key |

Unchanged (no JetBrains equivalent): Ctrl+K (palette), Ctrl+N (new thread), Ctrl+B, Ctrl+Alt+B, Ctrl+Alt+Shift+A, F6, Shift+F6.
Not mapped (no action here): Shift Shift, Ctrl+Shift+F12, Shift+Escape, Ctrl+{ and Ctrl+}, Ctrl+Alt+Left/Right, Shift+F6 as rename
(F2 stays), all editor, debug and run keys. In a terminal, Ctrl+`, Alt+F12, Alt+1, Alt+0, Ctrl+Shift+A/E/G/N and Ctrl+Alt+S go
to the app; Ctrl+E, Ctrl+P, Ctrl+K and the rest still reach the shell.

#### Tests
All with `CARGO_TARGET_DIR=target/claude`.
- `scripts/native/check.ps1` (no `-Update`): build and `cargo test -p hermes-native` pass (752 passed, 2 ignored); the snapshot step
  **fails as intended on 26 images** (not accepted: no `-Update`, nothing copied): 2 new, 24 changed, all under
  `target\claude\snapshots\<name>.diff.png` / `.actual.png`:
  new `thread-details-t3-{light,dark}` (the card; looked at by me, both themes at 200%);
  changed (each in `-t3-light` and `-t3-dark`): `palette` (Show all actions now Ctrl+Shift+A), `app-frame` and `sidebar`,
  `sidebar-more`, `sidebar-waiting`, `empty-states` (the theme button gone from the sidebar footer; the frame also has the new
  details toggle where it shows the title bar), `composer`, `composer-menus`, `composer-asks` (context meter gone from the
  footer), `thread-live`, `thread-tools-footer` ("over 12 requests" in the usage label; one diff image looked at: only that
  text), `panel-files` (3,100 pixels: not looked at; probably a shortcut label from the keymap).
  They need the Haiku visual check.
- `cargo test -p hermes_core`: 167 passed (one new). `cargo test -p hermes-desktop`: not run (no shared crate API changed).
- `cargo build --workspace --locked`: ok (needs Hermes's `dist-webapp`: copied from the main checkout for the run, removed after).
- `scripts/perf/native-thread-check.ps1`: ok. `native-approval-check.ps1`: ok.
- `scripts/clean-test-temp.ps1`: dry run 17 folders (test folders only), then `-Delete` removed 17. No process of ours left.
- Not run: `other_scales` pictures, clippy (pre-existing errors in `hermes_tools`), rustfmt.

#### User checklist
1. Open a thread in a repository, window maximised (1920 wide): a card at the top right with Open in ..., branch, Push, Changes vs
   origin/main +N -M and the Context bar. Narrow the window below about 1300 px: it goes and the branch chip appears in the title
   bar. Click the new first button at the right of the title bar: the card comes back over the thread; click again: it goes.
2. Click "Open in ...": your editor opens the folder. The arrow offers Zed / VS Code / File Explorer once.
3. Changes opens the diff tab (its scopes are the working tree, the turn and the thread; the row's count is against origin/main,
   as its tooltip says). Push: try it only on a throwaway repository with a local remote, never a real one. In a terminal:
   `git init --bare C:\tmp\remote.git`, `git clone C:\tmp\remote.git C:\tmp\play`, commit a file in `C:\tmp\play`, then
   `git push -u origin HEAD`; start a thread in `C:\tmp\play`.
   (a) Level with origin: the row is greyed and says "up to date".
   (b) Commit one more file and bring the window to the front: the row says "1 commit". Click once: it says "Click again to push"
   and nothing is pushed; wait 5 s: it is back to "Push".
   (c) Click twice: a toast "Pushed main to origin/main." (or your branch's name), and the row says "up to date" again.
   (d) `git checkout -b new`, commit: the row says "no upstream", greyed; its tooltip says how to publish the branch.
   (e) `git checkout --detach`: "no branch", greyed.
4. Run a turn with several tool calls. The context number grows request by request; the footer under the turn says "N in, M out
   over K requests" and its tooltip explains. The card's number is the last prompt, not the footer's total.
5. The sidebar's bottom left has Settings and Usage only. The theme is still in Settings > Appearance.
6. Hover each border (sidebar, thread, right panel, drawer): no highlight; the cursor changes; dragging works; double click resets.
7. Keys: Ctrl+` and Alt+F12 toggle the terminal (also while typing in it), Alt+1 shows the files tab and again hides the panel, Alt+0
   the diff, Ctrl+Shift+A the actions, Ctrl+Shift+N and Ctrl+E the file finder, Ctrl+Alt+S settings. Settings > Keybindings lists them.
8. At 150% and 200% scaling, light and dark: nothing in the card cut or overlapping.

#### For the reviewer
1. **Push** is a real `git push` from one click, with no confirmation (as t3code). It uses the core's `push` (upstream `origin`
   the first time). It is enabled on any branch (the status cannot say whether there is an upstream or anything ahead), so it can
   answer "Everything up-to-date". Consider a confirm.
2. `base_changes` runs about five git processes per header read (open, turn end, window activation, after a push); not measured
   on a large repository.
3. Forced on in a narrow window the card overlaps the timeline (like t3code's popover mode); the lane is not moved.
4. Visual: the open row's menu arrow is a Kit ghost button of 24 px in a 32 px row (t3code's fills the row height); the details
   toggle uses the `Info` icon (t3code's glyph differs). I looked at the story pictures (200%, both themes) only; the 100% and
   150% pictures (`--ignored other_scales`) were not looked at.
5. t3code states not captured, which the orchestrator would have to take: the card's hover and popup-open row states, the open
   "Open in" menu, a light-theme card.
6. Keymap: `ctrl-`` on non-US layouts (the user types Greek) may not be where the backtick is; Alt+F12 and Ctrl+J are the fallbacks.
   `ctrl-e` is bound globally, so it opens the finder from the composer too (no Kit input binding uses it here).
7. `thread-live` and `thread-tools-footer` baselines change only because the recorded fixture has several requests per turn, now
   read as "over 12 requests".
8. The core change is small (`Core::note_context`, in memory only). `hermes-desktop` was not run: its page calls
   `usage_snapshot(id, Some(..))` (unchanged); with `None` it now prefers the remembered value.

### Visual check (Haiku 5.5, 2026-12-01)
Pictures: `target\claude\snapshots\<name>.{actual,diff}.png`; baselines in `crates\native\snapshots\`. Cropped pairs
(baseline above, actual below) were made from the diff boxes, and the new details card was compared with
`docs\native-ui\reference\t3code\thread-details-card-dark.jpg` and `app-thread-details_open-maximized-dark.jpg`.

Verdicts, one per image:
- palette-t3-light: expected: "Show all actions" key Ctrl+Shift+P becomes Ctrl+Shift+A (single chip letter).
- palette-t3-dark: expected: same as light.
- app-frame-t3-light: expected: sidebar footer theme button removed; the rest unchanged.
- app-frame-t3-dark: expected: same as light.
- sidebar-t3-light: expected: theme button removed from the sidebar footer.
- sidebar-t3-dark: expected: same as light.
- sidebar-more-t3-light: expected: theme button removed.
- sidebar-more-t3-dark: expected: theme button removed.
- sidebar-waiting-t3-light: expected: theme button removed.
- sidebar-waiting-t3-dark: expected: theme button removed.
- empty-states-t3-light: expected: theme button removed.
- empty-states-t3-dark: expected: theme button removed.
- composer-t3-light: expected: context meter removed from the footer; the model label and stop button unchanged.
- composer-t3-dark: expected: context meter removed.
- composer-menus-t3-light: expected: context meter removed (the menu-open state is unchanged).
- composer-menus-t3-dark: expected: context meter removed.
- composer-asks-t3-light: expected: context meter removed (chunks 0, 3, 5, 7, 9 viewed).
- composer-asks-t3-dark: expected: context meter removed.
- thread-live-t3-light: expected: footer text "out" becomes "out over 12 requests".
- thread-live-t3-dark: expected: same as light.
- thread-tools-footer-t3-light: expected: "over 12 requests" in the usage label.
- thread-tools-footer-t3-dark: expected: same as light.
- panel-files-t3-light: expected: "Go to file" key chip Ctrl+P becomes Ctrl+Shift+N (the 3,100-pixel diff is this chip); no clipping at 200%.
- panel-files-t3-dark: expected: same as light.
- thread-details-t3-light (new, no baseline): expected: card layout and row content as specified; see findings 1 and 2.
- thread-details-t3-dark (new, no baseline): expected: same as light; see findings 1 and 2.

Counts: expected 26, unexpected 0.

Findings, by severity:
1. Low, thread-details (both themes): the t3code reference shows chevrons on the branch and Push rows (a branch picker and a push menu). Ours has none. This matches the deliberate omission in the CP8.2 notes (branch picker read-only), but the Push chevron is not documented as a deviation. Picture: `target\claude\snapshots\thread-details-t3-dark.actual.png`.
2. Low, thread-details (light): the context bar track (about #ddd on near-white) is faint next to the card border; the bar stays legible. Picture: `target\claude\snapshots\thread-details-t3-light.actual.png`.
3. Low, composer-t3-light (right-most card, chunk 1): with the meter gone, the model label appears truncated to "openro..." where the old meter sat. Designed ellipsis, but a truncated label is new in the footer at this width. Picture: `target\claude\snapshots\composer-t3-light.actual.png`, crop at x 6330-7330.
4. Note: the "-0" deletion counts in the card render in red, as t3code does for zero; not a defect.

Not verified: 100% and 150% scale pictures (not run); the Open-in menu and hover states (not captured); pixel-level colour values (judged by eye at 200%); composer-asks light chunks 1, 2, 4, 6, 8 and dark chunks 0-2, 4-8 (not viewed, same meter change by bbox); thread-tools-footer chunks 1-3 (not viewed, same text change); sidebar-more light chunk 0 (not viewed). Baselines were not accepted and no product code, commit or push was touched. Scratch crops are in the scratchpad vc folder.

### Review (Claude Opus 5.5, 2026-12-01)
Fresh reviewer; worked in the worktree only. Diff read whole; the points of the brief answered one by one.

**Fixed**
1. **Push (serious).** The row ran the core's `git_review::push` on one click: a plain `git push` that obeys the user's
   `push.default` (with `matching` it pushes every branch), follows tags when `push.followTags` is set, and on a branch without an
   upstream runs `git push -u origin <branch>`, publishing a new branch from a click; it was enabled on any branch, with nothing to
   push; and git's error went to the toast as is (an `https://user:token@` remote URL would show its token). Now:
   - new core `git_review::push_upstream` (additive; the Tauri app's push is unchanged): only a branch with an upstream;
     `git -c push.default=simple push --no-follow-tags --recurse-submodules=check` (the current branch alone, to its same-named
     upstream; a feature branch tracking `origin/main` is refused; never forced; no tags); no stdin, `GIT_TERMINAL_PROMPT=0`,
     `GCM_INTERACTIVE=never` and the 30 s `GIT_TIMEOUT` kill (a credential prompt cannot hang the app); errors pass through the new
     `mask_credentials`. Success says "Pushed main to origin/main.". It runs in `background_spawn`, never on the UI thread.
   - core `RepoStatus.upstream` (additive, parsed from `# branch.upstream` of the status already run) feeds
     `GitSummary.upstream` and `GitSummary::push_state()`: `Ready { commits, upstream }`, `UpToDate`, `NoUpstream`, `NoBranch`.
     The row is enabled only for `Ready`; otherwise greyed with a note ("up to date", "no upstream", "no branch") and a tooltip
     saying why and what to do.
   - **Confirmation: added.** Decision: a push publishes and the app cannot take it back, and the row sits 32 px above "Changes",
     so a mis-click must cost nothing. The first click arms the row ("Click again to push", accessible name "Confirm: push 2
     commits to origin/main"); a second click within `CONFIRM_WINDOW` (5 s) pushes; otherwise it disarms. Lighter than a dialog
     and keyboard-usable (Enter twice). Concurrent clicks: the `pushing` flag ignores clicks while one runs.
   - **Chevron:** not added (t3code's Push menu holds commit and pull-request actions this card does not have); written in the
     module header as a deviation.
   - Tests: core `push_upstream_pushes_the_current_branch_to_its_upstream_and_nothing_else` (a local bare remote in a
     `hermes_testdir` folder: no upstream refused; `matching` and `followTags` in the repository's config, yet only `main` moves
     and no tag is pushed; a differently named upstream refused; detached refused) and `credentials_in_urls_are_masked`; native
     `push_pushes_says_how_it_went_and_reads_git_again` (one click pushes nothing, the second does),
     `an_unconfirmed_push_disarms_after_a_while`, `push_is_disabled_without_a_branch_an_upstream_or_commits_to_push`, and the
     real-repository test now goes up to date, 1 commit, `push_upstream`, up to date. No test pushes to a real remote.
2. **Changes row tooltip.** The row counts against `origin/main` but the diff tab it opens has only the working tree, turn and
   thread scopes; the tooltip now says so (a "vs trunk" diff scope is left for CP8.8, the diff pane).
3. **Keymap.** New test `no_text_field_or_list_takes_a_commands_key` lists every command key a narrower context binds again.
   Result: none in text fields (Kit's input binds none of `Ctrl+E`, `Ctrl+P`, `Alt+1`, `Ctrl+Shift+N`; typed in the composer they
   run the command, and none of them edits text on Windows); only the palette's and the finder's `Ctrl+N` / `Ctrl+P` list
   navigation (allowed, pre-existing) and the terminal's pass-through. The terminal module's claim that no shell uses `Alt+1` /
   `Alt+0` was wrong (readline's and PSReadLine's digit argument): its doc now states the trade-off (the IDE's own terminal does
   the same). `Ctrl+E`, `Ctrl+P`, `Ctrl+K` still reach the shell (`terminal/view_tests.rs`).
4. `git_review.rs` run through rustfmt (it was clean before; the crates as a whole are not, so nothing else was formatted).

**Checked, no change**
- [17] The cause holds: the footer sums the turn's `Usage` events (each request's whole prompt), the meter is one prompt. The
  turn's event stream carries only the main loop's `Usage` (the review drains its own events, subagents fold theirs into their
  summary, compression emits none), so `note_context` is fed by the main loop only. Keyed by session id: no cross-thread race and
  no reset needed on a switch; a session not run since the start falls back to the store's last row (which can be a review's row:
  the earlier behaviour). A manual compression leaves the meter at the last prompt until the next request (as before). The Tauri
  app's `usage_snapshot(id, None)` (its session list) now prefers the remembered value too: an improvement. Labels and tooltips
  are accurate.
- `base_changes`: about 6 git processes; measured on this repository, ~0.3 s on top of ~0.15 s for the existing status read. It
  runs only inside `header_info`, in `background_spawn`, coalesced (one read at a time), at open, turn end, after a push or revert,
  and on window activation only when the last read is stale. Not per frame or per render: no caching added.
- Theme: Settings > Appearance and the palette's "Cycle theme" (`Ctrl+Alt+Shift+A`) remain; `toggle_theme` and
  `SidebarEvent::ToggleTheme` are gone with no other reference. Pane borders: cursor and drag intact (workspace test); there is
  still no keyboard resize (known since CP8.1).
- Visual-check findings: (1) chevron: decided above. (2) Light context track: decoration; the fill and the `27k / 200k` text
  carry the value and are legible; left as t3code has it. (3) "openro..." in the composer footer: not reproduced. Every card in
  `composer-t3-*` shows the full "fixture-model Medium", and the existing layout test asserts `no_overflow("model-chip/label")` at
  three widths. (4) The "Go to file" chip now reads Ctrl+Shift+N: expected.

**Snapshots accepted** (each looked at by me, cropped, baseline above actual): `palette` (Ctrl+Shift+A), `app-frame`, `sidebar`,
`sidebar-more`, `sidebar-waiting`, `empty-states` (theme button gone), `composer`, `composer-menus`, `composer-asks` (meter gone,
nothing else moved), `thread-live`, `thread-tools-footer` ("over 12 requests", fits), `panel-files` (Ctrl+Shift+N chip), each in
`-t3-light` and `-t3-dark`; new `thread-details-t3-{light,dark}` after the Push change (notes "2 commits", "up to date", "no
branch").

**Checks** (`CARGO_TARGET_DIR=target/claude`): `cargo test -p hermes_core` 169 passed; `cargo test -p hermes-desktop` passed
(needs Hermes's `dist-webapp`: copied from the main checkout for the run, removed after); `cargo test -p hermes-native` 754 passed,
2 ignored; `cargo build --workspace --locked` ok; `scripts/native/check.ps1` all ok (final run without `-Update`, after accepting the 26 images below); `native-thread-check.ps1` ok; `native-approval-check.ps1` ok; `scripts/native/a11y-check.ps1` ok; `scripts/clean-test-temp.ps1`: dry run listed 13 `.tmp*` test folders (2.9 MB), `-Delete` removed 13. No process of ours left running.

**Left, not verified**
- `Ctrl+`` on the user's Greek layout, and AltGr: the headless tests parse keystrokes, they do not go through a keyboard layout.
  On layouts where AltGr+S makes a character, `Ctrl+Alt+S` opens Settings instead (the same class as CP2's `Ctrl+Alt+B`).
  `Ctrl+J` and `Alt+F12` remain for the drawer, `Ctrl+,` for settings.
- A real push needing credentials (HTTPS credential manager, SSH passphrase): only the local bare remote was exercised. A prompt
  is refused, or killed after 30 s, by design, so a remote needing an interactive login fails with git's message.
- Tab order through the card and Narrator reading the armed Push on a live window; the 100% and 150% pictures.
- The card observes the composer of the moment the thread opened (the frame makes both in the same update; fine today).

### CP8.2.5 — The details card, as t3code has it
Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: Sonnet 5.5 (subagent)
Uncommitted. A follow-up the user asked for after using CP8.2. References: `reference/t3code/details-*` (six images) and
t3code's source (`ThreadDetailsPanel.tsx`, `threadDetailsPanelStyles.ts`, `OpenInPicker.tsx`, `GitActionsControl.tsx`,
`ChangeBreakdownGrid.tsx`, `packages/shared/src/changedFileKind.ts`).

#### What was built
- **The card never covers the text** (`details::room_beside_lane`, `fits_beside_lane`; `Workspace::details_fit` / `details_hidden` /
  `details_shown`). The thread area's width is read every frame: the text column is `min(736, width - 32)` wide and centred, and the
  card (280) with its 12 px margin from the edge and 12 px from the column needs `(width - column) / 2 >= 304`, so 1344 px with the
  full column. No room: the card is not drawn; room again (panes resized, sidebar or right panel closed, window grown): it comes
  back by itself. The title-bar toggle is now a **manual hide** (`native-ui.json` `details: false`); it survives resizing, and it is
  disabled (tooltip as before) while there is no room, so the card is never forced over the text. An old `details: true` from
  CP8.2 now means "automatic". The 1320 px rule is gone.
- **Hover shapes, as t3code's `threadDetailsPanelStyles.ts`**: a row is one rounded rectangle (8 px, row 32 px). The "Open in" row
  is a rectangle with two parts, the button and a 32 px chevron part: the pointer anywhere on it fills the whole rectangle (white
  at 8% in a dark theme, black at 3.5% in a light one: `details::hover_fill`) and the part under the pointer a second fill on top,
  so it is lighter still; the chevron part stays lit while its menu is open (t3code: `data-popup-open`). Branch, Push and Changes
  are one rectangle each with one level (see deviations). The old look (a separate small rounded box around the chevron) is gone.
  Looked at pixel by pixel in the snapshot (zoomed 2x, both themes): one outer rounded rectangle, the inner edge of the lit half
  straight, the outer corners 8 px.
- **Open in <editor> with its icon.** *Why it said "Open in editor":* Settings ▸ General's editor is **Automatic** by default, and
  `open_label` printed "Open in editor" for Automatic (and for a custom command) without asking which editor Automatic would start.
  Now `settings::editor::installed` finds the editors (Zed, then VS Code; `Backend::editors`, read once when the model attaches
  the backend) and `default_choice` resolves the setting: Automatic is the first found, else File Explorer; Zed / VS Code /
  System default are named as chosen; a custom command is named after its program. The button shows that editor's logo and
  "Open in Zed". Zed's installer only adds its `bin` folder to the user's own `PATH`, so a program started from the Start menu may
  not see it: `panel::data::find_program` also looks in `%LOCALAPPDATA%\Programs\Zed\bin`, `Microsoft VS Code\bin` and
  `%ProgramFiles%` (used for detection and for launching).
- **"Choose editor"** (tooltip on the chevron, also its accessible name) opens a Kit menu: the editors found, each with its logo,
  the default one with `Ctrl+O` (drawn by Kit from the binding of the action the row names), then **File Explorer** (a folder
  glyph) which shows the folder in Windows Explorer. A choice opens the folder in that editor this once. **`Ctrl+O` is a real
  command** ("Open in editor", id `editor.openFavorite`, t3code's name for it, group Files; palette and Keybindings page list it;
  `no_two_actions_share_a_key_in_the_same_context` and the terminal pass-through test are green with it).
- **Icons.** Zed's logo is copied from t3code (`Icons.tsx`; its single path) to `crates/native/assets/icons/editor-zed.svg`, with
  `licenses/MIT-t3code.txt` and a row in `THIRD_PARTY_NOTICES.md`. t3code's VS Code and File Explorer icons are multi-colour with
  gradients and filters; GPUI paints an SVG as a one-colour mask, so I **drew** simple matching glyphs (`editor-vscode.svg`, a
  ribbon; `editor-file-explorer.svg`, a two-tone folder) and tint them blue and yellow. Not copied from anywhere.
- **Tooltips.** Branch row: its tooltip as before (branch, changed files, ahead/behind). Push row: its tooltip says what Push does
  or why it is disabled (t3code's is "Commit"; this app has no commit action, so the row stays **Push**, see deviations). Changes row:
  `details_tip.rs`, one tooltip with the **label "Uncommitted"** above and the **table** under it: Code, Tests, Mocks, Generated,
  Docs (only the kinds that have changes), a rule, Total; mono numbers, additions green, deletions red; with no changed lines only
  the label. The row's secondary text reads **"Uncommitted"** (the working tree against `HEAD`), "vs origin/main" and everything
  that computed it (`GitSummary::vs_base`, `BaseChanges`, `base_changes`, about six git processes per header read) are gone; one
  `review_list("uncommitted")` runs instead, only when files changed.
- **The Code / Tests / Generated sort** (`thread/change_kinds.rs`): t3code's `classifyChangedFile` in `packages/shared`, by the path
  alone: lockfiles and build output are generated; mocks, fixtures and snapshots are kept apart from tests; tests by name
  (`.test.`, `.spec.`, `_test.go`, `test_x.py`, `FooTest.java`...) or by folder (`tests`, `e2e`, `cypress`...); prose is docs
  (`.md`, `.txt` but not `requirements.txt`); the rest is code, and the order of the checks matters. Written afresh as plain string
  comparisons instead of t3code's regular expressions, with the same lists; header cites the file. (The `GENERATED_*` / `DIRS`
  names are data, the same as in t3code, MIT.)
- **Gallery** (`thread-details`, both t3code themes): new states `hover-label`, `hover-chevron`, `hover-branch`, `hover-changes`,
  `menu` (a new `Interaction::Click`; the real Kit menu open under the row, chevron lit) and `changes-tip` / `changes-tip-small`
  (the tooltip bubble).

#### Deviations from the plan, and why
1. **No chevron on the branch, Push and Changes rows.** t3code has one on branch and Commit (a menu of branches, a menu of commit
   and pull-request actions). This app has neither menu, and a chevron that opens nothing would be a lie, so those rows are one
   rounded rectangle with **one** hover level (what t3code's Changes row has). Only the "Open in" row has two parts. If the user
   wants chevron-shaped rows there, they need a menu behind them (a branch list would need a core call to switch branches).
2. **Push stays Push** (t3code: Commit). Two-click confirmation, disabled reasons and tooltips are unchanged.
3. **A menu choice opens the folder once**; it does not change the default, which stays the Settings ▸ General choice. (t3code's
   card menu does the opposite: a choice only makes that editor the new default and opens nothing; `OpenInPicker.tsx`,
   `presentation` "toolbar".) The user's setting is the one source of truth here.
4. **One tooltip, not two.** t3code shows a label tooltip on the "Uncommitted" text and the table under the row at once; GPUI shows
   one tooltip per pointer, so the view holds both bubbles, label above the table. It also shows when the pointer is anywhere on the
   row, not only on the word.
5. **The menu is Kit's `PopupMenu`** (themed by the app's Kit theme: its selection highlight is Kit's, not the stacked white 8% of
   the card rows). Items are Kit `Item`s so each has a name for a screen reader (an element item has none: the a11y story test
   failed on it); their icons are drawn at Kit's menu size (12 px), smaller than t3code's 16 px.
6. **No "hidden" gallery state.** Hiding is the workspace's decision, not the card's: it is covered by layout tests that open and
   close the right panel and the sidebar and resize the window across the threshold both ways (a card hidden or shown is just
   absent or present in the dump). A story could only draw nothing.
7. **The table's Total is the row's total** (`git status`'s numbers, as t3code), while the kinds come from `review_list`: when one
   file is both staged and modified again the two can differ by a few lines.
8. **A running app locked the build for a while.** During the work `target\claude\debug\hermes-native.exe` was in use by a process that was not mine (started from that path with no arguments: most likely the user trying CP8.2), so I built into a second folder (`target/cp825`, deleted at the end) and did not stop it. When it had gone, the final `check.ps1` ran as written in `target\claude`.

#### Tests
`CARGO_TARGET_DIR=target/cp825` (see deviation 8). New or changed:
- `thread/change_kinds.rs`: 6 tests, one per rule and the order of the checks.
- `settings/editor.rs`: which editor is the default and what it is called (installed, none, chosen, custom).
- `panel/data.rs`: where editors are looked for besides the `PATH`.
- `thread/header_tests.rs` `mod details`: the threshold (1344 px) and the real column's right edge against the card; the panes and
  the window resized across the threshold both ways with a manual hide kept through it; the toggle (disabled without room);
  hover: at rest, on the label, on the chevron, on each one-part row, after leaving (painted alpha of every part); the rectangle
  spanning the row (button + chevron = the split, 32 px); "Open in Zed" and "Choose editor" names; the menu entries; the menu open
  (chevron kept lit), a choice, Escape, `Ctrl+O`, arrows and Enter; the Changes row's label and table; `git_state` against a real
  repository (uncommitted lines sorted code / tests / generated / docs) and the core's push.
- `gallery/details.rs`: the fills in **both** themes, the open menu under the row, the tooltip table (rows in order, numbers aligned).
- `keymap`, `palette`, `a11y_tests` (menu items named; handlers on controls) green with the new command.

#### Results
- `scripts/native/check.ps1` (no `-Update`): build ok, `cargo test -p hermes-native` ok (770 passed, 2 ignored), snapshots **fail as intended on 2 images, none accepted**:
  - `target\claude\snapshots	hread-details-t3-light.diff.png` (actual beside it, `.actual.png`)
  - `target\claude\snapshots	hread-details-t3-dark.diff.png` (actual beside it, `.actual.png`)
  Both: the story grew from 2 to 9 states (1220 to 4990 px wide), so the whole image differs; every other story is unchanged. I looked at the actuals myself (cropped, both themes): rows, hover shapes, menu and tooltip table as described above; the zoomed hover shape is one outer rounded rectangle with the lit half's inner edge straight. They need the visual check before any `-Update`.
- `cargo build --workspace --locked`: ok (Hermes's `dist-webapp` copied from the main checkout for the run, removed after). `cargo test -p hermes_core`, `hermes-desktop`: not run (no shared crate changed).
- `native-thread-check.ps1` ok, `native-approval-check.ps1` ok, `a11y-check.ps1` ok. `clean-test-temp.ps1`: dry run 22 test folders, `-Delete` removed 22. No process of ours left.
- Not run: clippy, rustfmt, the 100% / 150% pictures.


#### User checklist
1. Open a thread in a repository with the window maximised (1920 wide, sidebar open): the card is at the top right. Its first row reads
   **Open in Zed** with Zed's logo (or VS Code / File Explorer, whatever Settings ▸ General chooses; with Automatic, the first of
   Zed, VS Code, else File Explorer).
2. Hover the words "Open in Zed": the whole row lights a little and the left part is lighter. Hover the chevron at the right: the
   same, the chevron part lighter, as one rounded rectangle. Hover the branch row, Push and Changes: each lights as one rounded
   rectangle.
3. Hover the chevron and wait: the tooltip says **Choose editor**. Click it: a menu lists Zed (with **Ctrl+O**), VS Code (if installed)
   and File Explorer. Click File Explorer: Windows Explorer shows the thread's folder. Press Escape on the open menu: it closes. With the
   keyboard: Tab to the chevron, Enter, the arrows, Enter.
4. Press **Ctrl+O** anywhere in the window: the folder opens in the editor named on the button. (In a terminal tab Ctrl+O still reaches the shell.)
5. Hover **Changes**: a small tooltip says **Uncommitted** and under it a table: Code, Tests, Generated, Total with green additions and red
   deletions. The row itself reads "Changes  Uncommitted  +N -M" (no "vs origin/main").
6. Resize: drag the border of the right panel (or open it with Ctrl+Alt+B) so the text column would touch the card: the card goes by
   itself; close the panel or widen the window: it comes back with no click. The card never covers the text.
7. Click the title bar's first toggle (the card is shown): it hides. Open and close the right panel, resize the window: it stays hidden.
   Click again: it is back. While there is no room the button is dimmed and does nothing; hover it: the tooltip says there is no
   room beside the text and to widen the window or narrow the sidebar or the right panel.
8. Push is still Push: first click "Click again to push", second pushes; greyed with a reason when there is nothing to push.
9. Look closely at the "Open in Zed" row while hovering it: a thin vertical line appears between the label and the chevron (and
   stays while the menu is open); at rest the row has no line. The chevron is the same small size as the other row icons.
10. Keyboard: Tab until "Open in Zed" has the focus ring, Tab once more to the chevron, press Enter (or Space): the menu opens;
    Escape closes it and the ring is back on the chevron.

#### For the reviewer
1. **Rows without a menu have no chevron** (deviation 1): the user asked for the chevron shape on branch / Push / Changes too; that needs menus behind them. Decide whether to build a branch list and a commit action, or accept this.
2. The "Open in" menu is Kit's `PopupMenu`: its hover/selection look and its 12 px icons are Kit's, not t3code's stacked fill and 16 px icons. The menu items are named for a screen reader (an element item would not be).
3. Zed's logo path is copied from t3code (MIT, licence file and notice row added); VS Code and File Explorer glyphs are my own single-colour drawings tinted blue and yellow. Check the licence wording in `THIRD_PARTY_NOTICES.md`.
4. A menu choice opens once and does not change the default (t3code makes it the default). Say if the user wants that.
5. One combined tooltip instead of two (GPUI limit); it also shows over the whole row.
6. `vs_base` / `base_changes` and their git calls were removed; the header read now does one `review_list`. Not timed on a large repository.
7. Ctrl+O is passed to the shell while a terminal has focus (not in `RESERVED_IN_TERMINAL`); elsewhere it opens the folder. It is also bound while typing in the composer (no text-edit use of Ctrl+O there; the key-shadow test is green).
8. t3code states I could not capture: the "Open in Zed" tooltip over the label, the open menu with a highlighted row, the light-theme card, hover on a row that has a chevron-less layout.
9. The `window.resize` + `bounds_changed` trick in the resize test relies on the test platform; it works in this GPUI snapshot.
10. `Interaction::Click` was added to the gallery harness (`gallery/mod.rs`, `view.rs`).

### Review (Claude Opus 5.5, 2026-12-02)
Fresh reviewer, worktree only. There was no separate visual check, so I compared the cropped story pictures (both themes, 200%)
with the user's six references and t3code's source (`threadDetailsPanelStyles.ts`, `OpenInPicker.tsx`, `ThreadDetailsUsage.tsx`,
`ChangeBreakdownGrid.tsx`, `changedFileKind.ts`).

**Fixed (visual, to t3code's values)**
1. **Chevron glyph 24 px -> 16 px** (`THREAD_DETAILS_PANEL_CHEVRON_CLASS` `size-4`). Kit draws an icon button's glyph at 3/4 of the
   button, so the chevron was oversized next to the 16 px row icons. Now a 21.3 px Kit button stretched to the 32 px part (click
   target and focus ring unchanged; test asserts 32 x 32).
2. **The split hairline** (`THREAD_DETAILS_PANEL_SPLIT_SEPARATOR_CLASS`): 1 x 16 px of the border colour at 65% between label and
   chevron, shown only while the row is hovered or its menu is open (GPUI `group_hover`); tested at rest and on hover.
3. **Row text 14 px -> 13 px** (`text-[13px]`, as the module header already claimed). "Uncommitted" now fits beside the counts.
4. **Context bar**: 3 px tall (was 4), track muted at 20% dark / 30% light (was 25%), fill `foreground/80` (was muted grey), at least
   6 px once above 0 (was 2%).

**Fixed (behaviour, docs)**
5. The disabled details toggle said only "Toggle thread details": it now says why (`workspace::DETAILS_NO_ROOM`, also its
   accessible name; tested).
6. New keyboard test `the_details_cards_editor_menu_opens_from_the_keyboard_and_gives_the_focus_back` (real Tab walk under Kit's
   Root: "Open in Zed", then "Choose editor"; Enter and Space open the menu; Escape closes; focus back on the chevron). The
   implementer's keyboard test only clicked.
7. Editor-not-found messages said "not on the PATH" though the install folders are searched too: reworded.
8. Docs: deviation 3 was wrong about t3code (its card menu sets the default and opens nothing); the reference README had its
   CP8.2.5 table twice; `details_tip.rs` named a story state that does not exist; user checklist items 7, 9, 10 added.

**Checked, no change**
- Auto-hide: `room_beside_lane` uses `view::LANE` and the new `view::ROW_PAD` (the timeline's own constants); `main_width` is
  recomputed every render from the window width minus the sidebar and right panel, so it follows pane drags, toggles and window
  resizes (test crosses the threshold both ways for each). No flicker: the card is an overlay and does not change the width it is
  judged by, so there is no feedback loop and no hysteresis is needed. Manual hide survives (tested).
- Editors: detected once when the backend attaches (a few file stats, cached in `AppModel`), never per frame; no registry access;
  launching uses `Command::new(program).args([...])` (no shell string; `code.cmd` goes through Rust's own batch-argument escaping),
  in `background_spawn`. Automatic = Zed, VS Code, else File Explorer (which opens the folder in Explorer, not a reveal).
- `Ctrl+O`: decision, keep it passed to the shell in a terminal (readline's operate-and-get-next, nano's save); everywhere else it
  opens the folder. Key-shadow and pass-through tests green.
- `change_kinds.rs` against `changedFileKind.ts` rule by rule: same lists and order; both slashes; byte slicing only at ASCII dots
  (no panic on non-ASCII names). Two unreachable-in-practice differences: a name ending in a bare dot (`a.mock.`) and a dotfile
  stem (`.mock.ts`) classify differently from the regex.
- Licence: `licenses/MIT-t3code.txt` is t3code's LICENSE; the Zed path is byte-identical to `Icons.tsx`; the notice row is accurate.
- `vs origin/main` removal: no reference left to `vs_base`, `BaseChanges`, `base_changes`; Push confirm, disabled reasons and the
  context bar tests are intact.

**Snapshots accepted**: `thread-details-t3-light`, `thread-details-t3-dark` only (9 states, looked at cropped: rest, long names,
no repository, hover label, hover chevron with hairline, hover branch, hover Changes, open menu, the two tooltips).

**What still differs from t3code** (left, with the reason): no chevron on branch and Push rows and Push instead of Commit (no
menus behind them; deviation 1, user's call); the Changes tooltip is one bubble placed by GPUI under the pointer, not "Uncommitted"
above the row plus the table below (one tooltip per element in GPUI); tooltips of the two "Open in" parts are not forced above
(t3code `side="top"`); the menu is Kit's (12 px icons, Kit highlight); VS Code and File Explorer glyphs are single-colour
drawings, not t3code's multicolour logos; no "Add project script" row.

**Not verified**: 100% and 150% pictures; a real editor launch and Explorer on this machine (fixture only); t3code light theme and
an open menu with a highlighted row (no references); Narrator on a live window.

**Checks** (`CARGO_TARGET_DIR=target/claude`): `scripts/native/check.ps1` all ok (final run without `-Update`, after accepting
the two images above; `cargo test -p hermes-native` 771 passed, 2 ignored); `cargo test -p hermes_core` 169 passed;
`cargo build --workspace --locked` ok (Hermes's `dist-webapp` copied from the main checkout for the run, removed after);
`native-thread-check.ps1` ok; `native-approval-check.ps1` ok; `a11y-check.ps1` ok; `clean-test-temp.ps1`: dry run 15 `.tmp*` test
folders (4.6 MB), `-Delete` removed 15. `cargo test -p hermes-desktop` not run (no shared crate changed). Only
`keyboard_tests.rs` was rustfmt-clean before and was formatted; the other touched files were not clean at `HEAD` and were left.
No process of ours left running.

**Incident**: a PowerShell `[IO.File]` call with a relative path resolved against the main checkout and wrote three files there
(`keyboard_tests.rs`, `settings/editor.rs`, the reference README); noticed at once and restored with `git checkout --` (main
was clean before; `git status` clean after). Nothing was committed or pushed there.


### CP8.4 — Timeline: scrolling, folding, navigator, retry
Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: Opus 5.5 (subagent)
Uncommitted. Findings 33, 23, 37, 14, 35, 30. t3code sources: `chat/MessagesTimeline.tsx`, `MessagesTimeline.logic.ts`,
`TimelineMinimap.tsx`, `timelineMinimapItems.ts`; references `app-message_navigator-hover-dark.jpg`,
`app-thread-details_open-maximized-dark.jpg`.

#### What was built
- **The timeline's own list** (`thread/scroller.rs`, `TimelineScroller` + the `Timeline` element) over GPUI's public `ListState`,
  replacing Kit's `MessageScroller`: measurement readiness per row, a 2048 px overdraw, a proportional anchor across a width change
  (`KeepAnchor`), `pause_following`, `visible_range`. Every row holds its `TextViewState` (`Row::held`) so a long message is parsed
  once. A toggled block (reasoning, work group, tool card, subtask, folder) pauses tail-following first; a turn read back from the
  store is spliced in place instead of resetting the list.
- **Long prompts fold** past 10 lines (or the same height by an 80-column estimate): the bubble is clamped with a fade and a
  "Show more" / "Show less" button under it. The choice is kept per stored row (`expanded_rows`), so it survives scrolling away,
  re-render and the view being rebuilt in the same run; folding a prompt whose top is above the screen brings it to the top. Copy
  copies the full text.
- **Message navigator** (`thread/navigator.rs` the rules, `ThreadView::navigator` the drawing): one mark per user prompt in a strip
  centred left of the text column, only with two prompts or more and only where the 48 px gutter fits; the marks of turns on screen
  are brighter, the current one longer; under the pointer the marks swell around the pointed one and a 320 px card shows the
  prompt's first words and the start of the turn's last reply; a click brings the prompt to the top. Keyboard: one Tab stop named
  "Jump to message: <first words>", Up/Down/Home/End move, Enter/Space jump.
- **Retry on each prompt** (beside its time and copy, on hover or keyboard focus): `hermes_core::Core::retry_prompt` reads the
  prompt's typed text and images from the store, checks a provider is configured, then submits it with
  `Truncate::BeforeRow` (the rows from the prompt on are deleted from `sessions.db` with their search index by the existing
  `replace_messages`; no schema change) and runs it as a new turn. Not offered while a turn runs or a question/approval waits.
  On a prompt with later prompts after it, an inline confirmation ("Retry anyway" / "Cancel") says how many later turns are lost.
  A refusal puts the rows back and shows "Could not retry: ...". No file revert.
- **Scroll to end** (`jump-to-latest`): the theme's background as an opaque ground, a 1 px border (full on hover), a small shadow,
  `occlude()` and `cursor_pointer()`, role Button named "Scroll to end".
- **Changed files of the turn only** (finding 30): the turn's base is now the working tree as it was **before the turn started**:
  a tree of the tracked files made in a private copy of the index (the review replaced `git stash create`, see "Review"), else
  `HEAD`. Taken in a new additive `TurnHooks::starting` hook, which `Core::submit` calls before the turn's first tool can run (also
  for queued prompts); `NativeHooks` keeps it per session and `Backend::turn_base` answers it. (Read after `TurnStarted` it raced
  with the agent's first edit: the real-core footer test caught it.)
- Gallery: `thread-timeline` (folded, expanded, retry-hover, retry-ask) and `thread-navigator` (rest, hover), both themes. The
  harness accepts `"name:n"` for keyed rows (`gallery::element_id`).

#### The scroll bugs, in plain words
1. **Long messages came back short.** A message over 4 KB is parsed in the background. Each time it scrolled back into view the
   timeline made a new parser, so its first height was almost nothing, and the list kept that wrong height for rows above the
   screen; when the real height arrived the text under the reader moved. Now each row keeps its parsed text, and a row still
   being parsed is not taken as measured.
2. **Unseen rows counted as zero height.** The list measures only rows near the screen (400 px in Kit) and treats the others as
   0 px tall, so one wheel step could jump over several unmeasured turns, and the scrollbar thumb leapt. Now 2048 px above and
   below are measured.
3. **Resizing kept pixels, not the place.** A width change (window, sidebar, right panel) throws all heights away; the top row
   kept its pixel offset, which after re-wrapping pointed somewhere else, often far up. Now the offset is kept as a fraction of
   the row.
4. **Opening a block while at the end snapped.** With the list following the end, opening a tool card or thinking block re-pinned
   the list to the bottom, so the block moved away from the pointer. Following now pauses when the user toggles something.
5. **A finished turn reset the list.** When a turn ended and its rows were read back from the store, the whole list was rebuilt
   and scrolled to the end, wherever the reader was. Now only that turn's rows are replaced.

#### Deviations from the plan, and why
1. "Show more" / "Show less" (t3code: "Show full message"): the plan's words.
2. The 10-line rule also counts long lines (80 columns each), so a 3-line paragraph of 2000 characters folds too; it is a text
   estimate, not the drawn height.
3. No previous / next chevrons above and below the navigator (the arrow keys do it).
4. The current mark is longer than the others at rest (t3code scales it only under the pointer); it reads better without one.
5. The turn footer's own Retry (CP4.3, the last turn) is kept beside the new per-prompt Retry.
6. The navigator's hover card may cover the text for a moment (as t3code's does); the strip never does.
7. The scrollbar is still an estimate for rows never measured (GPUI counts them as 0 px until they are); it no longer jumps on
   a wheel step, but its thumb size can change as rows are measured.
8. Confirmation is asked whenever a later prompt would be lost, not only for "much" history.
9. A retry leaves stale: the checkpoint data of the deleted turns (on disk, unused), usage rows (keyed by session and time, not
   message: the Usage page still counts the deleted turns' tokens) and learning signals (they hold copies of their evidence).
   `branches.json` links sessions, not messages, so it is unaffected.
10. The core gained an additive hook (`TurnHooks::starting`, default no-op); the Tauri gateway does not use it.

#### Tests
- `thread/tests/timeline.rs`: 16 tests (see `docs/TESTING.md`, CP8.4). Each scroll test was run without its fix and failed: the
  wheel test without held states and readiness, the resize test without `KeepAnchor` and with a 400 px overdraw, the toggle test
  without the pause, the reload test without the in-place splice, the button test with a translucent ground.
- `thread/navigator.rs` unit tests; `hermes_core` `a_retry_drops_everything_after_the_prompt_and_sends_it_again_with_its_image`;
  `panel/real_tests.rs` `a_turn_in_a_folder_with_uncommitted_changes_counts_only_its_own` (and the existing real-core footer test,
  green again with the hook).

#### Results
All `CARGO_TARGET_DIR=target/claude`.
- `scripts/native/check.ps1` (no `-Update`): build ok, `cargo test -p hermes-native` ok (793 passed, 2 ignored), snapshots
  **fail on 6 images, none accepted**:
  - `target\claude\snapshots\thread-live-t3-light.diff.png` / `.actual.png` (6428 px) and `thread-live-t3-dark.diff.png` /
    `.actual.png` (12448 px): the "Scroll to end" button (opaque ground, border) and the scrollbar thumb in the long-history
    state (sized from more measured rows); nothing else moved.
  - New, no baseline: `target\claude\snapshots\thread-timeline-t3-light.actual.png`, `thread-timeline-t3-dark.actual.png`,
    `thread-navigator-t3-light.actual.png`, `thread-navigator-t3-dark.actual.png`.
  They need the visual check before any `-Update`.
- `cargo test -p hermes_core`: 170 passed. `cargo test -p hermes-desktop`: 130 + 68 passed (the Tauri gateway, with the new
  `image_data` field and the hook's default).
- `cargo build --workspace --locked`: ok (Hermes's `dist-webapp` copied from the main checkout for the run, removed after).
- `native-thread-check.ps1` ok, `native-approval-check.ps1` ok, `a11y-check.ps1` ok. `clean-test-temp.ps1`: dry run 27 test
  folders (11.1 MB), `-Delete` removed 27. No process of ours left.
- Not run: clippy, rustfmt, the 100% / 150% pictures, a live Tauri app over the retried data.

#### User checklist
1. Open a long thread (many turns with tool calls and thinking). Scroll up and down with the wheel, slowly and fast: the text
   moves by about the same amount each step, never jumps to the top or the bottom, and no turn is skipped.
2. Scroll to the middle, then resize the window, open and close the sidebar (and the right panel): the message at the top of the
   view stays at the top.
3. While at the bottom, open a tool card or a thinking block in the last turn: it opens where it is; the view does not jump.
4. Scroll up while a turn runs; when it ends, the view stays where you were (the "Scroll to end" button shows).
5. Send a prompt of more than 10 lines: it shows its first 10 lines faded at the bottom with **Show more** under it. Click it:
   the whole prompt, and **Show less**. Scroll far away and back: still as you left it. Hover the prompt and click copy: the
   clipboard has the whole prompt.
6. With two prompts or more and a wide enough window, a column of short marks is at the left of the thread. Hover it: the marks
   swell around the pointer and a card beside the marks shows the prompt's first words and the start of its reply, at every
   width the marks show (also with the right panel open, where it lies over part of the text, as in t3code; user's decision,
   2026-12-02). Hover the top and the bottom mark: the card stays inside the window. With the card shown, turn the wheel over
   it: the thread scrolls. Move the pointer off the marks: the card goes. Click a mark: that prompt comes to the top. Narrow
   the window: the column goes. Tab to it: the card shows; Up/Down move, Enter jumps.
7. Retry deletes turns for good (files the agent changed stay changed): try it **on a throwaway thread** (a new thread in a
   scratch folder, with two or three short prompts that only answer, such as "say hi"). Hover the newest prompt: **Retry**
   (the round-arrow icon) beside the time. Click it: the reply goes and the prompt is sent again as a new turn. Close and
   reopen the thread: the old reply is gone (the Tauri app, opened on the same data after closing this app, shows the same).
8. Hover an earlier prompt and click Retry: an inline question says how many later turns will be lost; **Cancel** leaves all;
   **Retry anyway** (red text) deletes from there on and resends. A prompt with an image is resent with the image. In a
   throwaway thread whose turn edited a file, Retry on that prompt asks too, and says the changed files stay as they are.
9. While a turn runs, or while an approval or a question waits: no Retry on any prompt.
10. Scroll up: the **Scroll to end** button has a solid ground and a thin border in both themes, and the cursor over it is a
    **hand**, not a text caret. Click it: back at the end.
11. In a repository that already has uncommitted changes, send a prompt that edits nothing: no changed-files card. Send one that
    edits one file: the card names only that file, with only the lines the turn changed.

#### For the reviewer
1. **The pointer cursor over "Scroll to end" is not tested** (GPUI keeps the cursor request private and the dump has no hover of
   other elements); `occlude()` + `cursor_pointer()` are set; checklist item 10.
2. **`TurnHooks::starting` is a new core hook** called synchronously in `Core::submit` (one `git stash create` on the submitting
   blocking thread, before the turn starts). Check it is acceptable in the core and fast enough on a big repository. Untracked
   files are not in the snapshot; the tested case (an untracked file before the turn) is still left out of the card by the
   existing narrowing, but an untracked file the turn then edits would count whole.
3. **Retry leaves usage rows and checkpoints of the deleted turns** (deviation 9). The Usage page will count them.
4. The **real-core retry test** is at the core level (`Core::retry_prompt` with a store and a mock provider), not through
   `ThreadModel` with a real core; the model's part is tested on the fixture backend (which truncates as the core does).
5. The navigator's current mark at rest (deviation 4) and the fold rule by estimate (deviation 2) are my choices.
6. `TimelineScroller` copies the row-padding rule of Kit's `MessageScroller` (first row top inset, last row bottom inset); Kit is
   a pinned dependency, not Zed code; check the header's attribution is enough.
7. The overdraw (2048 px) measures more rows per frame than Kit's 400 px; not timed on a thread of thousands of rows.
8. rustfmt: the touched files were not rustfmt-clean at `HEAD` (most of the crate is not), so nothing was formatted.
9. The Tauri app opening the data after a retry was not run live; the retry uses the same `replace_messages` path as the page's
   own edit-and-resend (`Truncate::BeforeRow`), which the Tauri app already reads.

### Visual check (Haiku 5.5, 2026-12-02)

Checked the six snapshot files in `target\claude\snapshots\` (fresh: written after the last change to `gallery/mod.rs`), as cropped
1:1 pictures in the scratchpad (`c-*.png`), plus the t3code references `app-message_navigator-hover-dark.jpg` and
`app-thread-details_open-maximized-dark.jpg`. Nothing was regenerated or accepted.

Verdicts:
1. `thread-live-t3-light` (diff): expected. Only the Scroll-to-end pill and the scrollbar thumb differ. The pill has an opaque
   ground, a 1 px edge (about #EDEDED on #FAFAFA) and a shadow; it sits centred over the code block without covering its text.
   The thumb length and position still need the scroll numbers to confirm (see finding 6).
2. `thread-live-t3-dark` (diff): unexpected. The pill's ground is #000 on a #090909 page, and its edge is about #0C0C0C, so the
   border the note promises is practically invisible (finding 4).
3. `thread-timeline-t3-light`: unexpected. The folded prompt's clamp stops in the middle of line 12 (finding 3). Retry icon
   alignment and the Retry-anyway bar are otherwise as intended (finding 5 for the contrast).
4. `thread-timeline-t3-dark`: unexpected. Same as 3, plus the dark Retry-anyway contrast (finding 5).
5. `thread-navigator-t3-light`: unexpected. The hover card covers the text column (finding 1) and cuts its body mid-word
   (finding 2). Marks, the longer current mark and the swelling under the pointer are as intended.
6. `thread-navigator-t3-dark`: unexpected. Same as 5; the dark card reads well.

Findings, most severe first (pictures in the scratchpad unless a path is given):
1. Medium: the navigator's hover card covers the text column, which the note says it never does. At 2x the card spans x 115 to
   752 px of the crop, from 328 px (the text column), and hides "Reply 17:", visible in the rest crop at the same place. The
   reference card sits beside the marks in the gutter. Pictures: `c-nav-light-hover.png`, `c-nav-light-rest.png`,
   `c-nav-dark-hover.png`.
2. Medium: the card's body is cut mid-word at the right edge ("keep the scroll pos") with no ellipsis. The reference ends with
   "...". `c-nav-light-hover.png`.
3. Medium: the folded prompt shows 11 whole lines and half of line 12 under the fade, so the cut falls mid-line, not between
   lines. Pictures: `c-fold-light.png`, `c-fold-dark.png`.
4. Low: the dark Scroll-to-end pill is darker than the page and its border is barely visible (edge #0C0C0C, ground #000, page
   #090909). The light pill is fine (edge #EDEDED on #FAFAFA, plus a shadow). Pictures: `c-scrollend-dark.png` against
   `c-scrollend-dark-base.png`, and `c-scrollend-light.png`.
5. Low: "Retry anyway" (white on red) is about 3.8:1 in light and 3.5:1 in dark for 13 px text, below 4.5:1. Pictures:
   `c-retryask-light.png`, `c-retryask-dark.png`.
6. Low, not verifiable from pictures: the scrollbar thumb is about 130 px of a 600 px crop (about 22 %) and sits near the middle,
   while the view shows turns 180 to 185 of a thread of about 185 turns with "Scroll to end" shown. The note's scroll numbers
   (content height, offset) would settle it. Pictures: `c-scrollbar-light.png`, `c-scrollbar-light-base.png`, and the
   full-height panel `p4-live-light.png`.
7. Note: the prompt's Retry is icon-only beside time and copy, while the reply footer's Retry is labelled. Icons are aligned on
   one row (`c-retryhover-light.png`, `c-retryhover-dark.png`); the mismatch of label style is a design choice to confirm.

Counts: 6 checked, 1 expected, 5 unexpected. Findings: 3 medium, 3 low, 1 note.

Not verified: live scrolling, the real hover and keyboard paths, Tab and arrow navigation, a real retry against the store, the
changed-files card on real data, the thread-details card (outside CP8.4), the folded prompt at other widths, and the
navigator's active-mark brightness in dark against the reference. The scroll-to-end pill's hover state is not in the gallery.

### Review (Claude Opus 5.5, 2026-12-02)

Read the whole diff and the new files; spot-checked that the resize and the open-a-block regression tests fail without
`KeepAnchor`'s remeasure and without `pause_following` (they do). Each new test below was run without its fix and failed.

Fixed:
1. **Retry could lose the conversation** (serious). `Core::submit` cut the rows, then the turn's start could still be refused
   (the provider's daily quota, another window's turn lock, a provider that cannot be built): the prompt and every later turn
   were gone while the view put them back on screen. The cut now returns what it dropped and `undo_cut` writes it back when
   the start is refused, unless the session changed since (another turn runs, or rows other than the refused prompt were
   added). Applies to the page's edit and regenerate too. Test `a_retry_refused_after_its_cut_puts_the_conversation_back`.
2. **Retry could cut in the wrong place** (serious). Row ids are positions; a compaction inserts rows (agent-only copies, its
   notice) before older messages, and another window may cut the thread, so a row id the view read earlier can name another
   prompt, and `retry_prompt` checked only that the row held *a* typed prompt. `Backend::retry` / `Core::retry_prompt` take the
   prompt's text as shown (`shown`); a row that does not hold it is refused and nothing is deleted. The footer's Retry (newest
   turn, fresh rows) passes `None`. Test `a_retry_of_a_row_that_holds_another_prompt_deletes_nothing`.
3. **Retry of a turn that changed files did not ask.** Files are not reverted and the new turn starts from them; the
   confirmation now also shows when the dropped turns' footers name files ("The N files the agent changed stay as they are").
   Test `retry_of_a_prompt_whose_turn_changed_files_asks_first`.
4. **The turn base no longer uses `git stash create`**: measured on this repository it rewrote the real index (stat cache, under
   `index.lock`; a time-limit kill would have left the lock and broken the user's git), took 0.2 to 0.9 s, and had no base with
   no commit yet or in a conflicted merge. Now: a private copy of the index (`GIT_INDEX_FILE`), `git add -u`, `git write-tree`
   (a tree id, which `git diff` takes); `HEAD` itself when nothing is uncommitted; 5 s per git call (`SNAPSHOT_TIMEOUT`), then
   `HEAD`. About 0.25 s here. Leaves only unreferenced loose objects (gc removes them). Still runs on the submitting thread,
   which is a blocking one (native: GPUI background; queued prompts: `run_queued` under `spawn_blocking`). Tests: the index file
   byte for byte unchanged; `a_turn_base_is_taken_with_no_commit_yet_and_in_a_conflicted_merge`.
5. **Scrollbar thumb (visual finding 6)**: GPUI counts never-measured rows as 0 px, so the thumb knew only the 2 x 2048 px band:
   at row 40 of 200 it sat at 0.30 of the track and was 8 % of it (true: about 0.21 and 3 %). The first page now starts every
   row at `ROW_ESTIMATE` (96 px, `reset_with_uniform_height`). Test `the_scrollbar_thumb_is_where_the_reader_is_in_a_long_thread`.
   Rows of an older page loaded later still start at 0 px (no public API to hint them); they are measured as they near the screen.
6. **Navigator card over the text (visual finding 1)**: the card is as wide as the gutter allows (at most 320 px) and not shown
   where it would cover the text column (`navigator::card_width`; needs about 1160 px of thread area). A deviation from t3code,
   whose card does lie over the text. The reply line ends with an ellipsis (finding 2). The story is now 1480 px wide.
7. **Dark "Scroll to end" border (finding 4)**: ground `card`, edge `input` (visible in both themes; the edge contrast is tested).
8. **"Retry anyway" contrast (finding 5)**: a new `Variant::DestructiveOutline` (t3code's `destructive-outline`: red text on the
   outline ground), 4.5:1 or more in both themes at rest and hovered (tested).
9. Docs: PITFALLS (the base, positional rows, the estimate), TESTING, the user checklist (Retry on a throwaway thread; the
   card's width). CRLF in seven of the implementer's files normalised to LF.

Checked and left:
- **Fold clamp (finding 3)**: not a bug. The box is exactly 10 rendered lines of 20 px; the sample prompt's single newlines are
  soft breaks in markdown, so its "Line 12" is the tenth rendered line, under the 28 px fade (t3code's value). (That a user's
  line breaks render as spaces is older than CP8.4.)
- Prompt Retry icon-only, footer Retry labelled: kept (t3code's user row has icon actions; the button is named "Retry").
- A held Enter cannot confirm: the confirmation takes no focus; Enter on the Retry icon only asks again.
- Usage rows, checkpoints and learning signals of dropped turns stay (deviation 9): the usage page counts calls that were paid
  for, which is right; checkpoints are unused data. The Tauri app reads the same rows `replace_messages` writes for its own edit.
- Untracked files are not in the turn base: one the turn creates shows as added; one that existed and the turn edits shows whole.
- Kit's scroller also had an overscroll bounce, not kept (no effect on Windows wheels). No keyboard scrolling before or after.
- Navigator and readiness do per-frame work over all rows (`user_rows`, `mark_preview`) and copy a held text to test it is
  parsed: fine at hundreds of rows, not timed at thousands.

Snapshots accepted after looking at cropped pictures: `thread-live` light and dark (the pill and the thumb), `thread-timeline`
and `thread-navigator` light and dark (new).

Not verified: a live retry against a real provider in the app, the Tauri app opening retried data, the pointer cursor, the
100 % / 150 % pictures.

### Navigator card like t3code (user's decision, 2026-12-02; Claude Opus 5.5, with the CP8.3 review)
The user asked that the navigator's hover card behave like t3code's: it **always** appears when a mark is hovered or chosen
with the keys, beside the marks, even when it lies over part of the text column. The review's rule above (fix 6: no card
below about 1160 px of thread area) is gone. Kept: the marks' own rules (only with two prompts or more, only where the 48 px
gutter fits, the strip never over the text). `navigator::card_width` is now t3code's 320 px (less only in an area narrower
than the card itself) and `navigator::card_centre` moves the card in at the area's top and bottom so it stays inside the
window. The card takes no clicks and no wheel (no `occlude`, no handlers: the text under it scrolls) and goes when the
pointer leaves the strip. Tests: `navigator` unit tests (`the_card_always_shows_and_stays_inside_the_area`) and
`thread/tests/timeline.rs` `hovering_a_mark_shows_its_card_and_a_click_brings_the_message_up` (1100 px and 900 x 420 px: the
card shows at full width inside the window for the top and bottom marks, the wheel over it scrolls the thread, it goes when
the pointer leaves). The `thread-navigator` story is now 1100 px wide (a maximised window with the right panel open), so its
hover picture shows the card over the text. User checklist item 6 above is updated.

### CP8.3 — Projects as containers
Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: Opus 5.5 (subagent)
Uncommitted. Findings 5, 28, 29. t3code sources: `ProjectSettingsPanel.tsx`, `ProjectIconPickerDialog.tsx`,
`projectIconOptions.ts` (cited in `sidebar/project_dialog.rs`); Zed: `crates/project_panel` (the rename).

#### What was built
- **Projects as containers.** "New project" (the search row's folder-plus button, tooltip "New project") opens a dialog:
  name, icon, folders (none needed). The header's pencil (on hover) and the context menu's "Edit project…" open the same
  dialog for a user project: rename, change the icon, add folders (folder picker), reorder them (up/down), make one primary,
  take one off the list, or "Remove project…" (asks first, as before). Escape and Cancel close it without a change; the
  dialog traps focus and sits over the workspace (`workspace.rs` `dialog_layer`, a click on the backdrop closes it).
- **Side file** `projects.json` (`hermes_core::project_data`): `{version: 1, projects: {id: {icon}}, sessions: {session:
  project}}`; pictures in `project-icons/`. The store schema is untouched; the store gained only additive methods
  (`new_session_id`, `create_session_with_id`).
- **Threads with no folder** (in a folderless project, or "No project") are created in `<data>/scratch/<session>`
  (`Runtime::create_scratch_session`): no more fallback to the home folder. Membership is recorded in `projects.json`.
- **Placement** (`hermes_core::projects::tree_with` + `Placement`): a chosen project wins over the folder's project; scratch
  threads that belong nowhere go to Home; scratch folders are one "No folder" lane, not a repository each. Shared by the native
  snapshot and the Tauri `projects.tree`.
- **Icons**: the monogram (default), one of 22 Lucide glyphs drawn in the project's colour, or a picture. The tile shows in
  folder headers, pinned rows and the title bar's project crumb.
- **[28] Hover**: every sidebar row and header already had a hover fill; the light theme's `sidebar_row_hover` was nearly
  invisible (#fcfcfc on #f9f9f9) and is now #efeff1; sidebar buttons get their own hover fill (ink at 12%,
  `Button::hover_fill`), since Kit's ghost hover is near the sidebar colour.
- **[29] Rename** (thread and project rows, the title bar): an inset field with a 1 px ring border on the editor background,
  the name selected when it opens (typing replaces it), Enter accepts, Escape cancels, a click elsewhere commits **only while
  the window is active** (Zed: Alt+Tab leaves the field open).
- Gallery: `sidebar-containers` (folderless project with a glyph and a thread, an empty project, a hovered header, a hovered
  button, a project rename) and `project-dialog` (new, filled, edit, empty-name error), both themes.

#### Decisions, and why
1. **`projects.json`, not the store.** `sessions.db` is frozen and shared with the GPUI app. The file is read on every call
   (no cache to go stale with a second window or a hand edit), BOM tolerated, unknown keys kept, written to a temp sibling and
   renamed (atomic). Missing = empty. A file that does not parse is read as empty and **never overwritten**: every change
   refuses with "... is not overwritten" (the dialog shows it as a toast). A stale entry (a removed project, a deleted
   session) is ignored when read and dropped when the project or session is removed.
2. **Folderless working directory = `<data>/scratch/<session>`.** The prompt is frozen at creation (rule 8), so the folder must
   exist before the prompt is built: the runtime makes the id first, then the folder, the prompt, the store row (removing the
   folder if the row fails). Tools, terminal, Files tab, @-mentions and checkpoints work there (the path policy already treats
   it as the session's workspace); the diff tab says "not a repository". A draft in a folderless project offers no @
   completions (there is no folder yet). Deleting the thread deletes its scratch folder (the runtime always removed
   `<data>/scratch/<id>` with the session; the delete question now says so), unless a branch still works in it (review).
3. **Several folders**: the first is primary; new threads start there; existing threads keep their folder; a thread's project
   is still decided by its folder (any of the project's folders) unless it was put there by choice. The agent learns the
   folder from its frozen prompt only, so adding a folder affects new threads.
4. **Moving**: onto a project with folders = the existing move (the thread's folder changes, membership cleared); onto a
   folderless project = membership only (its folder stays). Dragging onto a folderless header works.
5. **Removing a project** deletes nothing on disk: not its folders, not the scratch folders, not the threads (they fall back
   to the project their folder belongs to, or No project). Its icon file and memberships are forgotten.
6. **Pictures**: local only (`\\server`, `//`, `\\?\UNC`, relative paths and mapped network drives refused), PNG/JPEG/GIF/WebP/
   BMP, at most 2 MB and 4096 px a side, decoded with limits, re-encoded as a 64 px PNG named `<project>-<hash>.png`. The JSON
   may only name `project-icons/<safe>.png`; anything else is ignored. No emoji or site favicon (t3code has both; not useful
   offline / without a browser).
7. **Compatibility.** The Tauri page's shapes are unchanged (`icon` stays `null`); a folderless thread shows there under its
   project or a "No folder" lane; no action is needed to migrate. **Downgrade to v0.4.5** is safe: it ignores
   `projects.json`; folderless projects show with no threads under them; scratch threads show under Home; no icons.

#### Deviations from the plan, and why
1. The plan says "a session in a project without a folder works as a plain chat: tools that need a folder say so". It is a
   **scratch folder** instead: tools keep working, which is what a coding harness wants, and no tool needs a special case.
2. Icons: glyph or picture, no emoji, no favicon (decision 6).
3. The Tauri app is not taught the icons (rule 1: the page's protocol; Hermes has no project icons).
4. The light `sidebar_row_hover` token is shared with `ListRow`, `SectionHeader` and settings rows: they moved with it.
5. `IconName::Terminal` was not in Kit's default bundle, so the composer's built-in command icon was blank; adding it for the
   glyphs fixed that (the `composer-commands` snapshot diff).

#### Tests
- `hermes_core`: `project_data` 7 tests (missing file, broken file never overwritten, hand edits kept and bad entries
  skipped, picture copied small and replaced, pictures refused by size/type, local vs network paths, forgetting a project);
  `projects`
  `members_go_to_their_chosen_project_and_scratch_sessions_make_no_repository`; `sessions`
  `an_empty_project_holds_its_threads_across_a_restart`.
- `hermes-desktop`: `a_folderless_project_and_its_threads_keep_hermess_shape` (the page's JSON over such data).
- `hermes-native` `sidebar/tests.rs`: the dialog (new with glyph and folders in order, empty name refused, folderless
  project; edit with reorder and remove; Remove asks first; clicks and Escape on the drawn dialog; a refused picture), a
  folderless project taking a dragged thread, hover backgrounds of a row, a header and a button in both themes, rename
  selection (typing replaces) for thread and project, a click elsewhere commits (window active), and on a real core
  `a_folderless_project_holds_threads_across_a_restart` (new project with no folder and a glyph, a scratch thread in it, a
  thread moved onto it, a folder added, a restart, remove keeps everything on disk).

#### Results
All `CARGO_TARGET_DIR=target/claude`.
- `scripts/native/check.ps1` (no `-Update`): build ok, `cargo test -p hermes-native` ok (808 passed, 2 ignored), snapshots
  **fail on 14 images, none accepted**:
  - Light `sidebar_row_hover` token (decision [28]): `target\claude\snapshots\list-row-t3-light.diff.png` (23416 px),
    `thread-row-t3-light.diff.png` (63078), `section-header-t3-light.diff.png` (24157), `sidebar-t3-light.diff.png` (33692:
    also the header pencil and the new tooltip), `tokens-swatches-light.diff.png` and `tokens-swatches-dark.diff.png` (1424
    each: the swatch of the token).
  - `sidebar-more-t3-light.diff.png` / `sidebar-more-t3-dark.diff.png` (4196 each): the rename field is now Zed's inset box.
  - `composer-commands-t3-light.diff.png` / `-t3-dark.diff.png` (190 each): the built-in commands' terminal icon, blank
    before (deviation 5).
  - Each has its `.actual.png` beside it. New, no baseline: `sidebar-containers-t3-light.actual.png`,
    `sidebar-containers-t3-dark.actual.png`, `project-dialog-t3-light.actual.png`, `project-dialog-t3-dark.actual.png`.
  They need the visual check before any `-Update`.
- `cargo test -p hermes_core -p hermes-desktop -p hermes_store -p hermes_runtime`: all passed (core 181, desktop 131 + 68,
  store 35, runtime 265 + 258 with 7 ignored).
- `cargo build --workspace --locked`: ok (Hermes's `dist-webapp` copied from the main checkout for the build, removed after).
- `native-thread-check.ps1` ok, `native-approval-check.ps1` ok, `a11y-check.ps1` ok.
- **Live Tauri check**: `target\perf\home` seeded by the native core (`seed_synthetic_data_folder`, which now also makes
  "ideas", folderless with a glyph and a scratch thread, and "notes", empty); our `hermes-desktop` (debug) on port 47810:
  `projects.tree` lists both (path `null`, as Hermes's Home bucket; `icon` `null`), the scratch thread under "ideas" in one
  "No folder" lane, "notes" with 0 sessions, `projects.list` answers (an ad-hoc script, not kept); `rpc-dispatch-check.mjs`:
  all checks passed. Instance stopped.
- `clean-test-temp.ps1`: dry run 444 folders (180 MB), `-Delete` removed 444. No process of ours left.
- Not run: clippy, rustfmt, the Tauri page opened by eye on that data, the 100 % / 150 % pictures, Narrator on the dialog.

#### User checklist
1. Sidebar, search row: hover the folder-plus button. It lights up and its tooltip says **New project**. Click it.
2. A dialog opens over the window. Type "Ideas". Click the rocket under Icon. Leave Folders empty. Click **Create**.
   "Ideas" appears with a rocket tile in its colour and "No threads yet".
3. Hover the "Ideas" header and click the square-pen (new thread). Send "say hi". The thread works. Open the right panel's
   Files tab: it shows the thread's own folder (under `%APPDATA%\hermes-rs\scratch\`), and the diff tab says it is not a
   repository.
4. Drag a thread from another project onto the "Ideas" header. It moves there. Its folder does not change (check the details
   card).
5. Hover the "Ideas" header and click the **pencil**. Click **Add folder…** and pick a folder. Add a second folder. Click
   **Make primary** on the second one, then the up and down arrows. Click **Save**. A new thread in "Ideas" now starts in the
   primary folder.
6. Open the pencil again and click **Choose picture…**. Pick a small PNG or JPG: "Checking …" shows for a moment, then a small
   preview. Click **Save**: the tile shows the picture. Try a file over 2 MB or a `.txt`: a red sentence says why, and nothing
   is kept. Click **Monogram** and Save to go back. Click **Add folder…** and pick a network folder (`\\server\share\…`) if you
   have one: a red sentence says network folders can't be added.
7. Press Escape in the dialog, and click outside it: it closes with no change.
8. Light theme: move the pointer over thread rows, project headers and every small button in the sidebar (filter, add
   project, new thread, pencil, settings, usage). Each shows a clear grey fill.
9. Press F2 on a thread (or double-click it). The title is in a bordered field and **selected**. Type a new name: it replaces
   the old one. Press Enter: saved. Do it again and press Escape: unchanged. Do it again, type, then click another row: saved.
   Do it again, type, then Alt+Tab away and back: the field is still open with your text.
10. The same for a project (context menu, **Rename project**) and for the title bar's thread name.
11. Remove "Ideas" (pencil, **Remove project…**). The question says nothing on disk is deleted. Accept. Its threads move to No
    project (the scratch one) or to their folder's project; the folders and files are still on disk.
12. Make another folderless thread, ask it to write a file, then delete the thread (context menu, **Delete**). The question
    says the thread's own folder in the app's data folder goes too, with the files made there. Hold Enter while the question
    opens from the keyboard (select the thread, press Delete and keep the key or Enter down): nothing is answered until you
    let go and press again.
13. Close the app and open the Tauri app (v0.4.x) on the same data: it opens and lists the threads. Do not delete a scratch
    thread from v0.4.5 that has a branch: v0.4.5 deletes the folder the branch works in.

#### For the reviewer
1. **Scratch folder instead of "plain chat"** (deviation 1) is a product choice the user should confirm.
2. `create_scratch_session` builds the prompt before the store row exists: check nothing in prompt building reads the
   session row.
3. `projects.json` is read on every snapshot (one small file read per sidebar refresh); not cached on purpose (decision 1).
   Two windows writing at the same time are serialised only inside one process (`Mutex`); across processes the app lock
   already prevents two apps on one data folder.
4. The light `sidebar_row_hover` change moves 7 light snapshots beyond the sidebar (ListRow, SectionHeader, swatches);
   compare against t3code's light hover (`accent` at about 4% ink) before accepting.
5. The inactive-window blur rule is tested only in its active half (the headless window is inactive until activated; the
   inactive half is a one-line guard).
6. The dialog's Tab order and its screen-reader names (Dialog "New project", Group "Icons", each glyph button named, folder
   rows ListItem, Alert on the error) were not checked with Narrator; `a11y-check.ps1` does not open the dialog.
7. Pictures: GIF/WebP decode the first frame; an animated picture becomes still.
8. The Tauri page gets a folderless project with `path: null` (Hermes's own Home bucket has that, so its types allow it);
   checked through the JSON only, not by eye.
9. `seed_synthetic_data_folder` (ignored test) now also seeds the two containers.
### Visual check (Haiku 5.5, 2026-12-02)
Pictures (all in `C:\Users\alexandros\repos\hermes-rs-n8\target\claude\snapshots\`). Each `.diff.png` is three panels:
baseline | changed pixels in red | actual. Reviewed: the 11 diffs and 4 new `.actual.png` files, all 14 viewed.

Verdicts:
1. list-row-t3-light: expected. The row's hover fill is now visible (faint) behind "New thread"; the text and shortcut did not move.
2. thread-row-t3-light: expected. Faint hover fill on the hovered thread row; status labels and monograms unchanged.
3. section-header-t3-light: expected. Faint hover fill on the "Settled" header. The crop does not show clearly which panel is the baseline, so the chevron state is not confirmed.
4. sidebar-t3-light: expected. Row and header hovers are faint in the light theme, and not too strong.
5. tokens-swatches-light: expected. The `sidebar_row_hover` swatch changed (shown in red in the diff).
6. tokens-swatches-dark: unexpected (low). The dark diff shows no changed swatch that I could see, and the note only mentions the light hover token. Check the dark swatch values against `tokens.rs`.
7. sidebar-more-t3-light: expected. The rename field is an inset box with a thin border and the name "hi"; the filter button shows the new button hover fill.
8. sidebar-more-t3-dark: expected. Same rename box in dark, clearly editable and not clipped.
9. composer-commands-t3-light: unexpected (low). The terminal icon is now drawn, but in red (the `/init` and `/usage` rows). Expected colour is the ink, not red. The diff also has a pink padded area, so the two captures may differ in size or crop.
10. composer-commands-t3-dark: unexpected (low). Same red terminal icon in dark, and the same pink padding.
11. sidebar-containers-t3-light: expected. Glyph project "ideas" (rocket, orange) lines up with the monogram tiles; the hovered "engine" row shows its pencil and edit buttons; the empty "notes" project reads "No threads yet"; the "docs" rename field has a blue focus border and is not clipped. The selected name is not visibly highlighted at this scale.
12. sidebar-containers-t3-dark: expected. Same content in dark; hover and rename field are readable.
13. project-dialog-t3-light: expected. Name, icon row (monogram, picture, 22 glyphs with the selection shown), folder list (Primary badge, up/down, remove), buttons aligned; the red "Give the project a name." error reads well. Low contrast on the light "Primary" and "Make primary" labels and the helper text. Focus rings are not visible in this capture.
14. project-dialog-t3-dark: expected. Same layout in dark; nothing clipped or overlapping.

Summary: 11 expected, 3 unexpected (all low severity). Findings by severity:
- Low: tokens-swatches-dark has a diff I cannot explain from the note (item 6).
- Low: the terminal icon is red in both composer snapshots (items 9, 10).
- Low: light-theme "Primary" / "Make primary" labels and helper text are low contrast (item 13).
- Low: rename selection and focus rings not visible at this scale (items 11, 13).

Not verified: focus rings and keyboard navigation of the dialog; whether the name is selected when a rename opens (only a visual, not a test); the section-header chevron state (item 3); the 100 % and 150 % scaling; a live run on the user's data (not done, by rule); a comparison with the t3code sidebar screenshots (`docs/native-ui/reference/t3code/`, e.g. `sidebar.png`): I did not open them for CP8.3, so the hover strength and the glyph tiles are judged on their own, not against t3code. No snapshot was accepted, no code or commit changed, and no process was started.

### Review (Claude Opus 5.5, 2026-12-02)
Reviewed the whole CP8.3 diff and the new files; fixed what was real, with tests. The navigator change (CP8.4) is its own
commit and section above.

**Fixed**
1. **Data loss: deleting a scratch thread deleted its branch's working folder.** A branch of a folderless thread shares
   the parent's `<data>/scratch/<parent>`, and `delete_session` removed it unconditionally. The runtime now removes a scratch
   folder only when no other session works in it or below it (an error listing sessions keeps everything), and deleting
   the last such branch removes an orphaned `scratch/ses_*` folder whose owner is gone. Core test
   `a_scratch_folder_stays_while_a_branch_works_in_it`. A branch now also inherits the parent's project membership.
2. **The delete question did not say files go.** For a thread in its own scratch folder it now says the thread's own
   folder in the app's data folder is deleted, with the files made there (`deleting_a_scratch_thread_says_its_folder_goes_too`).
3. **A broken `projects.json` was silent.** It was never overwritten, but memberships just vanished. The core reports the
   problem; the native model shows a warning toast once per problem (`the_model_warns_once_about_a_broken_projects_file`,
   real core: `a_broken_projects_file_is_said_and_kept_and_network_folders_are_refused`).
4. **Pictures.** A path whose parts include a symlink or junction is refused (a junction can point at a share); the file is
   read once, at most 2 MB through `take`, and decoded with limits (4096 px, 128 MB) on a background thread. The dialog's
   preview is that decoded 64 px PNG, never the source path (GPUI's `img(path)` decodes without limits: a decompression bomb
   under 2 MB). "Checking …" shows meanwhile; Save waits for it. Tests: a 5000×1 header refused, a junction refused.
5. **Network folders** could be added to a project, and `git_root` probed them on every sidebar refresh. Both the dialog and
   the core refuse new `\server` / `//` folders (ones already in a project are kept); `git_root` never looks into a share.
6. **A held Enter answered a confirm.** The key that opened a question (key repeat) could accept it. The question arms only
   after a key-up (or a pointer action): `a_held_key_never_answers_the_question_it_opened`.
7. Light "Primary" badge text was 4.39:1 on the accent; now foreground (unit test checks the dialog's small text ≥ 4.5:1).
   The filter-clear button was the one sidebar button without the hover fill.
8. Turn test: a folderless session writes in its scratch folder, and is refused in another session's scratch folder and on
   `sessions.db` (rule: the path policy treats only its own scratch as workspace).
9. **Test-folder leak** (not from CP8.3: the commit before it leaves 223 from `turns`): `hermes_testdir` retried on the
   dropping thread, which in a one-thread `#[tokio::test]` is the thread whose tasks hold the files. It now hands such a
   folder to a reaper thread. Left per run, each suite with its own `TEMP`: core 4 → 0, `turns` 213 → 0, native 8 → 0,
   store, runtime lib, desktop 0 → 0. PITFALLS updated.
10. Docs: decision 2 (scratch deletion) was wrong ("nothing deletes scratch"); user checklist items 6, 12, 13; PITFALLS.

**Checked, no change**: `projects.json` writes are temp + rename under a process mutex (the app lock covers two
processes); bad entries are skipped; icon names are only `project-icons/<safe>.png`. Store schema unchanged. Removing a
project or a folder deletes nothing on disk. Memory and skills are keyed by the git root of the thread's folder, so
reordering folders or changing the primary does not move them. Adding a folder rewrites no prompt (new threads only).
Rename: Enter commits; an IME's composing Enter arrives as `VK_PROCESSKEY` (gpui-pre-windows) and does not commit (read,
not run). The dialog traps focus; Escape closes. Tauri shapes unchanged.

**Snapshots accepted** (all viewed): `tokens-swatches` light and dark (the swatch story draws light chips in both; dark
tokens are unchanged), `list-row`, `thread-row`, `section-header`, `sidebar` (light hover), `sidebar-more` light/dark
(rename box), `composer-commands` light/dark (the terminal icon is grey; the "red" was the diff's marking), new
`sidebar-containers` and `project-dialog` light/dark, `thread-navigator` light/dark (the CP8.4 change, now 1100 px).

**Left**
- v0.4.5 has no branch guard: deleting a scratch parent there still deletes the branch's folder (checklist item 13).
- The Tauri gateway's delete does not forget the membership in `projects.json` (stale, ignored when read).
- A folder that is a symlink to a share is not refused (only lexical `\` paths are); `a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core`
  failed once under load and passed alone (flaky, pre-existing).
- **For the user**: the scratch folder instead of "plain chat" (deviation 1).

**Not verified**: Narrator on the dialog, 100 % / 150 % pictures, a live IME rename, the Tauri page by eye.

### CP8.5 — Tool cards and activity indicators

Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: subagent (implementer)
Built and reviewed 2026-12-02 (review below; its fixes change the frame caps and the lines described here). Findings 12, 13, 11, 9, 36, 10, 31. t3code sources (read only): `apps/web/src/index.css`
(`live-activity-focus`, `visible-animate-spin`, `status-pulse`), `lib/visibleAnimation.ts`.

#### Causes
- **12, a long call leaked.** The command head put `truncate` on a box around a flex row (`$` and the text), so the text was cut
  mid-letter with no ellipsis; the generic (MCP) card drew each argument line `whitespace_nowrap` without clipping, so it ran
  out of the card; ellipsized paths, patterns, URLs, tool names and goals were shown whole nowhere; a finished command without
  output could not be opened; the icon column could shrink, so icons of long rows moved left. The approval panel did not leak.
- **13, no live output.** The event path already existed (terminal tool, `ToolProgress`, core, thread model; no new event). Two
  things hid it: the relay's throttle had no trailing event (lines printed within 500 ms of the last event were held until the
  command printed again), and the native card is closed by default and showed nothing of the output until opened.
- **11, the ring did not turn.** `IconName::LoaderCircle` is a still icon; nothing animated it.
- **9 / 36.** There was no animation and no "still producing" sign at all.
- **10.** The thread model ignored the approval, question and settled events.
- **31.** Kit's code-block actions box has a background and rounded corners but no padding, and our tag had none.

#### What changed
- `design/motion.rs` (new): `spinner`, `shimmer`, `dots` over one `Animated` element. It moves only while drawn, in a visible
  window (GPUI keeps drawing a hidden or minimized one), with Windows' "Show animations" on. Neither GPUI nor Kit reads that
  setting: we read `SPI_GETCLIENTAREAANIMATION` into GPUI's `reduce_motion` at start and on window activation (so Kit's own
  transitions follow it too). Frame caps 20 / 15 / 6 per second. Snapshots hold phase 0.4.
- Cards: the command head truncates with an ellipsis and ends in "…" when the command has more lines; every command card
  opens; a call longer than 36 characters (read, search, web, generic, memory, skill) is shown whole, wrapped, at the top of the
  opened card (scrolls past 240 px, capped at 20,000 characters); the diff's path and generic arguments wrap; a single delegated
  task shows its whole goal; short subtitles and the icon columns keep their room.
- Live output: the relay (`tools/src/shell.rs`) flushes what the throttle held while the command is quiet, keeps a 4 KB tail from
  a line start, and does not rebuild it per chunk. A closed running card shows the last 5 lines; a folded run shows its running
  calls (3 at most) under the header. The model's result, the stored rows and the event's shape are unchanged, so the Tauri page
  and ACP get the same `tool.progress`, only also while a command is quiet.
- "Thinking" shines while streamed. Three pulsing dots sit under the newest row while a turn runs, except while it waits for the
  user, and under a live thinking row (its shine is the sign).
- **10 was done** (a list of open prompt ids and two fields on the work group): "Working Xs" stands during an approval or a
  question, and "Worked for" does not count that time. The footer's turn time is unchanged (wall time).
- Beyond the findings: a thread opened while its turn runs now shows the dots and its unfinished stored calls as running (they
  read "No result was stored" before), with `Backend::is_running`; an `Idle` event ends a turn whose end was missed; the thread
  view's once-a-second redraw task now exists only while a clock counts (it woke every second forever).
- 31: 8 px left of the tag, inside the box.

#### Tests
- `thread/tests/activity.rs` (10), `design/motion.rs` (4), `thread/tools.rs` (3 new or rewritten), `shell::tests` (2 new): see
  `docs/TESTING.md`, "Tool cards and activity indicators (CP8.5)". One expected change in an old test: a multi-line command's
  title now ends in "…".

#### Results
All `CARGO_TARGET_DIR=target/claude`.
- `scripts/native/check.ps1` without `-Update`: build ok, `cargo test -p hermes-native` ok (829 passed, 2 ignored; run again
  after a last two-line cleanup in `ToolCard::resume`), snapshots **fail on 18 images, none accepted** (below).
- `cargo test -p hermes_core` 184 passed; `-p hermes-desktop` 131 + 68 passed; `-p hermes_runtime --test turns` 259 passed,
  7 ignored; `cargo test -p hermes_tools --no-fail-fast` 373 passed, 2 ignored. One earlier `hermes_tools` run failed
  `sandbox::tests::msys_programs_do_not_start_at_low` (an MSYS program did run at Low integrity); it then passed alone, in the
  full run and on a build of `HEAD`. Its code was not touched; it looks dependent on what else runs on the machine.
- `cargo build --workspace --locked` ok (Hermes's `dist-webapp` copied from the main checkout for the build and the desktop
  tests, removed after).
- `native-thread-check.ps1` ok, `native-approval-check.ps1` ok, `a11y-check.ps1` ok. `clean-test-temp.ps1`: dry run and
  `-Delete` found nothing. No process of ours left.
- **CPU and first frame** (our own instance with synthetic data, a window opened for 30 s each; the app's process time over
  15 s; release without LTO; baseline a release build of `HEAD`):

  | | before | after |
  |---|---|---|
  | idle (`--fixture`), % of one core, 3 runs | 0.1 to 0.4 | 0.2 to 0.3 |
  | `first-frame-ms`, idle runs | 268 to 280 | 264 to 278 |
  | a running turn that streams almost nothing (`mock_llm.py --tps 0.5`), 2 runs | 1.6 to 2.3 | 4.3 to 5.1 |
  | the same, window minimized | not measured | 0.7 to 1.2 |

  The cost while running is the dots: each of their 6 frames a second redraws the window. A debug build costs much more per
  frame (about 12 % before, 39 % after at the first caps of 30 / 20 / 10, which were then lowered to 20 / 15 / 6). A running
  tool's ring (20 frames a second) was not measured (the mock calls no tool); by the dots' cost per frame, expect roughly
  10 to 15 % of one core in release while a command runs and its card is on screen.

#### Snapshots (none accepted)
New, no baseline: `thread-activity-t3-{light,dark}`, `thread-tools-long-t3-{light,dark}`. Changed:
- `thread-tools-command`: "…" on the multi-line command, the ring at another angle, dots (the story's turn has not ended).
- `thread-tools-edit`, `thread-tools-lookup`: dots; the blocked web fetch is unchanged in its head.
- `thread-tools-agent`: dots; the memory entry is shown whole in a box; generic arguments are no longer cut at 12 lines.
- `thread-tools-group`: dots; the folded or open running command shows its output; "…" in its title.
- `thread-tools-footer`: "…" only.
- `thread-live`: "streaming" shows the running call under the folded run and the dots; "error" gives the stopped command a
  chevron and "…".
- The code tag's padding is visible but **not reported** by the `thread` story: the box colour differs from the code block by
  less than the harness's per-pixel threshold. Its baseline is therefore slightly stale until the next accepted change.

#### Not verified
- No live look at the running app: motion itself (how the ring, shine and dots look moving), the Windows setting switched in
  Settings, a really minimized window. Tests drive GPUI's test window; the snapshots are one frozen phase.
- A program that buffers its output into a pipe (Python without `-u`) still shows nothing until it flushes; setting
  `PYTHONUNBUFFERED` for foreground commands was left alone (Hermes sets it for background ones only). A progress bar redrawn
  with `\r` alone shows nothing until a newline.
- The dots have no accessible name (a screen reader is not told the turn runs, as before).
- The Tauri app was not run live. Clippy and rustfmt not run.

#### User checklist
1. Ask the agent to run `for i in $(seq 1 30); do echo line $i; sleep 1; done`. Under the closed card the last 5 lines appear and
   move on while it runs; the ring turns; "Working Xs" counts. Click the card: the whole tail, following the end.
2. Ask for two commands in a row: under the folded "Working" header the running one and its output show.
3. Ask for a very long single-line command (a long `echo` of one word): the head ends in "…" inside the column; open it: the
   whole command, wrapped. The same for reading a file with a very long path.
4. Send any prompt: three small dots pulse under the last message until the reply is finished, also while a command is silent.
   While the model thinks, a light sweeps over "Thinking".
5. In Manual mode, ask for a command that needs approval and wait: no dots, "Working Xs" stands; answer: both go on.
6. Windows Settings, Accessibility, Visual effects: turn "Animation effects" off, click back into the app, run a turn: the ring,
   the dots and "Thinking" are still. Turn it on again.
7. During a long command minimize the window and watch Task Manager: the app's CPU drops to about zero; restore: all goes on.
8. During a long command open another thread and come back: the call still shows as running, with the dots.
9. Look at a reply with a code block: "python" or "rust" has room left of it.
10. With nothing running, Task Manager shows the app at about 0 % CPU.

### Visual check (Haiku 5.5)

Checked the 18 differing images in `target/claude/snapshots` (diff, actual and the baseline where useful). Nothing was rebuilt, rerun or accepted.

- thread-live-t3-light: expected | dots under the newest row; running ring on "Read notes.md"; "Stopped before it finished" moved on the command row; nothing outside the card.
- thread-live-t3-dark: expected | same as light, in dark colors.
- thread-tools-command-t3-light: expected | "…" after the multi-line command title; dots below the card; the running card's ring at another angle; closed card shows the last lines.
- thread-tools-command-t3-dark: expected | same as light, in dark colors.
- thread-tools-edit-t3-light: expected | dots only under the cards; card content unchanged.
- thread-tools-edit-t3-dark: expected | same as light, in dark colors.
- thread-tools-lookup-t3-light: expected | dots only under the cards.
- thread-tools-lookup-t3-dark: expected | same as light, in dark colors.
- thread-tools-agent-t3-light: expected | memory entry now in its own box under "Remembered"; JSON result card scrolls; dots below.
- thread-tools-agent-t3-dark: expected | same as light, in dark colors.
- thread-tools-group-t3-light: expected | running command's output ("pass 12 tests / running 1 more...") under the group header; dots; "…" on the title.
- thread-tools-group-t3-dark: expected | same as light, in dark colors.
- thread-tools-footer-t3-light: expected | "…" on the command title only.
- thread-tools-footer-t3-dark: expected | same as light, in dark colors.
- thread-tools-long-t3-light (new): unexpected | the Edited diff rows and the Read "1|AAAA..." line run to the card's right edge and are cut mid-letter with no ellipsis (around x 1298 of 2000 in the overview); the rest wraps inside its card.
- thread-tools-long-t3-dark (new): unexpected | same clipping as light: diff rows and the Read line cut at the card's right edge, no ellipsis.
- thread-activity-t3-light (new): expected | "Thinking" row with its icon; the "Build it" turn shows dots; running ring on "cargo build" and "cargo test"; dots under the newest rows; nothing outside the cards.
- thread-activity-t3-dark (new): expected | same as light, in dark colors.

Count: 16 expected, 2 unexpected (thread-tools-long light and dark: long diff and Read lines cut at the card edge with no ellipsis).

### Review (Claude Opus 5.5, 2026-12-02)
Read the whole CP8.5 diff and the new files; measured our own release instance; fixed what was real, with tests.

**Fixed**
1. **Animations cost too much.** Measured (release, our seeded folder, `mock_llm.py` with the slow command as `sleep 600`,
   process time over 15 s): a quiet running command with its ring and the dots took **10.7 to 11.0 %** of one core, the dots
   alone 12.3 %. Cause: GPUI's `with_animation(..).with_max_fps(..)` gives every animated element its own timer, each timer
   redraws the whole window (no view is cached: sidebar, thread, composer and details all render again, about 6 ms of CPU a
   frame), and the timers are not in step, so N moving things made N times the frames. `design/motion.rs` now has one
   `Clock`: the animations drawn in a frame register their view, one timer at the fastest pace drawn redraws those views,
   phases come from one epoch; nothing drawn moving means no timer. Ring and shine lowered to 12 frames a second (dots 6).
   After: **6.7 to 7.2 %** with a running command, 7.1 to 7.9 % for the dots alone, **0.6 % minimized**, idle (`--fixture`)
   0.4 to 0.6 % against 0.4 as first built, `first-frame-ms` 272. Tests: `all_moving_things_share_one_clock` (five rings and
   the dots tick 12 times a second; none once stopped) and `a_running_turn_redraws_at_the_pace_of_what_moves` (the dots 6,
   three rings and the dots 12, none after the turn).
2. **Lines cut mid-letter** (the visual check's two unexpected images). An edit card's diff now wraps its long lines, as
   t3code's opened tool body does (`TimelineWorkEntryRow.tsx`: `whitespace-pre-wrap break-words`), with a right inset; a
   command's or a read's output line (one row each: the list is uniform, so it cannot wrap) and the approval panel's mini
   diff end in an ellipsis. Looked at both themes' crops myself. Test `a_long_diff_line_wraps_inside_the_card`.
3. **Old stopped calls spun again.** A prompt sent before the thread's history was read (the composer is quick, or
   `--dev-send`) made `resume_running` see a running turn and turn the history's unfinished calls of an older, stopped turn
   into running ones until the turn ended. A seen `TurnStarted` now counts like a seen end: the turn is this model's own.
   Test `a_stopped_call_of_an_older_turn_does_not_run_again_when_a_new_turn_starts` (fails without the guard).

**Checked, no change**
- `shell.rs` relay: `cut` only cuts at char boundaries (`char_indices`), prefers a line start, keeps a non-empty tail; the lock
  is dropped before `emit`; the event's shape and the model's result (masked from the whole output, not the relay) are
  unchanged; the trailing flush runs in the same task (`select!` with the command's future), no blocking call added, nothing
  after the command ends (the result replaces the live output); a late `ToolProgress` after the result is ignored by
  `ToolCard::progress`; events are keyed by call id and session. Each event is the whole tail, so nothing is doubled.
- `msys_programs_do_not_start_at_low` calls `Shell::run` directly, not `terminal()`: the relay is not on its path. In this
  review it failed every time, also with `HEAD`'s `shell.rs` put back (MSYS `echo` ran at Low: it depends on the machine's
  MSYS state); unrelated to CP8.5, left for the user.
- Nine `hermes_tools` skill and index tests fail when `TEMP` is the 8.3 short path (`C:\Users\ALEXAN~1\...`, which this
  agent's shell had); with the long `TEMP` they pass. Pre-existing, unrelated; noted for whoever runs the suite from such a
  shell. `git_review::push_upstream_...` (core) failed once under load and passed on the rerun.
- Clippy on the changed native files: clean (`--no-deps`; older warnings elsewhere). `hermes_tools` has its known
  pre-existing clippy errors (CONVENTIONS), none in the changed `shell.rs` lines.
- "Working" pause: several prompts (a list of ids), a settle, a stop and `TurnEnded`/`Idle` clear the list; a thread opened
  while one waits gets the open ids from the app model (`wait_on`); views reach the core only through the model.
- Formatting: the shell.rs changes are rustfmt-clean (`hermes_tools` has older unformatted code, not touched). `hermes-native`
  is not in the formatted set and has many older differences; not reformatted here (a formatting-only change is its own commit).
- `PYTHONUNBUFFERED`: left alone. Hermes sets it only for background processes (`process_registry.py`); for foreground
  commands it would change how stdout and stderr interleave in what the model sees and slow programs that print a lot.
  **For the user**: a Python script's output shows live only with `python -u` (or the variable set in the user's own
  environment).

**Left**
- A redraw of the whole window still costs about 6 ms, so a running command costs about 7 % of a core (2 % before CP8.5).
  The next step, if that is too much, is caching the views that do not move (`AnyView::cached`), a change across the app.
- The dots-alone case ticked about 9 to 10 times a second in release, more than the dots' 6: something else drawn moving
  (likely the shine of a reasoning row, or a ring) shares the clock; not chased further.
- A progress bar redrawn with `\r` alone shows when a newline comes (the shell reader is line based); the dots have no
  accessible name.

**Snapshots accepted** (viewed: `thread-tools-long` both themes after the fix, `thread-tools-group`; the rest as the visual
check described): the 14 changed `thread-*` images and the new `thread-tools-long-t3-*` and `thread-activity-t3-*`;
`hermes-staging-t3-*` (viewed: the wrapped diff's new right inset moves one word to the next line).

**User checklist addition**: 11. Ask for an edit that changes one very long line: the opened card's diff wraps inside the
card; a very long line of command output ends in "…".

### CP8.6 — Selection, copy and context menus

Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: subagent (implementer)
Built 2026-12-02; not reviewed. Findings 16, 19, 20, 32, 18. t3code (read only): `files/FilePreviewPanel.tsx` ("Copy
contents" beside the path).

#### Causes
- **16, tool contents not selectable.** They were plain styled text. Kit's window selection (what messages use) cannot serve
  them: it is anchored on the elements it painted and is dropped when an endpoint's element leaves the window, which a virtual
  output list does on every scroll.
- **19, no menu on a selection or a message.** There was none. (Kit's `context_menu` wrapper takes the focus even for an empty
  menu, so it was not used.)
- **20, the foreign menu.** Every GPUI Kit `Input`, `Textarea` and `Editor` builds by default a *native Win32* popup menu
  (`gpui-component` `input/input.rs`, `native_menu/windows.rs`); on a code editor it adds "Go to Definition" and "Show Code
  Actions". So it was on **every** field of the app, not only the file preview.
- **32.** The file view only copied the path, and the text it holds can have cut lines or replaced bytes.
- **18.** The design button drew the held-down state in the hover colour, so a press under the pointer showed nothing.

#### What changed
- `menu.rs` (new): one menu (Kit's `PopupMenu`: the sidebar menus' look and keys) in a layer mounted as a Kit root plugin
  (`menu::init`, before any window). Items per target: selected text anywhere (Copy); a user's or the assistant's message
  (Copy with a selection, Copy message = its markdown); the file view (Copy, Select all for source, Copy path, Open in editor
  where allowed); a text field (Cut, Copy, Paste, Select all); the terminal (Copy, Paste; a program that takes the mouse still
  gets the click, Shift+right-click gives the menu); the diff tab with lines selected (Copy). Nothing to offer: no menu.
- Every field state is made with `.context_menu(false)` and wrapped with `menu::FieldMenu`. The blur handlers that commit
  (the two renames, a settings field) and the composer's outside-click close ignore a blur or press while our menu is up; a
  rename left for elsewhere through the menu is kept.
- `select.rs` (new): our own selection for tool content, anchored on the text (part, line, byte). Drag, double click (word),
  triple click (line), Shift+click, Ctrl+C and the menu; a drag held past a list's edge scrolls it; lines out of view are
  copied. Wired into the opened card's body (call, command, folder, output, note, path, diff lines, arguments and result, a
  delegated task's tool lines and summary, the memory/skill message), a running command's preview, and the approval panel
  (command, diff, reason). While output arrives under a selection the card keeps the lines it had and says "New output is
  waiting"; the timeline stops following the tail while a selection starts during a turn.
- File preview: "Copy contents" button (`panel/fs.rs` `copy_file`: read anew off the UI thread with the view's path rules,
  whole, up to 5 MB; larger, binary and picture files say why in a toast). "Copy the path" now wears the link icon, so the two
  differ.
- `design/button.rs` `pressed_fill`: held down is the hover fill with 12% of the text colour over it. It applies to **every**
  design button, not only the copy buttons (Kit's own buttons are unchanged).

#### What a selection cannot span, and other limits
- Two blocks: two cards, a card and a message, a running card's preview and its opened body, the approval panel and a card.
- A card's head line and a delegated task's goal line (they are the open/close buttons; open the card, its full call is
  selectable). In the approval panel, the edited file's path (shortened in the middle). Question panels' text.
- One selection at a time; a left press anywhere drops it (the scrollbar too). It takes the keyboard focus to the thread, so
  typing afterwards needs a click in the composer.
- A message's selection is Kit's and still drops when its row leaves the screen (unchanged; see the review: a scroll
  that keeps the row on screen keeps it).
- A cut output row ("...") copies the whole line when the selection reaches the ellipsis.
- Right-click in a field does not move the caret. The rendered form of a markdown file has no "Select all".

#### Tests
`menu_tests.rs` (Kit's test app under a real `Root`, test clipboard only): items per target; a drag in an opened card past its
visible lines without closing it; live output held; the menu at the pointer and inside the window, Esc, arrows and Enter, a
pointer click; Copy message; a field's menu; a rename under the menu; the approval command; the terminal's Paste; the file
view's menu and "Copy contents". `panel/fs.rs`: the copy limit and refusals. `thread/tests.rs`: the pressed fill. Stories
`context-menus` and `tool-selection`. The accessibility walk lets through one shape of Kit's: its menu separators,
which it gives the role of a menu item with no name (only a hairline-high entry inside a popup menu).

#### Results (2026-12-02)
- `cargo test -p hermes-native`: all pass (853 in the library, 2 ignored; run again by `check.ps1` after the icon fix).
- `cargo build --workspace --locked` (with the built webapp copied in for the run and removed after),
  `native-approval-check.ps1`, `native-thread-check.ps1`, `a11y-check.ps1`: ok. `clean-test-temp.ps1`: nothing left.
- `check.ps1` without `-Update`: build and tests pass; 16 snapshot images differ, all meant, **not accepted**:
  `button-{default,outline,ghost,ghost-muted,destructive}` x light and dark (the pressed cell), `panel-files` x 2 (the
  "Copy contents" button, the link icon on "Copy the path"), and new `context-menus` x 2 and `tool-selection` x 2.
- Found by looking at those images: Lucide icons outside Kit's bundle draw as blanks, and four of the new ones were not
  compiled in (`Link`, `TextCursor`, `Scissors`, `ClipboardPaste`). Added to `design/icons.rs` and to its load test.

#### Not verified
- Nothing was tried in a real window with a real mouse: the native menu's absence, drag feel, autoscroll speed, the pressed
  colour by eye in the app, IME and touch, a screen reader on the menu.
- Selection geometry is tested with the test platform's fixed-width text; with real fonts only the snapshot shows it.

#### User checklist
1. Open a command card; drag across some output lines: they highlight, the card stays open. Ctrl+C, paste elsewhere.
2. Drag from the first line to below the output box and hold: it scrolls; release and paste: all passed lines are there.
3. While a long command runs, select a line in its preview: the preview stands still and says new output is waiting; click
   elsewhere: it catches up.
4. Right-click the selection: a small menu with "Copy". Esc closes it.
5. Right-click one of your messages, then a reply: "Copy message" gives the markdown; with text selected there is "Copy" too.
6. Open a file in the Files tab, right-click: Copy, Select all, Copy path, Open in editor, in the app's colours (no Windows
   menu, no "Go to Definition").
7. Press "Copy contents" in the file's header: a notice, and the clipboard holds the whole file. Try a picture (no button).
8. Right-click in the composer, a search field and a thread rename: Cut, Copy, Paste, Select all; the rename stays open.
9. Right-click in the terminal: Copy, Paste.
10. Hold the mouse down on the copy button under a reply: its fill changes while held (and on a blue primary button in
    the dark themes it darkens, so the white label stays readable).
11. At an approval request, select part of the command and copy it; the approval keys still work.
12. (review) Open a right-click menu, then turn the mouse wheel: the menu closes. Open it again and press the key that
    opens the palette: the menu closes.
13. (review) Select output in a running command's preview and wait until the command ends: the selection goes with the
    preview; Ctrl+C then copies nothing stale. Select in a card, switch to another thread and back: no selection is
    left.
14. (review) Known limit: select a few words in a short reply, then scroll until that reply has left the screen: the
    selection is gone (GPUI Kit drops a message selection whose text is no longer drawn). A small scroll that keeps the
    reply on screen keeps it. A selection cannot run from a message into a tool card or across two cards; copy each.
15. (review) "Copy contents", then open another file at once: the notice names the file that was copied.

### Visual check (Haiku 5.5)

Checked the 16 images in `target/claude/snapshots` (diffs and actuals against the approved baselines). Result: 16 expected, 0 unexpected.

- button-default-t3-light: expected — pressed cell (third of five: normal, hover, pressed, focus, disabled) is darker blue than hover; white text readable; other cells unchanged.
- button-default-t3-dark: expected — pressed cell lighter blue than hover; white text readable.
- button-outline-t3-light: expected — pressed cell grey fill clearly darker than hover; dark text readable.
- button-outline-t3-dark: expected — pressed grey fill lighter than hover; text readable.
- button-ghost-t3-light: expected — pressed grey fill distinct from hover; text readable.
- button-ghost-t3-dark: expected — pressed fill lighter than hover; text readable.
- button-ghost-muted-t3-light: expected — pressed grey fill darker than hover; muted text readable.
- button-ghost-muted-t3-dark: expected — pressed fill lighter than hover; muted grey text readable.
- button-destructive-t3-light: expected — pressed cell darker red than hover; white text readable.
- button-destructive-t3-dark: expected — pressed cell lighter red than hover; text readable.
- panel-files-t3-light: expected — diff confined to the header icons: "Copy contents" beside the path on text files, link icon on "Copy the path" on every file view; all icons drawn, none blank.
- panel-files-t3-dark: expected — same header-icon change; icons visible.
- context-menus-t3-light: expected — five menus (Copy; Copy and Copy message; Copy, Select all, Copy path, Open in editor; Cut, Copy, Paste, Select all; Copy, Paste) fully inside their cells, not clipped or overlapping; icons drawn; disabled items greyed; text readable.
- context-menus-t3-dark: expected — same five menus on dark; light text readable; icons drawn.
- tool-selection-t3-light: expected — highlight sits on the text of "test -p halo", "test parse", "test write" with edges matching the text; text readable.
- tool-selection-t3-dark: expected — navy highlight aligned to the text; light grey text readable.

No change was made to code, snapshots or baselines; nothing was rebuilt or rerun; nothing committed.

### Review (Opus 5.5)
Read the whole CP8.6 diff and the four new files; read GPUI Kit's selection, `PopupMenu` and input sources (0.10.0) and
GPUI's `list` to settle what is ours to fix. `main` had nothing the branch lacked. No `hermes_core`, `hermes-desktop` or
other crate is touched (only `crates/native` and docs), so their suites were not needed; `PORTING.md` (it maps
`hermes_core` and Hermes ports) and `scripts/perf/README.md` (no new live check) are not stale.

**Fixed**
1. **Stale selection copied.** A tool selection lived on after its text left: a running command's preview that ended, a
   card closed with a key, a retry that removed the card, an answered approval, a thread switched by key. Ctrl+C and the
   menu then copied text nobody saw. `select::begin_frame` now drops a selection whose block the frame before did not
   build (cards within the timeline's 2048 px overdraw are built, so scrolling a little keeps it); the workspace also clears
   it and closes the menu on a thread switch. Test `a_selection_whose_text_is_gone_from_the_screen_is_dropped`.
2. **Part places shifted under a held selection.** A block numbered its parts in the order of each frame; a delegated task
   that gained a tool line while a selection held the card moved every later part, so the highlight and the copied text
   (from the held snapshot) disagreed. A held block now keeps the held places and puts new pieces after them; a drag or a
   Shift+click into such a new piece is ignored. Test `a_held_block_keeps_the_places_of_its_parts`.
3. **The menu did not close on the wheel or when the focus left** (Kit's `PopupMenu` closes on Esc and an outside press
   only): a wheel turned anywhere, and the focus leaving the menu (a key that opens the palette or switches the thread)
   now close it, with the same focus return and rename-commit rule as a dismissal (`MenuLayer::close_menu`, `menu::close`).
   Test `the_menu_closes_on_the_wheel_and_when_the_focus_goes_elsewhere`.
4. **Pressed fill hurt the label.** Laying the text colour over the hover fill lowers the label's contrast by design;
   measured over all six themes it fell below AA for the filled primary button in Kit's and t3code's dark themes (5.5 to
   4.5) and under 3 for the red outlined button in Zed's themes. `pressed_fill(hover, label, palette)` keeps the usual ink
   where the label stays at least as readable as on hover or at 4.5, and otherwise lays black or white, whichever reads
   better. Test `a_pressed_button_stays_readable_in_every_theme` (every theme and variant).
5. "Copy contents" names the file in its notice (the read can finish after another file was opened; the clipboard then
   holds what the user asked for, and the notice says which).
6. Clippy on the new code (two redundant clones, a `last()`); the GAPS row had CP8.6's text after the size column (and
   CP8.5 still "not yet reviewed").

**Checked, no change**
- Selection maths: UTF-8 (positions floored to character boundaries everywhere they slice), reversed drags (`min`/`max`),
  wrapped text (copied from the source, so no newline is added or lost), cut lines (the ellipsis stands for the rest of
  the line: what is copied is the real line), highlights that would not fit a held row are dropped, not sliced. Per-frame
  work is the painted rows only (the output list is virtual); a held part compares by `Arc` pointer first.
- Live output: a held selection shows and copies the lines it was made in; the 4 KB tail moving on cannot change them;
  the list stops following while a selection is in it.
- Ctrl+C: a field's own copy wins (focused first); a selection in a card moves the focus to the thread (or the approval
  panel's), so the composer does not keep Ctrl+C; the terminal keeps its own `CopyOrInterrupt`, and a press in it drops
  our selection. A drag stops at the row (no card toggles), a plain click on the head still toggles (tests).
- Fields: every `InputState`/`TextareaState`/`EditorState` the app makes has `.context_menu(false)` and a `FieldMenu`
  (only the frozen spike's does not). A masked field (an API key) offers no Cut or Copy (Kit's `is_copyable` is false when
  masked), nothing is logged. IME is untouched (the menu opens on the right button's release, no key handling).
- Terminal: before CP8.6 a right press did nothing; now it opens Copy and Paste unless the program takes the mouse
  (Shift+right-click then), as in Zed. Paste goes through the same `paste` as Ctrl+V (bracketed paste unchanged).
- Copy contents: off the UI thread (`background_spawn`), the size checked from the metadata and the read capped with
  `take(max + 1)` (a huge file is not read), the viewer's `locate` rules (outside, credentials, links out), binary and
  pictures refused, a missing file says so. Tests write the test platform's clipboard only; no script touches it.
- Copy message: the row's own text (the user's prompt as sent and shown, the reply's markdown), never reasoning, tool
  content or attachments.
- The a11y exemption: role `MenuItem`, no name, inside `popup-menu`, at most 4 px high: Kit's separator only. Our entries
  carry their labels.
- No Zed code; t3code cited (`menu.tsx`, `FilePreviewPanel.tsx`); views reach the core through the app model
  (`Backend::project_copy`).

**Left (written in the user checklist)**
- A message selection still ends once the row holding one of its ends leaves the screen: GPUI Kit sweeps a selection
  participant that was not painted, and GPUI's list paints only rows on screen (it lays out the overdraw without painting
  it; it keeps a focused row, not a selected one). Kit has no public way to keep it; fixing it means drawing such rows off
  screen or a change in Kit, beyond this checkpoint. Test `a_message_selection_survives_a_scroll_that_keeps_its_row_on_screen`
  pins the part that works (a small scroll).
- Finding 19's "any highlighted text": a selection cannot span two blocks (messages and cards, two cards) or include a card
  head or question panel text; each piece can be copied on its own. A cross-block selection would need one selection model
  for Kit's text and ours.

**Snapshots accepted**: the 16 the visual check called expected. Changed by this review and looked at myself (crops): the
pressed cell of `button-default-t3-dark` and `button-destructive-t3-dark` now darkens instead of lightening (the white
label reads better); the ghost and outline cells are as the visual check saw them. `tool-selection-*` still shows its
selection under the new frame rule. `-Update` also rewrote `thread-t3-dark` and `thread-navigator-t3-dark` within the
tolerance; those were put back.

**Results (2026-12-02, `CARGO_TARGET_DIR=target/claude`)**: `cargo test -p hermes-native` 858 passed, 2 ignored;
`cargo build --workspace --locked` ok (Hermes's built webapp copied in for the run and removed after);
`check.ps1` without `-Update` all ok; `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1` ok;
clippy on the changed files clean (older lints elsewhere left); `clean-test-temp.ps1`: nothing left.

### CP8.7 — Composer and attachments

Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: subagent (implementer)
Built 2026-12-02 to 12-08; reviewed 2026-12-08 (below). Findings 6, 7, 39, 15, 38. t3code (read only): `BranchToolbar.tsx`,
`ChatView.tsx` (the drop zone), reference `composer-footer_branch-dark.jpg`.

#### Causes
- **6, see-through panes.** The theme's popover colour was opaque; the composer card's *border* was painted over the
  menus. GPUI paints an element's border after its children, so every menu opening from the card's footer had the card's
  outline across it. Two more cases: in a narrow window the settings' opened navigation was painted *under* the page, and a
  user's theme with translucent surfaces gave translucent panes.
- **7, the description stuck on the wrong mode.** Moving right quickly, the new segment's "hovered" fires before the old
  one's "left" (GPUI calls listeners in reverse registration order), and the old one's "left" put the description back to
  the current mode. The keyboard did not move it at all. The model and effort lists show no hover description: no such
  fault there.
- **39.** There was no branch line.
- **15, "no vision support".** Only the Tauri gateway asked the endpoint about the model before a turn
  (`Core::model_facts`). The native app never did, so every model counted as blind (and its context window as unknown).
  LM Studio's and llama.cpp's own APIs, which say it, were not asked by anyone.
- **38.** Drop was handled by the composer card only; the 16 MiB limit was the page's upload limit; a file was read whole
  to be copied; a sent message showed no files (and, read back from the store, showed the injected
  "--- Attached Context ---" and "[Attached image: ...]" text).

#### 1 GB and a model request
A file that is not a picture reaches the model only as an `@file:` path reference: text is inlined only if it fits the
context budget, a binary never (`tools/src/references.rs`). So the size does not enter the request and 1 GiB is
reasonable. A picture goes inside the request as base64, so pictures stay at 16 MiB, and the refusal says why.

#### What changed
- [6] The composer's outline is a separate layer under its menus; theme import composites `background`, `sidebar`, `card`,
  `surface_raised` and `popover` to opaque (washes such as hover and selection keep their alpha); the settings'
  narrow navigation is drawn over the page.
- [7] Leaving a segment clears the description only if it is still that segment's; arrows move through the modes and the
  description follows the focused one.
- [39] The branch (or "detached at 1a2b3c4") at the right under the card, nothing outside a repository or in a thread with
  no folder. Read off the UI thread (`git::checkout`); re-read when `HEAD` changes (a `notify` watch on the git folder, no
  polling), when a turn ends and when the window is activated. Display only.
- [15] The core asks before each turn (`ensure_model_facts`: Ollama `/api/show`, LM Studio `/api/v0/models`, llama.cpp
  `/props`, OpenRouter's listing; at most about 9 s, once, and not again for 60 s when an endpoint says nothing). Settings
  ▸ Models ▸ Image input: Auto / Yes / No per model, kept in `model-overrides.json` (the Tauri app reads the same file
  through the core). Order: General ▸ Images (when not Auto), then this answer, then the endpoint's.
- [38] Files can be dropped anywhere on the thread or the new-thread screen (`thread/composer/drop.rs`), with a layer
  saying so; several at once; a folder is refused with a sentence and the rest attached; during a turn or an open approval
  they wait for the next message. Files up to 1 GiB (`attach::Limits`, injectable), copied a piece at a time into
  `.hermes/attachments` with a progress line and "Stop copying"; Send is disabled meanwhile. A sent message shows a chip
  per file (name, size; "removed" when the copy is gone), also after reload; Retry keeps them. `read_file` goes through a
  file over 32 MiB line by line, and checkpoints leave large attachments out before git reads them.

#### Behaviour changes to know
- The native app now knows the model's real context window (as the Tauri app did), so the context meter and compaction
  use it.
- The first turn on an endpoint that does not answer the question can wait a few seconds.

#### Limits left
- `.hermes/attachments` inside a repository is not ignored by git (unchanged): "commit all" would include the copies.
  **Decided by the user (2026-12-08): leave it**; the app does not make git ignore the folder.
- Closing the app during a copy leaves a hidden `.attach-*.partial` file; the next attachment to that folder removes it
  once it is an hour old.
- Fallback providers' models are not asked about before a turn.
- A queued message is shown in the queue strip with its `@file:` lines.
- The terminal drawer, the right panel and the sidebar are not drop targets.

#### Tests
Composer: the description under a fast pointer and with the keyboard; the branch line (repository, detached, none, change,
long name) and its watch on a real repository; copy progress and Stop; the sent row's chips. App: drops at several places,
a folder among files, during a turn with an approval, the new-thread screen, a drag taken out again. Real core: chips
after reload, Retry sends the files again, a refused or stopped copy leaves nothing, a scratch thread has no branch.
Core: the streamed copy and its limit, `sent_prompt`, overrides, vision decisions for the four endpoint kinds and an
end-to-end first turn with a picture (mock servers). Tools: large `read_file`, checkpoints. No file near 1 GiB is written.

#### Results (2026-12-08, `CARGO_TARGET_DIR=target/claude`)
- `cargo test`: `hermes-native` 874 passed, 2 ignored; `hermes_core` 199; `hermes-desktop` 199; `hermes_runtime` lib 265
  and `--test turns` 259 (7 ignored); `hermes_tools` 377 (2 ignored); `hermes_llm` 483 (7 ignored). No failures.
- `cargo build --workspace --locked` ok. No built Hermes webapp was on the machine (the main checkout has no `target`), so
  the desktop build, its tests and the live check ran with a one-line placeholder `dist-webapp`, removed after. The page
  itself was therefore not exercised.
- `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1`, `attach-check.mjs` (Tauri backend) ok.
- `clean-test-temp.ps1 -Delete`: 17 folders removed, none left.
- `check.ps1` without `-Update` fails on snapshots only, on these 10, none accepted:
  - `composer-menus-t3-{light,dark}`: the composer's outline no longer crosses the menus (6).
  - `settings-t3-{light,dark}`: the "Image input" group on the Models page (15).
  - `composer-branch-t3-{light,dark}`, new: branch, detached, long name (39).
  - `composer-drop-t3-{light,dark}`, new: copy progress, drop layer idle and during a turn (38).
  - `thread-files-t3-{light,dark}`, new: file chips, files only, narrow (38).

#### Not verified
- A real drag from Explorer (only GPUI's own drop events in tests).
- No real model or real Ollama / LM Studio / llama.cpp / OpenRouter server: mock servers shaped after their APIs.
- Copying a real 1 GiB file: speed, and the progress line over a long copy.

#### User checklist
1. Open the model picker and the permissions menu: no line from the composer runs across them.
2. In the permissions menu sweep the pointer quickly to "Yolo": the description is Yolo's. Then use the arrow keys.
3. Open a thread of a repository: the branch is under the composer at the right. In the terminal run
   `git switch -c try-cp87`: the line follows. `git switch --detach`: "detached at ...". A thread with no project: no line.
4. Pick your vision model, attach a screenshot and ask what it shows: it describes it. If it does not: Settings ▸ Models ▸
   Image input, set the model to "Yes", send again.
5. Drag a file from Explorer over the middle of a conversation: "Drop to attach" appears; drop: it is in the composer.
   Try over the new-thread screen, with several files and a folder among them, and while a turn runs.
6. Attach a large file (a few hundred MB) and send: a progress line with "Stop copying". Send again and let it finish.
   Send it once more and, while it copies, open another thread and come back: the progress line is still there, Send
   stays off until the copy is done, and "Stop copying" still stops it.
7. Send a message with a PDF and a picture: a chip with name and size, and a thumbnail. Restart the app: both are there.
   Press Retry on that message: the answer again uses the file.

### Visual check (Haiku 5.5)

- composer-menus-t3-light: expected — the model menu and the permissions popover are opaque; the composer's outline that crossed them in the approved baseline (red lines at about y 483 and y 207 in the diff) is gone.
- composer-menus-t3-dark: expected — same as light; the card outline no longer shows through the model menu or the permissions popover.
- settings-t3-light: expected — only the Models page differs (the "Image input" group, about x 875-1045, under "Default model"); other pages, including the narrow ones, match the baseline at this downscaled size (detail not checkable at that scale).
- settings-t3-dark: expected — same differences as light, Models page only.
- composer-branch-t3-light: expected — "master" sits right-aligned under the card; "detached at 49e4600" and the truncated long branch name ("feature/a-very-long-branch-name-that-cannot-fit...") are readable, with the branch icon aligned.
- composer-branch-t3-dark: expected — same as light, readable against the dark card.
- composer-drop-t3-light: expected — left: "Copying 2 files: 42% of 700 MB" with a progress bar and "Stop copying", chips for capture-2026-12-02.pcap (700 MB) and notes.pdf (239 KB) not clipped; middle: "Drop to attach" card centred over the thread with readable helper text; right: the during-a-turn variant, readable.
- composer-drop-t3-dark: expected — same layout in dark; the drop card text and border are readable.
- thread-files-t3-light: expected — user message chips report.pdf (239 KB), a-very-long-name-of-a-capture... (1 GB, truncated with ellipsis, no overflow), old-log.txt "removed"; the thumbnail and text sit correctly in the bubble; no blank icons.
- thread-files-t3-dark: expected — same chips and layout in dark; contrast of the size and "removed" text is readable.

Expected: 10 | unexpected: 0 (viewed 15 images: the diffs and actuals of composer-menus and settings, light and dark, plus the light composer-menus baseline, and the six actuals of the new snapshots; no images missing).

### Review (Opus 5.5)
Merged `main` ("Version 0.4.6") into the branch first (a fast-forward under the stashed work; `Cargo.lock` keeps 0.4.6 and
`notify`). Read the whole diff and the four new files.

**The undone `cargo fmt`.** The implementer's pre-undo copies of every touched file were in its scratch folder: each,
formatted, equals today's file formatted, except for what was added after (the stories, two tests, the `drop.rs` move).
The two files restored whole (`llm/examples/registry_probe.rs`, `llm/src/observer.rs`) differed only in formatting. No
hunk was lost or half reverted, and no formatting churn is left in the diff.

**Fixed**
1. **Two copies of one name replaced each other.** The final name was picked by looking (`exists`) and then renamed onto;
   `rename` replaces on Windows, so two copies finishing together (two threads of one folder, two dropped files of one
   name) got the same name, one file lost and both prompts naming the other. The name is now claimed with `create_new`
   (`claim_unique`, which also replaces the old unbounded look-up loop) and the copy renamed over its own placeholder;
   the page's data-URL way in uses it too. Test `copies_of_one_name_made_at_once_never_replace_each_other` (8 at once).
2. **A copy outlived its composer unseen.** The composer is made per thread; opening another thread during a copy and
   coming back gave a composer with Send on and no progress line or Stop, so a prompt sent then started before the one
   still copying. The copies now live in the backend by thread (`RunningCopies`, ended by the send itself, off the UI
   thread); a composer made meanwhile shows that copy, can stop it and keeps Send off until it ends. Test
   `a_composer_made_while_its_threads_copy_runs_follows_it`; a step in the user checklist.

**Checked, no change**
- Copy: streamed a megabyte at a time, the limit held while reading (a file that grows), a partial removed on any error,
  stop or full disk; a folder, a junction to a folder or a device is refused (`is_file`); a link to a file copies its
  target; a vanished file is a read error; 0-byte files copy (no progress line). Closing the app mid-copy leaves one hidden
  partial, swept after an hour (in the note's limits). Images keep 16 MiB, files 1 GiB, both checked when added and when
  sent.
- Where copies land: the thread's folder (`record.cwd`); a folderless thread's is its scratch folder in the data folder.
  Deleting a thread or project removes no attachment copy (as before), never anything of the user's.
- `read_file` over 32 MiB: same fields, limits, gutter and offsets as the whole-file read (the test compares them), off
  the async workers, never recorded as fully read; secret redaction runs on the assembled output, so no chunk boundary
  matters. Checkpoints: only `.hermes/attachments` files over the cap are excluded, ignored paths skipped, restore keeps
  them (test). Store schema untouched; `model-overrides.json` is a side file the Tauri app reads through the core.
- Vision: the extra probes (LM Studio, llama.cpp) go only to a local or private-network address and without a key; a
  remote endpoint is asked only what it was asked before (its `/models`, Ollama's probe on a `/v1` base). Facts are
  cached per endpoint address, a silent endpoint is left 60 s; the wait before a first turn is at most 9 s, on the
  thread that starts the turn (the gateway's `blocking`, the native background executor), never an async worker. The
  override file is written via a temporary file and never over a file it cannot parse (test). The decision applies from
  the next turn (prompt caching).
- Drop: the layer exists only while something is dragged and only over the thread or new-thread screen (settings has no
  main area; the palette and menus are above it); internal drags see nothing; folders are refused one by one.
- Branch line: `rev-parse --absolute-git-dir` handles worktrees and submodules (`.git` file); unborn and detached HEADs
  tested; `git` has its timeout and runs off the UI thread; the watcher (one per composer, non-recursive on the git
  folder) and its task end when the composer is dropped on a thread switch; nothing polls.
- Themes: every shipped theme's floating surfaces are opaque (test over all of them); the description follows the
  pointer in either event order and the keyboard.
- **`.hermes/attachments` and git (finding raised by the implementer).** Hermes keeps attachments in its profile folder
  unless `attachments.storage: workspace` is set (`tui_gateway/prompt_attachments.py`); our build has copied them into
  `<cwd>/.hermes/attachments` since CP1.2 (then up to 16 MiB). The user decided to leave the folder unignored. Our own views
  do not choke on a 1 GiB copy: the diff counts and writes untracked files only up to 1 MiB, the header's line count
  stops at its size cap, the Files tab opens at most 20 MiB, `search_files` skips files over 10 MiB, checkpoints exclude
  it. A `git add -A` by the user or the agent would still stage it.

**Snapshots**: accepted the 10 the visual check called expected. I looked at the settings crops myself: the only pixels
that differ are the Models page (the Image input group, readable in both themes); the narrow strip is pixel-identical to
its baseline.

**Results (2026-12-08, `CARGO_TARGET_DIR=target/claude`, TEMP the long path)**: `cargo test` `hermes-native` 875 passed,
2 ignored; `hermes_core` 200; `hermes-desktop` 199; `hermes_runtime` lib 265 and `--test turns` 259 (7 ignored);
`hermes_tools` 377 (2 ignored); `hermes_llm` 483 (7 ignored). `cargo build --workspace --locked` ok, against Hermes's
real frontend built in the worktree (`build-hermes-webapp.ps1`). `check.ps1` without `-Update` all ok;
`native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1` ok; `attach-check.mjs` against our own
`hermes-desktop` serving that real page, all checks passed (instance stopped after, nothing left running);
`clean-test-temp.ps1 -Delete`: 6 folders removed, none left.

### CP8.8 — The diff pane

Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: subagent (implementer)
Built 2026-12-08, reviewed 2026-12-09 (below). Findings 25, 34, 24 (and CP8.2's "vs trunk" scope). Zed (read only) at dae18d9 of
2026-12-08 (PHASES.md now names it); t3code (read only): `diffs/diffHeaderClick.ts`, the toggle group's pressed style,
its "branch" scope.

#### Causes
- **34, slow to open.** Opening read the whole scope's patch and parsed every file; GPUI Kit's diff then prepared syntax
  colours and word emphasis for every file it held, collapsed or not, notifying once per file, so the cost grew with the
  whole diff, not with what was on screen (200 files: 9.4 s of preparation before the list was settled).
- Each untracked file cost one `git diff --no-index` process (up to 100); in the Turn scope that work was done and then
  thrown away. A big untracked file (an attachment copy) was read to be diffed.
- A race: opening a file from a card while the working tree was being read left the Turn scope unread.
- **25.** Kit's own file header: a small arrow was the only toggle, the row was not lit on hover.
- **24.** The scope switcher showed the chosen scope only by a faint colour.

#### What Zed does (dae18d9; ideas only, no code copied)
- The file list comes from git status it already holds; the counts from `git diff --numstat` (`StatusEntry.diff_stat`),
  never from the hunks (`crates/project/src/git_store.rs`, `diff_buffer_list.rs`).
- `crates/git_ui/src/diff_multibuffer.rs` loads buffers lazily, 16 at a time (`buffered(16)`), yielding between them;
  `BufferDiff::update_diff` runs on the background executor.
- Stale work is cancelled by dropping the stored task, plus generation counters.
- Excerpts are keyed by path (`PathKey`), so a refresh keeps the scroll anchor.
- Word diffs only for hunks of at most 5 lines; binary files skipped silently; no size cap; `--no-renames`; deleted files
  folded but still loaded.

#### What changed
- [34] **Two steps.** `hermes_core::git_review::review_stats` lists a scope's files and line counts in three `git` calls
  whatever their number (`rev-parse`, `diff -M --raw --numstat -z`, `ls-files --others`), untracked files counted
  in-process up to 1 MiB (git's binary test, git's line count). The panel shows that list first, every file collapsed;
  opening files reads only their hunks (`review_files_patch`: tracked files in batched `git diff` calls with literal
  pathspecs, untracked ones written in-process, 16 MiB cap). Kit holds a header-only stub for a collapsed file, so it
  prepares nothing for it. Everything runs off the UI thread; a list or a load answered after a newer read is dropped
  (generation counters). The Thread scope keeps its one read (the runtime's patch), cut into per-file sections.
- Refreshes keep what is open: the opened files' hunks are read again in one call; when nothing changed Kit is left
  alone (no reset, no scroll jump); when the list changed the scroll goes back to the topmost header that was on screen.
- Edge files: a file with more than 20,000 changed lines or an untracked file over 1 MiB says why it is not shown
  ("open it in the editor"); past 2,000 lines no syntax colours; binary files say so; renames show `old → new`;
  deletions, non-UTF-8 bytes (shown replaced) and CRLF lines read. A `.hermes/attachments` copy of 1 GiB is listed with
  its size and never read.
- [25] Our own file header in Kit's list (`Diff::header_visible(false)` plus a file annotation): one 32 px row, the whole
  row lit on hover (the sidebar's hover fill: the dark theme's `accent`, white at 4%, was invisible on black), a click
  anywhere toggles, no arrow; a rename shows the new path with a muted "from <old path>"; its open and revert buttons keep their clicks
  (`stop_propagation`, as t3code's `diffHeaderClick.ts`) and stay clear of Kit's 16 px scrollbar strip. It is a button
  with `aria-expanded`, a Tab stop, Enter and Space toggle.
- [24] The switcher is a segmented control: the chosen segment is lifted (background colour, border, foreground text,
  medium weight), the others muted; tab roles with `aria-selected`.
- CP8.2: a fourth scope, **Branch**: everything the branch changed since it left the default branch, committed or not
  (`sinceBranch`, the merge-base). No revert from it.
- Revert: the confirmation opens the file and scrolls it to the top of the list (it was hidden under the confirmation
  bar), and it is for the hunks shown (their blob); a file changed since is refused.
- Our header row is `diff-file-row:N` (Kit names its own row `diff-file:N`; docs/PITFALLS.md).
- The turn footer's counts come from the same list (`diff_list`), and equal the details card's Changes counts.

#### Timings
`crates/native/src/panel/perf_tests.rs` (ignored; how to run it: scripts/perf/README.md): a real `Core`, headless (no
GPU frame), medians of 5, on this machine. "List shown": from the tab asking until the frame that shows the list;
"preparation": the work after the first frame (Kit's syntax and word diffs, on the test's thread).

Debug build, before (60d76e3) and after:

| Case | List shown, before | List shown, after | Preparation before | after |
|---|---|---|---|---|
| A README, +100 lines | 265 ms | 147 ms | 124 ms | 37 ms |
| The same and 31 untracked attachment copies (one 64 MiB) | 2,092 ms | 234 ms | 773 ms | 101 ms |
| 200 files, +20 -5 each | 9,780 ms | 444 ms | 9,354 ms | 90 ms |
| This repository (19 files) | 676 ms | 286 ms | 424 ms | 97 ms |

The backend's read: the whole patch took 149 / 1,325 / 386 / 302 ms; the list takes 108 / 121 / 340 / 182 ms (three
`git` processes; the 200 files' numstat is most of it). Opening one file: 115 to 165 ms (its hunks read and drawn).

Release build (no LTO), after; "as before" gives Kit every file's hunks, which is what it held before CP8.8 (the old code
was not built in release):

| Case | List shown | Preparation | As before: preparation |
|---|---|---|---|
| A README, +100 lines | 116 ms | 5 ms | 6 ms |
| The same and 31 attachment copies | 133 ms | 10 ms | 90 ms |
| 200 files | 361 ms | 11 ms | 1,649 ms |
| This repository | 199 ms | 11 ms | 463 ms |

Opening one file in release: 13 to 62 ms. The README with untracked attachment copies was slow because of one `git` process per
untracked file (gone: they are counted in-process); the README alone is bound by the three `git` processes of the list.

#### Limits left
- After a refresh that changed the list, the scroll returns to the top of the topmost visible file's header, not to the
  line inside it.
- Opening all files of a very large diff still reads them all (in one background call) and Kit prepares them all.
- The Thread scope is still one read of the runtime's whole patch (it is built from the session's edits, not from git).
- More than 1,000 untracked files: the rest are not listed (a note says how many).

#### Tests
`panel/diff_tests.rs` (new): collapsed files' hunks never read (the fixture counts `diff_files` calls), a header click
toggles while its buttons keep their clicks, the header as one lit row (width, no arrow, role, `aria-expanded`, hover
fill, buttons clear of Kit's scrollbar strip), Tab / Enter / Space under Kit's `Root`, the switcher's lit scope (four
scopes, also at the narrowest window), open files kept and Kit untouched across refreshes (the same load, the same
header position) and new hunks shown when a file changes, a load answered after a newer read dropped, a failed load and
its retry, opening from a card during a working-tree read. `panel/tests.rs`: huge and large new files never read, a
6,000-line diff installs only stubs, collapse-all / open-all in one read, revert from the header. `real_tests.rs`:
every kind of file through the real core (renamed, deleted, binary, untracked, non-UTF-8, CRLF, a 1 GiB attachment copy
never read), the counts equal to the details card's, the Branch scope. `hermes_core`: `stats_*` (every kind of change
without a hunk; no commit yet; since the branch left its trunk) and the 16 MiB cap.

#### Results (2026-12-08, `CARGO_TARGET_DIR=target/claude`)
- `cargo test`: `hermes-native` 883 passed, 3 ignored; `hermes_core` 203; `hermes-desktop` 131 + 68; `hermes_tools` 377
  (2 ignored). No failures.
- `cargo build --workspace --locked` ok.
- `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1` ok.
- `clean-test-temp.ps1`: dry run 6 folders (4 MB), `-Delete` removed 6, none left. No process left running.
- `check.ps1` without `-Update` fails on snapshots only, on these 2, not accepted:
  - `panel-diff-t3-{light,dark}`: every file collapsed with our header rows (no arrow), the four-scope switcher with the
    chosen one lifted, and two new states (`hover`: a lit row; `open`: two files open); `tree` and `split` now show
    `src/main.rs` opened; `confirm` shows the file at the top above the bar. The image grows from 5 to 7 cells.

#### Not verified
- A real window: only headless tests and snapshots (no screenshot of the user's app).
- Timings are from a headless harness (no GPU frame), on this machine.

#### User checklist
1. Open a thread in a repository with changes and open the right panel: the Diff tab shows the file list at once, every
   file collapsed.
2. Hover a file's row: the whole row is lit. Click anywhere on it: it opens; click again: it closes. There is no arrow.
3. Press Tab until a file row has the focus ring; Enter opens it, Space closes it.
4. Click the open-in-editor and revert icons on a row: they act, and the file does not toggle.
5. The scope switcher: the chosen scope is lifted. Try Turn, Thread, Working tree and Branch (on a feature branch: the
   branch's commits and uncommitted changes).
6. Open two files, let the agent finish a turn: they stay open and the view does not jump.
7. Attach a large file (a few hundred MB) in a repository: the diff lists `.hermes/attachments/...` with its size and
   says it is too large to show; the tab stays quick.
8. A file with Windows line endings and one with accented Latin-1 text: both open and read sensibly.
9. Revert a file from its row: the file opens, the confirmation appears, Discard reverts it.
10. The thread details card's Changes numbers equal the diff's totals.

### Visual check (Haiku 5.5)

Checked the seven cells of `panel-diff-t3-{light,dark}.actual.png` against the old baselines and the `.diff.png` masks.
The masks are mostly text shift; the `This turn` cell is red end to end because its layout moved, so they say little.

- **Leftover arrow (intended removal, not done):** expanded file headers still show a `⌄` before the name
  (`⌄ Cargo.toml +1 -1`, `⌄ assets/logo.png`, `⌄ src/main.rs`) in both themes. Folder chevrons in the tree cell are
  correct. The `⌄ 7 files` toolbar chevron is a collapse-all control, not a file row. Needs a check against the spec.
- **Hover (row lit):** visible in light (the `Cargo.toml` row in cell 2 has a clear grey fill). In dark it is a faint
  band on black, hard to see; the spec's "visible on hover" is weak there.
- **Scope switcher:** the lifted segment (border, darker fill, medium text) reads clearly in both themes; four scopes
  fit with the Branch scope; no clipping at this width.
- **Header buttons vs scrollbar:** open and revert icons sit clear of the scrollbar in every expanded cell.
- **Muted text:** the light theme's `from docs/intro.md` and the deleted file's greyed open icon are low contrast;
  the dark theme's are readable.
- **Code wrap (pre-existing, same in old baseline):** the `src/main.rs` line `std::env::args().nth(1).unwrap_or_defa`
  breaks mid-identifier onto `ult();` in the tree, split and confirm cells, both themes.
- **Confirm bar:** readable in both themes (orange/brown band, red `Discard changes`, `Cancel` visible).
- **Empty `This turn` cell:** "No edits of the latest turn are known." readable; scope lifted.
- No overlapping or clipped text found in the header rows. No fault found that is new beyond the leftover arrow and the faint dark hover.

### Review (Opus 5.5)

Reviewed 2026-12-09: the whole diff, including `diff_tests.rs` and `perf_tests.rs`.

#### Findings and fixes
- **Stale hunks could land in another scope.** Suppose the user switched scope and then opened a file of the list
  still on screen, before the new list arrived. The read of that file's hunks carried the same generation as the list
  read, so it was kept after the new list replaced the old one. The file then showed the old scope's hunks, marked
  fresh, and was never read again. Also, `ensure_loaded` built its request with the scope being read, not the scope
  shown. Fix: a `load_epoch`, raised each time a list is shown; a load answers only for the `(generation, epoch)` it
  started in, and its request uses the shown scope. Test
  `a_file_opened_while_another_scope_is_read_does_not_land_in_it`. In the fixture this test passes with or without the
  fix, because the race does not happen in a deterministic order there. It documents the behaviour; it does not
  reproduce the bug.
- **A revert could skip its "changed since" guard.** Before CP8.8 the confirmation always knew the file's blob (the
  whole patch was read). Now the blob comes from the file's hunks, which are read when the confirmation opens it. A
  quick "Discard" before they arrived sent `seen = None`, so the revert was not checked against what the user saw. Fix:
  "Discard" / "Revert file" is disabled while that file's hunks are being read, and `confirm_revert` refuses in that
  state. Two tests now wait for the hunks (`a_failed_revert_says_why_and_leaves_the_list` asserts that the question is
  kept while they are read).
- **The Haiku arrow finding was wrong.** Enlarged crops of `panel-diff-t3-{light,dark}.actual.png` (the Cargo.toml,
  assets/logo.png and src/main.rs headers, open and closed) show no arrow: a letter box, the path, counts and two icons.
  The only "⌄" left is the toolbar's collapse-all, which is right.
- **Dark hover and the light "from docs/intro.md":** not changed. The hover uses the sidebar's hover fill, the same as
  every other row in the app. It is faint but visible in the crop. The "from" label is `muted_foreground`, which reads
  in the crop, and it is the token every secondary label uses. The mid-identifier wrap was there before and is left.
- **`git_review` checked and found correct:**
  - Renames: the numstat's empty path is followed by the old and new paths, and both go into one batch.
  - Copies, binary files (`-\t-`), deleted files, type changes (counted as M) and paths with spaces: correct.
  - Non-ASCII paths: correct, through `quotepath=false` and `-z`.
  - Pathspec magic: `:(top,literal)` is used.
  - The command line: batches are cut at 16,000 bytes, which is conservative against 32,767 UTF-16 units.
  - Untracked files over 1 MiB: stat only, never read.
  - An unborn repository: `rev-parse` prints `HEAD` and fails, and the empty tree is used.
  - Detached HEAD: correct.
  - No default branch: the note says so.
  - The Tauri page's protocol and `review_patch` are unchanged (no `crates/desktop` change).
  - Minor and left: Branch costs up to 5 more `merge-base` calls, so it is not three `git` calls. Reading up to 1,000
    untracked files of up to 1 MiB each for their line counts is bounded, and it runs off the UI thread.
- Snapshots: `panel-diff-t3-{light,dark}` accepted after looking at them. `-Update` also rewrote
  `thread-t3-dark` and `thread-navigator-t3-dark`, with 1,620 pixels at most 8 levels apart: rendering noise inside
  the tolerance, so they were restored to their baselines.

#### Results (2026-12-09, `CARGO_TARGET_DIR=target/claude`, TEMP the long path)
- `cargo test`: `hermes-native` 884 passed, 3 ignored; `hermes_core` 203; `hermes-desktop` 131 + 68. No failures.
- `cargo build --workspace --locked` ok.
- `check.ps1`: the first run failed only on `panel-diff-t3-{light,dark}`, which were looked at and accepted; the final
  run without `-Update` was all ok.
- `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1` ok.
- `perf_tests` (debug) agree with the implementer's numbers. List shown: 192 / 269 / 499 / 346 ms. Giving Kit every
  file, as before CP8.8, costs 60 ms / 826 ms / 16.3 s / 5.3 s.
- `clean-test-temp.ps1`: the dry run found 10 folders (6.7 MB); `-Delete` removed all 10. No process was left
  running.

#### Not verified
- A real window (headless tests and snapshots only); the timings were not re-measured (the fixes do not touch the
  read paths they time).
- The stale-load race is fixed by reading the code; no test reproduces it deterministically.

#### User checklist
1. Open a thread in a repository with changes, then the right panel's Diff tab: the file list shows at once, and every
   file is collapsed.
2. Hover over a file's row: the whole row is lit. Click anywhere on it to open it; click again to close it. There is no
   arrow.
3. Tab to a file row: it gets a focus ring. Enter opens the file, Space closes it.
4. Click the row's open-in-editor icon: the editor opens and the file does not toggle.
5. Click the row's revert icon: the file opens at the top and the confirmation appears. "Discard changes" is greyed for
   the moment while the file's changes are read, then becomes active. Discard reverts the file.
6. Switch between This turn, This thread, Working tree and Branch: the chosen scope is lifted. Open a file right after
   switching: it shows that scope's changes, not the previous scope's.
7. Open two files and let the agent finish a turn: they stay open and the view does not jump.
8. Attach a large file (a few hundred MB): the diff lists `.hermes/attachments/...` with its size, says it is too large
   to show, and stays quick.
9. The thread details card's Changes numbers equal the diff's totals.

## CP8.9 — Settings modal, usage button, text size, cleanups
Worktree: C:\Users\alexandros\repos\hermes-rs-n8   Branch: native/p8-trial   Model: Sonnet 5.5 (implementer, 2026-12-09). Uncommitted.

### Changes
- [3] **Modal.** `Workspace::settings_modal` (`workspace.rs`) draws the settings view in a centred panel (`settings-layer` > `settings-box`) over
  the palette's dim; at most 1280 x 960 (80 x 60 rem), 16 px radius, border, shadow (0 25 50 -12, 40%), 40 px from the edges from 1024 px wide,
  24 px (40 at the top, clear of our title bar) from 720 px, and under 720 px it fills the window below the title bar (t3code does that under
  640 px, which our minimum window never is; deviation). Close button `settings-close` (Close icon, "Close (Esc)") at the panel's top right, in
  the view, with the page's background so scrolled rows hide under it. Esc is the view's own key (unchanged order: revert field, question, list,
  search, close). Backdrop: mouse-down on it sets `backdrop_press`, mouse-up closes only if set; the panel stops both, so a selection that begins
  inside and ends on the backdrop does nothing. Focus: `focus_trap` on the box; `settings_return` restores it. The thread stays visible behind (the
  title bar keeps its title). Only the welcome page still takes the main area. On close, dirty text fields are saved (`commit_dirty`: a dropped
  field never sees its blur), the view is kept 3 s so a started write is not cut off, and the section is remembered in `native-ui.json`
  (`settings_section`). No open/close animation (not done; the dev loop and snapshots stay still).
- [2] Sidebar usage button opens Settings at Usage (`SidebarEvent::OpenUsage`).
- [8] **Text size and density.** `design/tokens.rs::scale` (a `thread_local`, so each test is its own): `TextSize` is now read with `.size()` /
  `.line_height()` (about 270 call sites changed mechanically), scaled by the UI or Code step (90, 100, 110, 125, 140 %), line height never under
  size + 2. Kit's own sizes (inputs, markdown, code) follow because `theme::apply` reads the tokens, so `Workspace::set_text` applies the theme again.
  The terminal re-measures when its size changes. Density (Comfortable, Compact) multiplies, through `scale::space`, the sidebar row and folder
  heights, `ListRow`, the thread's row gap and the settings rows' padding. Settings > Appearance > "Text size and spacing" (three choices); kept in
  `native-ui.json` (`text`). Not scaled: fixed control heights (buttons, 20 to 36 px), the other row heights, a few literal sizes (icon letters).
- [26] The "Approvals" group (Manual / Smart / Off) is gone from Sandbox. **The config key `approvals.mode` stays and still decides the mode a
  session starts in** (smart = Auto, off = YOLO, manual = Accept edits), so nobody loses a choice and no mapping is needed; the composer picks per
  thread as before. What is not done: a new default for threads cannot be changed from the UI any more (only per thread), and the composer's
  pick is not written back as the default. Say if you want that.
- [27] `design/when.rs`: "just now", "5 minutes ago", "2 hours ago", "yesterday 14:05", "Nov 20, 09:30", "Nov 20, 2025"; the exact time
  (`2026-11-20 09:30:15`) is the note's tooltip (`RowSpec::note_tip`). The note reads "Last run <when>. <result>".

### Tests
`design::when` (3), settings tests: modal geometry at three sizes and 1280 x 960, Esc / button / backdrop / drag-ending-on-backdrop, focus trap and
restore, last section, usage button, toast link, no approvals row, last run, text and density apply and are kept, every page fits at the smallest
and largest step in both densities (four windows); workspace tests: frame at the extremes, `native-ui.json` round trip. Changed older tests: back
button -> close, "the thread is hidden", the welcome test's "Settings" title, `settings-slot` paths in `scale_tests`, the maintenance note,
the choice-writes-key test (now `terminal.sandbox`).

### Snapshots
New stories `settings-modal` (appearance, small-text, large-text) and `settings-modal-narrow`, both themes: no baselines accepted. Existing ones that
may change are listed in the final report.

### Not verified
A real window; the corners of the rounded panel (GPUI clips to a rectangle, so a child with its own background could poke past the 16 px
radius: none was seen in the snapshots); the pointer feel of the backdrop; the user's checklist below.

### User checklist
1. Press Ctrl+, : a large panel opens over a dimmed window; Esc, the X at the top right (tooltip "Close (Esc)") and a click outside close it.
2. Select text in a field and drag the pointer out onto the dim: it stays open.
3. Tab around: the focus never leaves the panel; after closing it is where it was. It reopens on the page you left.
4. Click the chart icon at the bottom left of the sidebar: the Usage page opens.
5. Settings > Appearance > Text size and spacing: pick 125% / 140% and Compact; the whole app changes at once; restart: kept.
6. Settings > Sandbox: no Manual / Smart / Off row. Maintenance > Run now: "Last run 2 hours ago", hover for the exact time.

### Visual check (Sonnet 5.5)
`check.ps1` (no -Update) failed only on the expected snapshots: settings, hermes-memory, hermes-skills, hermes-learned, hermes-staging and usage (both themes, diffs only in the header: back arrow and title replaced by title plus a close X at the top right; Sandbox without Approvals) and the new settings-modal and settings-modal-narrow (both themes, no baselines). Images read: modal (all three frames, both themes), narrow (both themes), settings Sandbox (light) and Maintenance (dark), memory (light), usage (dark); learned, skills and staging only via the diff list (same header change). Nothing was committed or accepted.
- **Modal, wide (appearance, small text, large text):** centred, rounded, bordered, close X at the top right, and in light a visible dim and soft shadow. Text, rows and the new "Text size and spacing" group (Interface, Code, Density) are aligned and readable; no clipping apart from rows cut by scrolling at the panel bottom (expected). No defects.
- **Modal, narrow:** fills the window below the title bar, icon-only nav, no border, shadow or dim (as designed, under 720 px). Fine in both themes.
- **Not defects / minor:** (a) dark theme: the dim is barely visible on a black window; the border carries the edge. (b) The bottom-right corner is squarer than the others (known). (c) At 140 % text the close X sits slightly above the title's centre line (about 16 px in the frame) next to the larger "Appearance" title; cosmetic.
- **Sandbox:** the removed Approvals group leaves no gap; "Always allowed commands" is the first group. **Maintenance:** "Last run Nov 20, 2026." reads fine.
- **Pre-existing, unchanged:** Budget page still has an "Approvals" row (side jobs, a different setting); layouts of Memory, Usage and the dialogs are unchanged apart from the header.
- Real defects found: none.

### Review (Opus 5.5)

Reviewed 2026-12-09: the whole diff (53 files), against t3code's `AppRouteModal.tsx`.

#### Findings and fixes
- **A custom editor command typed just before closing was lost.** Closing saves the dirty fields (`commit_dirty`), but the
  custom editor command is checked off the UI thread and reported later by `SettingsEvent::Editor`. `close_settings`
  dropped the subscription at once, so that report never reached the workspace or `native-ui.json`. The same was true
  for a failure toast from a write that finishes after the close. Fix: the subscription is kept with the closing view for
  the same 3 s. From a view that is no longer the open one, only `Editor` and `Notice` are acted on, so a late `Close`
  cannot close a newly opened modal. Test `a_custom_editor_typed_before_closing_is_kept` fails without the fix.
- **Keys reached the window behind the modal.** With the focus in the modal, the workspace's own actions still ran:
  Ctrl+B, Ctrl+Alt+B, Ctrl+J and the other terminal keys, Ctrl+P/E (the file finder opened over the settings),
  Alt+1/Alt+0, Ctrl+O. Fix: the modal box handles these actions itself and does nothing with them. Still allowed: the
  palette, Ctrl+N, Ctrl+, and the theme cycle (an explicit command). F6 also stays, because it is how the focus leaves
  a memory or skill editor that keeps Tab; inside the modal it moves within the focus trap. Test
  `keys_for_the_window_behind_do_nothing_while_the_modal_is_open`.
- **Tool output was clipped at large text sizes.** The text-size change scaled the text but not the rows that hold it.
  A command's output lines are 18 px uniform rows (`thread/cards.rs` `LINE_H`). At 140 % they hold 17 px text with a
  22 px line, and at 125 % they still cut descenders. Fix: `line_h()` = the XS line height + 2, which is 18 px at
  100 %. No other fixed row was too short at 140 %: the files tree (26 px for 22), `ListRow` (28 for 28), the terminal
  tabs (24 for 22).
- **The text size was not per frame.** The size was put in force only when a workspace was created or changed. In
  the gallery, the three modal states drawn side by side in one window would all use the size of the last state
  created. The snapshots render each state in its own window, so they were not affected. Fix: `Workspace::render` puts
  its own size in force first. This is one thread-local write per frame.
- **The close X sat above the title**: 12 px at 100 % and 17 px at 140 %. t3code puts the button in the page's header
  row. Ours stays an absolute button at the top right, so it does not scroll away, and is now placed so that its centre
  is level with the title's line at every size. Test `the_close_button_is_level_with_the_title_at_every_text_size`.
- **`design/when.rs`:** a time well ahead of the clock (another machine's clock, or a wrong one) read "just now". It now
  reads as a date ("Dec 10, 2026 09:30"). Within a minute it is still "just now". Each moment is read in its own UTC
  offset, so a summer-time change between the run and now does not move "today" or "yesterday" by an hour (test
  `each_moment_reads_in_its_own_offset`). Checked and correct: midnight ("yesterday" is a calendar day, not 24 h),
  long ago (the year instead of the clock), and the tooltip's exact local time. Locale: English month names and a
  24-hour clock, like the rest of the app.
- Minor: `topbar_title`'s leftover `let _ = view` is gone; the indentation of one test is fixed; `PITFALLS.md` has a
  new entry, *Text sizes are read at render*, and its `.line_height(..)` example is updated.

#### Checked and left as built
- **Backdrop.** A press that starts in the box clears the backdrop flag and stops there. A release closes the modal
  only if the press started on the backdrop. So a selection that is dragged out onto the dim does not close it, and a
  press on the dim that is released inside the box does not either. The layer occludes, so nothing behind it gets
  hover, clicks or the wheel. The backdrop also covers the title bar (as the palette's does): a click on the dimmed
  title bar or its window buttons closes the modal first. t3code leaves the native caption buttons usable; ours are
  drawn by us. Left as built; say if the window buttons should work while the modal is open.
- **The 3 s keep-alive cannot lose or misplace a write.** `write` and the editor check are detached tasks: the core's
  `apply` runs to the end even if the view is dropped. The 3 s only keep the view alive so the row state and the
  reload can land. Closing with Esc or the backdrop goes through `request_close`, which still asks before it drops an
  unsaved endpoint form or skill/memory editor. Selecting another thread (Ctrl+N) closes the modal without that
  question; this was the same before CP8.9. If the modal is opened again within 3 s, it reads the page again; a write
  that is still running then shows on the next read.
- **Openers.** The sidebar's settings button, the palette, Ctrl+, and Ctrl+Alt+S, `/settings`, the usage button
  (Usage), a toast's "open review results" (Review results; toasts are drawn above the modal), and the welcome page,
  which gives way to the modal. The welcome page still takes the main area, is not remembered, and is not closed by Esc.
- **Remembered section.** An unknown slug opens General. `TextPrefs` that do not parse fall back to the defaults, and
  values that parse are put on the nearest step (0 becomes 90 %, 1000 becomes 140 %). Tested.
- **The mechanical `TextSize` change.** At the default step, `size()` and `line_height()` return exactly the old
  constants (whole-pixel sizes; every line is already at least size + 2). The snapshots outside settings did not move
  (results below). Kit's theme sizes are read from the tokens when the theme is applied again, and the terminal
  measures its cell again when the code size changes. The scale is a `thread_local` set on the UI thread; each test
  runs on its own thread; `open_story` resets it.
- **Approvals.** `approvals.mode` is read as before (`hermes_core::settings`, `SessionTools::mode`) and is not written
  by the native app any more. The Tauri page still writes it. Nobody loses a choice, so no mapping is needed. The
  Budget page's "Approvals" side-job row is a different setting (the reviewer model).
- **The squarer bottom-right corner:** see *Snapshots*.
- **Accessibility:** the box is a `Dialog` named "Settings", the close button is named "Close (Esc)", and the trap
  holds Tab and Shift+Tab (tested). `a11y-check.ps1`: results below.

#### Snapshots
- Accepted after looking at them: `settings-modal-t3-{light,dark}` (all three states) and
  `settings-modal-narrow-t3-{light,dark}`, which are new. In the changed `settings`, `hermes-{memory,skills,staging,learned}`
  and `usage` (both themes), the back arrow has given way to the close X at the panel's top right, level with the title.
  Sandbox has no Approvals group and no gap, Maintenance reads "Last run Nov 20, 2026." (the story's clock is
  2027-01-15), and Budget's approval side job is described in the composer's terms.
- `-Update` also rewrote `thread-t3-dark` and `thread-navigator-t3-dark` (the same rendering noise CP8.8 saw), so both
  were restored to their baselines. No other story moved, so the `TextSize` change draws the same pixels at 100 %.
- The "squarer" bottom-right corner: in enlarged crops of both bottom corners in both themes, the corners are equally
  rounded. What draws the eye is the page's scrollbar edge, which ends near that corner. No change.

#### Results (2026-12-09, `CARGO_TARGET_DIR=target/claude`)
- `check.ps1`: the final run without `-Update` was all ok. `hermes-native` had 902 passed and 3 ignored.
  `cargo test -p hermes_core`: 203 passed. `cargo test -p hermes-desktop`: 131 + 68 passed.
- `cargo build --workspace --locked`: ok.
- `native-thread-check.ps1`, `native-approval-check.ps1` and `a11y-check.ps1`: ok.
- `clean-test-temp.ps1`: the dry run found 6 folders (4 MB), and `-Delete` removed all 6. No process was left
  running.

#### Not verified
- A real window: the pointer feel of the backdrop, the X's tooltip, and Kit's dropdowns that open near the panel's edge
  (they should not count as backdrop presses, because they occlude).
- The live text-size change on the terminal: the cell is measured again in code, but not in a headless test.
- With the modal open, the window buttons and the title bar's drag are covered by the backdrop (decision 7 below).

#### CP8.9 checklist
1. Press Ctrl+, : a large panel opens over a dimmed window, with the thread still visible behind it. Esc closes it.
   Open it again: the X at the top right (tooltip "Close (Esc)") is level with the page title and closes it. Open it
   again and click the dim: it closes.
2. In a settings field, select text and drag the pointer out onto the dim, then let go: the panel stays open. Press on
   the dim, move into the panel and let go: it stays open too.
3. Tab and Shift+Tab many times: the focus never leaves the panel. Close it: the focus is back where it was. Open it:
   it is on the page you left.
4. With the panel open press Ctrl+B, Ctrl+J, Ctrl+P, Alt+1 and Ctrl+O: nothing happens behind it. Ctrl+K still opens
   the palette.
5. Settings ▸ General ▸ editor: Custom. Type a valid command (for example the full path of `notepad.exe` and `{file}`)
   and click the X at once, without pressing Enter. Restart the app: the custom editor is kept.
6. Click the chart icon at the bottom left of the sidebar: the panel opens on Usage.
7. Settings ▸ Appearance ▸ Text size and spacing: pick 140 % for both sizes. The whole app grows at once: sidebar,
   thread, composer, terminal, the settings themselves. Run a command in a thread: its output lines are not cut. Pick
   Compact: the rows draw closer. Restart: kept. Go back to 100 % and Comfortable.
8. Settings ▸ Sandbox: there is no Manual / Smart / Off row. A new thread still starts in the mode it did before (your
   old choice decides it).
9. Settings ▸ Maintenance ▸ Run now, then look at the note: "Last run just now" (later "5 minutes ago", tomorrow
   "yesterday 14:05"). Hover it: the exact date and time.
10. Make the window narrower than about 720 px: the settings fill the window below the title bar.

#### The batch's checklist, CP8.2 to CP8.9 (for the trial)
Build from this branch as in *User checklist (the Phase 8 trial)*, steps 1 to 4, after backing up the data folder.
Items that change data (Push, Retry, delete, revert) go on a throwaway thread or repository only.

**CP8.2: top-right card, numbers, keys, frame** (some of it was redone in CP8.2.5)
1. Run a turn with several tool calls. The card's Context number is the last prompt's size and grows request by request.
   The footer under the turn says "N in, M out over K requests", and its tooltip explains it.
2. The sidebar's bottom left has only Settings and Usage. The theme is in Settings ▸ Appearance.
3. Hover each border (sidebar, thread, right panel, drawer): there is no highlight, but the cursor changes, dragging
   works, and a double click resets the size.
4. Keys: Ctrl+` and Alt+F12 toggle the terminal (also while you type in it). Alt+1 shows the files tab, and again hides
   the panel. Alt+0 shows the diff. Ctrl+Shift+A shows the actions. Ctrl+Shift+N and Ctrl+E open the file finder.
   Ctrl+Alt+S opens settings. Settings ▸ Keybindings lists them.
5. At 150 % and 200 % display scaling, light and dark: nothing in the card is cut or overlapping.

**CP8.2.5: the details card**
6. Maximise the window on a thread in a repository: the card's first row reads "Open in Zed" (or your editor) with its
   logo. Hover the label, then the chevron: each part is lit inside one rounded rectangle. The branch, Push and Changes
   rows light as one rectangle each.
7. The chevron's tooltip is "Choose editor". Its menu lists the editors, with Ctrl+O beside the default one, and File
   Explorer. Ctrl+O anywhere opens the folder in the named editor.
8. Hover Changes: a tooltip "Uncommitted" over a table of Code, Tests, Generated and Total.
9. Widen the right panel until the text column would touch the card: the card goes by itself and comes back when there
   is room. The title bar toggle hides it by hand, and it stays hidden.
10. Push, on a throwaway repository with a local remote only (`git init --bare C:\tmp\remote.git`, clone, commit,
    `git push -u origin HEAD`). The first click says "Click again to push". The second click pushes. The row is greyed,
    with a reason, when there is nothing to push, no upstream or no branch.

**CP8.4: timeline**
11. On a long thread, scroll with the wheel, slowly and fast: no jumps to the top or the bottom, no skipped turns.
    Resize the window or toggle the sidebar: the message at the top stays at the top. Open a card in the last turn
    while you are at the bottom: the view does not jump.
12. A prompt of more than 10 lines folds: Show more, Show less. Copy still gives the whole prompt.
13. With two prompts or more, the marks column is at the left of the thread. Hover it: a card with the prompt's first
    words. Click a mark: that prompt comes to the top. Tab to the column and use Up, Down and Enter.
14. Retry, on a throwaway thread only: hover the newest prompt and click Retry. The reply goes and the prompt is sent
    again. On an earlier prompt, Retry asks first. There is no Retry while a turn runs or waits.
15. Scroll up: "Scroll to end" has a solid ground and a hand cursor. A turn that edits nothing shows no changed-files
    card. A turn that edits one file names only that file.

**CP8.3: projects as containers**
16. Sidebar ▸ New project: name it "Ideas", choose an icon, add no folder, then Create. Start a thread there and say
    "say hi". It works in its own scratch folder under `%APPDATA%\hermes-rs\scratch\`.
17. Use the pencil on the "Ideas" header: add two folders, make the second primary, pick a picture (try a file over
    2 MB: it is refused). A new thread starts in the primary folder.
18. Drag a thread onto "Ideas": it moves there and keeps its folder. Rename with F2 or a double click: the field is
    bordered and its text is selected. Enter saves, Escape cancels.
19. Remove "Ideas": nothing on disk is deleted. Delete a folderless thread: the question says that its own folder goes
    too.
20. Close the app and open the Tauri app on the same data: it opens and lists the threads.

**CP8.5: tool cards and activity**
21. Ask the agent to run `for i in $(seq 1 30); do echo line $i; sleep 1; done`. The closed card shows the last 5
    lines as they arrive, the ring turns, and "Working Xs" counts.
22. A very long one-line command ends in "…". Opened, the card shows it whole and wrapped.
23. Dots pulse under the last message until the reply ends, and a light sweeps over "Thinking". In Manual mode, while
    an approval waits: no dots, and the clock stands still.
24. Turn off Windows' animation effects: everything stands still. Minimised or idle, the app's CPU is near 0 %.

**CP8.6: selection, copy, menus**
25. In a command card, drag across output lines and press Ctrl+C. Right-click the selection: a menu with Copy.
    Right-click a message: Copy message.
26. Files tab, right-click a file: Copy, Select all, Copy path and Open in editor, in the app's colours. "Copy contents"
    copies the whole file.
27. Right-click in the composer, a search field, a rename, and the terminal: our menu each time. Hold a copy button down:
    its fill changes.

**CP8.7: composer and attachments**
28. Open the model picker and the permissions menu: no line of the composer runs across them. Sweep the pointer fast
    to "Yolo": the description is Yolo's.
29. In a repository thread, the branch shows under the composer and follows `git switch`. A detached HEAD reads
    "detached at …".
30. With a vision model, attach a screenshot and ask what it shows. If the model refuses, set Settings ▸ Models ▸ Image
    input to Yes.
31. Drag files from Explorer onto the middle of a conversation: "Drop to attach" shows. Attach a file of a few hundred MB:
    a progress line with "Stop copying". Send a PDF and a picture: a chip and a thumbnail, still there after a restart.

**CP8.8: the diff pane**
32. In a repository with changes, the Diff tab shows the file list at once, every file closed. A click anywhere on a
    row opens or closes it, and so do Enter and Space on a focused row. The chosen scope is lit. Try Turn, Thread,
    Working tree and Branch.
33. Revert a file from its row, in a throwaway repository: the file opens, the question appears, and Discard reverts
    it. The card's Changes numbers equal the diff's totals.

**CP8.9: settings modal, text size, cleanups.** Steps 1 to 10 of the *CP8.9 checklist* above.

#### Open decisions for the user
1. **Folderless projects use a scratch folder** (CP8.3, deviation 1). A thread in a project without a folder works
   in its own folder under the data folder, instead of as a plain chat. Keep this, or ask for "plain chat"?
2. **Chevron menus on the branch and Push rows** (CP8.2.5). These rows have one hover level because there is no menu
   behind them yet. Build a branch list and a commit action (core calls), or accept this?
3. **The editor menu's pick** (CP8.2.5). Choosing an editor in the card's menu opens the folder once. In t3code the
   choice becomes the new default instead. Keep ours?
4. **The focus of the delete question** (CP8.1). It opens with the card focused, so Enter accepts. Should it open on
   Cancel instead?
5. **Checking the backup's `sessions.db`** (Phase 3 and the trial steps). Should the backup step also run
   `PRAGMA integrity_check` on the copy, or is a plain copy enough?
6. **The composer's mode as the default** (CP8.9). With Manual / Smart / Off gone from Sandbox, a new thread's mode
   still comes from `approvals.mode`, which only the Tauri page or `config.json` can change now. Should the mode picked
   in the composer become the default for new threads (writing `approvals.mode`)? Or should a "Default mode" row
   come back in Settings in the composer's terms (Accept edits, Auto, YOLO)?
7. **The window buttons under the modal** (CP8.9 review). A click on the dimmed title bar, including minimise,
   maximise and close, closes the modal first. t3code leaves its caption buttons usable. Keep this?

#### Proposed version (not changed)
**0.4.7**. The batch is a set of fixes and additions to the native preview, which still ships beside the Tauri app.
v0.5 stays reserved for the switch-over, when the native app replaces the Tauri one (README, *Release*). The last
release is 0.4.6 (`crates/native/Cargo.toml`, `crates/desktop`), so 0.4.7 is next, after merging `native/p8-trial`
with the user's yes.

## CP8.10 — Trial follow-ups: icons, sidebar lines, smooth motion, the card's room, cached models

Implemented 2026-12-09 (Opus, worktree `hermes-rs-n8`, branch `native/p8-trial`, not committed: the review follows).
Six findings from the user after the CP8.2 to CP8.9 batch.

### Implementer notes

**1. Two icons too alike.** The project row's *edit* button changes, from a pencil to a gear (`IconName::Settings`,
`sidebar/render.rs`); *new thread* keeps the square pen. Why this one: the square pen is t3code's new-thread icon
(`SquarePenIcon`) and is what people look for; t3code's per-project button is a gear (`SettingsIcon`, "Project
settings for …"), and our own row menu already shows a gear for "Edit project…". The button's name ("Edit project
X") is unchanged.

**2. The fade over the first project.** A 1 px line in the sidebar's border colour (`search-divider`, 8 px inset
each side) under the search and filter box; the list starts 8 px below it; the list's top fade is drawn only once
the list is scrolled (at rest it covered the first folder's header). The bottom fade is unchanged.

**3. Pinned and the rest.** The same line (`pinned-divider`, in a 13 px row) after the pinned threads, only when
folders follow; the first folder then has no top margin. Projects cannot be pinned in this app (only threads, the
store's flag), so the line parts the pinned threads from the projects.

**4. Smooth rings and dots.** CP8.5 redrew the whole window at each tick (a release frame of the thread costs about
6.5 ms), which is why the ring ran at 12 frames a second and the dots at 6. At 60 that would be about 40 % of a core.
What changed (`design/motion.rs`, module doc):
- *A layer.* A ring or the dots inside a view that has a layer (the thread's timeline, now its own view
  `TimelinePane` in `thread/view.rs`) draws an empty box of the same size that records its slot (bounds, clip,
  colour) as it is laid out. The thread view paints every slot at the current phase (`motion::painter`), after the
  timeline and before the navigator, the scroll button, the composer and its menus, the details card and the dialogs,
  so all of those still cover the rings. The ring is the same `LoaderCircle` SVG, turned with a transformation
  matrix; the dots are three quads.
- *Reused views.* While something moves, the timeline, the sidebar and the right panel are GPUI cached views
  (`motion::embed`): a tick redraws the thread view's own few elements and the frame, not the rows. A cached view is
  drawn afresh when it notifies (the timeline observes the thread's model and the list; the sidebar and panel their
  models), on any hover or focus change (GPUI refreshes the window), and at least every 500 ms (`STALE`). Not with a
  screen reader on (GPUI rebuilds the accessibility tree from each frame's elements), not in a held (snapshot) frame,
  and not in this crate's tests unless a test asks (`allow_reuse`), so element dumps and layout tests see every
  element. `--dump` asks for a fresh frame first.
- *Paces.* The ring 60 frames a second (6° a step), the dots 30 on a cosine swell (CP8.5's straight ramp looked
  stepped), the shine stays 12 in its row (it changes text colour; the user found it fine). The clock now keeps a
  due time per view: the thread view is redrawn at the ring's pace, the timeline only at the shine's (when it
  shines). Measured in the real window: Windows' timers fire on a 15.6 ms grid, so a 16.7 ms timer gave 30 frames a
  second; the fast paces now also follow the display's frames (`Clock::frame`, `Window::on_next_frame`, which wakes
  without dirtying the window), and the timer stays for a minimized window and for the tests. Counted with a
  temporary probe in a release build: 60 painter frames a second with the ring and dots on screen.
- *Guarantees kept.* Hidden, minimized, Windows' "Show animations" off, snapshots: no slot is recorded, nothing ticks
  (`things_move_only_in_a_shown_window_with_animations_on`, `the_layer_moves_the_rings_without_drawing_their_rows_again`,
  `the_rings_and_dots_of_a_running_turn_are_left_to_the_layer`). One clock. Nothing at idle.

**5. The text moves left for the card.** The rule, re-derived (`thread/details.rs`): the card needs
`RESERVED = WIDTH + 2·GAP = 304` px right of the text column. With the sidebar shown the column stays centred and the
card shows from a 1344 px thread area (unchanged). With the sidebar hidden the column may move left by
`lane_shift = max(0, 304 − room beside the centred column)`, down to the navigator's 48 px gutter, so the card shows
from `48 + 736 + 304 = 1088` px. The shift is applied to the rows (right padding of twice the shift, so the lanes
centre that much to the left), the composer, the scroll-to-end button and the navigator's gutter test
(`navigator::shows_shifted`); `Workspace::lane_shift` decides it and hands it to the thread view. The column keeps its
736 px; the card is always at least 12 px right of the text and right of the composer.

**6. The model list.** `model/models.rs`: one `ModelList` per backend (a GPUI entity behind a global keyed by the
backend). `AppModel::connect` reads it in the background at start-up; every composer's picker and the settings screen
follow it (`cx.observe`) and ask the network only when there is no list at all (the first read failed or was never
made). A timer reads it again every ten minutes; Settings' endpoint save, delete and "make active" read it again at
once (a change during a read reads again after it). A failed read keeps the old list (logged); with no list the
error shows and the next opening asks again. The list is not per session: `CoreBackend::model_choices` ignored the
session for the entries already.

### Tests
- `design/motion.rs`: `the_layer_moves_the_rings_without_drawing_their_rows_again` (slots recorded, the pane drawn
  ≤ 4 times in a second while the layer paints ~60, slots cleared with animations off), the dots' pulse without
  jumps, `all_moving_things_share_one_clock` (now at the ring's 60).
- `thread/tests/activity.rs`: `the_rings_and_dots_of_a_running_turn_are_left_to_the_layer`.
- `thread/header_tests.rs`: `with_the_sidebar_hidden_the_text_moves_left_to_make_room_for_the_card` (the 1088 rule,
  at 1100 × 700 with the sidebar hidden: card shown, clear of the lanes and the composer, lanes past the gutter; the
  sidebar back: no card, no shift). The helper `lane_right` found no lane before (it compared a whole path with
  `starts_with("lane")`) and so checked nothing: fixed, and the existing checks still pass.
- `thread/composer/wiring_tests.rs`: the composer centred `shift` px left of the area's centre exactly when the
  sidebar and right panel are closed at 1100.
- `sidebar/tests.rs`: `lines_part_the_search_the_pinned_threads_and_the_projects` (both t3 themes).
- `model/models.rs`: four tests with the fixture's read counter (`FixtureBackend::choice_reads`, `fail_choices`).

### CPU (release build, `lto=false`, 16 codegen units; own instance, synthetic data, a mock whose terminal command sleeps, 15 s windows)

| | before (HEAD, ring 12 fps, dots 6, whole-window redraw) | after (ring 60, dots 30, layer + reused views) |
|---|---|---|
| A running call: ring and dots on screen | 7.91 %, 7.81 % of one core | 11.76 %, 11.56 % |
| Idle | 0.62 %, 0.42 % | 0.31 % |
| Minimized during the turn | 2.6 % | 1.35 % |

Five times the frames for about 3.8 points more (a naive 60 fps would have been about 40 %). The total is a little
over the brief's ~10 % of a core; the marginal cost of the smoothness is under 4 %. If the reviewer or the user wants it
lower, `SPIN.1` is the knob (40 frames a second would be about 2 points less, by the same per-frame cost); the next
saving would be to make the composer and the title bar cached views too (they are drawn each frame now: their height
depends on their content, which a cached view cannot have). Not measured: how smooth it looks to a person (no window
was watched; the frame count was checked with a temporary probe, removed).

### Verification
`cargo test -p hermes-native --features dev`: 910 passed. `hermes_core` and other crates are not touched.
`cargo build --workspace --locked`: ok. `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1`: ok.
`check.ps1`: unit and layout tests pass; 30 snapshots differ, all on purpose, **not accepted**: `sidebar`,
`sidebar-more`, `sidebar-waiting`, `sidebar-containers`, `empty-states`, `app-frame`, `settings-modal` (the search line,
the list 8 px lower, no fade at rest, the pinned line, the gear) and `thread-live`, `thread-tools-{command,edit,lookup,
agent,group,long}`, `thread-activity` (the dots' eased strength at the frozen phase), each in t3-light and t3-dark.

### Visual check (Haiku 5.5)

Checked against the old baselines in `crates/native/snapshots/`, t3-light and t3-dark. Coverage was partial: sidebar, sidebar-containers, sidebar-waiting, app-frame, settings-modal and thread-live (actual images; settings-modal and thread-live not compared pixel by pixel with their baselines). sidebar-more, empty-states, thread-activity and thread-tools-* were not viewed.

- **sidebar (light, dark):** the 1 px search divider is present, clear, and not colliding with the search text. The list starts about 17 px lower (intended). No gradient covers the first project header. The bottom cut-off row ("No project", faded) visible in the baseline is absent in the actual; the list may simply end earlier, so check it. Pinned divider after "Port the command…" is present in the waiting column, both themes, clear of text.
- **sidebar-containers (light):** the gear replaces the pencil on the hovered "engine" row and reads as a gear, not the square pen. The square pen stays as the second icon, so the row shows two edit-like icons. The gear is small and low-contrast on the hover fill; alignment is fine.
- **sidebar-waiting (light, dark):** Working, Approval, Failed and Done badges are unchanged from the baseline and readable in both themes.
- **app-frame (light):** same list shift and divider; same bottom-row difference as the sidebar. No chat/details overlap (no card shown at that width).
- **settings-modal (light):** modal layout intact, no clipping in the visible rows; the bottom of the list is cut by the modal edge as before.
- **thread-live (light):** the floating "Scroll to end" button sits over code at the right edge, as designed; no text is clipped.

Not found in any viewed image: a divider colliding with text, unreadable contrast, or chat/details-card overlap. Open: confirm the missing bottom row, and view the dark theme for app-frame, settings-modal and thread-live.

### Review (Opus 5.5)

Reviewed 2026-12-09 on the whole diff (with `model/models.rs`), against GPUI's sources (`gpui-pre` 0.3.12: cached
views, `mark_view_dirty`, notifies made during a draw, `on_next_frame`).

**The motion layer (4): sound.** What was checked:
- *One clock, no storms.* Each view has one due time; the timer is re-armed once per due time and a stale timer
  does nothing (`timer` counter); the frame callback is asked once per pending frame (re-asked after 40 ms if a window
  stops giving frames). A tick notifies only the thread view (the painter) and, while the shine runs, the timeline.
  With nothing moving nothing is armed: idle stays at zero work.
- *Still when it should be.* Hidden, minimized, "Show animations" off and held snapshots take the `Off`/`Held` paths:
  no slot, no tick. If motion stops while the timeline is still reused (at most the 250 ms slack), the painter draws its
  slots still, which looks exactly like the rows' own still ring and dots.
- *Stale content while things move.* A reused (cached) view is drawn afresh when it or any view under it notifies
  (GPUI marks a notified view's ancestors dirty), on `window.refresh()` (hover, focus, tooltips, selection drags in
  tool output all refresh; theme changes re-measure the scroller, which the pane observes), when its bounds change
  (window resize, sidebar toggle, panel drag) and every `STALE`. Streaming text, card toggles, "Show more", retry
  and the "Working Xs" clock all go through the thread's model or the scroller, which the pane observes; list scrolling
  notifies the pane itself. A notify made *during* a draw (the `STALE` renewal, the lane shift set from the
  workspace's render) is kept by GPUI for the next frame, which the clock brings within a frame. A thread switch
  makes a new pane (never cached on its first frame); the old one drops its layer. The worst case found is one frame
  (16 ms) of an old column position when the card is toggled by hand during a turn: acceptable.
- *Screen reader.* No reuse while accessibility is active.

**Decision on `SPIN.1`: kept at 60.** The user's complaint was smoothness, and only the ring and dots were named. On a
60 Hz display 60 is one step per display frame; 40 does not divide 60, so its steps would alternate one and two display
frames (judder, which reads worse than an even 30); 30 is even but 12° a step, close to what was called choppy. The
cost is about 3.8 points of one core *only while a turn shows a ring*; idle (0.3 %) and minimized (1.35 %) are lower
than before. If the trial says the app feels heavy during turns, 30 is the next even step (about 2 points less).

**Fixes made in the review**
1. `--dump` / F12 (`dev/mod.rs`): GPUI runs a frame's `on_next_frame` callbacks *before* it draws that frame, so the
   dump asked for "after a refresh" was taken from the frame before the refresh: with something moving the timeline's
   rows could be missing. The dump now waits one more frame (after the refreshed one was drawn).
2. A composer view reused under a new thread view kept the previous thread's lane shift until the workspace changed
   it; `ThreadView::new` now centres it, and the new-thread screen (no thread view) centres its composer.
3. `ThreadView`: two doc comments had been swapped (`timeline_pane_id`, `lane_shift`).
4. `model/models.rs` module doc: "a failed read keeps the list" is true for a read that errs (no core, no settings),
   but the core reports an endpoint that does not answer as a success with only its configured models
   (`picker_ids` does `list_models().unwrap_or_default()`). So with LM Studio off at a ten-minute read, its picker
   entries shrink to the configured ones until the next read or an endpoint save. Documented; not changed (it is how
   every opening behaved before CP8.10, and telling "down" from "no models" needs a `hermes_core` change).

**Other findings, no change**
- (6) The list: read at start-up on a background thread; one entity per backend (by address; dead backends are
  pruned); every composer and the settings screen observe it; `ensure` reaches the network only with no list; one
  timer, owned by the entity (cancelled with it); endpoint save, delete and "make active" invalidate, and a change
  during a read reads once more after it. Not per endpoint: one read lists every endpoint, as before. API keys are part
  of the endpoint form, so a key change also re-reads.
- (5) The rule (1088 px with the sidebar hidden, 1344 with it shown) matches the geometry: rows, composer and the
  scroll button use the same `pr(2·shift)`; the navigator's gutter test uses the shifted gutter, which is exactly 48 px
  at 1088. The card is shown only where the shifted column clears it, so no overlap at any width
  (`header_tests`, `wiring_tests` at 1100, both sidebar states).
- (1) The gear: the hovered project row now shows a gear (edit project) and the square pen (new thread in it), which
  is the point of the finding: two different glyphs. Both are the same `icon_button` in the same muted colour and
  size; the gear only looks lighter because Lucide's gear is drawn with more, thinner detail. Not changed.
- (2)(3) Dividers, all 30 snapshots viewed against their baselines, light and dark: the search line is there in
  every sidebar, also with an empty list and in search results (it parts the search box from the list, not groups);
  the pinned line only when pinned threads and folders are both there. The "No project" row at the bottom of
  `sidebar` and `app-frame` is not lost: the list starts 9 px lower (8 px room and the 1 px line), so that last row
  moved below the visible part of the fixed-height story; it is reached by scrolling, as `sidebar-more` shows it.
  `thread-*` and `thread-activity` differ only in the dots (the eased pulse at the frozen phase); `settings-modal`
  and `empty-states` only in the sidebar behind them.

**Verification (review):** `scripts/native/check.ps1` after accepting the 30 intended snapshots: all ok (unit,
layout, snapshots). `cargo test -p hermes-native --features dev`, `cargo build --workspace --locked`,
`native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1`: all ok (910 unit tests). The 30 snapshots accepted
are exactly the implementer's list; two unrelated baselines that `-Update` rewrote with noise (`thread-t3-dark`,
`thread-navigator-t3-dark`) were restored. `clean-test-temp.ps1 -Delete`: 6 folders, 4 MB removed. No process left.

**Not verified:** how smooth the ring and dots look to a person on the real display (no window of ours is watched;
the frame rate is the implementer's probe); 120/144 Hz displays (the clock redraws the thread view at the display
frame nearest each 16.7 ms step: about 60 a second, less even than on 60 Hz); CPU on the user's machine.

#### CP8.10 checklist (for the user)
1. Hover a project's header in the sidebar: a gear (Edit project) and the square pen (New thread here). Click the gear:
   the project's dialog opens.
2. Look under the search box: a thin line, and the first project starts a little below it, with no fade over it.
   Scroll the list down a little: a soft fade appears at the top of the list; scroll back up: it goes.
3. Pin a thread (row menu, Pin): a line between the pinned threads and the projects. Unpin it: the line goes.
4. Run a turn that calls a tool for a few seconds (`sleep 10` in a terminal command). The ring turns smoothly and the
   dots under the message swell one after another without stepping. Hover rows, select output text and scroll during
   the turn: everything follows at once, and the reply's text streams as before.
5. Turn off Windows' Settings > Accessibility > Visual effects > Animation effects: the ring and dots stand still. Turn it
   back on. Minimize the app during a turn: Task Manager shows it near 1 %.
6. With a window about 1100 to 1340 px wide, hide the sidebar (the toggle at the top left) on a thread in a repository:
   the text column and the composer slide left and the details card shows at the top right, clear of the text. Show the
   sidebar again: the column is centred and the card goes (at that width).
7. Open the model picker in the composer several times, in several threads: the list is there at once each time (no
   "Loading"). With LM Studio or Ollama, pull or load a new model: it appears within ten minutes, or at once after
   Settings > Providers > save the endpoint.

The batch's whole checklist above (*The batch's checklist, CP8.2 to CP8.9*) gets these seven steps as **CP8.10**. The
proposed version stays **0.4.7** (fixes to the native preview).
