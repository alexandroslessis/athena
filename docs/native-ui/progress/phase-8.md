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
- No font size or density setting; Windows' "Text size" setting is not followed (display scaling is).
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
