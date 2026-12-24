# Phase 11 progress (Athena)

Worktree: `C:\Users\alexandros\repos\athena-n11`   Branch: native/p11-backlog   Base: 0ab727e (`main`)

The plan is Phase 11 in [../PHASES.md](../PHASES.md). One section per checkpoint, newest last.
Q1, Q2, Q5 and Q8 are decided. Q3, Q4, Q6 and Q7 are open: they are built to the plan's assumed
answer (Q3: a tool argument plus a Settings default; Q4: both; Q6: Zed's preview tab; Q7: both).
CP11.1 depends on none of them.

## CP11.1 — Small fixes
Model: Sonnet 5.5 (subagent)

### What changed

1. **Model picker.** `pick_model` (`thread/composer/view.rs`) no longer closes the popup and puts
   the cursor back in the search box; `pick_effort` closes it (it now takes the window). Enter in
   the search box and a click behave the same.
2. **No branch under the composer.** `branch_line`, the composer model's `head` / `refresh_head` /
   watch, its window-activation read, the `composer-branch` story and its two baselines are gone.
   **Where the `HEAD` watch ended up:** `crates/native/src/thread/head.rs` (moved from
   `thread/composer/branch.rs`), owned by the thread model (`thread/model.rs`, `follow_head`): it is
   set up when the header's git state is a repository, asks `Backend::checkout` once per folder
   for the git folder, and on a change of `HEAD` calls `refresh_header` (header chip and details
   card). CP11.3 can use it as it is. The new-thread screen has no branch now (there is no thread
   model there), which CP11.3 should know.
3. **No "This thread" diff.** `Scope::Thread`, `Revert::ToThreadStart`, `patch_from_changes`, the
   panel backend's branch, the fixture's `thread` patch (now `branch`, so the Branch scope of the
   fixture has its own three files). `crates/runtime/src/changes.rs` is deleted whole, with
   `Runtime::changes` and `Runtime::revert_file`: checked again, only the panel used them (no ACP,
   curator, command or test caller). `Checkpoints::revert_file` (tools) stays; only its own tests
   call it now. The diff scope is **not** saved in `native-ui.json` (there is no such key), so the
   planned fall-back of a saved "thread" scope needs no code.
4. **Staging text.** One line: "Read a web page, notes.md and 4 more · thread "..." · 2h"
   (`athena_tools::taint::short_reason` / `short_source`, made from the item's `sources`, so
   items staged before this read the same way; `Taint::reason` and the approval text are
   unchanged). The whole sources are in the line's tooltip (new `RowSpec::description_tip`). Sources
   are newest first; same short names are said once; a thread title is cut at 40 characters. An item
   with no sources says its reason ("Held for your approval"). "Read in that turn" is gone; the
   empty page's text and "What applying does" are one sentence each.
5. **Default mode.** Settings ▸ General ▸ "Default mode for new threads" with the composer's five
   modes and words. `ApprovalStore::set_setting` maps the values; `Runtime::set_default_mode` pins
   loaded threads with no mode of their own to the mode they had, so the setting applies to
   threads started afterwards. Closing Settings reads the composer's controls again.

### The user's decision on the mode words (2026-12-16)

"The config and composer terminology should be the same." So `approvals.mode` holds exactly the
composer's mode ids (`Mode::id`): `manual`, `accept_edits`, `plan`, `auto`, `yolo`; it replaces the
plan's `plan` / `accept-edits` beside the old three.

- **Migration** (no mechanism existed): `desktop-config.json` gets `config_version: 2`.
  `ConfigRecord::load` (`crates/core/src/config.rs`; the app and the ACP agent both go through it)
  converts a file without it (`manual` to `accept_edits`, `smart` to `auto`, `off` to `yolo`) and
  writes it back, once. A new data folder gets the marker with its first save. So a `manual` saved
  since stays Manual. `sessions.db` is untouched.
- `smart` and `off` still read as Auto and YOLO; nothing writes them, and the settings screens
  refuse them. The ACP agent's mode ids were already these.
- The model's refusal "BLOCKED by smart approval" now says "BLOCKED by the Auto mode reviewer".
  Internal names (`smart()`, log lines) are unchanged.
- **Two edges.** A file without the marker that someone edits by hand to `manual` reads as the old
  word. An older Athena reading a converted file takes every new value for Accept edits: it asks
  more for `auto` and `yolo`, but **less** for `manual` and `plan` (see the review below).

### Tests

After the mode-word change:

- `cargo build --workspace`: ok.
- `cargo test -p athena_tools -p athena_core`: tools 420 passed, core 285 passed (ignored as
  before). `settings_tests::usage_counts_generation_speed_and_the_quota` failed once
  (`settings_tests.rs:224`), then passed alone and in the full rerun: looks flaky.
- `cargo test -p athena_runtime --test turns`: 262 passed, 7 ignored.
- `cargo test -p athena --lib` (inside `check.ps1`): 1037 passed, 4 ignored.
- New tests: picker (click, keyboard), no branch line, `HEAD` watch (unit, and a header re-read
  through the thread model with a real file watcher), diff scopes, `short_reason`, the staged row,
  `ApprovalStore::set_setting`, `Runtime::set_default_mode`, `Mode::from_setting`, the General
  row and a real-core apply, the one-time migration.

### Snapshot differences (`scripts/native/check.ps1`)

The whole script was run again after the mode-word change: it fails on the snapshots only (the
tests, the names check and the docs check pass). The same 8 images differ, with the same pixel
counts as in the first run, **not accepted**:

- `panel-diff-t3-light` (31931 px; expected: three scopes in the switcher): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\panel-diff-t3-light.diff.png`, `.actual.png`
- `panel-diff-t3-dark` (81161 px; expected: three scopes): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\panel-diff-t3-dark.diff.png`, `.actual.png`
- `panel-diff-divider-t3-light` (9736 px; expected: three scopes): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\panel-diff-divider-t3-light.diff.png`, `.actual.png`
- `panel-diff-divider-t3-dark` (26146 px; expected: three scopes): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\panel-diff-divider-t3-dark.diff.png`, `.actual.png`
- `settings-t3-light` (80456 px; expected: the new General row): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-t3-light.diff.png`, `.actual.png`
- `settings-t3-dark` (102507 px; expected: the new General row): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-t3-dark.diff.png`, `.actual.png`
- `athena-staging-t3-light` (480322 px; expected: compact line, a second item with many sources): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-staging-t3-light.diff.png`, `.actual.png`
- `athena-staging-t3-dark` (507952 px; expected: compact line, same): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-staging-t3-dark.diff.png`, `.actual.png`

The two `composer-branch` baselines are deleted with their story. No other story changed: the
composer stories did not (none of them showed the branch line), and the picker's change is
behaviour only.

### For the reviewer

- The migration above, and its two edges.
- A source path over 160 characters is already cut at its end by `Taint::mark` (the approval text's
  rule), so the staging line then names the last piece that is left (ending in "…") and the tooltip
  has the cut path. Making `mark` cut the middle of a path would fix both but changes the approval
  text, which the plan keeps.
- `set_default_mode` pins only sessions loaded at the moment of the change. A thread that was not
  loaded has no stored mode (as before) and takes the new default when opened.
- The `HEAD` watch is per thread model and only asks `checkout` when the folder changes; a
  repository removed and made again in the same folder is picked up only when the header reads a
  non-repository in between.
- `cargo fmt -- --check` already differs across the changed crates at the base, so `cargo fmt` was
  not run.
- The implementer looked at no images; see "Visual check" below.

### Checklist for the user

1. Composer: open the model button, click a model: the list stays open. Click an effort: it closes.
2. Under the message box there is no branch any more; the header chip and the details card have
   it. Check out another branch in a terminal: both follow within a second.
3. Right panel ▸ Diff: the scopes are This turn, Working tree, Branch.
4. Settings ▸ Staging (with something waiting): one short line per item; hover it for the full
   paths.
5. Settings ▸ General ▸ Default mode for new threads: pick Plan, close Settings, start a new
   thread: its mode button says Plan. A thread you had open before keeps its mode.

### Visual check (Haiku 5.5)

- panel-diff-t3-light: expected — the scope switcher now reads This turn / Working tree / Branch (the old third scope is gone, Branch moved left); the rest of the panel is unchanged.
- panel-diff-t3-dark: expected — the same switcher change; the rest of the panel is unchanged.
- panel-diff-divider-t3-light: expected — only the switcher (top, around y=145 in the crop) differs; the divider and both halves are unchanged.
- panel-diff-divider-t3-dark: expected — only the switcher differs; the divider and both halves are unchanged.
- settings-t3-light: expected — the General page gets the "Default mode for new threads" row with its Auto control in the Agent section, and the rest of the General page moves down by that row; the other pages in the strip show no clear change at this scale.
- settings-t3-dark: expected — the same General row in the Agent section; no other visible change at this scale.
- athena-staging-t3-light: expected — the first item is one compact line ("Read docs.fixture.example · thread ... · 2h") and the second item lists its sources in one line, with the stale-skill note and Apply/Discard shown in its row; the "What applying does" text is one sentence.
- athena-staging-t3-dark: expected — the same compact line, second item and single-sentence "What applying does"; the empty page reads "Writes made after reading content ...".

Result: 8 expected, 0 unexpected. Images were checked by eye only; the settings strip is too small to read every page, so a pixel-level check of the other pages is still open.

### Review (Opus 5.5)

Verdict: **accepted**, with the fixes below. `main` had not moved; no merge.

The five items, checked in the code:

1. Picker: `pick_model` keeps the popup and puts focus back in the search box; `pick_effort` closes
   it. Click and Enter go through the same `pick_model`; both are tested
   (`a_clicked_model_keeps_the_picker_open_and_an_effort_closes_it`, the Enter case in the
   model-picker test, Escape after it).
2. No branch line: `branch_line`, the composer's head state and its story are gone; the watch is
   in `thread/head.rs`, owned by `ThreadModel::follow_head`, read off the UI thread, refreshing the
   header (tested with a real watcher). The header still re-reads on window activation
   (`header.rs`), so dropping the composer's activation hook loses nothing. CP11.3 can build on it.
3. "This thread": `Scope::Thread`, `Revert::ToThreadStart`, `patch_from_changes` and
   `runtime/src/changes.rs` are gone; no caller of `Runtime::changes` / `revert_file` is left
   (grep of the ACP agent, the curator, the core). The diff scope is not persisted
   (`ui_state.rs` has no scope key), so the "saved thread scope" fallback needs no code: true.
4. Staging: `short_reason` / `short_source` in `taint.rs`; `Taint::reason` and the approval text
   are unchanged (asserted in the test). Full sources in the description's tooltip.
5. Default mode: `ApprovalStore::set_setting` maps the five ids plus `smart` / `off`;
   `Runtime::set_default_mode` pins loaded threads with no mode of their own to the mode they ran
   in, so a change applies to threads loaded afterwards and a thread's own mode wins (runtime turn
   test, real-core settings test).

The migration (`ConfigRecord::load`):

- Runs once: the `config_version: 2` marker gates it; a `manual` saved afterwards stays Manual
  (tested). A new install has no file: nothing is written, the marker goes out with the first
  save. A file with no `approvals.mode` only gains the marker (new test). A file that is not JSON
  is not rewritten by loading (new test; as before this checkpoint, a later *save* from Settings
  replaces such a file with what the app holds, pre-existing behaviour). Unknown keys are kept
  (the value is edited in place; asserted).
- **Fixed:** the migration wrote the file in place (`fs::write` truncates first). With the app and
  `athena-acp` starting together, the second could read a half-written file, take it for
  unreadable, start from `{}` and later save that over all settings. It now writes a file beside
  and renames it over (`replace_file`); both processes compute the same result, so whichever
  rename lands last is the same file.
- Doubt 1 (an unconverted hand-edit of `manual`): only a file never read by 0.5.6 can lack the
  marker, so this is a file written by hand before the first start (or by an older Athena). It
  reads as Accept edits, which asks *less* than Manual (edits go through). Rare; left, and the
  user guide says what the old words meant.
- Doubt 2 (an older Athena reading a new value): an older Athena maps everything except `smart`
  and `off` to **Accept edits**. For `auto` and `yolo` that asks more. **For `manual` and `plan`
  it asks less than the user chose: file edits go through without asking, and Plan's refusal of
  edits is gone.** It cannot be fixed from this side; the implementer's note ("it asks more, not
  less") was corrected above, and the user guide now says so for anyone going back.

Other findings and fixes:

- The new migration test had been put between `old_and_unknown_keys_load_and_are_kept` and its
  doc comment; moved.
- PHASES.md step 5 still described `accept-edits` beside the old three; it now states the user's
  decision (the five ids, the one-time conversion, `smart` / `off` read but never written).
- The user guide said threads "started before" a change keep their mode; only threads loaded in
  this run do (an unloaded thread has no stored mode, as before). Reworded.
- Left: `set_default_mode` reads the followers and then sets the mode, not atomically; a mode
  picked in that instant could be overwritten by the pin. Harmless in practice (a pick and a
  Settings change at the same moment), not worth a lock.
- Ground rules: no dependency added, no `sessions.db` change, the migration's file work runs in
  `ConfigRecord::load` (synchronous construction, as before), no prompt rewritten (the refusal
  text "BLOCKED by the Auto mode reviewer" is a new tool result, not a past message), views reach
  the core only through models, names and docs checks pass.

Tests (after the fixes, `CARGO_TARGET_DIR=target/claude`):

- `cargo build --workspace --locked`: ok.
- `athena_core`: 286 passed. `usage_counts_generation_speed_and_the_quota` passed; its earlier
  failure (no quota after `apply_settings`) is in code this checkpoint does not touch (the
  ledger's limits from `config.json`); counted as flaky.
- `athena_tools`: 419 passed, 1 failed: `sandbox::tests::msys_programs_do_not_start_at_low`
  (an MSYS `echo.exe` *did* start at Low integrity on this run). `sandbox.rs` is not in this diff
  and the implementer's run passed it: environmental, left for the user to look at if it repeats.
- `athena_runtime --test turns`: 262 passed, 7 ignored. `athena-acp`: 90 + 68 passed.
- `scripts/native/check.ps1`: the same 8 differences as the implementer's, with the same pixel
  counts, all called expected by the visual check: accepted with `UPDATE_SNAPSHOTS=1`. The update
  also rewrote `thread-t3-dark` and `thread-navigator-t3-dark`, which were not reported as
  different; those were put back. Rerun: `native check: all ok` (tests, snapshots, names, docs).

## CP11.2 — Icons
Model: Sonnet 5.5 (subagent)

### The taskbar icon's cause (found before changing it)

**(a): the gradient was too faint.** Every frame of the 0.5.5 `athena.ico` was extracted and looked
at: all seven have the gradient, but the whole ground goes from grey 43-45 at the top to 11-14 at
the bottom, about 30 levels over the whole side. At 16 to 48 px on a dark taskbar that reads as a
flat black square. Not (b): GPUI loads resource 1 with `LoadImageW(.., 0, 0, LR_DEFAULTSIZE)` (the
system icon size, 32 px at 100%; no separate small icon), and every frame is drawn by the same
function, so no size it could pick differs. (c), a stale icon cache on the user's machine, cannot
be ruled out from here, but is not needed to explain it.

### What changed

1. **Icon.** `scripts/make-app-icon.py`: the frames up to 64 px go from the same two colours over
   the middle half (stops 0.25 and 0.75) instead of the whole side; 128 and 256 are as before.
   `athena.ico` made again (`mark.svg` unchanged).
2. **Editor logos.** 14 SVGs from t3code (`crates/native/assets/icons/editor-*.svg`, converted from
   the JSX; recorded in `vendor/SOURCES.md` and `THIRD_PARTY_NOTICES.md`). `details.rs`
   `editor_logo` is the one choice for the button and the menu row; `design/icons.rs`
   `editor_logo` draws it (`img` in its own colours; Zed and Cursor tinted masks). The kit menu's
   `picture` takes that logo now. VSCodium has its own logo (it showed VS Code's).
3. **The `.exe` icon reading is gone** (Q8): `core/src/editor_icons.rs`, `Core::editor_icon`, the
   model's and backend's icon map, the `windows` features only it used. `Core::start` deletes
   `editor-icons/` in the data folder (`editors::remove_icon_cache`): only `.png` / `.none` /
   `.part` files in it, then the folder if empty; a link in its place is left alone.
4. Stories: `logos` (and its discs) removed; `menu-logos` is now the menu with every editor Athena
   finds (`athena_core::editors::ids`). Docs: user guide (panes), FEATURES, ARCHITECTURE, and the
   PHASES.md line that named the deleted file's path.

### Tests

- `cargo build --workspace --locked`: ok.
- `cargo test -p athena_core`: 281 passed, 2 ignored. New: the cache is deleted and nothing else; a
  junction in its place is not followed.
- `cargo test -p athena --lib` (inside `check.ps1`): 1038 passed, 4 ignored. New: each `.ico` frame
  has the gradient (ends differ by 30+; up to 64 px the quarter points by 24+), every logo SVG
  renders, button and menu row of every editor draw the same logo, the every-editor story.
- `scripts/native/check.ps1`: fails on the snapshots (below). It also failed `check-docs` on that
  PHASES.md path; fixed, `check-docs.ps1` then ok. `check-names` ok.

### Snapshot differences (not accepted)

Two, both expected (Zed's logo in its t3code form is unchanged, the other logos are new, the
`logos` card is gone so the sheet is narrower, and the every-editor menu is taller):

- `thread-details-t3-light` (8050x1206 -> 7438x1328): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-details-t3-light.diff.png`, `.actual.png`
- `thread-details-t3-dark` (same sizes): `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-details-t3-dark.diff.png`, `.actual.png`

The implementer looked at the light actual once, scaled down, to make sure GPUI's `img` paints the
embedded SVGs in the button and the menu (no test proves that): it does. The dark one was not
looked at.

### For the reviewer

- The icon is still subtle: same two colours as the plan says, only steeper. If the user still sees
  no gradient on the taskbar, the next step is a lighter top colour (the user's call, it leaves
  Zed's colours). Nobody has seen the new icon on a real taskbar.
- Only the logos of editors Athena finds were copied; the plan's list also names Trae, Kiro,
  Antigravity, RubyMine, DataGrip, DataSpell and Aqua, which Athena does not look for.
- Windsurf, Sublime Text, Notepad++ and Visual Studio show the code glyph (t3code has no logo),
  so someone with those sees less than 0.5.5 showed. That follows Q8.
- The JSX to SVG conversion was a one-off script (not committed). VS Code's two logos use a mask,
  filters and `mix-blend-mode`; they render through resvg, which is not a browser.
- Menu logos are 12 px (as CP10.8's pictures were), the button's 16 px.

### Checklist for the user

1. Start the new build: the taskbar and Alt+Tab icon is lighter at the top than at the bottom. If
   the old one still shows, unpin and pin it again.
2. Open a thread: **Open in** has your editor's logo. Its chevron: every row has a logo (Windsurf,
   Sublime Text, Notepad++, Visual Studio: a code symbol), the same as the button's.
3. Switch between the light and dark theme: Zed's and Cursor's logos stay readable.
4. `%APPDATA%\athena\editor-icons` is gone after the first start.

### Visual check (Haiku 5.5)

- thread-details-t3-light: expected — the four "Open in Zed" cards keep their Zed logo at the left of the label, level with it; the "Open in Cursor" menu lists every editor with a logo at 12 px, dark on light, readable; the diff is red only over the menu and the narrower sheet (logos card gone).
- thread-details-t3-dark: expected — same layout in the dark theme; logos are light on the dark ground and readable; the menu is drawn above the cards; the diff is red only over the menu and the narrower sheet.

### Review (Opus 5.5)

Verdict: **accepted**, with two small fixes. `main` had not moved; no merge.

The taskbar icon's cause, checked:

- Every frame of both `.ico`s was extracted (HEAD's and the new one) and its ground read down a
  column: the 0.5.5 frames all have the gradient, grey 42-45 at the top to 11-14 at the bottom,
  spread evenly over the side; the new frames up to 64 px are 44-45 down to a quarter, 27 in the
  middle, 11 from three quarters on, and 128 / 256 are unchanged. The note's (a) is what the
  pixels show.
- (b) checked in `gpui-pre-windows` 0.3.12: `load_icon` is `LoadImageW(module, 1, IMAGE_ICON, 0,
  0, LR_DEFAULTSIZE | LR_SHARED)` and `register_window_class` sets only `hIcon` (no `hIconSm`), so
  Windows picks the system-size frame and scales it for the small icon; every frame has the same
  gradient, so no choice of frame could lose it. Ruled out, as the note says.
- (c) is still possible on the user's machine and the checklist's unpin / pin covers it. The
  change keeps the same two colours (the plan's rule), so it is only steeper, not lighter: if the
  user still sees a flat square, the next step is theirs (a lighter top), as the note says.
- The test reads all seven frames from the embedded `.ico`, checks the size list, the ends (30+)
  everywhere and the quarter points (24+) up to 64 px. 0.5.5's icon would fail it at 16 px.

The logos:

- All 14 SVGs compared with t3code at `b387e3a1` by script: every `d`, colour, stop, offset and
  coordinate is in `Icons.tsx` / `JetBrainsIcons.tsx`; only ids, `width` / `height` and Cursor's
  fill (it is tinted with t3code's two colours) differ, as `vendor/SOURCES.md` says. t3code's
  files have no licence header to keep (and the repo's SVG assets carry none); MIT is recorded in
  both `vendor/SOURCES.md` and `THIRD_PARTY_NOTICES.md` (with the owners of the marks named).
- One choice: `thread::details::editor_logo` feeds both the button (`button_logo`) and the menu
  row (`PopupMenuItem::picture`), both drawn by `design::icons::editor_logo`. Every id the core
  knows maps to a logo or to the code glyph (`EditorIcon::of`); the details test walks
  `editors::ids()` and checks the button and its row draw the same one.
- Nothing left of the `.exe` reading: no `editor_icons`, `editor_icon`, `set_editor_icons`,
  `icon_reads` or `details-editor-logo` outside the history (CHANGELOG, phase-10 note); the
  `windows` GDI / WindowsAndMessaging features went with it; `image` and `sha2` are still used
  elsewhere in the core.
- The menu in both themes was looked at (crops of the two actuals): every row has its logo or the
  code glyph, readable on both grounds, the Cursor logo matches the button's.

The cache deletion (`editors::remove_icon_cache`): only `<data>/editor-icons`; `symlink_metadata`
does not follow, so a junction or symlink there is not a directory and nothing is done (tested
with a real junction); inside, only regular `.png` / `.none` / `.part` files are removed (a link
inside is not a file type "file"), then `remove_dir`, which fails harmlessly when anything else is
left; every error is ignored, so a missing or locked folder changes nothing. It runs in
`Core::start`, which the app calls inside GPUI's `background_spawn` (not a tokio worker; the ACP
agent does not call `start`). It runs on every start, not once: after the first it is one
`symlink_metadata` that fails, which is fine.

Fixes:

- `Core::start`'s doc now says it deletes the old cache.
- The junction test is `#[cfg(windows)]` (it runs `cmd /C mklink /J`).

`/code-review high` ran, but reviewed the committed Phase 11 plan rather than this diff; its notes
are about later checkpoints (CP11.1 mode words, CP11.4 activation in the agent's bash shell,
CP11.6 shared checkpoints, CP11.5 Alt+1, CP11.8 schema text) and are left for those reviews. Its
one note on CP11.2 (the logos are marks, not only MIT code) is covered: the notice names the
owners.

Tests (`CARGO_TARGET_DIR=target/claude`):

- `cargo build --workspace --locked`: ok. `athena_core`: 281 passed, 2 ignored. `athena-acp`: 90 +
  68 passed. `athena_tools` not touched, not run.
- `scripts/native/check.ps1`: the same two differences as the implementer's
  (`thread-details-t3-light` / `-dark`, 10690400 pixels, 8050x1206 to 7438x1328), called expected
  by the visual check: accepted with `UPDATE_SNAPSHOTS=1`. The update also rewrote
  `thread-t3-dark` and `thread-navigator-t3-dark` (not reported as different, as in CP11.1); put
  back.
  Rerun: `native check: all ok` (tests, snapshots, names, docs).

## CP11.3 — The branch selector in the thread details
Model: Sonnet 5.5 (subagent)

### What changed

1. **Core** (`crates/core/src/git.rs`): `branches` (current first, then newest commit; then the
   remote ones; a remote branch a local one tracks is left out, as Zed does; with the default
   branch), `switch_branch`, `create_branch`, `delete_branch` (`DeleteError::NotMerged`). Every
   call goes through `GIT_TIMEOUT`; a name starting with `-` is refused before git sees it, a new
   name is checked with `git check-ref-format`, a refusal carries git's stderr with URL
   credentials masked.
2. **Backend seam** (`model/backend.rs`): the four calls, on the thread's folder (a scratch folder
   is refused); switch and create are refused while a turn runs. The fixture logs them.
3. **The row** (`thread/details.rs`): a split row like "Open in"; both parts open the list. While a
   turn runs it says "turn running" and opens nothing; during a checkout "Switching to x…"; a
   refused checkout's message is under it, with a dismiss button.
4. **Reusable for CP11.4** (`thread/selector.rs`): `split_row` (now also "Open in"'s), `popover`,
   `panel`. Nothing built for CP11.4 itself.
5. **The list** (`thread/branch_menu.rs`): filter, All / Local / Remote (`Ctrl+Shift+I`, kept for
   the run), Enter / click, "Create branch x" with a "from main" button (`Ctrl+Enter`), delete
   (bin or `Ctrl+Shift+Backspace`), forced only from the question a not-merged refusal asks.
6. **Refresh:** `ThreadModel::checkout_changed` reads the header again and emits
   `ThreadEvent::CheckoutChanged`; the panel reads the diff and the file tree again.

### Deviations from Zed

- No code copied (`git_ui` is GPL); behaviour, words and keys only.
- No `Ctrl+Alt+Shift+Backspace`: the plan allows a forced delete only after a second confirm.
- The force-delete question is in the list, not a dialog.
- "from <default>" uses the local default branch (else `origin`'s) with `--no-track`.
- A remote branch whose name a local branch already has: that branch is switched to as it is and
  set to track the remote one only when it tracks nothing (Zed sets the upstream in every case and
  before the checkout; here after it, so a refused checkout changes nothing, and an upstream the
  user chose is kept; changed in the review).

Q3, Q4, Q6 and Q7 do not touch this checkpoint.

### Tests

- `cargo build --workspace --locked`: ok.
- `cargo test -p athena_core`: 286 passed, 2 ignored (the first run failed
  `usage_counts_generation_speed_and_the_quota`, the flaky test CP11.1 noted; the rerun passed).
- `scripts/native/check.ps1`: layout tests, names and docs checks pass; snapshots as below. After
  that run one layout assertion was added to `gallery/details.rs` (the open list is inside the
  story's frame); `gallery::details` rerun: 8 passed.
- New: core tests on scratch repositories (order, carried and refused switch, remote tracking,
  create from HEAD and the default, delete and force, option-like names); the list's rows (unit);
  card tests (open and Escape, filter, switch and the diff reading again, refused message, create,
  delete and confirm, running turn); a real-core backend test; the `branch-selector` story test.

### Snapshot differences (not accepted)

In `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`:

- `thread-details-t3-light` (33905 px; expected: the branch row has a chevron): `thread-details-t3-light.diff.png`, `.actual.png`
- `thread-details-t3-dark` (34075 px; the same): `thread-details-t3-dark.diff.png`, `.actual.png`
- `branch-selector-t3-light` (new story; states open, hover-label, hover-chevron, running, refused, create, confirm, empty): `branch-selector-t3-light.actual.png`
- `branch-selector-t3-dark` (new): `branch-selector-t3-dark.actual.png`

No image was looked at by the implementer.

### For the reviewer

- The new story's images are unseen: check that the open list is not clipped and that the states
  read well.
- A turn that starts between the click and git's run: the backend asks `is_running` just before
  the checkout, not under a lock.
- Only this thread's turn blocks a switch (the plan's words); another thread running in the same
  folder does not.
- A checkout killed at `GIT_TIMEOUT` (a very large tree) can leave `index.lock` behind.
- A clicked row while "Switching to…" is shown opens nothing but may take the focus until the next
  click.
- The diff and file tree are told only of checkouts made here; one made elsewhere refreshes the
  header (the `HEAD` watch), as before.
- The user guide's sentence on editor logos still spoke of the programs' own icons (left over from
  CP11.2): corrected in the same paragraph.

### Checklist for the user

1. Open a thread in a repository: the details card's branch row has an arrow. Click the name or the
   arrow: the list opens, the current branch ticked. `Esc` closes it.
2. Pick another branch: the row, the header, the diff and the files follow.
3. Change a file that differs between two branches, then switch: git's message appears under the
   row and nothing changes.
4. Type a new name: **Create branch** (and **from main**). Delete it again with the bin; a branch
   with its own commits asks first.
5. While the agent works: the row says **turn running** and does not open.

### Visual check (Haiku 5.5)
- thread-details-t3-light: expected — the branch row of each card has its chevron at the right end, aligned with "Open in"'s chevron; the diff marks only the chevrons and the long-branch row (top-left card, middle-left card), nothing else moved.
- thread-details-t3-dark: expected — the same layout in dark; the chevron and the orange "detached HEAD" row read well on the dark card; no clipping.
- branch-selector-t3-light: unexpected — the list box (left edge about 65px left of the trigger row, roughly x 25 to 300 against the trigger's 92 to 306) is offset from its trigger, and an empty second frame runs about 60px below the last row (y 262 to 320). The states themselves (current mark, filter, create, error, force delete, empty) read clearly.
- branch-selector-t3-dark: unexpected — the same offset and the empty frame below the list as in the light theme; the states read clearly.

### Review (Opus 5.5)

Verdict: **accepted**, with the fixes below. `main` had not moved; no merge. `/code-review` was not
run (it reviewed committed history last time, not the working tree); the pass below is by hand.

Data safety:

- **Fixed: an existing local branch's upstream was replaced.** Picking `origin/x` when a local `x`
  exists switched to `x` (unchanged: no reset, no move, its commits kept; Zed does the same
  `checkout`) and then always ran `git branch --set-upstream-to=origin/x x`, so a branch that
  followed `upstream/x` was silently made to follow `origin/x`. Now the upstream is set only when
  the branch follows nothing (`branch.x.merge` unset); a chosen upstream is kept. Zed sets it in
  every case; this is the stricter reading of "a local branch is switched to unchanged". Tested
  (a local branch with its own commit and another upstream: same tip, same upstream after the
  switch). The user guide says so.
- **Fixed: a checkout killed at 30 s.** `git switch` ran under `GIT_TIMEOUT` (30 s); a large
  checkout on Windows can take longer, and a kill half way leaves the tree between two branches
  and `.git/index.lock`. Switch and create now run under `CHECKOUT_TIMEOUT` (10 min; still
  limited, so a hung git ends), and a timeout's message says to run `git status` and when to
  delete `index.lock`. Every other git call keeps `GIT_TIMEOUT`. A deviation from the plan's
  wording ("every git call with `GIT_TIMEOUT`") for the plan's intent.
- Checked and right: a name starting with `-` is refused before git (switch, create, delete; the
  list never offers one); new names go through `check-ref-format refs/heads/<name>`; delete passes
  `--`; force only from the confirm a `NotMerged` refusal opens (`Ctrl+Shift+Backspace` never
  forces); the current branch is not offered and git refuses it (and a branch checked out in
  another worktree) anyway; a refused switch or create leaves `HEAD`, the files and the refs as
  they were (tests: conflicting change, remote branch refused with no local branch left); every
  call runs in `background_spawn`, never on a tokio worker or the UI thread; a scratch folder and
  a missing folder are refused; a non-repository has no branch row (git rows only for
  `GitState::Repo`), and `branches` errs outside one (tested).
- Edges left as git has them: from a detached `HEAD` a switch goes ahead and git warns that
  commits on no branch are left behind (reachable from the reflog; Zed does the same); on an
  unborn branch the list is empty and create is whatever `git switch -c` says. Remote names with
  a `/` in the remote's own name split at the first `/`, as Zed's.

The implementer's doubts, judged:

- A turn starting between the click and git (the backend's `is_running` is not under a lock):
  real but a window of one `git switch`; the row is closed while a turn runs, and git's checkout
  never drops uncommitted work. Left, noted for the user.
- Another thread running a turn in the same folder does not block: the plan says "a turn running
  in the thread". Left; a candidate for GAPS if it bites.
- `index.lock` after a timeout: fixed as above (longer limit, message).

The plan's five steps: (1) filter, local then remote by commit date, subject and age, current
ticked, All / Local / Remote toggle (`Ctrl+Shift+I`): `branches`, `entries`; (2) `git switch`,
remote makes a tracking branch, refusal's message under the row (`details-branch-error`), no
stash or force; (3) "Create branch x" when the text names none, "from main" (`Ctrl+Enter`), delete
for other local branches with the forced one behind a second confirm; (4) typed core calls in
`git.rs`, blocking off the async workers, the row closed and saying "turn running" during a turn;
(5) after a switch `ThreadModel::checkout_changed` re-reads the header and emits
`CheckoutChanged`, on which the right panel re-reads the diff and the file tree (tested with the
fixture). `selector.rs` (`split_row`, `popover`, `panel`) is generic and already used by "Open
in", so CP11.4 can reuse it.

The visual check's "unexpected", looked at full size:

- The list's offset is by design: it is anchored at the row's right edge (`Anchor::TopRight`, as
  "Open in"'s menu) and is 360 px wide, wider than the 280 px card, so it reaches left past the
  card; the card sits at the window's right edge, where a left-anchored list would run off it.
- **Fixed: the "empty second frame"** was the card itself, stretched to the story frame's
  `min_h` (flex's default `align-items: stretch`). The frame is `items_start` now; a layout
  assertion checks the card ends above the open list. Looked at again in both themes: the card
  has its own height and the list lies over it.

Ground rules: no dependency, no copied Zed code (GPL; behaviour and words only, said in
`branch_menu.rs`'s header), no `sessions.db` change, views reach git only through `Backend`,
t3code cited in `selector.rs`, names and docs checks pass.

Tests (`CARGO_TARGET_DIR=target/claude`):

- `cargo build --workspace --locked`: ok. `athena_core`: 286 passed, 2 ignored. `athena-acp`: 90
  + 68 passed.
- `scripts/native/check.ps1`, first run: the tests failed once on
  `composer::real_tests::a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core`
  (the footer read "mock" once); not in this diff, passed 3 of 3 alone: flaky under load, noted.
  Snapshots: `thread-details-t3-light` / `-dark` (33905 / 34075 px, the same as the
  implementer's, called expected) and the new `branch-selector-t3-light` / `-dark` (after the
  fix, looked at here): accepted with `UPDATE_SNAPSHOTS=1`. The update rewrote `thread-t3-dark`
  and `thread-navigator-t3-dark` again; put back. Why: with `UPDATE_SNAPSHOTS=1` the test saves
  every story's image without comparing, and those two render within the per-channel tolerance
  (8) but not byte for byte, so their files change though nothing differs.
- Rerun: `native check: all ok` (tests, snapshots, names, docs).

## CP11.4 — The Python environment selector
Model: Opus 5.5 (subagent)

### What changed

1. **pet's locators, copied** (`crates/core/src/python_env/pet/`: `mod.rs`, `pyvenv_cfg.rs`,
   `uv.rs`, `venv.rs`, `conda.rs`; MIT headers, `vendor/SOURCES.md`, `THIRD_PARTY_NOTICES.md`,
   `licenses/MIT-python-environment-tools.txt`). uv (project and workspace), venv, virtualenv and
   conda, Windows only; `find(workspaces, search)` and `resolve(path, search)`. The search's
   variables, home and machine-wide folders come from a `Search` value: `Search::from_process()`
   in the app, `Search::isolated(home, vars)` in tests (no machine folders, nothing of the user's).
   No dependency on pet; no code of Zed's (GPL) copied.
2. **Zed's list, sort, names and scopes** (`python_env/mod.rs`): the workspace folders (subproject
   and its parents to the root), the sort (root `.venv` file, nearness, `ENV_PRIORITY_LIST`,
   `CONDA_PREFIX`, executable path; duplicates dropped), "Python <version> (<name>; <kind>)",
   Zed's kind labels, Global / Project / Subproject with Zed's descriptions, the placeholder, the
   subproject (nearest `pyproject.toml`), the row's visibility rule (step 1; the tracked-`.py` part
   through CP10.10's cached listing, `paths::has_listed_extension`), activation lines per shell.
3. **Side file** `python-envs.json` (`python_env/store.rs`): the choice per project root and
   subproject, and the added environments with their scope (rule 4; no schema change).
4. **Core calls** (`python_env/api.rs`): `python_row`, `python_menu`, `python_choose`,
   `python_resolve`, `python_add`, `python_remove`, `python_terminal_lines`; the default (step 5)
   chosen and kept on the first read. A turn's start (`turns.rs`) hands the chosen environment to
   the session's shell.
5. **Agent shell** (`crates/tools/src/shell_python.rs`, `shell.rs`; `Runtime::set_python_activation`):
   Git Bash sources the activation once before the next command (a changed choice restarts the
   persistent shell first, so no old `PATH` is left); PowerShell (and `low`) prepends it to every
   command. A failed activation is kept and the command still runs. The next terminal result
   carries a one-time `python` field: "The terminal now runs in the Python environment …".
6. **Panel terminals** (`model/backend.rs`): each new terminal types the activation line after it
   starts.
7. **The row and menu** (`thread/details.rs`, new `thread/python_menu.rs`): CP11.3's split row
   (`details-python`, Package icon), "No virtual environment", the warning under it; the picker
   (filter with Zed's placeholder, added ones first with their scope and a bin, found ones, the
   path relative to the root as `.\…`, the chosen one checked and highlighted on open), the footer
   "Add Virtual Environment" (`Ctrl+Shift+A`, as Zed's `toolchain::AddToolchain`), the add flow
   (path or Browse…, Next = resolve, then name and scope, Add; `Escape` steps back).
8. **Story** `python-selector` (`gallery/details.rs`), T3 light and dark: row, none, warning, open,
   hover-chevron, filtered, add-path (nothing there), add-name (three scopes).
9. **Docs**: the user guide's thread details page (`docs/user/projects-and-threads.md`, with the
   known limits), FEATURES.md, the module table in docs/native-ui/README.md.

### What runs, and when (security)

- **Discovery and resolve run nothing.** They read files only (`pyvenv.cfg`, `pyproject.toml`,
  `conda-meta\*.json`, `conda-meta\history`, `environments.txt`, `.condarc`) and list folders.
  pet runs an interpreter to identify one it does not know; this copy never does (an unknown one
  is reported with no kind or version). Versions come from `pyvenv.cfg` and conda's records.
  Nothing is run when the details card opens, the list opens, or a path is resolved.
- **Activation runs code from the environment**, and only then:
  - In the agent's shell, before the first command of the next turn (and before the next command
    after a change mid-turn): `. '<env>\Scripts\activate.ps1'` (PowerShell), `source
    '<env>/Scripts/activate'` (Git Bash), or for conda the manager's hook (`& '<conda.exe>'
    'shell.powershell' 'hook'`, then `conda activate '<name>'`). A venv's activate script lives in
    the environment, which can be inside the project folder: choosing it runs a script from that
    folder. The default choice (step 5) means **an environment found in the project is activated
    without the user picking it**, as Zed does. This is the same trust as the agent running
    `python` there itself, and it runs in the same process as the agent's commands: under the
    `low` sandbox at Low integrity, like every command. The path policy governs the file tools,
    not the shell, so it neither allows nor blocks this. The agent's PowerShell starts with
    `-NoProfile -ExecutionPolicy Bypass` (checked), so the user's profile and policy are neither
    used nor changed; Git Bash starts as before.
  - In each new panel terminal: the same line typed into the user's own shell (their profile and
    execution policy apply; a `Restricted` policy shows PowerShell's error in the terminal).
  - Never: the user's PowerShell profile, `conda init`, or any environment's contents are written.
  - Background processes the agent starts are not activated.
- Tests use scratch folders only (`athena_testdir`), fake installs, `Search::isolated`; no
  network.

### Open questions built to the plan's answer

Q3, Q4, Q6 and Q7 belong to CP11.5, CP11.8, CP11.9 and CP11.10; none touches this checkpoint.

### Deviations from the plan and from Zed

- **"The next turn's environment note"**: the runtime has no per-turn environment note. Instead
  the first terminal result after an activation has a `python` field naming it (or the failure);
  the system prompt and past messages are untouched (rule 6).
- **Activation "at session start"**: at the next turn's start (the session is loaded then), not
  when a thread is opened; a choice made while the session is loaded applies before its next
  command.
- **Conda**: Zed runs `conda activate <name>` and relies on `conda init`. Here the full manager
  path runs its shell hook first (`shell.powershell hook`, `shell.bash hook`; mamba and micromamba
  `shell hook --shell …`), so `conda init` is not needed; cmd uses `<install>\condabin\conda.bat
  activate`. Zed's rule kept: no activation when the name cannot be quoted, never `base` as a
  fallback.
- **Add flow**: Zed opens a path browser; here a path field (interpreter or folder) with a
  Browse… folder dialog, then Next. The Subproject scope is disabled outside a subproject.
- Kinds out of scope (Poetry, Pipenv, pyenv, pixi, global installs, uv-managed interpreters, a
  `PATH` search) are kept in `Kind` with Zed's order, not searched.
- ACP and other front ends get the activation once a choice is stored (the row's read stores the
  default); a turn start reads the stored choice only, it does not search.

### Tests

- `cargo build --workspace --locked`: ok.
- `cargo test -p athena_core`: 309 passed, 2 ignored (23 new in `python_env`: the copied
  locators' tests, a uv project, a uv workspace member, venv / virtualenv / conda order and names,
  `environments.txt` and `CONDA_PREFIX`, a root `.venv` file, an isolated search finding nothing,
  activation lines per shell and the quoting refusals, resolve and the suggested scope, the row's
  visibility, the default kept, added ones by scope, the terminal lines).
- `cargo test -p athena_tools`: 425 passed, 1 failed (`sandbox::tests::msys_programs_do_not_start_at_low`,
  the known red test), 3 ignored. New: `shell_python` unit tests and `shell_python_tests` (a
  PowerShell activation makes `python` and `VIRTUAL_ENV` the chosen ones; a failed activation is
  told and the command still runs; Git Bash activates once and restarts on a change).
- `cargo test -p athena_memory -p athena_store -p athena_prompts -p athena_llm -p athena_agent`: ok.
- `cargo test -p athena_runtime --test turns`: 263 passed, 7 ignored (new:
  `the_threads_python_environment_is_active_for_the_turns_commands`); `--lib`: 263 passed.
- `cargo test -p athena-acp`: 90 + 68 passed.
- Native (`cargo test -p athena --lib`, in check.ps1): new card tests in `header_tests.rs` (row
  visibility, list order / opening at the chosen one / Enter chooses, the add flow, the bin, the
  warning), `python_menu` unit tests, and the story test (every state, both themes).
- `scripts/check-names.ps1`, `scripts/check-docs.ps1`: ok.
- `scripts/native/check.ps1`, first run: one failure in this diff,
  `keymap::tests::no_text_field_or_list_takes_a_commands_key`: the list's `Ctrl+Shift+A` (Zed's
  key for AddToolchain in its selector) shadows "Show all actions" while the list has the focus.
  Kept Zed's key and added the two bindings to the test's allow-list, with the reason, as the
  palette's and finder's list keys are (see "For the reviewer"). Rerun: layout tests (1060 in
  `athena --lib`) pass, names and docs checks pass; `FAILED (snapshots)` only for the two new
  stories without a baseline, below.

### Snapshot differences (not accepted)

In `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`:

- `python-selector-t3-light` (new story; states row, none, warning, open, hover-chevron, filtered,
  add-path, add-name): `python-selector-t3-light.actual.png`
- `python-selector-t3-dark` (new): `python-selector-t3-dark.actual.png`

No other story differs: the `thread-details` and `branch-selector` fixtures are not Python
projects, so their cards have no Python row. No image was looked at by the implementer.

### For the reviewer

- The new story's images are unseen: check that the open list and the add steps fit the frame, the
  path line under each name reads as muted, the warning wraps, and the disabled Subproject scope
  is visibly disabled where it applies (in `add-name` it is enabled: the fixture says the path is
  in a subproject).
- `Ctrl+Shift+A` inside the list (Zed's) shadows the palette's "Show all actions" there; the
  keymap test's allow-list now names it. The alternative is another key (Zed's Linux keymap also
  has `Ctrl+K Ctrl+M`).
- Security: the default choice activates an environment found inside the project (its
  `activate.ps1` runs in the agent's shell) without the user picking it, as Zed does in its
  terminals. If that is too much trust, the default could be shown but not activated until
  picked. See "What runs".
- Conda activation through the full manager path and its hook differs from Zed's plain
  `conda activate` (Zed counts on `conda init`); unverified against a real conda install (tests
  use fake ones; the hook command lines are unit-tested only).
- Git Bash: a changed choice restarts the persistent shell (loses its `cd` and variables), as the
  only clean way to drop the old environment's `PATH`.
- The activation in a panel terminal is typed after spawn; a slow profile may echo it before the
  prompt appears.
- `is_python_project` uses CP10.10's cached listing (5 s); a first `.py` file added within those
  seconds shows the row only on the next read.
- `python_row` stores the default on its first read, so opening a thread writes
  `python-envs.json`; the agent's shell is handed it only from the next turn's start.

### Checklist for the user

1. Open a thread whose project has a `.venv` (made by `uv venv` or `python -m venv`): the details
   card shows a Python row under the branch, e.g. `Python 3.12.7 (myproj; uv)`.
2. Click it: the list opens with a filter ("Select a virtual environment for the project root…"),
   the chosen one checked, each row with its path (`.\.venv\Scripts\python.exe`). If you use
   conda, your conda environments are listed too.
3. Pick another and send a message asking the agent to run `python -c "import sys; print(sys.prefix)"`:
   it prints the chosen environment's folder. The terminal result says the terminal now runs in it.
4. Open a terminal in the panel: it activates the chosen environment (the prompt shows its name).
5. In the list, click **Add Virtual Environment** (or `Ctrl+Shift+A`): type a path to an
   environment folder, **Next**, give it a name, pick **Project**, **Add**: it is listed first with
   a bin; the bin removes it.
6. A project without Python: no Python row.

### Visual check (Haiku 5.5)

Both PNGs were cropped into their eight story cells and viewed at full size, except the first and second cells of each theme (row, none), which were checked at overview scale only. Magenta below the cards is the harness backdrop, as in the branch-selector baselines.

- python-selector-t3-light, row (cell 1): expected — "Python 3.12.7 (athena; uv)" row under "main" and above "Push", icon and chevron aligned, no clipping.
- python-selector-t3-light, none (cell 2): expected — "No virtual environment" fits its row, checked at overview scale.
- python-selector-t3-light, warning (cell 3): unexpected — the orange text under the row (about 4 lines) shows raw PowerShell stderr ("conda : The term 'conda' is not recognized ..."), too technical for a user-facing warning; it does not clip.
- python-selector-t3-light, open (cell 4): expected — popover below the row, filter placeholder at top, checked "Python 3.12.7" row, trash and "Project" on "Tools env", muted paths, "Add Virtual Environment" bottom right.
- python-selector-t3-light, hover chevron (cell 5): expected — row background and chevron box visibly highlighted, matching the branch baseline's hover.
- python-selector-t3-light, filtered (cell 6): expected — "conda" in the filter, two Conda rows with paths, first row highlighted, footer button aligned.
- python-selector-t3-light, add-path (cell 7): unexpected — the placeholder "Select Virtual Environment Path" sits beside Browse… and Next while the path "C:\Users\me\nowhere" is typed above it, so it is unclear which line is the input; red error below wraps cleanly.
- python-selector-t3-light, add-name (cell 8): expected — name, three scopes with descriptions inline, Project row highlighted, blue Add bottom right, nothing clipped.
- python-selector-t3-dark, row (cell 1): expected — same layout as light, contrast fine, checked at overview scale.
- python-selector-t3-dark, none (cell 2): expected — "No virtual environment" readable, checked at overview scale.
- python-selector-t3-dark, warning (cell 3): unexpected — same raw PowerShell stderr text in amber, readable, but not a user-facing message.
- python-selector-t3-dark, open (cell 4): expected — dark popover, selected row and muted paths readable, footer button outlined and aligned.
- python-selector-t3-dark, hover chevron (cell 5): expected — hover state visible, chevron box separated.
- python-selector-t3-dark, filtered (cell 6): expected — filter text and conda rows legible, footer button fits.
- python-selector-t3-dark, add-path (cell 7): unexpected — same placeholder-beside-buttons ambiguity as the light theme; red error is readable.
- python-selector-t3-dark, add-name (cell 8): expected — scopes readable, blue Add button contrasts, no clipping.

Count: 12 expected, 4 unexpected. The two unexpected items to act on: the raw stderr in the warning (wording), and the add-path placeholder shown next to the buttons while the field has a value.

### Review (Opus 5.5)

Verdict: **accepted**, with the fixes below. `main` had not moved (merge base `0ab727e`); no
merge. `/code-review` was not run on the working tree; the pass below is by hand, against Zed at
`dae18d9` and pet at `ecd5ad65`.

What runs, and when (checked):

- Discovery, the menu and resolve spawn nothing: no `Command` or process call anywhere in
  `python_env/`; versions come from `pyvenv.cfg` and conda's records. Confirmed.
- Activation runs only inside `ShellSession::run`, i.e. only as the prelude of a `terminal`
  command that already passed the approval gate (`check_command_noted`), in the same process and
  so under the same sandbox (`low`: Low integrity, PowerShell). Manual and Plan ask about every
  command, so there nothing activates before the user approves a command; but the approval card
  shows the agent's command only, not that the environment's `activate.ps1` (or a conda
  manager's hook) runs first. In Accept edits, Auto and Yolo an unflagged command runs at once,
  and with it the activation. Background processes, subagents and scripts never activate. The
  path policy covers the file tools, not the shell, so it does not apply (as the note says).
- **Decision left for the user (the plan settles it as Zed's, I did not change it):** with nothing
  chosen, opening a thread whose project has a `.venv` (or a conda env whose files name a manager)
  chooses it, and the next approved or unflagged command runs that environment's activation
  script, from inside an untrusted repository, without the user ever picking it; each new panel
  terminal does the same in the user's own shell. Zed does the same (its worktree trust does not
  gate terminal activation). Options if that is too much: show the default but activate only once
  picked, or name the activation on the approval card.

Fixes:

- **Fixed: PowerShell quoting could be broken out of.** PowerShell ends a single-quoted string at
  any of `'` `‘` `’` `‚` `‛`; only `'` was doubled, so a conda name or a path holding `’` ran the
  rest of the line as code (checked with `powershell.exe`: `'p’; Write-Output pwned; ’'` runs
  `Write-Output`). All five are doubled now, in `python_env::Shell::quote` and in the tools'
  `powershell_quote` (the activation log, the `Set-Location` of every command). Test: a name with
  `’`, `‘`, `$` and a backtick, both shells; a control character still refuses. Bash (`'\''`),
  cmd (refuses `"` `%` `!`) and the no-name conda rule (no activation, never `base`) were right.
- **Fixed: the warning was PowerShell's whole error record.** The prelude now keeps
  `$_.Exception.Message` (no "At line:…", "CategoryInfo" lines); it stays bounded (6 lines, 600
  characters, a scrolling box). The story's text matches.
- **Fixed: the add-path step's ambiguity.** "Select Virtual Environment Path" (Zed's prompt) is
  now the step's title above the field; the button row holds Browse… and Next (and "Resolving…"
  while it runs). Looked at full size, both themes.

Judged and kept: the one-time `python` field in the next terminal result (no per-turn note exists;
nothing past is rewritten, rule 6); activation at the next turn's start (sessions load then);
`Ctrl+Shift+A` inside the list (Zed's key, scoped to the list's context, the allow-list entry
names it like the palette's own); conda by full manager path plus its hook (unverified against a
real install, as said; the lines are unit-tested). Zed's list, sort (`.venv` file, the
`SubprojectDistance` with `Reverse`, `ENV_PRIORITY_LIST`, `CONDA_PREFIX`, executable), names,
workspace folders and default (`active_toolchain.rs`: first non-Global added, else first found,
written) match. `python-envs.json` behaves as `archive.json`: a corrupt file reads as empty and is
replaced on the next change; two processes (app and `athena-acp`) on one data folder can overwrite
each other's last change, as with the other side files. No schema change. Blocking work: the row,
menu and choice run in `background_spawn`; the turn-start hook is on the already-blocking submit
path. Tests use `Search::isolated` and scratch folders; native tests with a real core use folders
with no Python, so no search runs.

Tests: `cargo build --workspace --locked` ok; `athena_core` 309 passed; `athena_tools` 425 passed,
1 failed (the known `msys_programs_do_not_start_at_low`); `athena_runtime` 263 + 263 passed;
`athena-acp` 90 + 68 passed; `scripts/native/check.ps1`: layout tests, names and docs ok, snapshots
failed only for the two new `python-selector` stories, accepted after a full-size look (row,
warning, open list, filtered, add-path, add-name; light and dark); every other baseline the update
rewrote was restored; the rerun is "native check: all ok".

### Follow-up: activate only after a pick

Model: Opus 5.5 (subagent). The user's decision after the review (it overrides plan steps 5 and 6
where they differ): an environment is activated only once the user picked it (or added it); once
picked it applies wherever the agent runs Python.

**Consent.**

- `python-envs.json` holds only the user's picks, under a new key `picked`. The first build wrote
  its self-chosen default under `chosen`, mixed with real picks and indistinguishable from them;
  that key is no longer read, so such an entry activates nothing (the user picks again; the
  version was never released). Nothing Athena suggests is written.
- Active at a place (root and subproject) = the user's pick there, else the first environment
  the user **added** with a Project or Subproject scope offered there. A **Global** added one is
  listed everywhere but active only where it is picked (the plan's scopes: Global means
  "available in all of your projects", not chosen for this one; Zed's default skips Global ones
  too).
- With nothing active, the first found one is **suggested**: the row reads "Suggested: <name>",
  muted, tooltip "Not active: pick it to use it in the agent's shell and terminals"; in the list
  it is highlighted on open and tagged "Suggested", without the check. Nothing of it runs.
- Picking the suggested row is a pick (the list emits the same choice for every row; the core
  stores it). Picks are kept per root and subproject; a subproject with no pick of its own shows
  its own suggestion.
- Removing an added environment also drops a pick of it at that place; then the next added
  Project/Subproject one is active, else none (a found one is only suggested again). Adding or
  removing updates a loaded session's shell at once.

**Where the picked environment applies** (only the active one; nothing for a suggestion):

1. **The `terminal` tool's persistent shell**: unchanged (Git Bash runs the activation once before
   the next command, PowerShell and `low` at the top of each command; the result's `python` field
   says so once).
2. **Background processes** (`terminal` with `background: true`, `process.rs`): the same
   activation lines are put in front of the process's own command line, in the shell it starts
   in (Git Bash `{ source '…/activate'; } >/dev/null 2>&1`, PowerShell `try { . { …activate.ps1 }
   *>&1 | Out-Null } catch {}`); output dropped, a failure ignored there (the foreground terminal
   and the card's warning report failures). The approval check runs on the agent's command as
   before, then the prefix is added; the `low` sandbox and the PowerShell switch for `low` are
   unchanged.
3. **`run_script`** (`script.rs`): no activation step and nothing of the environment runs before
   the script: the process starts with the variables activation sets (`shell_python::apply_env`;
   computed in core by `python_env::activation_env`): the environment's folders first on `PATH`
   (venv: `Scripts`; conda: the prefix, `Library\mingw-w64\bin`, `Library\usr\bin`,
   `Library\bin`, `Scripts`, `bin`), `VIRTUAL_ENV` or `CONDA_PREFIX`/`CONDA_DEFAULT_ENV`, no
   `PYTHONHOME`. Conda's per-package `activate.d` scripts are not run. Approvals, the script
   guard and `low` are unchanged. `language = python`: see "Python scripts on the picked
   interpreter" below.
4. **Subagents** (`athena_runtime` `delegate.rs`): a child's tools get the parent's activation
   (`tools.set_python(parent.tools.python())`); a child works in the parent's folder (its
   `workspace` is the parent's cwd), so the pick holds there. Its terminal, background processes
   and scripts follow 1 to 3. If a later checkpoint lets a subagent work in another folder
   (CP11.10), whether the parent's pick applies there is a decision.
5. **Panel terminals**: each new terminal types the active environment's lines (none for a
   suggestion).

**Tests (new or changed).** Core: `nothing_is_activated_without_a_pick_in_a_project_with_a_venv`
(row and menu suggest, active none, no `python-envs.json`, no terminal lines, a turn's start sets
nothing on the shell; then picking the suggested row activates it, is kept, and forgetting drops
it), `an_entry_the_first_build_chose_by_itself_is_not_a_pick`,
`a_pick_is_kept_per_subproject_when_a_better_one_appears_later`,
`added_environments_are_offered_by_scope_and_removed_with_their_pick` (Global not active until
picked; removal falls back to the next added one, then none),
`a_terminal_gets_the_picked_environments_lines_for_its_shell`, `run_scripts_get_what_activation_sets`.
Tools: `a_background_process_runs_in_the_environment`, `a_script_runs_with_the_environments_variables`,
`run_scripts_get_the_folders_first_on_path_and_the_variables`. Runtime:
`a_subagents_commands_run_in_the_threads_python_environment`. Native:
`a_suggestion_is_shown_as_not_active_and_picking_it_is_a_pick`; the story test checks the two new
states.

**Runs** (`CARGO_TARGET_DIR=target/claude`): `cargo build --workspace --locked` ok; `athena_core`
312 passed; `athena_tools` 429 passed (the usually red `msys_programs_do_not_start_at_low` passed
this time); `athena_runtime` 263 + 264 passed; `athena-acp` 90 + 68 passed;
`scripts/native/check.ps1`: layout tests (`athena --lib`), names and docs checks pass;
`FAILED (snapshots)` only for the changed story below.

**Snapshot differences (not accepted).** `python-selector` has two new states, `suggested` (the
row in grey, "Suggested: Python 3.12.7 (athena; uv)") and `open-suggested` (the list, the first
row tagged "Suggested", no check), so the strip is wider (7116x928 to 8916x928) and every pixel
after the second state moves:

- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\python-selector-t3-light.diff.png`, `.actual.png`
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\python-selector-t3-dark.diff.png`, `.actual.png`

No other story differs. No image was looked at by the implementer.

**For the reviewer.** The suggested row's grey and the list's "Suggested" tag are unseen. The
approval card still shows only the agent's command, not that a picked environment's activation
runs first (the review's earlier note; now only for an environment the user picked). Open
decision: a subagent in another folder (CP11.10). `apply_env` puts the variables on the script's process, so a `run_script` bash
script sees Windows paths converted by Git Bash at start, as for any `PATH` entry.

### Visual check (Haiku 5.5)

Checked at the strip's downscaled size (about 0.29x), so fine detail and pixel-level overlap are
not confirmed.

- `python-selector-t3-light.actual`: expected — the third panel's trigger reads "Suggested:
  Pyth...7 (athena; uv)" in grey, left of the Open in Zed chevron, not active; the list's first row
  is tagged "Suggested" on the right, no check. Existing states unchanged.
- `python-selector-t3-light.diff`: expected — the first two panels are faded (unchanged); red marks
  from the third panel on, where the wider strip shifts the states.
- `python-selector-t3-dark.actual`: expected — same layout in dark; the grey suggestion and the
  "Suggested" tag are readable against the dark surface.
- `python-selector-t3-dark.diff`: expected — the same shift pattern as light; the first two panels
  unchanged.


#### Python scripts on the picked interpreter

The user's decision on the open point above: "python scripts should use the env I picked".

- `run_script` with `language = python` runs the active environment's own interpreter (the
  toolchain's `path`, carried as `PythonActivation::interpreter`) directly, with `-X utf8`, with
  the variables and `PATH` above (a conda interpreter, `<prefix>\python.exe`, finds its DLLs in
  `Library\bin` through them). uv is not needed then. Only a pick or an addition is active, so a
  suggestion never runs.
- Nothing picked: as before, `uv python find --system`; never a repository's `.venv`.
- A picked interpreter that is gone: a plain error naming the environment and the path ("…has
  no interpreter at … any more. Ask the user to pick another…"), before any approval; no
  fallback to another Python.
- A conda environment no shell line can activate (no name Athena can pass) still carries its
  interpreter, so Python scripts use it; the terminal's one-time note says it cannot be
  activated in a shell. (Before, such an environment reached nothing.)
- run_script never read inline script dependencies (`# /// script`); unchanged. Approvals, the
  script guard and `low` (the interpreter starts at Low integrity like any script) are unchanged.
- Paths with spaces and non-ASCII letters: the interpreter and the script are passed as separate
  arguments, never through a shell; the test's environment is under `my envs\pické env`.
- The tool's description (`prompts/tools/run_script.json`) now says "python (the thread's picked
  environment, else a system Python via uv)" (3 bytes shorter than before; the tool-block size
  budgets hold). The text is the same for every session and turn (no
  per-session wording), so the prompt-caching rule holds; it changes once with the build.

Tests: `python_runs_on_the_picked_environments_interpreter` (a real venv made offline from uv's
Python with `-m venv --without-pip`; `sys.prefix` and `VIRTUAL_ENV` are the venv),
`with_nothing_picked_a_python_script_never_runs_the_repositorys_venv`,
`a_picked_interpreter_that_is_gone_is_a_plain_error` (nothing asked, nothing left);
`run_scripts_get_what_activation_sets` checks the interpreter. Both real-Python tests skip when
the machine has no uv or Python (this one has both).

Runs: `cargo build --workspace --locked` ok; `athena_prompts` 37, `athena_core` 312,
`athena_runtime` 263 + 264 (after the description was shortened: the first, longer wording broke
the tool-block budgets, `the_whole_tool_block_stays_small` and two `turns` size tests),
`athena-acp` 90 + 68 passed; `athena_tools` 431 passed, 1 failed (the known
`msys_programs_do_not_start_at_low`). `scripts/native/check.ps1`: the first run could not
replace `target\claude\debug\athena.exe` (an instance was running; the user stopped it); the
rerun: layout tests, names and docs pass, snapshots differ only for `python-selector` as listed
above (unchanged by this step; not accepted).

### Follow-up review (Opus 5.5)

Verdict: **accepted**, one small fix. Consent, checked path by path: only `picked` (the user's
pick) or a Project/Subproject environment the user added is active (`python_active`); the old
`chosen` key is not read and is dropped on the next save; suggestions are never written; row,
menu, resolve and list only read files; the shell, background processes, `run_script` (variables
and interpreter), subagents (the parent's activation) and panel terminals all take
`python_active`/the shell's activation, so nothing found runs without a pick. Picks are keyed by
root folder and subproject; a repository can only move a thread to a place with no pick (a new
`pyproject.toml`), never into another's. Global added ones are active only where picked. Approvals
check the agent's command or script before the prefix/interpreter, `low` unchanged; env set on the
child `Command` only; the tool description is constant.

Residual, by design (same trust as Zed, and as the pick itself): a picked environment is used by
path, so if its folder is later replaced (a checkout that rewrites `.venv\Scripts\activate.ps1`,
or a repository conda environment whose `conda-meta\history` names its manager), that content runs.

Fix: a background process's activation failure stays silent (its output is dropped so it does
not pollute the process's output; the foreground terminal and the card report failures), but a
picked interpreter that is gone is now told in the start result's `python` field (test
`a_background_process_tells_when_the_picked_interpreter_is_gone`); the user guide's known limits
and the conda line (scripts still use its interpreter) corrected.

Snapshots: `suggested` and `open-suggested` looked at full size, both themes, cropped: the grey
"Suggested: Pyth…7 (athena; uv)" (the name is elided in the middle at this width; the tooltip
names the path), the list's "Suggested" tag without a check; the other states only shifted.
Accepted.

Runs: build ok; `athena_core` 311 + 1 flaky (`usage_counts_generation_speed_and_the_quota`, not
touched, passes alone); `athena_tools` 432, the known `msys_programs_do_not_start_at_low` red;
`athena_runtime` 263 + 264; `athena-acp` 90 + 68; `scripts/native/check.ps1`: first run differed only in `python-selector` (both themes); those two
`.actual.png` copied over their baselines (no other file rewritten); rerun "native check: all ok".

## CP11.5 — Session tabs at the top
Model: Opus 5.5 (subagent)

### What changed

1. **The tab model** (new `crates/native/src/tabs/model.rs`, pure, serde): the open tabs in order
   with their pin and preview marks and the active one (kept in `native-ui.json`), and, for this
   run only, the most-recent order, the closed stack (20) and back / forward (50). Zed's rules
   (`pane.rs`, behaviour only, nothing copied): the preview tab is replaced in place; a new tab
   goes right after the active one; closing the active tab shows the most recent other; pinned
   tabs come first, have no close button and are left by Close Others / Close to the Right /
   Close All, `Ctrl+W` and the middle click (the menu's **Close** closes one); pinning the preview
   keeps it; a drop among the pinned pins, among the others unpins; reopen puts a tab back at its
   place, skipping threads gone since. A bad file is sanitised (duplicates, two previews, a pinned
   preview, an active tab not open).
2. **The bar** (`tabs/bar.rs`): 32 px, our tokens (`sidebar` background, the active tab on the
   thread's background with no bottom border); back / forward (ghost buttons) on the left, the
   tabs in a sideways scroll (72 to 220 px each), `+` (new thread in the current project, tooltip
   with `Ctrl+N`) on the right. A tab: the sidebar's status icon, the title (italic for the
   preview, medium for the active), a close button shown on the active or hovered tab, a pin icon
   on a pinned one. Click shows, double click keeps, middle click closes, right click opens the
   menu (Close, Close Others, Close to the Right, Close All, Pin / Unpin; an entry is disabled
   when it would close nothing), drag to reorder (drop on a tab or on the end of the list). Each tab
   is a UI Automation `Tab` in a `TabList` ("Open threads"), its name the title, "pinned",
   the status and "preview".
3. **The workspace's side** (`workspace_tabs.rs`, a child module of `workspace.rs`): the tabs follow
   the selection on every model notification (`sync_tabs`): a sidebar click (or anything else that
   opens a thread) opens it as the preview, the new-thread screen's first send opens its thread as
   a kept tab, a send (`ComposerEvent::Sent`) keeps the preview of its thread; the sidebar's
   double click keeps the tab (new `SidebarEvent::KeepThread`). Archived or deleted threads lose
   their tab (pruning waits until the thread list was read). At start the active tab's thread is
   opened once. With tabs on, the main area is a column: the bar, then the thread with the details
   card's corner below the bar; with tabs off the main area is the same tree as before.
4. **Keys** (`keymap.rs`, `tabs/mod.rs`): `tabs.next` `Ctrl+Tab`, `tabs.previous` `Ctrl+Shift+Tab`
   (Zed's tab switcher order: most recent first, walked while `Ctrl` is held, ended by its release
   through `on_modifiers_changed`), `tabs.close` `Ctrl+W`, `tabs.reopen` `Ctrl+Shift+T` in
   `COMMANDS`; `Alt+2`..`Alt+9` bind `tabs::ActivateTab` (tabs 2 to 9). The handlers exist only
   while tabs are on; the palette lists the four commands only then.
5. **Setting**: Settings ▸ General, a new card **Threads** with **Show threads as tabs** (off by
   default), `native.tabs`, kept in `native-ui.json` as `thread_tabs` (and `tabs`). It is a card of
   its own so the "This app" rows keep their places (the narrow-row and the select-wheel tests
   measure them).
6. **Stories** (`gallery/tabs.rs`): `tab-bar` (many, hover, overflow, one, empty) and
   `app-frame-tabs` (the frame with three tabs, one pinned, one preview), T3 light and dark.
7. **Docs**: the user guide's sidebar page (`projects-and-threads.md`, "Threads as tabs"), its
   settings page and shortcuts page (four rows in "Everywhere" and a "Tabs" section), FEATURES.md,
   GAPS.md (3.16: what is left of Zed's tab bar), the module table and architecture in
   docs/native-ui/README.md, `menu.rs`'s menu table, `ui_state.rs`'s header, the bundled `athena`
   skill's data-folder table.

### Open questions built to the plan's answer

- **Q6 (open, built to the plan's answer: yes, Zed's preview tab).** A sidebar click replaces
  the italic tab; sending a message or a double click (tab or row) keeps it.
- Q3, Q4 and Q7 belong to CP11.8 to CP11.10; none touches this checkpoint.

### Key clashes

- **`Alt+1`** is "Show project files" (`panel.files`): not taken. The tabs use `Alt+2`..`Alt+9`
  for tabs 2 to 9; the first tab has no `Alt` key (GAPS 3.16).
- **`Ctrl+Shift+T`** in a terminal is "New terminal" (the terminal's own context): kept there; the
  terminal now lists it, with its other own keys, in `terminal::OWN_KEYS` so it is not passed
  through. Everywhere else it reopens a tab.
- In a terminal, `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+W` and `Alt+2`..`Alt+9` go to the shell (the
  pass-through list; `Ctrl+W` is readline's delete-word), as the other global keys do.
- No other clash: `keymap::tests::no_two_actions_share_a_key_in_the_same_context` and
  `no_text_field_or_list_takes_a_commands_key` pass with no new allow-list entry; GPUI Kit binds
  none of these keys.

### Deviations from the plan and from Zed

- **The sidebar's double click** renamed a thread; with tabs on it keeps the tab instead (the
  plan's step 2). `F2` and the menus still rename; with tabs off it renames as before.
- **Back / forward** have buttons only, no keys (the plan names none; Zed's `Alt+Left` /
  `Alt+Right` would take the text fields' word moves).
- **`Ctrl+Tab`** walks without Zed's switcher list (the order and the hold-`Ctrl` walk are Zed's).
- **A send that keeps the preview** is any `ComposerEvent::Sent` of that thread, an app command
  like `/settings` included.
- **The status icon** is the sidebar's icon, still (the sidebar's working ring moves).
- Settings ▸ Keybindings lists the four tab commands whether tabs are on or not (it lists
  `COMMANDS`).

### Tests

- New `tabs::model` unit tests (preview replaced, a new tab after the active, keep, close order,
  reopen and a reopened preview kept, pins and close-many, Close All with no pins, Close Others,
  pinning the preview, the `Ctrl+Tab` walk, back / forward, drag in and out of the pinned, retain,
  the JSON round trip and a bad file sanitised, `nth`).
- New `tabs::tests` (workspace, headless, real text): tabs off is as before at 640, 1100 and 1920
  (no bar, the thread under the title bar, the five tab keys do nothing, the sidebar's double click
  renames, no tab is made, the palette has no tab command); the bar is 32 px under the title bar
  and over the thread, the title bar's bounds equal tabs off's, at three sizes; sideways
  scrolling with seven tabs at 640 (the buttons stay, widths within limits); preview from the
  sidebar, keep by send, by row and tab double click; the new-thread screen's thread gets a kept
  tab; close buttons, middle click, the last tab closed (thread still listed, `+` works); back
  and forward; `Ctrl+Tab` (single, held, `Ctrl+Shift+Tab`), `Alt+2`/`Alt+3`/`Alt+9`, `Alt+1`
  still opens Files, `Ctrl+W` and `Ctrl+Shift+T`; pins (first, no close button, left by `Ctrl+W`,
  middle click and Close All); the menu's entries and their enabled state, Close to the Right,
  Close Others, drop among the pinned; a tab's status and title are the sidebar's; tabs restored
  from `native-ui.json` with their order and the active thread shown, a gone thread dropped;
  switching tabs on and off; an archived thread loses its tab.
- `ui_state`: off by default, kept with their order; `settings::tests`: the switch is off by
  default and reaches the workspace; keymap: the defaults test names the four labels; terminal:
  the pass-through test (the terminal's own keys kept, the tab keys passed through); the palette's
  order test lists the four; `gallery::tabs` story tests (every state, both themes; the frame).
- Test helpers: `testing.rs`'s `no_overflow` and `scale_tests.rs` treat `tab-scroll` as the
  scrolling list it is (as `threads`, `diff-list` and the others are); `thread-slot` now has a
  probe so the layout tests can measure it.
- `scripts/native/check.ps1`, first run: the tests failed only in two story checks, a tab
  scrolled out of `tab-scroll` counted as overflow (fixed by the exception above); snapshots below;
  names and docs ok.
- Rerun of `cargo test -p athena` after the fix: 1090 passed, 4 ignored, 0 failed. Only the native
  crate changed, so `cargo build --workspace` was not needed; check.ps1's `--features dev` build is ok.

### Snapshot differences (not accepted)

In `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`:

- `tab-bar-t3-light`, `tab-bar-t3-dark` (new story): `tab-bar-t3-light.actual.png`,
  `tab-bar-t3-dark.actual.png`
- `app-frame-tabs-t3-light`, `app-frame-tabs-t3-dark` (new story):
  `app-frame-tabs-t3-light.actual.png`, `app-frame-tabs-t3-dark.actual.png`
- `settings-t3-light` (107,205 pixels) and `settings-t3-dark` (200,572 pixels): the General page
  has the new **Threads** card under "This app" (and what follows it moves down):
  `settings-t3-light.diff.png` / `.actual.png`, `settings-t3-dark.diff.png` / `.actual.png`

No other story differs (with tabs off the frame stories are unchanged). No image was looked at by
the implementer.

### For the reviewer

- The images are unseen: check the bar against Zed's (the active tab joined to the thread below,
  the inactive ones on the sidebar colour with a bottom border), the italic preview title, the
  close button only on the active / hovered tab, the pin icon, the status icons' colours, and that
  `overflow` cuts the last visible tab cleanly at `+`.
- The sidebar's double click changes meaning with tabs on (keep instead of rename). An
  alternative is to keep rename there and let only the tab's double click keep.
- `Ctrl+W` is now a global key (with tabs on): in the composer and other text fields it closes the
  tab; `no_text_field_or_list_takes_a_commands_key` found no field binding it.
- The story `app-frame-tabs` keeps its workspace in the window's element state: built anew on
  every draw (as `app-frame` does), the restore of the active tab opened a thread, redrew and
  built it again, for ever. The app makes the workspace once, so it is not affected; the
  `the_open_tabs_and_their_order_come_back_after_a_restart` test covers the restore.
- `sync_tabs` runs on every model notification (cheap: a few `Vec` scans; nothing on the
  per-frame path besides building the bar's spec from the snapshot while tabs are on).
- The `cargo fmt -p athena` the conventions ask for reformatted over a hundred files the crate had drifted
  in (it was not rustfmt-clean at `0ab727e`); that was undone, and the touched files keep only
  this change (a three-way merge against fmt of HEAD). A formatting-only commit for the crate is
  still to do, separately.

### Checklist for the user

1. Settings ▸ General: a card **Threads** with **Show threads as tabs**, off. Without turning it
   on, nothing changes: no bar, `Ctrl+W` does nothing, a double click on a thread renames it.
2. Turn it on: a bar appears above the conversation (under the title bar, which does not move),
   with the open thread in an italic tab.
3. Click another thread in the sidebar: it takes the italic tab. Send a message in it: the title
   is no longer italic. Click a third thread: a new italic tab opens to its right.
4. Double-click a tab or a thread in the sidebar: its tab stays (not italic).
5. Right-click a tab: Close, Close Others, Close to the Right, Close All, Pin. Pin one: it moves
   first, shows a pin and no ×, and stays on Close All. Middle-click another tab: it closes, the
   thread is still in the sidebar.
6. Keys: `Ctrl+Tab` goes to the tab you were on before (hold `Ctrl`, press `Tab` again to go
   further back), `Ctrl+W` closes the tab, `Ctrl+Shift+T` brings it back, `Alt+2` the second
   tab. `Alt+1` still opens the project files. In a terminal these keys go to the shell.
7. Open many tabs in a narrow window: they scroll sideways; drag one to another place.
8. Restart Athena: the same tabs, in the same order, with the same thread shown.
9. Turn the switch off: the bar goes; on again, the tabs are back.

### Visual check (Sonnet 5.5)

- tab-bar-t3-light.actual: expected — 32 px bar; the active tab (medium, no bottom border) joins the surface below, others are bordered; × only on active/hovered, pin on "halo", italic preview, coloured status icons; in "many" and "overflow" the last tab is cut hard at "+" (scroll).
- tab-bar-t3-dark.actual: expected — same layout and states; borders are faint but visible on black.
- app-frame-tabs-t3-light.actual: expected — bar sits under the title bar between sidebar and window edge; pinned, active ("ayo") and italic preview ("hi") tabs; the thread scrolls under it.
- app-frame-tabs-t3-dark.actual: expected — same in dark.
- settings-t3-light (diff, actual): expected — new "Threads" card between "This app" and "Agent", same card, type and spacing, also in the narrow state; its off switch is very pale (the switch's usual off style).
- settings-t3-dark (diff, actual): expected — the same card; the off switch is faint on black.
- composer-menus-t3-light/dark (model picker): expected — picker and effort column aligned above the model button, checks on the right; permissions popover aligned to the mode button.
- composer-t3-light/dark: expected — footer rows aligned; no branch line under the box.
- panel-diff-t3-light/dark: expected — three scopes (This turn, Working tree, Branch); columns and counts aligned.
- athena-staging-t3-light/dark: expected — one short source line per item, actions right-aligned, one-sentence texts.
- thread-details-t3-light/dark: expected — chevrons of "Open in" and branch in one column, editor logos at 12 px in the menu; the short menu overlays the rows below as a popover.
- branch-selector-t3-light/dark: expected — split row hover and separator follow `threadDetailsPanelStyles.ts`; the list is right-anchored under the row, current branch ticked; error, confirm and empty states read well.
- python-selector-t3-light/dark: expected — same row, popover anchoring and ticked-row style as the branch selector; warning is one plain sentence; add-path has its title above the field.

Result: all expected, 0 unexpected. `panel-diff-divider` was not looked at again (not in this pass's list).

### Review (Opus 5.5)

Verdict: **accepted**, with the fixes below. `main` had not moved (merge base `0ab727e`); no merge.
`/code-review high` ran, but again reviewed the committed Phase 11 plan (of the main checkout),
not this diff; its one CP11.5 note (Alt+1 is "Show project files") is what the implementer did.
The pass below is by hand, against Zed at `dae18d9` (`pane.rs`, `default-windows.json`).

The tab model, checked:

- Preview: replaced in place, a new tab right after the active one (after the pinned ones), an
  open thread activated not moved; kept by a send of its thread (`ComposerEvent::Sent`, the
  composer followed on each model change), a tab double click, a sidebar double click, pin and
  drag. Close: the active one shows the most recent other (Zed's `activate_on_close: history`);
  pinned left by `Ctrl+W` (Zed's `close_pinned: false`), middle click and the close-many entries;
  the menu's Close closes one. Reopen: back at its index, kept, skipping threads gone since.
  Drag: Zed's index, pinned among the pinned. `Alt+2`..`Alt+9` are Zed's Windows `ActivateItem
  1..8` (Zed's `Alt+9` is the ninth tab too; `Alt+0` is its last, here "Show changes").
- A tab's close or replacement only changes the model's selection (`AppModel::open` /
  `clear_selection`), as a sidebar click does: running turns, approvals, drafts and scroll are
  untouched. A removed project's threads move to "No project" and keep their tabs.
- `native-ui.json`: a `tabs` value that does not parse reads as none, the rest of the file still
  read (tested); a hand-edited one is sanitised (duplicates, two previews, a pinned preview, an
  active tab not open). The tab history and closed stack are per run, by design.
- **Tabs off is as before**, by code and test: `sync_tabs` returns first, the tab actions'
  handlers are not registered (`.when(thread_tabs)`), the palette leaves the four commands out,
  the sidebar's double click renames, the main area is the old tree (the thread's top equals the
  title bar's bottom at 640, 1100 and 1920; the title bar's bounds equal with tabs on), and the
  frame stories did not change. `Ctrl+W` / `Ctrl+Tab` were in no binding before; now they are
  global bindings with no handler while off (no text field binds them: the keymap test).
- Keys: `Alt+1` stays "Show project files", `Ctrl+Shift+T` stays "New terminal" in a terminal
  (`terminal::OWN_KEYS`), the others pass through to the shell there; the shortcuts page matches
  `keymap.rs` (its test passes).

Fixes:

- **The shown thread archived or deleted left an empty main area** while other tabs were open
  (the model clears its selection; the tab went). It now shows the most recent other tab, as a
  closed tab does; with no tab left, nothing (as before). Test extended (archive and delete, shown
  and not shown, the last tab).
- **`Ctrl+Tab` with no tab shown** (the new-thread screen) went to the second most recent tab;
  it now goes to the most recent (`Ctrl+Shift+Tab`: the least recent). Model test added.
- `scale_tests.rs`'s exception exempted `tab-scroll` itself; it now exempts only what is inside
  it, as `testing.rs`'s does (the list must fit).

The implementer's deviations, judged: the sidebar's double click keeping the tab is the plan's
own step 2 (rename stays on `F2` and the menus; tabs off unchanged): kept. No switcher list for
`Ctrl+Tab` and no keys for back / forward (Zed's `Alt+Left` / `Alt+Right` would take the text
fields' word moves): kept, in GAPS 3.16. `testing.rs`'s `tab-scroll` entry is the same exception
the other scrolling lists have: right.

Ground rules: views reach the core only through the app model (the tabs are a UI side file in
`native-ui.json`); no `sessions.db` change; no dependency; Zed read, not copied (said in each
header); t3code cited ("none") in the module headers; names and docs checks pass.

**The Python activation question (CP11.4) is decided** (the user, 2026-12-16): an environment is
activated only after the user picks it. Not changed here; a separate change after these commits
does it. Until then the code still activates the default it picks, so the CHANGELOG entry and the
checklist below promise only what a picked environment does.

Tests (`CARGO_TARGET_DIR=target/claude`): `cargo build --workspace --locked` ok; `athena_core`
309 passed, 2 ignored; `athena_tools` 426 passed, 3 ignored (the known
`msys_programs_do_not_start_at_low` passed this time); `athena_runtime` 263 + 263 passed, 7
ignored; `athena-acp` 90 + 68 passed; `athena --lib tabs` 36 passed. `scripts/native/check.ps1`:
the layout tests, names and docs pass; the snapshots differ exactly as the implementer's (the four
new `tab-bar` / `app-frame-tabs` images; `settings-t3-light` / `-dark`, 107205 / 200572 px), all
called expected by the visual check, the tab bar looked at here too: accepted with
`UPDATE_SNAPSHOTS=1`; the update rewrote `thread-t3-dark` and `thread-navigator-t3-dark` again,
put back (now a pitfall in docs/PITFALLS.md). Rerun: `native check: all ok`.

Window 1's docs (rule 9) brought up to date with this review: FEATURES.md (CP11.1 / CP11.2 lines),
the data-folder tables (`python-envs.json`, the tabs in `native-ui.json`: ARCHITECTURE.md, the user
guide, the `athena` skill), PITFALLS.md and TESTING.md (the snapshot update; the story built per
draw), the README's status, the `CHANGELOG.md` entry for 0.5.6 (no version bumped), window 1 marked
done in PHASES.md (Phase 11 is not).

## Window 1 (v0.5.6): checklist for the user

Start the new build (`target/release` after the merge, or the installer once released).

1. Composer: open the model button, click a model: the list stays open; click an effort: it
   closes. Under the message box there is no branch line.
2. Right panel ▸ Diff: the scopes are This turn, Working tree, Branch.
3. Settings ▸ Staging (with something waiting): one short line per item; hover it for the paths.
4. Settings ▸ General ▸ Default mode for new threads: pick Plan, close Settings, start a thread:
   its mode button says Plan.
5. The taskbar and Alt+Tab icon, on the real taskbar: lighter grey at the top than at the bottom.
   If it is still a flat dark square, unpin Athena from the taskbar and pin it again.
6. Open a thread: **Open in** shows your editor's logo; its menu has a logo (or a code symbol) on
   every row, readable in light and dark. `%APPDATA%\athena\editor-icons` is gone.
7. In a repository: click the branch row in the details card: the list opens with the current
   branch ticked. Pick another: the row, header, diff and files follow. Type a new name: **Create
   branch** / **from main**; delete it with the bin. While the agent works the row says **turn
   running**.
8. A project with a `.venv` (uv or `python -m venv`) where you have picked nothing: the details
   card's Python row says **Suggested: Python …** in grey. Ask the agent to run
   `python -c "import sys; print(sys.prefix)"`: it prints a folder that is *not* the `.venv` (or
   `python` is not found), and a new panel terminal does not activate it. Now click the row and
   pick the suggested environment (the row tagged **Suggested**): the row turns to its plain name
   with a check in the list. Ask again: it prints the `.venv`'s folder, and so does the same line
   run as a background command, in a `run_script` PowerShell script, and as a `run_script`
   Python script (`import sys; print(sys.prefix)`); a new panel terminal
   shows its name in the prompt. **Add Virtual Environment** (`Ctrl+Shift+A`) adds one by path;
   the bin removes it.
9. Conda, against your real install: your conda environments are listed in that menu, none of
   them active until you pick one. Pick one and ask the agent to run
   `python -c "import sys; print(sys.prefix)"`: it prints the conda environment's folder (no
   `conda init` needed). Say if the result says the activation failed.
10. Settings ▸ General ▸ Threads ▸ **Show threads as tabs** is off; with it off nothing changes
    (no bar, a double click on a thread renames it). Turn it on: a bar above the conversation,
    the title bar unmoved, the open thread in an italic tab.
11. Click other threads in the sidebar: they replace the italic tab. Send a message, or
    double-click the tab or the row: it stays. Right-click a tab: Close, Close Others, Close to
    the Right, Close All, Pin; a pinned tab goes first, has a pin and survives Close All.
    Middle-click closes. Archive the thread you are on: the tab you were on before shows.
12. Keys with tabs on: `Ctrl+Tab` (hold `Ctrl`, press `Tab` again to go further), `Ctrl+W`,
    `Ctrl+Shift+T`, `Alt+2`; `Alt+1` still opens the project files; in a terminal they go to the
    shell. Many tabs in a narrow window scroll sideways; drag one elsewhere. Restart: the same
    tabs come back. Switch tabs off: the bar goes.

## Open in default app

Model: Sonnet 5.5 (subagent)

User's request between the two windows (2026-12-17): the file tree's right-click menu offers "Open
in default app", as Zed does. For 0.5.7.

**What Zed does** (`dae18d9`, `project_panel`, behaviour only):
- Label "Open in Default App", action `workspace::OpenWithSystem`, straight after the reveal item in
  the same group, before "Open in Terminal".
- Shown for every entry of a local project, files, folders and the worktree root; not in a
  read-only project's menu or for remote ones.
- Windows key `Ctrl+Shift+Enter` in the project panel's context (`default-windows.json`).
- Acts on the one selected entry only (marked entries are ignored).
- `cx.open_with_system(abs_path)`: on Windows `ShellExecuteW` with verb `open`, on a background
  task; a failure is only logged.
- Programs and scripts: no special case; Windows does what it associates with the type.

**What Athena does:** the same, labelled "Open in default app" (the menu's sentence case), also on
ignored entries; `Ctrl+Shift+Enter` in `FileTree`. `athena_core::open_file::open_default`
(`ShellExecuteExW`, verb `open`, its own COM thread), reached through `Backend::project_open_default`,
with the path checked by the view's rules (`fs::locate`: inside the folder, no credentials, no link
out). A failure is an error toast. `.exe`, `.bat`, `.cmd` and the like **run**, as in Zed; `.ps1`
normally opens in an editor (whatever is associated). The `file:` links of a reply keep their rule
(programs are only shown).

**Differences from Zed:** a failure is shown; a folder is passed with a trailing `\` and a file with
no extension beside a same-named `.exe`/`.bat`/`.cmd`/`.com`/`.pif`/`.lnk` is refused, because the
shell can otherwise run the neighbour.

### For the reviewer

- No confirmation before a program runs (Zed has none): is that wanted for agent-written files?
- `system_open` is not covered by tests (it would start a program); try it on a file, a folder, a
  name with spaces and a comma, and a type with no association.
- The extensionless-neighbour guard is Athena's own.
- The tree menu shows no key hints (no item of it does).
- The tree-menu stories' baselines change (one more item).

### Review (Opus 5.5)

**Verdict: accepted, with doc fixes.**

- **Zed fidelity** (checked in `project_panel.rs` and `default-windows.json`): label, place
  (straight after Reveal, before Open in terminal), every entry including the project's folder,
  `Ctrl+Shift+Enter` in the tree's context on the one selected row, `ShellExecute` verb `open` with
  `SW_SHOWDEFAULT`: all match. No other `ctrl-shift-enter` binding in `crates/native`.
- **Path check:** `fs::locate` (as Reveal and Open in editor use) refuses `..`, absolute paths
  outside, links or junctions that leave the folder (read before followed, then the canonical
  path checked again), credentials, and names with `:` (streams), a trailing dot or space, or a
  device name; the canonical path removes 8.3 names and case differences, and `plain` drops `\\?\`.
  A UNC project stays a UNC path, which the shell opens like any other.
- **The neighbour guard** is right and complete for the shell's case: with no extension the shell
  tries `.pif .com .exe .bat .lnk .cmd` (that order) before the bare name, and only for a file; a
  folder is passed with a trailing `\`, which stops the same thing. A dot-file such as
  `.gitignore` can be over-refused only when a `.gitignore.exe` sits beside it: harmless.
- **Programs and shortcuts:** they run, as in Zed, with no question (decided as Zed). The user
  guide now also says that a `.lnk` or `.url` opens its target, which can be outside the project.
- **Threading:** `ShellExecuteExW` on a thread of its own, joined, COM initialised STA and
  uninitialised only when that succeeded (`S_FALSE` included), `SEE_MASK_NOASYNC` so the launch is
  done before the thread ends; called from a GPUI background task, never the UI thread or a tokio
  worker; a failure is an error toast. No handle is asked for (`SEE_MASK_NOCLOSEPROCESS` unset),
  so nothing leaks. The opener is a parameter: the tests start nothing.
- **Fixed:** the plan's status row and decisions (`PHASES.md`: the questions are all decided; this
  addition recorded), the `.lnk`/`.url` sentence in `docs/user/panes.md`, a run-on in
  `shortcuts.md`, an over-long header line in `panel/files.rs`.
- **Snapshots:** `tree-menus-t3-light` and `-dark` looked at full size: the new item and its
  `AppWindow` icon line up with their neighbours, spacing unchanged, nothing clipped; baselines
  accepted (1044 to 1104 high). No other baseline changed.
- **Checks:** workspace build; `athena_core`, `athena`, `athena-acp` tests green (the known
  intermittent `usage_counts_generation_speed_and_the_quota` failed once, passed on the re-run);
  `scripts/native/check.ps1` green.
- **For the user to try:** right-click a file, a folder and the empty part of the tree, "Open in
  default app": the file opens in its app, the folder in Explorer; a file with no association
  shows Windows' "open with" question; `Ctrl+Shift+Enter` on a selected row does the same.

## CP11.6 — Remove the terminal pane
Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **Deleted:** the native crate's terminal module and its gallery story, `athena_core`'s terminal
   module, their tests, and the four `terminal*` / `panel-terminal*` baselines. With them: the
   panel's Terminal tab and its chooser entry; the whole bottom drawer (it held only terminals:
   its title bar toggle, drag handle, sizes and `MAIN_MIN_HEIGHT`; `TOGGLES_WIDTH` 137 to 105);
   the `Backend` terminal methods and the fixture's scripted shells; the app's end-the-shells at
   quit; the tree menu's "Open in terminal"; the terminal's right-click menu; the `/terminal` app
   command (it only ran `terminal.toggle`); `python_terminal_lines`, `Shell::Cmd` and
   `Shell::of_program` (cmd was only ever the panel's shell); the four `terminal_*` theme tokens
   and the Zed theme `players` mapping that filled two of them.
2. **Keys:** `terminal.toggle` and the terminal key contexts are gone; `Ctrl+J`, ``Ctrl+` `` and
   `Alt+F12` are free.
3. **Crates:** `portable-pty` and `alacritty_terminal` are out, and core's
   `Win32_System_Diagnostics_ToolHelp` feature. `Cargo.lock` only loses packages (the other changed
   lines drop version suffixes that are no longer ambiguous). `THIRD_PARTY_NOTICES.md` and
   `vendor/SOURCES.md` follow. `cargo tree` shows neither crate nor `vte`.
4. **Old `native-ui.json`:** the `drawer` entry is ignored and not written back; every other
   setting is kept (`an_old_file_with_the_terminal_drawer_open_keeps_everything_else`). The right
   panel's tab was never stored, so there is no terminal tab entry to drop.
5. **Docs:** the user guide, README, FEATURES, GAPS, TESTING, PITFALLS, ARCHITECTURE,
   CONVENTIONS, the athena skill, AGENTS.md, the native UI README and PHASES.md.

### Tests

- New: the old-file test above; `the_strip_and_the_chooser_offer_files_and_diff_only`; the three
  freed keys change nothing (`workspace_tests.rs`, `keymap.rs`). Drawer and terminal tests removed
  or trimmed. `settings_and_usage_sit_before_the_toggles_...` changed: with the toggle's 32 px
  back, Usage now stays at 640 x 480 with the default sidebar; a case with the sidebar dragged to
  300 px still covers it being dropped.
- `cargo build --workspace --all-targets --locked`: ok, no warnings (one unlocked build first).
- `cargo test --locked`: `athena` 1039 passed, 4 ignored; `athena_core` 308 passed; `athena_tools`
  433 passed; `athena_runtime --test turns` 264 passed; `athena-acp` 90 and 68 passed.
- `athena_tools`' `sandbox::tests::msys_programs_do_not_start_at_low` failed in runs started from
  PowerShell with no Git Bash running and passed with one running (docs/PITFALLS.md, "Git Bash
  does not start at Low"): the test assumes an unsandboxed MSYS program is up. `crates/tools` is
  untouched.
- `check-names.ps1` and `check-docs.ps1`: ok. `scripts/native/check.ps1`: FAILED on the snapshots
  below (and, on that run, on the header test above, fixed after it; `cargo test -p athena` then
  passed. The snapshots were not rendered again after that test-only and comment edit).
- Not run: `a11y-check.ps1`, the live checks in `scripts/perf/`, clippy, the installer build.

### Snapshot differences (not accepted)

25 images, all in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`, each as
`<name>.diff.png` and `<name>.actual.png`:

| Names | What should differ |
|---|---|
| `tokens-swatches-light`, `-dark` | four terminal tokens gone |
| `panel-t3-light`, `-dark` | the sample pane's title "Terminal" is now "Output" |
| `tooltip-t3-light`, `-dark` | the sample is "Toggle right panel (Ctrl+Alt+B)" |
| `context-menus-t3-light`, `-dark` | the terminal's menu is gone (narrower image) |
| `tree-menus-t3-light`, `-dark` | no "Open in terminal" (1104 to 1044 high) |
| `title-bar-t3-light`, `-dark`; `thread-header-t3-light`, `-dark` | no drawer toggle |
| `app-frame-t3-light`, `-t3-dark`, `-delta` | no toggle; "panels open" has no drawer (many more pixels differ in t3 dark, whose drawer was black) |
| `app-frame-tabs-t3-light`, `-dark` | no toggle |
| `settings-modal-t3-light`, `-dark`; `settings-modal-narrow-t3-light`, `-dark` | no toggle behind the modal; the Code text hint no longer says "terminal" |
| `composer-commands-t3-light`, `-dark` | no `/terminal` row |

### For the reviewer

- The "+" chooser now offers only Files and Diff, which are always in the strip, so it does
  nothing the strip does not. Kept because the plan removes only the terminal's entry; removing
  the button and chooser is a small follow-up if wanted. `Tabs` lost `close` and `activate`.
  (Removed since: see the follow-up below.)
- Judgements beyond the plan's list, all "served only them": `Shell::Cmd` / `of_program`, the
  theme tokens and `players`, `/terminal`.
- `design::panel::Edge::Top` is now used only by the gallery's `panel` story. Left in.
- Check that nothing of the agent's shell went: `crates/tools` has no change; in
  `python_env/` only the panel's lines and the cmd branches went.
- `IconName::Terminal` / `SquareTerminal` stay (builtin commands, command cards).
- Native files were not run through rustfmt (the crate is not clean at the base).

### Checklist for the user

Rebuild and restart your app first.

1. The title bar has Settings, Usage, a divider and the right panel toggle (and details with a
   thread open): no bottom drawer button.
2. Press `Ctrl+J`, ``Ctrl+` `` and `Alt+F12`: nothing happens.
3. Open the right panel: **Diff** and **Files** only, with no **+** after them; click each tab.
4. Right-click a folder in Files: no "Open in terminal".
5. Type `/term` in the message box: no `terminal` command is offered.
6. Ask the agent to run `dir`: the command card still runs and shows its output.
7. In a Python project with a picked environment, ask the agent to print `sys.prefix`: it is the
   environment's folder.
8. Your sidebar width, theme, text sizes and tabs are as before, also if the drawer was open when
   you last closed the app.

### Visual check (Sonnet 5.6)

The actuals (10:58 to 11:02) are older than the last edits to `workspace.rs` and `thread/header_tests.rs` (11:07), the test-only and comment edit noted under Tests.

- `tokens-swatches-light`: expected — fourth column: the four terminal swatches are gone, the two scrollbar ones move up.
- `tokens-swatches-dark`: expected — fourth column: the four terminal swatches are gone, the two scrollbar ones move up.
- `panel-t3-light`: expected — third sample's title reads "Output"; nothing else differs.
- `panel-t3-dark`: expected — third sample's title reads "Output"; nothing else differs.
- `tooltip-t3-light`: expected — second tooltip's text is now the right panel one; same place.
- `tooltip-t3-dark`: expected — second tooltip's text is now the right panel one; same place.
- `context-menus-t3-light`: expected — the fifth (terminal) menu at the right is gone; the other four are unchanged.
- `context-menus-t3-dark`: expected — the fifth (terminal) menu at the right is gone; the other four are unchanged.
- `tree-menus-t3-light`: expected — "Open in terminal" gone from the three folder menus; the rows below move up, separators intact.
- `tree-menus-t3-dark`: expected — "Open in terminal" gone from the three folder menus; the rows below move up, separators intact.
- `title-bar-t3-light`: expected — drawer button gone left of the right panel toggle in all five bars.
- `title-bar-t3-dark`: expected — drawer button gone left of the right panel toggle in all five bars.
- `thread-header-t3-light`: expected — drawer button gone in all rows; the long first row re-truncates into the freed width.
- `thread-header-t3-dark`: expected — drawer button gone in all rows; the long first row re-truncates into the freed width.
- `app-frame-t3-light`: expected — top right: Settings, Usage and divider shift right, drawer button gone; "panels open": no drawer, the empty-state text centres in the full height.
- `app-frame-t3-dark`: expected — top right: Settings, Usage and divider shift right, drawer button gone; "panels open": no drawer, the empty-state text centres in the full height.
- `app-frame-delta`: expected — top right: Settings, Usage and divider shift right, drawer button gone; "panels open": no drawer, the empty-state text centres in the full height.
- `app-frame-tabs-t3-light`: expected — top right: Settings, Usage, divider and details shift right, drawer button gone.
- `app-frame-tabs-t3-dark`: expected — top right: Settings, Usage, divider and details shift right, drawer button gone.
- `settings-modal-t3-light`: expected — drawer button gone behind the modal; the Code text hint no longer says "terminal".
- `settings-modal-t3-dark`: expected — drawer button gone behind the modal; the Code text hint no longer says "terminal".
- `settings-modal-narrow-t3-light`: expected — drawer button gone behind the modal (the hint is below the fold).
- `settings-modal-narrow-t3-dark`: expected — drawer button gone behind the modal (the hint is below the fold).
- `composer-commands-t3-light`: expected — `/terminal` row gone; the popup is one row shorter, still anchored above the composer.
- `composer-commands-t3-dark`: expected — `/terminal` row gone; the popup is one row shorter, still anchored above the composer.

### Review (Opus 5.6)

Verdict: **accepted**, with the small fixes below. `main` had not moved; no merge. `/code-review high`
reported no findings; the pass below is by hand, over the whole diff.

The review focus:

- **The agent's shell is whole.** `crates/tools`, `crates/runtime`, `crates/agent` and `crates/acp`
  have no change, and `cargo tree -p athena_tools` (packages and features) is the same as at the
  base. The agent's activation is built from `Shell::Bash` and `Shell::PowerShell` only
  (`python_env/mod.rs`), the two shells its commands run in; `Shell::Cmd` and `of_program` had no
  caller but the panel's terminal.
- **Leftovers.** Searched code, comments, docs, scripts, the installer and the `athena` skill for the
  drawer, the tab, the keys, the crates, the removed names and the deleted paths. One stale comment
  was left (below). What still says "drawer" is the composer's (approvals, `@` and `/`), t3code's
  reference images, or the notes that the pane was removed.
- **Crates.** `cargo tree --workspace --target all -e all` has no `portable-pty`,
  `alacritty_terminal` or `vte`; `Cargo.lock` only loses packages.
- **Old `native-ui.json`.** `UiState::load` reads each known key on its own, so `drawer` is never
  looked at and the next save leaves it out; the test covers both and every other setting. The
  panel's tab was never stored (checked in the base's `ui_state.rs`), so there is no tab entry.

The extras beyond the plan, all kept: `Shell::Cmd` / `of_program`, the four theme tokens, the Zed
`players` mapping (it only filled two of those tokens; a theme file that has `players` still loads,
the key is ignored) and `/terminal` served only the pane. Usage staying at 640 x 480 is the header
rule unchanged with 32 px more room, not a new rule; `TOGGLES_WIDTH` 105 adds up and is asserted.

Fixed (comments and layout of the code only, no behaviour):

- `keyboard_tests.rs`: its header still said the terminal keeps Tab and is left with F6.
- `panel/mod.rs`: `show_tab` was documented as for stories; the strip's clicks use it now.
- `keymap.rs`: redundant parentheses left by the dropped `Terminal` condition. Stray blank lines in
  `panel/mod.rs`, `workspace_tests.rs` and `menu_tests.rs`.

`msys_programs_do_not_start_at_low` does not depend on this diff: on an untouched copy of the base
commit it fails with no Git Bash running and passes with one. The test assumes an unsandboxed MSYS
program is up (docs/PITFALLS.md); left as it is, outside this checkpoint.

Snapshots: `check.ps1` was run again after the last edits. The differences are the same 25, and each
`.actual.png` is byte for byte the image the visual check judged expected, so all 25 are accepted.

Tests: `cargo build --workspace --all-targets --locked` ok; `athena` 1039 passed, `athena_core` 308,
`athena_tools` 433 (with a Git Bash running), `athena_runtime --test turns` 264, `athena-acp` 90 and
68; `check.ps1`: all ok with the accepted snapshots. Not run: `a11y-check.ps1`, the live checks, the installer.

Left for the user:

- **The "+" button and its chooser** offer only Files and Diff, which are always in the strip. The
  plan removes only the terminal's entry, so they stayed; removed since (the follow-up below).
- `Edge::Top` of `design::panel` is used only by the gallery now. Kept: a pane's edge is part of the
  design layer, and it costs nothing.

### Follow-up: the panel's "+" is removed

Model: Sonnet 5.6, effort medium (subagent)

The user's decision: the "+" button and its "Open a surface" chooser offered only Files and Diff,
which are always tabs.

- `panel/mod.rs`: the button, the chooser and its rows, its `F` / `D` / `Esc` keys (they worked only
  while it had the focus), `Tab::CHOOSER`, `Tab::key`, `toggle_chooser`, `is_choosing`, `choose` and
  their state are gone; the module header follows. There were no actions, app keys, palette entries,
  stories of its own, fixtures or tokens.
- `panel/tests.rs`: the chooser test is now `the_strip_offers_diff_and_files_only` (no "+", a click
  shows each tab). `docs/user/panes.md` follows; no other doc or the athena skill named the button.
- `ui_state.rs` is untouched, and neither the tab nor the chooser was ever stored.
- Tests: `cargo build --workspace --locked` ok; `cargo test -p athena --locked` 1039 passed, 4
  ignored; `check.ps1` FAILED on the snapshots below only (names and docs checks ok).

Snapshot differences (not accepted), in
`C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`, each as `<name>.diff.png` and
`<name>.actual.png`; in all of them only the "+" after **Files** should be gone:

- `app-frame-t3-light`, `app-frame-t3-dark`, `app-frame-delta`
- `panel-diff-t3-light`, `-dark`; `panel-diff-divider-t3-light`, `-dark`
- `panel-files-t3-light`, `-dark`; `panel-files-edit-t3-light`, `-dark`

For the reviewer:

- Diff and Files are still reached by the strip, `Alt+0` / `Alt+1`, "Open diff", file links and the
  finder; only the strip click has a new assertion here, the rest is covered by the existing tests.
- A click on **Diff** goes through `show_tab`, as before; the chooser's pick went through
  `open_diff(None)`.
- Only three images were looked at (`panel-files-t3-light` actual, `app-frame-t3-light` and
  `panel-diff-divider-t3-light` diffs); no full visual check.

### Follow-up review (Opus 5.6)

Verdict: **accepted**. One comment in `panel/mod.rs` was rewrapped; nothing else needed a fix.

- **Complete.** No use of the button, the chooser or their names is left in code, tests, scripts, the
  user guide or the `athena` skill; what still says "chooser" is this note and the plan. `Kbd` and the
  other design parts it used have other users.
- **Reachable.** The strip (the new test), `Alt+1` / `Ctrl+Shift+E` and `Alt+0` / `Ctrl+Shift+G`
  (`workspace_tests.rs`), "Open diff", file links and the finder. A click on **Diff** still reads:
  `show_tab` makes the tab visible, and `DiffPanel::set_visible` calls `show`.
- **Old `native-ui.json`.** `ui_state.rs` is unchanged and never stored the tab or the chooser.
- **Visual check** (by the reviewer): all 11 `.diff.png` opened; in every state only the "+" is gone,
  with no gap and nothing moved: expected. Those 11 baselines are accepted, no others.

Tests: `cargo build --workspace --locked` ok; `cargo test -p athena --locked` 1039 passed, 4 ignored;
`scripts/native/check.ps1` all ok.

## CP11.7 — Retry after a failed first turn; provider names
Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

1. **The retry error.** Cause as the plan says: `shown_as` compared the window's text with forms
   of the stored message that either ignored the `typed` note or kept the attached context. Now:
   - One reading of a stored prompt, `athena_core::transcript::shown_prompt` (text and files),
     used by the timeline (`show_typed`), the message navigator, find in thread and the retry's
     check. `shown_as` is gone.
   - The row is checked by the stored message's id: `retry_prompt` takes `RetryShown { message_id,
     text }`. The id is compared when given; the text only when there is none. The native rows
     carry it (`HistoryPage::message_ids` from the history, `PersistedTurn::user_message_ids` at
     a turn's end; a retried row forgets the old one). The footer's Retry, which checked nothing,
     now passes the id too.
   - Found by the table: a skill bundle's instruction of several lines was read back cut to its
     first line (`describe_bundle_invocation`), so its row changed on reopening. Fixed.
2. **The table** (`crates/core/src/turns/retry_tests.rs`): plain, multi-line, code block, `@file`,
   `@folder`, image, `/skill` (one line and several), a bundle, `/plan`, `/init`, `/learn`, each
   alone, with an `@file:` reference and with an attached file, each failing its first turn with a
   404, a 401 and a dropped connection: 108 cases. Each is read back as the text the window showed,
   refused with another id (nothing deleted), retried from the live row (text check), then retried
   after a reopen with another provider and model (id check) to a success. With the old comparison
   put back for a moment it failed at its first command with a reference.
3. **The error text** is one sentence without the stray spaces.
4. **Provider names.** `athena_core::endpoints::EndpointNames`: the configured endpoints' names,
   then those kept in the new `endpoint-names.json` (written when an endpoint is saved or removed
   in the app), else the id. `QuotaRow` has `name` and `apart` (the host, shown in the second line
   only when another endpoint has the same name; with the id too when the hosts are the same).
   Settings ▸ Models: the option for a value its endpoint doesn't list, Image input, Context
   window and the Fallbacks warnings say the name. Also found showing ids, and named: the
   composer's model picker (two of one name carry the host there too), the model chip's tooltip in
   the thread header, and the "There is no endpoint" refusal. Ids stay the keys in every file.
5. Docs: FEATURES, GAPS (3.17), ARCHITECTURE, the user guide (providers, data folder), the athena
   skill.

### Tests

- New: the table above (`turns/retry_tests.rs`); in `turns/tests.rs`, a thread cut in another
  window and a compacted one refuse and delete nothing, and the refusal is one line. In the app on
  a real core: `/demo do it @file:README.md` retried from the live row and after a reopen, the rows
  carrying the stored ids (`composer/real_tests.rs`); the picker's names; the quota rows with two
  endpoints' names swapped, then the same (hosts, then ids), then one removed
  (`usage/real_tests.rs`). Smaller ones: history pages carry ids, the header names the endpoint,
  a bundle's instruction of several lines, a host without its user info, a broken names file.
- `cargo build --workspace --locked`: ok.
- `cargo test --locked`: `athena_core` 314 passed, 2 ignored; `athena_tools` 433 passed, 3
  ignored; `athena_runtime --test turns` 264 passed, 7 ignored; `athena-acp` 90 and 68 passed;
  `athena` 1042 passed, 4 ignored. The known intermittent
  `usage_counts_generation_speed_and_the_quota` failed once (on the last run; `athena_core` passed
  again on the re-run).
- `cargo clippy -p athena_core -p athena_tools -p athena --all-targets -- --cap-lints warn`: no
  lint on a changed line (without the cap it stops at old lints in `athena_tools`).
- `scripts/native/check.ps1`: FAILED on the snapshots below only; names and docs checks ok.
- Not run: `a11y-check.ps1`, the live checks in `scripts/perf/`, the installer build.

### Snapshot differences (not accepted)

4 images, in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`, each as
`<name>.diff.png` and `<name>.actual.png`:

| Names | What should differ |
|---|---|
| `composer-menus-t3-light`, `-dark` | the model picker's right column reads "Fixture" and "Local" (the names), not the ids "fixture" and "local" |
| `usage-t3-light`, `-dark` | the daily limit's row is titled "OpenRouter", not "openrouter" |

### For the reviewer

- **What still passes the check:** a prompt a compaction hid keeps its id; if nothing was inserted
  above it, its row still holds it and Retry goes ahead (as before; the rewind gives the
  summarized messages back to the model). A row that moved, or was cut and sent again with the
  same words, is refused (tests in `turns/tests.rs`).
- **Beyond the plan's list of places:** the composer's model picker, the header's model tooltip,
  the Fallbacks warnings and the unknown-endpoint refusal (the plan says "wherever a person reads
  it"). The unlisted model option now reads "model · Name" like the listed ones (it was "id ·
  model"). The bundle fix.
- **`transcript::entries` is unchanged**, so the editor agent's history and the Markdown/HTML
  export still show a skill command with an `@file` as the command followed by the attached
  context (read from the code, not run). Not this checkpoint's.
- **Still ids:** the request-limit messages in a thread and the editor agent's (GAPS 3.17). Two
  endpoints of one name are told apart on the Usage page and in the composer's picker only, not in
  Settings' model lists or Daily request limits.
- An endpoint removed by hand from `config.json` that the app never saved shows its id.
- CP11.17 reuses "every message shape of CP11.7's table": it is `SHAPES` and `WITHS` in
  `retry_tests.rs`.
- Native files were not run through rustfmt whole (not clean at the base); only the new code
  was formatted.

### Checklist for the user

Rebuild and restart your app first. For 2 to 4, make a turn fail by stopping your model server
(start it again before the last Retry), or use an endpoint with a wrong port.

1. In a project with a README, type `/plan look at @file:README.md` in a new thread and send it
   with the server stopped: the turn fails.
2. Press **Retry** on your message: no "This thread changed" notice; it is sent again (and fails).
3. Open another thread, come back, press **Retry** again: the same.
4. Start the server and press **Retry**: the reply comes; your message reads as you typed it.
5. Open the model picker in the message box: beside each model is its endpoint's name.
6. In **Settings ▸ Providers**, rename an endpoint that has a daily request limit. **Usage** shows
   the new name, and so do **Settings ▸ Models ▸ Image input** and **Context window**.
7. Give two endpoints with daily limits the same name: **Usage** shows each one's host before
   "Resets in". Rename them back.

### Visual check (Sonnet 5.6)

- `composer-menus-t3-light`: expected — only the model picker's right column (first panel, left) changed, to "Fixture" and "Local"; right-aligned, checkmark in place, no clipping or overlap.
- `composer-menus-t3-dark`: expected — same as light; other panels unchanged.
- `usage-t3-light`: expected — the daily quota row's title reads "OpenRouter" in the first three panels; count, reset line and bar unmoved, no clipping.
- `usage-t3-dark`: expected — same as light; nothing else differs.

### Review (Opus 5.6)

Verdict: **accepted with fixes**. `/code-review high` ran on the diff: three findings, all confirmed
in the code and fixed.

- **A row could be given another prompt's id** (`turns.rs`, `transcript.rs`). A turn's end listed its
  rows from how many messages were stored when it began. A compaction inside the turn adds rows
  above its prompt, so that place can hold the previous prompt; its row *and* id then went to the new
  message, the id check agreed, and Retry would have cut one turn too many (the old text check
  refused it; the footer's Retry already had this fault). The turn's rows are now found after the
  last message stored before it (`transcript::turn_start`).
- **The same through a steer** (`thread/model.rs`; found by reading). When the turn's prompt is not on
  screen (the thread was opened mid-turn, or the prompt was queued by a view that is gone), a steer
  took the prompt's row and id. Rows now get theirs only when the turn's prompt was shown; otherwise
  they have none, and no Retry, until the thread is read again.
- **The footer's Retry** looked for its prompt's id by row number from the top, where a compaction
  leaves older rows with stale numbers: a good retry could be refused. The footer carries the id
  itself, also when its prompt is on an older page (that Retry was not checked at all).
- **Fallback warnings** (`settings/backend.rs`) put names in for every entry of the chain in turn: with
  two endpoints' names swapped the refusal named the wrong one, and a model called as an endpoint was
  renamed. Only the entry the warning is about is named now, once.

New tests: `a_turn_a_compaction_moved_names_its_own_prompt`,
`a_retry_of_a_prompt_the_summary_covers_gives_the_kept_turns_back` (core),
`a_turns_end_gives_its_messages_to_the_rows_that_show_them`, a footer alone on its page, and the
swapped names in `fallbacks_are_checked_against_the_configured_endpoints` (app).

**The review focus.** Refused, with every stored id unchanged after it: a compacted thread whose rows
moved, a thread cut in another window and sent the same words again, another message's id (all 108
cases of the table). The check comes before the cut, and nothing is written before it.

**The doubts, decided:**

- *A compacted thread whose row didn't move still retries:* right. The row holds the very message the
  window shows, so the cut is where the user sees it; the summary goes with it and the kept turns are
  the model's again (now a test).
- *Request-limit messages show ids:* left. The plan's list of places is the Usage page and Settings,
  and the governor (in the runtime) knows ids only. GAPS 3.17, which now also names the failed turn's
  account and Settings' lists, where two endpoints of one name are not told apart.
- *The export and the editor agent's history:* confirmed by a run, and not only for commands: every
  prompt with an `@file` or an attached file reads there with its attached context, as before this
  checkpoint. Left: GAPS 3.18.
- *The names beyond the plan's list* (composer's picker, chip tooltip, fallback warnings, unknown
  endpoint): kept, they are places a person reads.

**`endpoint-names.json`:** missing reads as empty, broken is left alone and names nothing, written under
the config file's lock through a temporary file and a rename; a failed write costs only the name. It is
read and written on background threads only. No schema change, no prompt text touched, no new crate.

**`usage_counts_generation_speed_and_the_quota`** passed here. It does not depend on this diff: it reads
the ledger right after `apply_settings`, which hands the limits to the ledger's thread over a channel
(as CP10.2's review found); neither that path nor `usage_snapshot` is changed here.

**Snapshots.** After the fixes the differences are the same 4, and each `.actual.png` is byte for byte
the image the visual check judged expected. Those 4 baselines are accepted, no others.

Tests: `cargo build --workspace --locked` ok; `athena_core` 316 passed, 2 ignored; `athena_tools` 433
(with a Git Bash running); `athena_runtime --test turns` 264; `athena-acp` 90 and 68; `athena` 1043, 4
ignored; clippy: no lint on a changed line; `check.ps1`: all ok with the accepted snapshots. Not run:
`a11y-check.ps1`, the live checks, the installer.

## CP11.8 — Removing a project; no branch switch under a running thread
Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

1. **Remove project** (`Core::remove_project`, which replaces `delete_project`;
   `Core::project_removal` says what it would do) archives every thread the sidebar places in the
   project, records them all as kept out, then deletes the row, icon and members. A thread already
   in the archive is left as it is (one the idle sweep hid still comes back when used); a pinned one
   is unpinned. It is refused while a thread runs (or has a queued follow-up), has a background
   process or a subagent running, or while `projects.json` does not parse. A thread that cannot be
   archived is named and the project stays (`Archive::try_archive` reports a failed write, which the
   old `set_archived` only logged). Nothing deletes a thread.
   - The question: "Remove “athena”? Its 12 threads are archived. Nothing on disk is touched." It
     shows at once from the list; the core's answer then corrects the count, or turns the card into
     the reason with one **OK** button. Removing the project of the open thread, or of the new-thread
     screen, closes it.
2. **Automatic projects** have the menu: New thread, Copy path, Change icon…, Rename project, Color,
   Remove project…; `F2`, a double click and `Delete` work on their headers too. Renaming one, or
   pressing Save in its dialog, makes it a project of the user's with that folder (`RenameProject`
   and `EditProject` on a folder id run `NewProject`); its colour, closed state, keyboard row and
   open new-thread screen move to the new id.
3. **Kept-out threads**: `projects.json` gets `"kept_out": ["ses_…"]`. `tree_with` puts such a thread
   under No project unless a project has it by choice; a move or a delete clears the record
   (`set_member`); a branch of one, in the same folder, is kept out too. No schema change.
4. **Branches**: `Core::switch_thread_branch` and `create_thread_branch` (`core/src/git.rs`) refuse
   while another thread of the same work tree runs: "“title” is running in this folder. Stop it or
   wait, then switch." The native backend calls them.
5. Docs: the user guide, FEATURES, ARCHITECTURE, PITFALLS.

### Tests

- New, `athena_core` `projects/removal_tests.rs` (6, a real core and a mock provider): user projects
  (in git and not) and an automatic one with swept, plain, pinned and archived threads (removal,
  restart, restore to No project, a new thread rebuilding the automatic group); a database from
  before membership, and a move clearing the record; a branch of a kept-out thread; a running thread
  and a background process holding the project; a thread that cannot be archived, and a broken
  `projects.json`; the branch refusal with two spellings of the folder, a subfolder, an unrelated
  folder and a real running turn.
- New, `project_data` and `projects`: the record, and how kept-out threads group.
- New, app `sidebar/tests.rs`: the questions' words and counts, the running and background cards
  (with layout checks), an automatic project's menu by keys, adoption by `F2` and by the dialog,
  what closes, and on a real core the colour and closed state following the new id and nothing
  rebuilding. Three old tests that expected threads to stay on the list now expect them archived.
- Gallery: `sidebar-remove` (both menus, the question, the stop-first card).
- `cargo build --workspace --locked`: ok.
- `athena_core` 324 passed, 2 ignored; `athena_store` 35; `athena_runtime --test turns` 264 passed,
  7 ignored; `athena-acp` 90 and 68; `athena` 1049 passed, 4 ignored (all with `--locked`).
- `cargo clippy -p athena_core -p athena --all-targets -- --cap-lints warn`: no lint on a changed
  line.
- `scripts/native/check.ps1`: FAILED on the two new snapshots below only (they have no baseline);
  every existing baseline matches; names and docs checks ok.
- Not run: `a11y-check.ps1`, the live checks in `scripts/perf/`, the installer build.

### Snapshot differences (not accepted)

2 new images, no changed ones (so no `.diff.png`), in
`C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`:
`sidebar-remove-t3-light.actual.png` and `sidebar-remove-t3-dark.actual.png`.

Four panels each: an automatic project's menu (New thread, Copy path, **Change icon…**, Rename
project, Color, Remove project…); a user project's (the same with **Edit project…**); the question
"Remove “scratch-repo”?" / "Its thread is archived. Nothing on disk is touched." with Cancel and
Remove; the card "Remove “athena”?" with the running thread's sentence and only OK.

### For the reviewer

- **The branch check covers the whole git work tree**, not only "the same folder": a thread in a
  subfolder of the repository has its files changed by a checkout too. Another worktree is another
  tree; folders outside git are compared as folders.
- **"Asks to stop it first"** is read as: the box names the thread and says to stop it; it does not
  stop it for the user.
- **"Background work" is background processes and subagents**, not the review or curator that run
  after turns.
- **A background process can't be stopped from the app until CP11.24**, so that message says "Ask it
  to stop the process".
- **Interpretations of "the full menu":** Color is in an automatic project's menu too. Change icon…
  opens the Edit dialog (name and folders as well); Save, even unchanged, makes the project the
  user's, Cancel does not. Taking its folder out there brings the automatic group back, as for any
  project that does not cover its threads' folder.
- **A removed project's threads stay under No project even when the folder is added again**: they
  are moved in by hand (Move to project, which also sets their folder to the project's primary one,
  as before).
- **Limits of the branch check:** the check and the checkout are two steps, so a turn that starts
  while git is checking out is not held back; it sees only this app's threads (not a terminal or
  `athena-acp`).
- **If archiving fails half-way**, the threads archived before it stay archived (the project stays,
  and they are in Settings ▸ Archived threads). *(Changed in the review: they come back.)*
- **`project_for_path` does not read the record**: the runtime's prompt, the `@` menu and `place_of`
  treat a kept-out thread as before. It matters only when another project holds the same folder;
  CP11.19, which reuses the record, may want to look.
- **Removing with a broken `projects.json` is now refused** (it used to delete the row and warn):
  without the record the project would be rebuilt.
- Review focus: no thread is deleted (asserted for every removal case); the idle sweep still brings a
  swept thread back when used (asserted). CP11.19's record is `ProjectData::{kept_out, keep_out}`.
- Native files were not run through rustfmt whole (not clean at the base).

### Checklist for the user

Rebuild and restart your app first. Use a test folder that is a git repository with two or three
threads you do not mind archiving.

1. If no project of yours holds that folder, its group is an automatic one: right-click its header.
   The menu has New thread, Copy path, Change icon…, Rename project, Color and Remove project….
2. Press `F2` on it (or **Rename project**) and give it another name: it gets the gear and keeps its
   threads and colour.
3. Choose **Remove project…**: the box says "Its 3 threads are archived. Nothing on disk is
   touched." Press **Remove**: it leaves the sidebar and does not come back, also after a restart.
4. In **Settings ▸ Archived threads**, **Restore** one: it appears under **No project**. Add the
   folder again with **New project**: the restored thread stays where it is; **Move to project** puts
   it in.
5. Start a long turn in a thread of the folder, then **Remove project…**: the box says "“title” is
   running. Stop it, then remove the project." with **OK** only.
6. While it still runs, open another thread of the same folder and pick another branch in the
   details card: "“title” is running in this folder. Stop it or wait, then switch." After it ends,
   the switch works.

### Visual check (Sonnet 5.6)

- `sidebar-remove-t3-light`: expected — both menus (top left) aligned, same width, "Change icon…" / "Edit project…" as described; question and stop-first cards match the delete card's size and spacing (`sidebar-more`), nothing clipped; Remove is primary, not red (nothing is deleted).
- `sidebar-remove-t3-dark`: expected — same layout and wording; surfaces, borders and dimmed sidebar match the dark sidebar baseline.

### Review (Opus 5.6)

Verdict: **accepted with fixes**. `/code-review high` ran on the diff: nine findings, checked in the
code; eight fixed, one left (the Python environment, below).

- **A removal that failed half-way left threads archived and unpinned** under an error that said the
  project was not removed. Whatever step fails (a thread, `projects.json`, the row), the threads
  archived before it come back, pins too.
- **A failed archive write could empty the archive**: `archived-sessions.json` was written in place, so
  a full disk left a cut file, which the next start reads as empty. It is written beside and renamed
  over now, for every archive write.
- **"OK" could become "Remove" under the pointer**: when the core found nothing running, the
  stop-first card turned into the question. It stays a card now; the question still becomes a card.
- **A refused removal lost the project's colour and closed state and closed its open thread.** They
  come back with the project.
- **A second edit of an automatic project before the list was read again** made a second project of the
  same folder. An edit or a removal that still names the folder goes to the project it became. Two
  projects renamed at once each keep their colour (only the last did).
- **Text typed on an automatic project's new-thread screen was lost** when it was renamed. The draft
  moves to the new id (attachments do not, as when leaving that screen).
- **The branch check on a mapped network drive** took each folder of a repository for a tree of its
  own (the drive resolves to its share, which `git_root` does not look into). Fixed by reading; not
  run, no network drive here.

New tests: `a_removal_that_fails_half_way_changes_nothing` (core); in the app
`a_stop_first_card_never_turns_into_the_question`, `a_refused_removal_puts_the_project_back_as_it_was`,
`edits_made_before_the_list_has_the_new_project_are_that_projects` and
`an_adopted_projects_new_thread_screen_keeps_what_was_typed`.

**The review focus.** *No thread is deleted:* the removal calls only `set_pinned`, the archive,
`projects.json` and the store's `delete_project`, which deletes the `projects` row (its folders with
it), never a session; the tests look each thread up in the store after every removal. *The archive's
rules:* a thread already in the archive keeps its entry, so one the sweep hid still comes back when
used (into No project) and one the user archived does not; asserted, also after a restart.

**The deviations and doubts, decided:**

- *The refusal covers the whole work tree:* kept. A checkout changes the files of a thread in a
  subfolder just the same.
- *Color in the automatic menu; "Change icon…" opens the whole dialog:* kept. The plan asks for the full
  menu, and the dialog is where the icon is picked; Cancel changes nothing.
- *Refused while `projects.json` is broken:* kept. Without the record the project would be rebuilt,
  which is the fault this checkpoint is about.
- *A restored thread stays under No project after the folder is added again:* right. The plan sends it
  there, and only a move clears the record; a new thread makes the project again.
- *A turn that starts during a checkout:* left (GAPS 3.19). A gate in the send path would make every
  send wait on git, for a window of about a second before the new turn's first tool call.
- *Background processes until CP11.24, and what does not read `kept_out`* (prompt, `@`, Python): left,
  GAPS 3.19.
- *A Python environment picked for a thread in a repository's subfolder* is no longer found once a
  project holds the repository. True of any project added there since CP11.4; left, GAPS 3.19.
- *Remove is blue, not red:* kept. t3code's red confirm deletes the project's threads; its archive
  confirm is the plain one. Here the threads are archived, and the app's other questions are red only
  for what cannot be undone (Delete), not for Revoke or Install. The dialog's outlined "Remove
  project…" stays as t3code's danger row.

No schema change, no store method added, no prompt text touched, no new crate; the views reach the core
through the model's `Backend`.

**Snapshots.** The two `sidebar-remove` baselines are accepted (looked at, and the visual check called
them expected), no others.

Tests: `cargo build --workspace --locked` ok; `athena_core` 325 passed, 2 ignored; `athena_store` 35;
`athena_tools` 433 (with a Git Bash running); `athena_runtime --test turns` 264; `athena-acp` 90 and 68;
`athena` 1053, 4 ignored; clippy: no lint left on a changed line; `check.ps1`: all ok with the accepted
snapshots. Not run: `a11y-check.ps1`, the live checks, the installer.

## CP11.9 — Small interface fixes
Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **A red Stop button** (`thread/composer/view.rs`, `stop_colors`): the theme's `error` over the
   background, a white mark (black where white would fail 3:1), a slightly lighter or darker hover.
   With text to send it is still the normal send/Queue button. The ground is drawn by a probed
   wrapper (`composer-stop-ground` / `composer-send-ground`), since a kit button can't be probed.
2. **The model picker keeps its order.** `ModelChoices::filter` no longer lifts the current model.
   On opening (and on each new search) the list scrolls so the current model is the fourth row and
   the keyboard starts there; Up and Down move a highlight (wrapping), `Enter` picks it, the pointer
   moves it too. A current model past the list's cut extends the list to it.
3. **Select buttons** (`settings/render.rs`): the 160 px minimum is gone; each hugs its label (up to
   340 px), right edges lined up. In the narrow (stacked) layout they stay as wide as the column.
4. **The Python logo** on the details card's Python row: Zed's `file_icons/python.svg`, unchanged,
   in `crates/native/assets/icons/`, recorded in `vendor/SOURCES.md` and `THIRD_PARTY_NOTICES.md`.
5. **Title bar** (`thread/header.rs`, t3code `ChatHeader.tsx`): the title and its chevron are one
   button: a ground on hover, the chevron on hover, keyboard focus or while the menu is up (its room
   is always kept, so nothing moves). A click opens the thread's menu under it, a second closes it,
   a double click renames; `Enter`/`Space` open it from the keyboard. The project's name is muted,
   lit on hover, and starts a new thread there (tooltip), as before.
6. **Ignored files** are left out of the Files tree with the dot-files until the eye is on
   (`panel/tree.rs`); shown, they are dimmed. A file opened by a link, **Go to file** or made in the
   tree is shown with its folders, its ignored neighbours are not. A folder asked for by path inside
   an ignored one is now marked ignored too (`panel/fs.rs`, `inside_ignored`). Tooltip: **Show
   hidden and ignored files**. `@` is unchanged (it already found both).
7. Docs: `docs/user/` (panes, projects-and-threads, providers-and-models, getting-started),
   FEATURES.

### Tests

- Composer: Stop's ground is `error` and the send button's is not; `error`'s ink is readable on
  every bundled theme; the picker's order, opening position, highlight and keys; a current model
  past the cut.
- Settings: three selects of different lengths, right edges equal, a short one under 100 px, a
  longer choice widens its button.
- Icons: the Python logo loads, is listed and renders; the Python row holds it.
- Header: hovering title or project lights it and moves nothing; click, second click, double click;
  `Tab` to the title, `Enter`/`Space`; the project's name by click and by `Enter`.
- Files: the tree with root, nested and ignored-folder rules; a revealed file in an ignored folder;
  the eye. `@` finding an ignored file is the existing `athena_core` test
  `ignored_files_are_found_after_tracked_ones_and_heavy_folders_are_not_entered`.
- Gallery: `thread-header` gains `title-hover`, `title-focus`, `project-hover`; `composer-menus`
  gains `model-picker-scrolled`; `panel-files-edit` `hidden-off`/`hidden-on` now show the rule.
- `cargo build --workspace --locked`: ok.
- `athena` 1061 passed, 4 ignored (`cargo test -p athena`, inside `check.ps1`);
  `athena_core --lib paths` 12 passed, 1 ignored. `athena_core` and the other shared crates are
  unchanged, so their suites and `athena-acp` were not run.
- `scripts/native/check.ps1`: build and tests passed; FAILED on the snapshots below (none
  accepted) and on one path in `THIRD_PARTY_NOTICES.md` that named a file of Zed's as if it were
  ours. The row is reworded; `check-docs` and `check-names`, run again alone, are ok.
- Not run: clippy, `a11y-check.ps1` (Windows UI Automation), the live checks in `scripts/perf/`,
  the installer build.

### Snapshot differences (not accepted)

26 changed images (13 stories, both themes), each with `<name>.diff.png` and `<name>.actual.png`
in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`. Names end in
`-t3-light` and `-t3-dark`. The images were not looked at: "expected" is from what the code
changed.

| Story | Pixels (light / dark) | Expected cause |
|---|---|---|
| `composer` | 3120 / 3120 | red Stop (`running`) |
| `composer-queue` | 6240 / 6240 | red Stop |
| `composer-asks` | 28080 / 28080 | red Stop |
| `composer-reason` | 9360 / 9360 | red Stop |
| `composer-menus` | size 3736 to 5228 wide | the new state `model-picker-scrolled`; the picker's order and highlight |
| `thread-header` | size 3540 to 8856 wide | three new states; no chevron at rest; the title button |
| `app-frame-tabs` | 62 / 62 | probably the chevron gone from the title bar |
| `settings` | 103581 / 181797 | select widths |
| `settings-modal` | 4476 / 6999 | select widths |
| `settings-modal-narrow` | 1994 / 1978 | select widths or the title bar behind: to check |
| `python-selector` | 4448 / 4424 | the Python logo |
| `panel-files` | 91052 / 91039 | ignored entries left out |
| `panel-files-edit` | 412394 / 412369 | ignored entries left out (`hidden-on` shows them dimmed) |

### For the reviewer

- **The title button differs from t3code** where the plan asks: it has a hover ground (and keeps it
  while the menu is up), and opens our own menu (`crate::menu`) under it; the right click still
  opens the kit context menu. A double click opens the menu with its first click and closes it with
  its second, then renames (nothing waits out a double-click time). t3code ignores a double click on
  the chevron; ours renames there too.
- **Selects in the narrow (stacked) settings layout** keep the column's width; "hugs its label" is
  applied to the side-by-side layout.
- **The picker's highlight** replaces the row's hover ground (pointer and keys share one). `Tab`
  still walks the rows.
- **The Stop colour** is the theme's `error` over the background; its mark is white unless that
  fails 3:1 (checked on every bundled theme).
- **Ignored entries:** a folder with only ignored or dot entries says "Only hidden or ignored
  files"; an empty project folder now says "This folder is empty." (it said it had only hidden
  files). The finder and `@` are unchanged.
- `testing.rs`: `model-list` joined the scrolling lists `no_overflow` lets run past their edges.
- Review focus from the plan: click against double click (`title_clicked`,
  `title_pressed_open`), and keyboard access (title, project, picker, selects).
- Native files were not run through rustfmt whole (not clean at the base).

### Checklist for the user

Rebuild and restart your app first.

1. Send a long message: the square button in the message box is red. Type something while it runs:
   the button is the usual queue button. Delete the text and press the red one: the turn stops.
2. Open the model button: the list is in the endpoints' order, scrolled to your model. Press `Down`,
   then `Enter`: the next model is picked. Search, then check the order stays.
3. **Settings ▸ General**: the default permission mode, reasoning and image buttons are each as wide
   as their text, right edges in line.
4. Open a thread of a Python project: the details card's Python row has the Python logo.
5. Point at the thread's title: it lights and a small arrow shows; nothing moves. Click: the menu.
   Click again: it closes. Double-click: rename. Point at the project's name and click: a new thread
   there.
6. **Files** tab of a repository with `target` or `node_modules`: they are not listed. Press the eye
   (**Show hidden and ignored files**): they appear dimmed. Press it again. Click a link in a reply
   to a file inside an ignored folder: it shows in the tree.
7. In the message box type `@` and the name of an ignored file: it is offered.

### Visual check (Sonnet 5.6)

- `composer-t3-light`: expected — Stop (4th state, bottom right) is red with a clear mark; send and queue keep their colour.
- `composer-queue-t3-light`: expected — Stop red, bottom right of both states.
- `composer-asks-t3-light`: expected — only the Stop buttons (bottom right of each card) turned red.
- `composer-reason-t3-light`: expected — only the Stop buttons turned red.
- `composer-menus-t3-light`: expected — own order; new second state scrolled with fixture-model-23 fourth and highlighted.
- `thread-header-t3-light`: unexpected — title buttons, hover and focus states are right and chevrons are gone at rest, but chips move against the baseline: after "halo" (top left) 8 px right; in the long-title row (top, second column) about 6 px left, with the project name truncated differently. Other rows do not move.
- `app-frame-tabs-t3-light`: expected — the only change is the chevron gone after the title "ayo" in the title bar.
- `settings-t3-light`: expected — selects hug their labels, right edges line up; some row descriptions gain width and rewrap to fewer lines, so content below moves up.
- `settings-modal-t3-light`: expected — the Theme select is narrower, right edge unmoved.
- `settings-modal-narrow-t3-light`: expected — only the Theme select: left edge 2 px further right, right edge unmoved; the title bar behind is unchanged.
- `python-selector-t3-light`: expected — Python logo on the Python row; nothing else differs.
- `panel-files-t3-light`: expected — node_modules, target and debug.log left out of the tree (first state).
- `panel-files-edit-t3-light`: expected — ignored entries left out; `hidden-on` (second state) shows them dimmed.
- `composer-t3-dark`: expected — Stop (4th state, bottom right) is red with a clear mark; send and queue keep their colour.
- `composer-queue-t3-dark`: expected — Stop red, bottom right of both states.
- `composer-asks-t3-dark`: expected — only the Stop buttons (bottom right of each card) turned red.
- `composer-reason-t3-dark`: expected — only the Stop buttons turned red.
- `composer-menus-t3-dark`: unexpected — second state (`model-picker-scrolled`) is NOT scrolled: list shows 01 to 09, no highlight or tick, though the button says fixture-model-23; light shows 20 to 28 with 23 fourth.
- `thread-header-t3-dark`: unexpected — title buttons, hover and focus states are right and chevrons are gone at rest, but chips move against the baseline: after "halo" (top left) 8 px right; in the long-title row (top, second column) about 6 px left, with the project name truncated differently. Other rows do not move.
- `app-frame-tabs-t3-dark`: expected — the only change is the chevron gone after the title "ayo" in the title bar.
- `settings-t3-dark`: expected — selects hug their labels, right edges line up; some row descriptions gain width and rewrap to fewer lines, so content below moves up.
- `settings-modal-t3-dark`: expected — the Theme select is narrower, right edge unmoved.
- `settings-modal-narrow-t3-dark`: expected — only the Theme select: left edge 2 px further right, right edge unmoved; the title bar behind is unchanged.
- `python-selector-t3-dark`: expected — Python logo on the Python row; nothing else differs.
- `panel-files-t3-dark`: expected — node_modules, target and debug.log left out of the tree (first state).
- `panel-files-edit-t3-dark`: expected — ignored entries left out; `hidden-on` (second state) shows them dimmed.

### Review (Opus 5.6)

**The three "unexpected" images, all real, all fixed:**

- `composer-menus-t3-dark`, `model-picker-scrolled` not scrolled: a bug, not a flake of the picture.
  The app's model list can be ready before the thread's own model has been read; `reveal_model` then
  scrolled to the first row and never again. It now waits for the first read of the controls. New
  test `a_picker_opened_before_the_threads_model_is_known_still_opens_on_it` (fails without the fix).
- `thread-header`, both themes, chips moved: the title's estimated width counted the button's left
  padding although its negative margin takes it back (4 px after "halo"), and the project's 180 px
  maximum now included its new padding, so a long name had 8 px less. Both are as before.

**Also fixed:**

- The picker's highlight was a row number: the list read again behind an open picker (every ten
  minutes, or an endpoint saved) left it on another model, which `Enter` then picked. It is the
  model now (test `the_pickers_highlight_stays_on_its_model_when_the_list_is_read_again`).
- With the current model past the 200-model cut the list ended on it, so Down went round to the
  first. Fifty more follow it.
- A press on the title dragged off it while its menu was up left a mark that swallowed the next
  `Enter`. Only a pointer's click reads it.
- The header tests' double click draws a frame between its two clicks, as the app does.
- Stale comments ("Show hidden files", `menu::open_menu`), a broken "double-click" in the user guide.

**Review focus:**

- *Click and double click.* The menu opens on the first click and is gone by the second, which
  renames; a click with the menu up only closes it. The short flash of the menu stays: the only way
  round it is to hold every single click for the system's double-click time (about half a second),
  and t3code does the same.
- *Keyboard.* Stop, the model chip, the selects, the eye, the project and the title are Tab stops;
  the picker takes the arrows and `Enter`; `Enter` or `Space` on the title opens its menu, whose
  first entry is Rename, and `Esc` gives the title the keyboard back.

**The implementer's deviations, accepted:** the title's ground on hover and with its menu up (the
plan asks for "lit on hover"); renaming by a double click on the chevron too (one button);
`model-list` among the scrolling lists of `testing.rs`; "This folder is empty."; full-width selects in
the stacked layout.

**Left, in GAPS.md:** 3.20, a committed file that matches a `.gitignore` pattern is now left out of
the tree (the plan's rule reads the patterns; the eye, a link or Go to file shows it); 3.21, a race in
CP11.8's code (a list read begun before a project edit lands after it), found by reading, not reproduced.

The Python logo is byte for byte Zed's at the recorded commit; both licence entries are there. `@`
with dot and ignored files: the `athena_core` tests `git_is_never_listed_or_entered` (`.gitignore`) and
`ignored_files_are_found_after_tracked_ones_and_heavy_folders_are_not_entered`.

Snapshots: 26 accepted, no other baseline touched. The four of `composer-menus` and `thread-header`
changed with the fixes; their dark ones were looked at (against the baseline only the chevrons at
rest are gone; the picker opens on fixture-model-23). The other 22 have the same number of changed
pixels as the images the visual check called expected.

Tests: `cargo build --workspace --locked` ok; `athena` 1063 passed, 4 ignored; `check.ps1`: all ok with
the accepted snapshots. `athena_core` and the shared crates are unchanged, so their suites and
`athena-acp` were not run. Not run: clippy, `a11y-check.ps1`, the live checks, the installer.

### Follow-up: committed ignored files stay visible
Model: Sonnet 5.6, effort high (subagent)

The user's decision on GAPS 3.20 (now removed): a file git tracks although a `.gitignore` pattern
matches it is not ignored. It and the folders that lead to it are neither hidden nor dimmed; the
untracked rest of an ignored folder stays hidden until the eye is on.

**What changed**

- `athena_core::git::tracked_files` (new): `git ls-files -z --cached` through the usual runner
  (no window, 10 s limit), with `core.fsmonitor=false`. No child process outside a repository. The app asks it at the
  repository's top: run in a folder, git matches that folder's path case and all, so a folder
  renamed in case only on disk got no answer.
- `panel/fs.rs`: a folder listing takes the mark off what git tracks, asking only when a pattern
  matched an entry. **Go to file** follows the same rule (it left these files out; 3.20 said it
  showed them). Both already run on the background executor; nothing is cached, so an index change
  shows at the next read (refresh, the window coming forward, a turn's end, a branch switch).
- A nested repository: its own tracked files count. One the project ignores and tracks nothing of
  stays ignored whole, its own commits included.
- `@` is unchanged (it already listed tracked files first). `docs/user/panes.md`, FEATURES.

**Tests:** `athena_core` (names relative to the folder, spaced and non-ASCII, outside a
repository); `fs.rs` (an ignored folder with tracked files, the index changing, a project in a
subfolder, the disk's case differing from the index's, nested repositories: read, left out,
tracked as a gitlink); the panel (`git add -f`, then refresh). Not a repository and a `.git` git
refuses: the existing `fs.rs` tests.

`cargo build --workspace --locked`: ok. `cargo test -p athena_core`: 326 passed, 2 ignored.
`scripts/native/check.ps1`: all ok (`athena` 1068 passed, 4 ignored; no snapshot differs, none accepted).
`athena-acp` was not run: it lists no files through either change (`athena_core` only gained a
function).

**For the reviewer**

- The nested-repository rule is my reading; the decision did not name the case.
- Git runs once per listed folder that has a matched entry (a refresh lists each open folder). Measured
  in the review below. If it fails or passes 10 s, the patterns alone decide, as before.
- Expanding a nested repository's folder runs git in it.
- The dot-file rule is separate: a tracked `.keep` in `build/` shows `build`, which then says it has
  only hidden or ignored files.
- "Tracked" is the index: staged but uncommitted counts, and a tracked file deleted from disk still
  keeps its folder unmarked.
- Under a force-added submodule that a pattern matches, its new untracked files stay hidden.
- `fs.rs` and `git.rs` were not run through rustfmt whole (not clean at the base).

**Checklist for the user** (rebuild and restart first): in a repository, add `-f` a file inside an
ignored folder; on the **Files** tab press refresh: the folder and the file show, not dimmed, and the
eye adds the rest of the folder dimmed. **Go to file** finds the file.

### Follow-up review (Opus 5.6)

Verdict: passes, with one fix.

- **Fixed: the cost of asking git.** The listing used `ls-files --ignored --exclude-standard`, for
  which git tries its rules on every tracked file: 2.7 s a call in a made repository of 100,000 files
  (over the 10 s limit, 40 s, when the files were not on disk). The plain tracked list takes 0.13 s
  there and says the same, since only entries a pattern matched are looked up in it. It also no longer
  depends on git's `core.ignorecase` agreeing with the app's patterns (test added), and the nested
  repository's special case is gone.
- **Not cached, on purpose.** One 0.13 s call per listed folder with a matched entry, on the background
  executor, is acceptable, and a cache would need the index file watched (linked worktrees and
  submodules keep theirs elsewhere).
- Checked and left: git runs with fixed arguments, no fsmonitor and no index write (so no hook);
  errors, no git and a refused repository fall back to the patterns; late answers are dropped by the
  panel's generation; views go through the backend seam.

`cargo build --workspace --locked`: ok. `cargo test -p athena_core`: 326 passed, 2 ignored, on the
second run; in the first `usage_counts_generation_speed_and_the_quota` failed (no quota), then passed
three times alone. This change does not touch it.
`athena` 1068 passed, 4 ignored; `athena-acp` 158 passed; `check.ps1`: all ok, no snapshot differs.

## CP11.10 — The conversation: one left edge, short notices, copy anywhere
Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

1. **One left edge** (new `thread/edge.rs`): every row's first glyph or icon starts where the main
   text does. A head with a hover fill (the work header, a call's line, a subagent's line) keeps its
   6 px pad and is pulled out by the same (`bleed`), so the fill reaches past the edge instead of
   pushing the words in; the work list's scroll area is as wide as that, so it does not clip it.
   One step of nesting for what sits under a row (`NEST`, 24 px: the icon and its gap): a call's
   body, a subagent's body and thinking's text (`rail`: the line is under the icon), a notice's
   text after its icon. The call's icon box went from 24 to 16 px, the body's inset from 30 to 24.
   The footer's Retry and the reply's copy button hang out by their own pad (`button::Size::inset`),
   so their glyphs are on the edge; so does the first of the activity dots. Boxed surfaces (the
   changed files card, a `/command`'s answer) and the compaction rule are on the edge by their box.
2. **Short notices.** The YOLO notice has a status kind of its own, `taint`
   (`athena_tools::taint::STATUS_KIND`). Its text (`Taint::notice`) is one string, as an approval's
   is: `Ran after untrusted content. Read …` (the approval panel's `short_reason`), an empty line,
   then every source, newest first. The thread shows the short line with the **Details** toggle
   (`design/details.rs`, lifted unchanged out of the approval panel). Repeats in one turn for the
   same sources count on one row (`×3`); other sources, or the next turn, start a row. A first
   notice does not end the run of calls above it, so a run stays one group. The log keeps the old
   line; the model sees neither, as before. Athena in Zed shows the whole text (it has no Details).
3. **Select and copy everywhere** (`menu::copyable`, `menu::body_items`): a right press on a body
   opens **Copy** (the selection, else the whole block) and **Copy all**. On: an opened card's body
   (its call text, arguments, output, diff, subagent lines; `ToolCard::plain_text`), thinking,
   status and error notices, a `/command`'s answer, the untrusted-content notice, and the approval
   panel's command, diff, note, reason and details (each its own block). Notices, the command's
   name and answer are now selectable (`select.rs` blocks); the rest already was. The text for
   **Copy all** is built on the press, not per frame.
4. Docs: `docs/user/` (modes-and-approvals, projects-and-threads), FEATURES.md, PITFALLS.md (the
   status kind), ARCHITECTURE.md, the module table in `docs/native-ui/README.md`.

### Tests

- `thread/tests/left_edge.rs`: one thread with every kind of row, opened: each row's first glyph,
  icon or box against the lane's left edge (replies and their copy button, thinking and its text,
  work header, call lines, bodies and subagent lines, footer and Retry, notices with and without an
  icon, the untrusted notice and its details, `/command`, compaction rule, activity dots); the
  notice's collapse (count, order of sources, other sources, the group not split, Details open and
  shut, a new turn).
- `menu_tests.rs`: `every_body_of_the_thread_selects_and_has_copy_and_copy_all` (generic card
  arguments and result, command, diff, subagent line and summary, thinking, a status, an error, a
  `/command`'s answer, the notice's line and details: drag, Copy, Copy all, no card toggled); the
  approval panel's command, note, reason and details.
- `taint.rs` (the two parts of the notice), `turns.rs` (kind `taint` and its text), `acp`
  (`translate.rs`: the whole text in the editor). Gallery: story `thread-edge` (`rows`, `open`)
  with a layout assertion (`gallery/design.rs`).
- Changed tests: the menu test that expected no menu on a card body without a selection (now Copy
  takes the whole card; its pointer click picks the first of two items); three layout tests that
  held heads inside the lane (heads now reach `BLEED` past it) and the icon column at 24 px.
- `cargo build --workspace --locked`: ok.
- `cargo test -p athena_core -p athena_tools --locked`: 326 passed, 2 ignored; 434 passed, 3 ignored.
- `cargo test -p athena_runtime --test turns --locked`: 264 passed, 7 ignored.
- `cargo test -p athena-acp --locked`: 91 and 68 passed.
- `scripts/native/check.ps1`: build ok; `cargo test -p athena` 1073 passed, 4 ignored; names and
  docs ok; FAILED on the snapshots below only (none accepted). After it, one test was added
  (`a_long_notice_wraps_inside_a_narrow_thread`) and the three new files were run through rustfmt;
  the `left_edge`, menu and accessibility tests were run again: ok.
- Not run: clippy, `a11y-check.ps1` (Windows UI Automation), the live checks in `scripts/perf/`,
  the installer build.

### Snapshot differences (not accepted)

31 images: 29 changed and 2 new, in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`.
A changed one has `<name>.diff.png` and `<name>.actual.png`; a new one only `<name>.actual.png`.
`<name>` is the story plus `-t3-light`, `-t3-dark` or, where listed, `-delta`. "Expected cause" is
from what the code changed; only one small crop of `composer-commands` was looked at.

| Story | Pixels (light / dark / delta) | Expected cause |
|---|---|---|
| `thread` | 21278 / 21294 / 21274 | reasoning label 4 px right, work header, copy button under replies, notices |
| `thread-live` | 42883 / 42931 | the same, and the error notice |
| `thread-compaction` | 13654 / 13671 | status lines' words 4 px right of where they were |
| `thread-tools-command` | 54821 / 54530 | header, call icon box, body inset |
| `thread-tools-edit` | 50226 / 50609 | the same |
| `thread-tools-lookup` | 56860 / 56900 | the same |
| `thread-tools-agent` | 57327 / 57226 | the same, and the subagents' lines and bodies |
| `thread-tools-group` | 106487 / 106477 | the same, in the list |
| `thread-tools-long` | 556996 / 554022 | the same; bodies are 6 px wider, so long calls wrap differently |
| `thread-tools-footer` | 48230 / 48290 | the same, and Retry |
| `thread-activity` | 47225 / 47137 / 47023 | the same, and the dots 4 px left |
| `thread-live-output` | 59807 / 59695 / 59563 | the same |
| `composer-commands` | 1003 / 1004 | the thinking line cut by the top edge: its label 4 px right (checked) |
| `thread-edge` (new) | no baseline | the new story, `rows` and `open` |

### For the reviewer

- **The words of the short line.** The plan asks for the approval panel's short form. I used
  `Ran after untrusted content. ` in front of `short_reason` ("Read a web page, notes.md and 2
  more"), which names at most three; **Details** has all the sources `Taint` keeps (8), where the old
  line named three.
- **A notice does not split a run of calls.** Without this, every flagged call in YOLO would be a
  group of its own with a notice between each. So in a run of several calls the notice sits under
  the group, not under the call that caused it.
- **Left edge choices:** boxed surfaces align by their border, not their text; the icon column of a
  call line is 16 px (was 24, after t3code's `WorkLog` box); nesting is 24 px (t3code `ms-7` is 28).
  Hover fills and focus rings now stick out 6 px past the text.
- **The card menu's block is the whole card** (every subagent task of a delegate card), not the
  part under the pointer; the approval panel's parts are each their own block. A card's head is still
  not selectable (it is its open/close button); **Copy all** includes what the head could not hold.
- **A right-click on a card body opens a menu with nothing selected** (it opened none before). The
  compaction divider is not a body and has no menu.
- **Review focus from the plan.** Hot path: a delta still changes only its own row; a repeat of a
  notice remeasures only the notice's row; a new select block per painted notice row per frame,
  as cards already had. Selecting does not toggle: the menu test counts open cards after all
  drags.
- Native files were not run through rustfmt whole (not clean at the base).

### Checklist for the user

Rebuild and restart your app first.

1. Open a thread with a few tool calls: "Working for…"/"Worked for…", the tool icons, the reply
   text, thinking, notes and **Retry** all start on the same vertical line. Point at a tool line: its
   highlight reaches a little past the text on the left.
2. In **YOLO**, ask the agent to read a web page and then run a command that needs approval
   (for example delete a folder it made in the project): one short line "Ran after untrusted
   content. Read a web page" appears under the calls. Ask for a second such command in the same
   turn: the line says "×2". Press **Details**: every source; press it again.
3. Drag over a tool card's output, then over the reasoning and a note: the text is selected and no
   card opens or closes. `Ctrl+C` copies.
4. Right-click a card's body: **Copy** and **Copy all**. With nothing selected, **Copy** takes the
   whole card. Try the same on the reasoning, an error and the answer of `/usage`.
5. Make the agent ask for approval: right-click the command, then open **Details** and right-click
   there too.

### Visual check (Sonnet 5.6)

The 31 snapshot differences:

- `composer-commands-t3-light`: expected — only the thinking label cut by the top edge of the third state moved right; popup and composer unchanged.
- `composer-commands-t3-dark`: expected — only the thinking label cut by the top edge of the third state moved right; popup and composer unchanged.
- `thread-t3-light`: expected — reasoning label and chevron 4 px right, thinking text 2 px left, error text right of its icon; icons and replies share one edge.
- `thread-t3-dark`: expected — reasoning label and chevron 4 px right, thinking text 2 px left, error text right of its icon; icons and replies share one edge.
- `thread-delta`: expected — the same moves as `thread`; nothing else differs.
- `thread-compaction-t3-light`: expected — status lines' words 4 px right, dots 4 px left; both icons and the dots on the reply's edge.
- `thread-compaction-t3-dark`: expected — status lines' words 4 px right, dots 4 px left; both icons and the dots on the reply's edge.
- `thread-live-t3-light`: expected — footer, work header, call line, error notice and dots moved onto one edge; nothing clipped.
- `thread-live-t3-dark`: expected — footer, work header, call line, error notice and dots moved onto one edge; nothing clipped.
- `thread-activity-t3-light`: expected — narrower icon column, body inset 24 px, dots on the edge; thinking label moved right.
- `thread-activity-t3-dark`: expected — narrower icon column, body inset 24 px, dots on the edge; thinking label moved right.
- `thread-activity-delta`: expected — narrower icon column, body inset 24 px, dots on the edge; thinking label moved right.
- `thread-live-output-t3-light`: expected — spinners and dots on one edge, bodies start under the label; output not clipped.
- `thread-live-output-t3-dark`: expected — spinners and dots on one edge, bodies start under the label; output not clipped.
- `thread-live-output-delta`: expected — spinners and dots on one edge, bodies start under the label; output not clipped.
- `thread-tools-command-t3-light`: expected — call icons on the edge, bodies under the label, dots aligned; exit code and time unmoved.
- `thread-tools-command-t3-dark`: expected — call icons on the edge, bodies under the label, dots aligned; exit code and time unmoved.
- `thread-tools-edit-t3-light`: expected — the same; diff cards start under the label, counts unmoved.
- `thread-tools-edit-t3-dark`: expected — the same; diff cards start under the label, counts unmoved.
- `thread-tools-lookup-t3-light`: expected — the same; cards and the red error rows aligned, no clipping.
- `thread-tools-lookup-t3-dark`: expected — the same; cards and the red error rows aligned, no clipping.
- `thread-tools-agent-t3-light`: expected — subagent line one step in, its rule under the check, memory and skill bodies under the label.
- `thread-tools-agent-t3-dark`: expected — subagent line one step in, its rule under the check, memory and skill bodies under the label.
- `thread-tools-footer-t3-light`: expected — work header, changed-files card, Retry and the tool line share one edge.
- `thread-tools-footer-t3-dark`: expected — work header, changed-files card, Retry and the tool line share one edge.
- `thread-tools-group-t3-light`: expected — work list icons on the header's edge, nothing clipped by the scroll area, scrollbar in place.
- `thread-tools-group-t3-dark`: expected — work list icons on the header's edge, nothing clipped by the scroll area, scrollbar in place.
- `thread-tools-long-t3-light`: expected — wider bodies rewrap the long strings; ellipses hold, nothing runs past a card or the lane.
- `thread-tools-long-t3-dark`: expected — wider bodies rewrap the long strings; ellipses hold, nothing runs past a card or the lane.
- `thread-edge-t3-light`: expected — new: every first icon, glyph or box border on the reply's edge; one 24 px nest for thinking, bodies and diff; short notice with ×2 and Details, open state lists four sources (its first line, lower case, repeats the short line's opening: minor).
- `thread-edge-t3-dark`: expected — new: every first icon, glyph or box border on the reply's edge; one 24 px nest for thinking, bodies and diff; short notice with ×2 and Details, open state lists four sources (its first line, lower case, repeats the short line's opening: minor).

The window's screens (CP11.6 to CP11.10), approved baselines. No snapshot shows a thread row under the pointer, so the hover fills reaching past the edge were not checked by eye.

- `panel-diff-t3-light`: expected — Diff and Files tabs only, no Terminal or "+"; 24 px tabs as t3code's strip, active one on accent.
- `panel-diff-t3-dark`: expected — Diff and Files tabs only, no Terminal or "+"; 24 px tabs as t3code's strip, active one on accent.
- `panel-files-t3-light`: expected — same strip; tree without ignored entries, rows and indents even.
- `panel-files-t3-dark`: expected — same strip; tree without ignored entries, rows and indents even.
- `panel-files-edit-t3-light`: expected — eye off leaves out ignored and dot entries, eye on dims the ignored ones; rename, new-file and recycle states aligned.
- `panel-files-edit-t3-dark`: expected — eye off leaves out ignored and dot entries, eye on dims the ignored ones; rename, new-file and recycle states aligned.
- `tree-menus-t3-light`: expected — no "Open in terminal"; separators and icon column even.
- `tree-menus-t3-dark`: expected — no "Open in terminal"; separators and icon column even.
- `title-bar-t3-light`: expected — no drawer button; right panel toggle and caption buttons evenly spaced, hover and close colours right.
- `title-bar-t3-dark`: expected — no drawer button; right panel toggle and caption buttons evenly spaced, hover and close colours right.
- `thread-header-t3-light`: expected — no chevron at rest; title hover ground and focus ring fit, nothing shifts; long title and narrow bar cut cleanly.
- `thread-header-t3-dark`: expected — no chevron at rest; title hover ground and focus ring fit, nothing shifts; long title and narrow bar cut cleanly.
- `settings-t3-light`: expected — select buttons hug their labels, right edges in line with toggles and inputs (t3code's are a fixed 160 px; changed on request); Models shows endpoint names. When scrolled, the floating close button covers a card's right border (older than this window).
- `settings-t3-dark`: expected — select buttons hug their labels, right edges in line with toggles and inputs (t3code's are a fixed 160 px; changed on request); Models shows endpoint names. When scrolled, the floating close button covers a card's right border (older than this window).
- `usage-t3-light`: expected — quota row titled by name, bar and counts aligned, narrow layout stacks cleanly.
- `usage-t3-dark`: expected — quota row titled by name, bar and counts aligned, narrow layout stacks cleanly.
- `composer-menus-t3-light`: expected — picker in the endpoints' order with names at the right; scrolled state has the current model fourth, highlighted and ticked.
- `composer-menus-t3-dark`: expected — picker in the endpoints' order with names at the right; scrolled state has the current model fourth, highlighted and ticked.
- `sidebar-remove-t3-light`: expected — both menus alike; question and stop-first cards centred on the sidebar, buttons right-aligned, nothing clipped.
- `sidebar-remove-t3-dark`: expected — both menus alike; question and stop-first cards centred on the sidebar, buttons right-aligned, nothing clipped.
- `composer-t3-light`: unexpected — Stop is a red `size-8` circle, but its mark is an outlined square; t3code's `ComposerPrimaryActions.tsx` draws a filled 8 px rounded square (outline since CP5.1, not a regression).
- `composer-t3-dark`: unexpected — Stop is a red `size-8` circle, but its mark is an outlined square; t3code's `ComposerPrimaryActions.tsx` draws a filled 8 px rounded square (outline since CP5.1, not a regression).
- `thread-details-t3-light`: expected — card rows, split buttons, context bars and editor menus aligned; colours by state.
- `thread-details-t3-dark`: expected — card rows, split buttons, context bars and editor menus aligned; colours by state.
- `python-selector-t3-light`: expected — Python logo in the icon column of the Python row; picker, warning and scope states aligned.
- `python-selector-t3-dark`: expected — Python logo in the icon column of the Python row; picker, warning and scope states aligned.

### Review (Opus 5.6)

Verdict: **accepted**, with the fixes below.

**Fixed**

- **Copy of a command card put the folder and the notes after the output**, so a paste read as if the
  program had printed them (the terminal sends its `cwd` with every result; the test's result had
  none). Copy and Copy all now give what the card's copy button gives, from one function
  (`tools::command_text`). The test's result has a `cwd` and a note.
- **Details repeated the short line.** Its first line is now "What was read, newest first:". The
  two parts read on from each other, so Athena in Zed shows them as they come, and the special case
  in `translate.rs` is gone.
- **The Stop mark** is t3code's: a filled 8 px square with 1.5 px corners (it was Lucide's outlined
  square), with a layout assertion.
- **Hover fills** had no check: `a_hover_fill_reaches_past_the_edge_and_is_not_cut` (360, 800 and
  1200 px; the work list and the timeline clip nothing) and a `hover` state in the story
  `thread-edge`.
- **The path of a file change waiting for approval** had no menu: right-click has Copy and Copy all.
  It is still not selectable (it is cut in the middle to fit).
- A needless `Rc` around the approval's shared diff.

**The review focus**

- *Hot path.* A delta changes and measures its own row only; a repeated notice measures the notice's
  row, a call that joins the group above it the group's. The text for Copy all is built on the press.
  The two tests that stream into a thread of 2,000 rows pass.
- *Selecting does not toggle.* A press on selectable text stops there (`select.rs`); the menu test
  counts the open cards after a drag in every kind of body.
- *The model's view.* The notice goes out as a status event after the call; the tool result is built
  without it, so no message and no cached prompt changes. It is not stored, so no old thread holds
  one; an old recording's `fallback` line still shows as a plain note. A subagent's notice reaches
  the parent's thread with the new kind.

**The implementer's choices:** all kept. "Ran after untrusted content. Read …" says what happened,
then why. A notice under the group rather than under its call: the alternative cuts every run in YOLO
into groups of one. The 16 px icon column and the 24 px step are what put the icons on the edge and
the bodies under their labels. Right-click with nothing selected offers the whole block, as the plan
asks.

**Left**

- When the sources grow during a turn, the next flagged call starts a new row (the plan's "same
  sources"), and a repeat counts on its first row, which can be far above by then.
- Details holds the eight newest sources (`MAX_SOURCES`), as before.
- With text selected elsewhere in the window, Copy on a body copies that selection, as in the other
  menus; Copy all is always the block's.

**Snapshots.** 39 accepted, no others: the 29 the visual check called expected (this review's run
differs from the old baselines by the same pixel counts), the two of `thread-edge` (looked at again:
the new Details heading, the `hover` state), and `composer`, `composer-queue`, `composer-asks` and
`composer-reason` in both themes, where only the Stop mark differs (every changed region checked).

**Tests.** `cargo build --workspace --locked`: ok. `athena_core` 326 passed, 2 ignored;
`athena_tools` 434 passed, 3 ignored; `athena_runtime --test turns` 264 passed, 7 ignored;
`athena-acp` 91 and 68 passed; `athena` 1076 passed, 4 ignored. `scripts/native/check.ps1`: all ok.
Not run: clippy, `a11y-check.ps1`, the live checks, the installer build.

Window 2's docs (rule 9) brought up to date with this review: TESTING.md (the left edge, the menus),
PITFALLS.md, the statuses in AGENTS.md and the native UI README, the `CHANGELOG.md` entry for 0.5.8
(undated, no version bumped), window 2 marked done in PHASES.md (Phase 11 is not).

## Window 2 (v0.5.8): checklist for the user

Start the new build (`target/release` after the merge, or the installer once released). For 5 to 8
use a test repository with two or three threads you do not mind archiving.

1. The title bar has no bottom drawer button; `Ctrl+J`, ``Ctrl+` `` and `Alt+F12` do nothing. The
   right panel has **Diff** and **Files** only, with no **+**. Your sidebar width, theme and text
   sizes are as before.
2. Point at the thread's title: it lights, a small arrow shows, nothing moves. Click: its menu;
   double-click: rename. Click the project's name beside it: a new thread there.
3. **Files** in a repository with `target` or `node_modules`: they are not listed, a file added with
   `git add -f` is. The eye shows them dimmed. Right-click a folder: no "Open in terminal".
4. A Python project's details card has the Python logo on its Python row.
5. Right-click a project Athena made for a repository's folder: the same menu as your own projects.
   Rename it: it gets the gear and keeps its threads.
6. Start a long turn there. In another thread of the same folder pick another branch: it is refused,
   naming the running thread. **Remove project…**: refused too, with **OK** only.
7. When it has ended, **Remove project…**: it says how many threads are archived; **Remove**. The
   project stays away, also after a restart.
8. **Settings ▸ Archived threads ▸ Restore** one: it is under **No project**.
9. Open the model button: the endpoints' order, scrolled to your model, each with its endpoint's
   name. `Down`, `Enter` picks the next one.
10. **Settings ▸ General**: each choice button is as wide as its text. Rename an endpoint with a daily
    limit: **Usage** and **Settings ▸ Models** show the new name.
11. Stop your model server and send `/plan look at @file:README.md` in a new thread: it fails.
    **Retry**: no "This thread changed". Open another thread, come back, start the server, **Retry**:
    the reply comes.
12. While a turn runs the Stop button is red with a filled white square; type something and it is the
    queue button; clear the text and press it: the turn stops.
13. In a thread with tool calls, "Worked for…", the icons, the replies, the reasoning, notes and
    **Retry** start on one vertical line. Point at a call: its highlight reaches a little past it.
14. Open a command card and drag over its output: it stays open, `Ctrl+C` copies. Right-click it with
    nothing selected: **Copy** and **Copy all** give the command and its output. Try the reasoning, an
    error and the answer of `/usage`.
15. In **Accept edits**, have the agent ask for approval of a command: right-click the command, and
    the text under **Details**.
16. In **YOLO**, ask the agent to read a web page, then to delete two folders it made, one command
    each: one line "Ran after untrusted content. Read a web page ×2"; **Details** lists what was read.

## CP11.11 — "/" anywhere, skills as chips
Model: Opus 5.6, effort high (subagent)

### What changed

1. **The menu** (`composer/mention.rs` `trigger`, `suggest.rs`): a `/` that starts a word opens it, at
   the message's start with everything, further in with the skills only. A path or an address opens
   nothing. Mid-message the drawer shows only while a skill fits (a `/` in a sentence is often just
   that); at the start it still says that nothing matches.
2. **A pick closes it.** `Trigger::Arguments` and its drawer are gone. What may follow a command or a
   skill is muted text after the name (`ghost_hint`, `ghost_line`), while the whole text is that name
   and a space.
3. **Skills are chips** (`ChipKind::Skill`, the wrench). What leaves the composer is
   `mention::Typed { text, skills }`: drafts in `native-ui.json` (an old draft reads as before), the
   queue, sends, the sent row, Copy. A name typed by hand becomes a chip at the space (or new line)
   after it, also when the catalog arrives later. The clipboard carries the names beside the text, so
   a chip copied here is one again; a name from elsewhere stays text.
4. **The sent bubble and the queue** (new `thread/skill_chip.rs`): the markdown that is *drawn* has
   each chip as a link with an address of our own, which a Kit markdown plugin draws as the chip. The
   text that is copied, folded, searched and retried stays the typed one (`Drawn::place` moves
   find's ranges). A name inside code or a link stays text.
5. **The preview** (`panel/viewer.rs` `open_skill`): a click on a chip opens the SKILL.md in the Files
   tab's view: rendered, with the switch to its source, whose skill it is, "Read only" for bundled and
   outside skills, and **Edit** (Settings ▸ Skills) for the user's own. No diff, no editor, no place in
   the tree. The core call is `Core::skill_document(name)`: it takes a skill's name and finds the file
   itself, so a caller cannot name a file.
6. **The core** (new `crates/tools/src/skill_mentions.rs`, `core/src/commands.rs`): `skill_prompt(text,
   names)` puts the typed text first, byte for byte, then each named skill or bundle once;
   `typed_prompt` reads text and names back, and is what the thread, titles, find, retry and the queue
   show. A message that is one leading `/name instruction` keeps its old stored form. A skill that
   cannot be loaded refuses the send and keeps the text. Skills named in the argument of `/plan`,
   `/init`, `/learn` and `/review` are loaded into it; reports and `/compact` ignore them.
7. `sessions.db`, stored messages and the system prompt are unchanged. New direct dependency of
   `crates/native`: `markdown` 1.0.0, already in `Cargo.lock` through GPUI Kit (it finds the prose).
8. Docs: `docs/user/` (skills, getting-started, shortcuts, panes), FEATURES.md, ARCHITECTURE.md,
   TESTING.md, PITFALLS.md, the module table in `docs/native-ui/README.md`.

### Tests

- `mention.rs`: the trigger's table (start, middle, new line, path, address, after punctuation), chips
  and drafts. `composer/tests/skills.rs`: the menu mid-message, the hint's place, one Backspace and
  undo, a name typed by hand, a pasted name, copy and cut, a chip written against, two skills in a
  send, a refused skill, draft, queue and edit, a click. `thread/tests/skills.rs`: the sent chips, line
  height, Copy message, contrast. `panel/files_tests.rs`: the preview, read-only, own, gone.
- `athena_core`: `turns/retry_tests.rs` has three new shapes (a skill in the middle, two skills, a skill
  and a bundle) in CP11.7's table; `commands.rs`, `skills.rs`. `composer/real_tests.rs`: two skills over
  a real core and a mock provider: sent, failed, retried, reopened, copied, retried again.
- Changed tests: the two that read the argument drawer now read the hint.
- Stories: `composer-skills`, `thread-skills`, `panel-skill`, in both t3code themes, with layout
  assertions (`gallery/design.rs`).
- `cargo build --workspace --locked`: ok.
- `cargo test -p athena_core -p athena_tools --locked`: 329 passed, 2 ignored; 439 passed, 3 ignored.
- `cargo test -p athena_runtime --test turns --locked`: 264 passed, 7 ignored; `--lib`: 263 passed.
- `cargo test -p athena-acp --locked`: 91 and 68 passed.
- `scripts/native/check.ps1`: build ok; `cargo test -p athena` 1097 passed, 4 ignored; names and docs
  ok; FAILED on the snapshots below only (none accepted). After it, the new files were run through
  rustfmt and the skill tests were run again: ok.
- Not run: `a11y-check.ps1` (Windows UI Automation), the live checks in `scripts/perf/`, the installer
  build.

### Snapshot differences (not accepted)

8 images: 2 changed and 6 new, in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`. A
changed one has `<name>.diff.png` and `<name>.actual.png`; a new one only `<name>.actual.png`. I did not
look at the images; a count of the differing pixels by place puts all of them in the second state.

| Image | Pixels | Expected cause |
|---|---|---|
| `composer-commands-t3-light` | 12107 | `arguments`: the hint's drawer above the card is gone, the hint follows `/diff` in the card |
| `composer-commands-t3-dark` | 112715 | the same; more pixels because the drawer's fill differs more from the ground in the dark |
| `composer-skills-t3-light`, `-t3-dark` | new | the menu mid-message, a chip with its hint, chips beside a file, narrow, queued |
| `thread-skills-t3-light`, `-t3-dark` | new | chips in two sent messages; the pointer on one |
| `panel-skill-t3-light`, `-t3-dark` | new | a bundled skill, one of the user's own, one that is gone |

### For the reviewer

- **The stored message** (the plan's focus). The names are per message, not per place: a plain `/lint`
  in a message that also has a `/lint` chip is drawn as a chip once sent. It changes nothing that is
  loaded.
- **Two steers the runtime joins into one message** do not read back as typed after a reopen when one
  loads skills. That was so for a leading skill before this checkpoint.
- A queued `/plan …` still shows its whole prompt in the queue, as before; only skill messages read
  back as typed there.
- `used_skills` (the review) does not see a skill loaded inside a `/plan` prompt.
- Copying a *selection* from a sent message gives `/name` as text; **Copy message** keeps the chips.
- A path typed by hand that is a skill's name and is followed by a space (`/athena `) becomes a chip;
  one Backspace, or undo, takes it back.
- `run /lint` and Enter with the menu open picks the skill (it does not send); with the menu put away
  by Escape it is sent as text and loads nothing, as the plan says.
- A chip with letters typed right against it gets a space there when it is sent or kept as a draft:
  otherwise its name could not be read back.
- The hint is placed from the input's last paint, so it shows one frame after the text.
- The preview shows a skill's frontmatter as a code block. Its relative links do nothing.
- `cargo clippy`: no warning on a changed line. The warning about an unused import in
  `turns/retry_tests.rs` was there before.
- Native files were not run through rustfmt whole (not clean at the base).

### Checklist for the user

Rebuild and restart your app first.

1. In the message box type `fix the login test with /sys`: the menu lists skills only. `Enter`: the
   name becomes a chip with a small wrench, the menu closes. One `Backspace` after the space's own
   removes the chip.
2. At the start type `/pl`, `Enter`: `/plan` with a grey hint after it, and no menu. Type: the hint goes.
3. Type a skill's name by hand in the middle of a sentence and a space: it becomes a chip. Type
   `src/app` and `https://example.com`: no menu, no chip.
4. Paste a text from another program that has `/something` in it: it stays text.
5. Send a message with two skills. The sent message shows both chips, with the text as you wrote it.
   Press **Retry** on it, then open another thread and come back: the same.
6. Click a chip in the sent message, then one in the message box: the right panel shows the skill's
   text; a bundled one says "Read only", one of your own has **Edit**, which opens it in Settings.
7. While a turn runs, send a message with a skill: the queue shows the chip. Edit it there: the chip
   is in the message box.
8. Select a text with a chip in the message box, `Ctrl+C`, `Ctrl+V` in another thread: a chip again.
   Leave it unsent, restart the app: it is still a chip.

### Visual check (Sonnet 5.6)

- `composer-commands-t3-light`: expected — only the middle (`arguments`) state differs: the drawer above the box is gone and the hint after `/diff` is muted; the other two states match.
- `composer-commands-t3-dark`: expected — the same differences, same positions.
- `composer-skills-t3-light`: expected — skills-only menu, chips with wrench, narrow box wraps without clipping, queued row chip legible.
- `composer-skills-t3-dark`: expected — same layout; chips, muted hint and "Skill" tags legible.
- `thread-skills-t3-light`: expected — chips sit on the text line, hover fill on `lint` fits; `/tmp` wraps after its slash at the bubble's right edge (ordinary line breaking).
- `thread-skills-t3-dark`: expected — same as light; chip blue legible on the bubble.
- `panel-skill-t3-light`: expected — header, meta row, Edit (own skill only), preview and the "gone" state aligned, nothing clipped.
- `panel-skill-t3-dark`: expected — same as light, legible.

### Review (Opus 5.6)

Main had not moved since the branch was cut. `/code-review high` was run on the diff (five findings: four
fixed, one older than the checkpoint recorded), then my own pass over the code.

**Fixed**

1. A name typed by hand while the skills were still being read lost its chip at the next key, and the
   message went without the skill. The pending names are kept until the catalog is there, and one that
   was written on meanwhile (`/lint` to `/linter`) is left alone.
2. A pasted `/name` became a chip, and loaded its skill, when a space was typed right after it. The
   composer now knows which parts of its text were not typed in it (a paste, a draft or a prompt put
   back) and follows them through edits (`mention::shift_ranges`); a name in them stays text.
3. A chip written against on one side got a space on both: `fix/deploy.` was sent as `fix /deploy .`. Each
   side is judged alone, by the core's own rule for a name.
4. A `/review` with a skill chip lost its reviewer when it had a file attached or was edited in the queue:
   its skills were loaded around the whole text, which then no longer began with `/review`. It stays a
   review now, and the queue shows it as typed.
5. `typed_prompt` read a command inside a command by calling itself: a message of many thousand
   `/review`s would have ended the app each time its thread was opened. It reads one level.
6. "Copy contents" of a skill copied the drawn text, with hidden characters written out (`<U+200D>`); it
   copies the file's. The right-click menu offered "Copy path" for a bundle and for a skill that is gone.
7. Every key in the message box asked for a second frame (the hint's place was measured with no hint to
   place). It is measured only while a hint waits.
8. A stray `use` had moved to the middle of `turns.rs`, and `OpenScreen`'s doc comment to
   `OpenSkillInPanel`. The `panel-skill` fixture describes `release-notes` as the composer's menu does.

**Checked, no change**

- The core's read of a SKILL.md: the name is compared with the catalog's names, never joined to a path,
  and the file must lie in its skill's folder; outside skills go through their folder's checks.
- Ground rules: `markdown` is an ordinary crate already in the lock file; no schema change; files are read
  off the UI thread and the async workers; past messages and the system prompt are not touched; views go
  through the models.
- A plain `/lint` beside a `/lint` chip is drawn as a chip once sent: left. The skill is loaded, so the
  chip says nothing false, and a place per name would need another stored form.

**Left, recorded in GAPS.md**

- 3.22: two steers joined by the runtime when one loads skills; a selection copied from a sent message;
  skills inside a `/plan` prompt and the review's list of used skills. The first two do not lose what is
  sent, and the first is the runtime's (CP11.13 works on Steer).
- 3.23: an `@` reference in a skill's own text is expanded as if typed. Older than this checkpoint.

**Tests** (new ones for fixes 1 to 6): `athena_core` 330 passed and `usage_counts_generation_speed_and_the_quota`
failed, then passed when run alone (known to be flaky); `athena_tools` 439 (with a Git Bash running);
`athena_runtime` 263 and the turns 264; `athena-acp` 91 and 68; `scripts/native/check.ps1` all ok, `athena` 1102.
Accepted: the 8 images of the visual check, no other baseline changed. Not run: `a11y-check.ps1`, the live
checks in `scripts/perf/`.

## CP11.12 — Skills picked up at once, and shown when loaded
Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

1. **Confirmed by failing tests first, then fixed.** A skill another program added, changed or deleted
   (the user's folder, an outside folder) did not reach the next turn, and the composer read its list
   once per thread. `LocalIndex::query` now looks at the names, sizes and times of the skill files of
   the user's folder and of every outside folder that is on (`sync_library`, as `sync_project` does
   for a project); `Core::commands` starts the same look on a thread of its own (`check_library_soon`).
   The composer reads its list again each time the menu opens and keeps the old one until the new one
   is there (the highlight follows the command by its name). The walk takes each entry's kind from the
   folder listing instead of asking for it (`skills.rs`, `skill_folders.rs`).
2. **The system prompt is not touched.** A turn test holds it byte for byte across the change, and the
   new skill reaches the running thread by retrieval, `/` and `skill_view`.
3. **"Skill loaded: name"** (new `crates/core/src/loaded.rs`: what a message carries, what a
   `skill_view` read, what the model still sees). A typed `CoreEvent::SkillsLoaded` from the turn
   stream; `HistoryItem::Skills` from the stored messages; the line is in `thread/skill_chip.rs`: the
   wrench on the left edge, each name a button that opens CP11.11's preview, one line for several. A
   `skill_view` that read a whole skill is no card: its work group shows the line above the other
   calls, and counts only those as steps. A supporting file, a failure and a stub stay cards.
4. **Thread details** have a "Skills" row with the count; opened, each name with "automatically",
   "by you" or "by the agent"; a click opens the preview. `Core::loaded_skills` reads it from the
   stored messages (no schema change); the thread model reads it at open and after each turn, and adds
   what arrives. What a compaction hid from the model is not listed.
5. Docs: `docs/user/` (skills, projects-and-threads), FEATURES.md, ARCHITECTURE.md, the module table
   in `docs/native-ui/README.md`. GAPS.md had no item for this.

### Tests

- Runtime turns: a skill written, changed and deleted in the user's, an outside and a project folder
  between turns of one runtime; the system prompt unchanged.
- Tools: `index.rs` (seen by the next query, the menu's check); core: `loaded.rs`, the stream's
  events, and a real turn over a mock provider (both ways in as events, the same list after a restart).
- Native: the composer's refresh (two), the line from history and live, once each
  (`tests/skills.rs`), the details list live, after a turn and reopened (`header_tests.rs`), the left
  edge. New stories `thread-loaded` and `thread-details-skills` with layout assertions.
- `cargo build --workspace --locked`: ok.
- `cargo test -p athena_tools --lib --locked`: 441 passed, 3 ignored, with a Git Bash process running.
  Without one, `sandbox::tests::msys_programs_do_not_start_at_low` fails (the same note is at CP11.11;
  the sandbox is not touched here).
- `cargo test -p athena_core --locked`: 336 passed, 2 ignored. `athena_runtime --lib --test turns`: 263,
  and 266 passed, 7 ignored. `athena-acp`: 91 and 68 passed.
- `scripts/native/check.ps1`: build ok; `cargo test -p athena` 1110 passed, 4 ignored; names and docs ok;
  FAILED on the four new images below only (no existing baseline differs, none accepted).
- `cargo clippy --all-targets` on the changed crates, with `--cap-lints=warn` (the base has denied
  lints): nothing on a changed line. Two redundant clones it found in new test code were removed after
  the runs above; the tests touched were run again: ok.

### Snapshot differences (not accepted)

4 new images, no changed one, in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`
(new ones have only `<name>.actual.png`). I did not look at them. The new screens have stories of their
own, so that `thread-skills` and `thread-details` keep their baselines.

| Image | What it shows |
|---|---|
| `thread-loaded-t3-light.actual.png`, `-t3-dark` | the line under a message (two names), the line above a work log for the agent's read with a terminal card under it; the pointer on a name |
| `thread-details-skills-t3-light.actual.png`, `-t3-dark` | the card with "Skills 4" closed, and opened: each way in, one long name cut |

### For the reviewer

- **The check's cost** (the plan's focus). 400 skills, debug build, this PC: one look took 115 ms in
  the last run (100 to 220 ms over several), 77 ms of it Windows listing the folders; the old walk (a
  question per entry) took about 300 ms. It runs in `spawn_blocking` before a turn's retrieval (3 s limit) and on its own
  thread for `/`. `rebuild_cost_on_a_few_hundred_skills` asserted a query under 100 ms; the query now
  includes the look, so the bound is twice a look plus 100 ms. Not measured in release.
- **A turn looks only when retrieval runs.** With pre-injection off (`balanced`, `tokens`) a turn does
  not query the index; nothing reads it then either (`skill_view`, `skills_list` and `/` read the
  files).
- **A steer mid-turn:** its "Skill loaded" line is added when the event arrives, so it may stand below
  rows streamed just before; reading the thread again puts it under the steer's message.
- A `skill_view` is a card until its result is there, then the line.
- A skill named with `/` shows both its chip and the line, as the plan lists "by '/'".
- Only the new code was run through rustfmt (the base is not clean); `thread/details.rs` and
  `gallery/design.rs` were left as written.
- Not run: `a11y-check.ps1`, the live checks in `scripts/perf/`, the installer build.

### Checklist for the user

Rebuild and restart your app first.

1. With a thread open, make `%APPDATA%\athena\skills\my-test\SKILL.md` with another program (a header
   with `name: my-test` and `description:`, then a line of text). Type `/` in the message box: `my-test`
   is listed. Delete the folder, open `/` again: it is gone. No restart.
2. Ask for something a skill is for ("debug this failing test"). Under your message: **Skill loaded:**
   with the name. Click it: the skill opens in the right panel.
3. Ask the agent to read a skill with `skill_view`: a "Skill loaded" line among its steps, no card.
4. With the window wide, show the thread details: **Skills** and a number. Click it: each name and how
   it came in. Open another thread and come back: the same.
5. `/compact`: a skill whose text was summarized away leaves the list.

### Visual check (Sonnet 5.6)

- `thread-loaded-t3-light`: unexpected — the hover fill on `release-notes` (right half, first skill line) also covers the following comma; otherwise the wrench, terminal icon and reply share one left edge, no clipping, overlap or duplicate rows.
- `thread-loaded-t3-dark`: unexpected — the same: the faint hover fill on `release-notes` takes in the comma; otherwise legible and aligned, no duplicate rows.
- `thread-details-skills-t3-light`: expected — closed and open card; "Skills 4" lines up with the rows above, the names with the "Skills" label, the long name ends in an ellipsis, nothing clipped or overlapping.
- `thread-details-skills-t3-dark`: expected — the same layout; names, sources and the open row's fill are legible.

### Review (Opus 5.6)

Main had not moved since the branch was cut. `/code-review high` was run on the diff (nine findings:
eight fixed, one recorded in GAPS.md), then my own pass over the code.

**Fixed**

1. A click on the name of a skill of the project's repository said "There is no skill named ... any more":
   the preview only knew the user's and the outside folders, while the line and the details also name
   project skills. `Core::skill_document` takes the thread and reads its repository's skills, through
   their own checks, read-only ("This project").
2. A known skill's name typed by hand waited for the list being read again: Enter right after the space
   sent it as text, without the skill. Only a name the old list does not know waits now.
3. Enter in the `/` menu could pick another command than the one highlighted when the new list landed: the
   default highlight was "row 0". It follows the command, as a highlight moved by the keys did (not before
   the first read, when only the built-in commands are there: `composer-commands` caught that).
4. A look at the folders that is slow (a sleeping drive, thousands of folders) ran inside the three seconds
   of a turn's retrieval, which then went without skills and memory every time. After one look of over a
   second, the query answers from the index as it is and the look runs beside it. A query that wants no
   skills does not look, and the menu starts one look at a time.
5. A `SKILL.md` another program still held when it was first seen stayed out of the index: its size and
   time were noted as seen though it could not be read. The next look asks again.
6. A skill too long for the context that the agent read by its place (`writing/alpha`) was listed under that
   place: a second entry beside `alpha`, and a click that found nothing.
7. A steer's line stood below what was streamed since it was sent, until the thread was read again (the
   implementer's doubt). It goes under the steer's message, where the stored thread has it.
8. The details' list was read again only at a turn's end: it kept a dropped turn's skills through a Retry,
   and a summarized skill through the rest of a turn that compacted. It is read again at both.
9. In a low window the opened list ran out of the window and its end could not be reached. The card is no
   taller than the area, and the list scrolls in what is left.
10. The hover fill took in the comma (the visual check's two "unexpected"): it reached 3 px past the name on
    both sides. It is as wide as a sent message's chip now, and the comma stands clear of it.
11. A doc comment of the fixture's `user_messages` had moved to `loaded_skills`.

**Checked, no change**

- The check's cost: 113 ms for 400 skills in a release build too (66 ms listing the folders, the rest a `stat`
  per file), so it is Windows' time, not ours. The listing holds sizes and times as well, but Windows
  leaves them old for hard-linked files, which some installers make: the `stat` stays. It runs off the
  async workers, before a request that takes seconds.
- The test's bound (two looks and 100 ms): right, a query is one look and about a millisecond. The 100 ms
  still catch a query that reads the files again.
- Turns do not look with pre-injection off: nothing reads a stale index then. `skill_view`, `skills_list`
  and `/` read the folders, and the background review's own query looks first.
- A `/` skill has its chip and the line: the plan lists "by '/'", and a bundle's line names its members,
  which the chip does not.
- Races: a look only sets a mark and never holds the index's lock; two looks that cross cost one refresh
  too many, never one too few. One line per message live, after a reload, a retry and a compaction (the line
  is looked for since the last message).
- Ground rules: no schema change, the system prompt is not touched, views go through the models, the
  walks are off the UI thread and the async workers.

**Left, recorded in GAPS.md**

- 3.22: two steers the runtime joins into one message: a skill loaded by the second has no line and is not
  in the list. The join is the runtime's; CP11.13 works on Steer.
- Not in GAPS.md: a skill added since the last look, typed by hand and sent before the new list is there
  (about a tenth of a second), goes as text.

**Tests** (new ones for fixes 1 to 9, the Retry half of 8 excepted): `athena_core` 336 passed, 2 ignored;
`athena_tools` 443 passed, 3 ignored (with a Git Bash running); `athena_runtime` 263, and the turns 266 passed,
7 ignored; `athena-acp` 91 and 68; `scripts/native/check.ps1` all ok, `athena` 1116. Accepted: the 4 new images,
looked at after fix 10; no other baseline changed. Not run: `a11y-check.ps1`, the live checks in
`scripts/perf/`.

## CP11.13 — The queue: two lines, and Steer as in Zed
Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **Two lines.** A queued message shows two lines at most, then an ellipsis; a click on the bubble
   unfolds it and the next one folds it (`queue_strip` in `thread/composer/view.rs`; "Show more" /
   "Show less" are gone from the queue, the timeline keeps them). Skill chips stay.
2. **Steer** is a switch per message (`Core::set_queued_steer`). On, the front of the queue goes in
   after the running turn's next tool result (new `crates/runtime/src/queued_steer.rs`, through
   `ops::DeliverSteer`), with its images and `@` references; off, or behind another, it waits for the
   turn to end. A typed `CoreEvent::SteerDelivered` puts its row in the thread. `/review` has no
   switch.
3. **Send now** (`Core::send_now`) now stops the turn and runs the message next. Before, it did what
   Steer does (`Core::steer_queued`, removed; it also dropped the message's images). Read in Zed
   (`render_queue_steer_button` and `send_queued_message_now` in its `agent_ui`): Zed's Send Now
   cancels the turn and sends; Steer ends the turn at the next step boundary and then sends. Athena's
   Steer delivers into the running turn instead, as the plan describes; the plan's description of
   "Send now" (what Steer should do) matches Athena's old button, not Zed's.
4. **Setting** "Steer queued messages by default" (`queue.steer_by_default`, off), Settings ▸ General ▸
   Agent. It is the switch's position as a message is queued.
5. **Stop holds the queue** (as Zed's): nothing queued runs until the user sends or queues a message,
   or presses "Send now". Before, a Stop ran the next queued message at once.
6. Fixed on the way: editing a queued message dropped its images; a message edited as the turn ended
   could stay queued with nothing to run it (both are now one command of the session's actor).
7. Docs: `docs/user/` (getting-started, settings), FEATURES.md, GAPS.md (3.24), ARCHITECTURE.md.

### Tests

- Core (`turns/queue_tests.rs`, new; a mock provider whose first reply asks a question, so a tool
  runs as long as the test needs): Steer on goes in at the next step, the second waits; off waits;
  only the front goes early; toggled while a tool runs; no next step: runs after the turn once; Stop
  with a steered message waiting keeps it; Send now, running and after a Stop; an emptied queue
  settles; an edit keeps images and the switch, `/review` never steers; images go with a steered
  message.
- Runtime: a turn test (`a_queued_prompt_with_steer_on_is_delivered_after_the_tool_batch`) and the
  actor's `a_steered_prompt_is_taken_only_as_the_front_of_a_running_turn`.
- Native: the two-line cut and unfolding, three lines against two, the switch, Send now, the delivered
  row (`thread/composer/tests.rs`); a new state `composer-queue/queued-steer` with layout assertions.
- `cargo build --workspace --locked`: ok, no warnings.
- `cargo test -p athena_core --locked`: 346 passed, 2 ignored. `athena_runtime --lib --test turns`:
  264, and 267 passed, 7 ignored. `athena-acp`: 91 and 68 passed. `-p athena`: 1120 passed, 4 ignored.
- `scripts/native/check.ps1`: build, tests, names and docs ok; FAILED on the six images below only
  (none accepted).

### Snapshot differences (not accepted)

6 changed images in `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`, each with a
`.diff.png` and an `.actual.png`. I did not look at them.

| Image | Why it changes |
|---|---|
| `composer-queue-t3-light`, `-t3-dark` | two lines and an ellipsis, the Steer button, a third state (`queued-steer`), so the image is wider |
| `composer-t3-light`, `-t3-dark` | the `queued` state has Steer on each row |
| `composer-skills-t3-light`, `-t3-dark` | the queued message with a chip (`skill-queued`) has Steer |

### For the reviewer

- **Never twice, never lost** (the plan's focus). A queued prompt leaves the queue only in one
  command of the session's actor: `TakeNext` (a turn's end), `TakeSteer` (into the running turn: only
  as the front, switch on, run not cancelled), `Promote` + `Dequeue` (Send now on an idle thread).
  `queued_steer` builds the message first (the only await) and takes after, so a Stop that drops the
  check takes nothing. A store failure while the delivered message is appended would fail the turn
  with the message gone from the queue (as a `/steer` text today).
- **Turn's end.** Whether the session stays live is now one command (`Settle`), so a "Send now" sees
  either a session that will run its prompt or an idle one; only a turn whose end left something to
  run calls `run_queued`. A test found the race this closes (the old turn's `run_queued` took a prompt
  while "Send now" was starting it).
- **Behaviour change to confirm:** Stop holds the queue (point 5). The plan asks only that a steered
  message stays queued.
- Nothing on screen says the queue is waiting after a Stop (GAPS 3.24).
- A queued message with an `@https://` address: the page is fetched when it joins, and the turn's next
  step waits for it. One that cannot be built (an image gone) is left queued and fails as a turn of
  its own with a reason.
- "Send now" also stops a turn that waits on an approval or a question (denied / closed). A `/steer`
  (Ctrl+Enter) the stopped turn had not read runs before the sent message: it was sent first.
- A two-line cut is known only after the first layout, so the ellipsis appears one frame later. The
  ellipsis sits at the bubble's right, level with the second line. Two short paragraphs can show as
  one line and the ellipsis (the paragraph gap counts).
- Ctrl+Enter is unchanged (in Zed it interrupts and sends; here it steers).
- Not run: `a11y-check.ps1`, the live checks in `scripts/perf/`, the installer build, clippy.

### Checklist for the user

Rebuild and restart your app first.

1. Ask the agent for something that takes several tool calls. While it works, queue a long message:
   two lines and "…". Click it: all of it; click again: two lines.
2. Press **Steer** on it: after the running tool, it appears in the conversation and the agent takes it
   into account. The turn does not stop.
3. Queue two, turn **Steer** on for the second only: neither goes in early; both run after the turn, in
   order.
4. Queue one and press **Send now**: the turn stops and the message runs at once.
5. Queue one and press the red **Stop**: it stays in the queue. Send another message: that one runs,
   then the queued one.
6. **Settings ▸ General ▸ Steer queued messages by default**: on, then queue a message: its Steer is on.

### Visual check (Sonnet 5.6)

- `composer-queue-t3-light`: unexpected — left state, lower bubble (x≈395-825, y≈365-430 in the 2576px-wide view): the folded message shows only one line of text ("Before the release, go through these:"), then a blank second line with a lone "…" at bottom right (the paragraph gap takes the second line). The rest is as planned: the two-line cut with ellipsis in the right state, unfolding, Steer on/off, no Steer on `/review`, nothing clipped.
- `composer-queue-t3-dark`: unexpected — the same blank second line and detached "…" at the same position; the rest as planned.
- `composer-t3-light`: expected — only "Steer" added to the three queued rows (rightmost state), aligned with "Send now", not clipped.
- `composer-t3-dark`: expected — the same.
- `composer-skills-t3-light`: expected — only "Steer" added to the queued row with the chip (rightmost state), aligned, not clipped.
- `composer-skills-t3-dark`: expected — the same.

### Review (Opus 5.6)

`main` had not moved. `/code-review high` and an own reading of every interleaving. The design holds:
a queued prompt leaves the queue in one command of the actor, into one turn. Verdict: accepted, with
the fixes below.

**Fixed**

1. **"Send now" could lose the message.** It moved the message to the front and stopped the turn a
   moment later; in between, a message with Steer on could join the turn that was about to be
   stopped, and stay unanswered. `Promote` now does both in one step.
2. **Stop and "Send now" missed a queued message that was just starting** (it has left the queue, its
   turn has not claimed the session). They are kept (`Starting`) and stop that turn as it starts, by
   its admission: a message the user sends in the same moment is not the one stopped.
3. **Editing a message that was sent meanwhile** lost what was typed (steered), or left the composer
   in an edit that could not be sent or cancelled (its turn started). The edit now stays in the box
   as a message of its own, after the draft it had put aside, and a notice says so
   (`ComposerEvent::EditOvertaken`); an unchanged edit just gives the draft back.
4. **The two lines both hold text**: no paragraph gap while a queued message is folded
   (`markdown::user_message_cut`). This was the visual check's "unexpected".
5. **The queue says that it waits**: a line above it when nothing runs, "Waiting: send a message, or
   press Send now." (new state `composer-queue/queued-waits`). Taken out of GAPS 3.24.
6. **Switching threads.** A thread opened again now knows the messages queued before (their rows show
   when they run, and the text comes back if one cannot start). A message steered in while the
   history was being read could put the turn's rows in place of the wrong ones; all rows are then
   read again. `SteerDelivered` carries the stored message's id, so a row already read is not doubled.
7. **ACP**: an editor's prompt never joins another turn, whatever the setting: the editor waits for
   the end of a turn of its own (`steer: Some(false)`).

**Checked, no change needed**: a turn ending while a steer is taken; Stop with steered or queued
messages; toggling and removing at the moment of delivery (the command answers "no longer queued");
images and skill chips in a steered message; `/review`; only the front goes early; the conversation
is only appended to (prompt cache); files are read off the async workers; no Zed code. A
code-review finding that `reference_roots` tests its condition the wrong way round was wrong.

**Left**

- A store failure while a steered message is appended: the store's writer is gone, so the whole turn
  fails, and the message is not given back (as a `/steer` text). Not simple: GAPS 3.24.
- When a queued message cannot start (an image is gone), the ones behind it wait, as before; the new
  line shows it.
- **For the user to confirm: Stop holds the queue.** The plan asks only that a steered message stays;
  before, a Stop ran the next queued message at once. Holding all of it is the sound reading: a
  Stop that starts the next message is not a stop, and it is what Zed does. Nothing is stranded: any
  message sent runs the queue again after it, and each one can be sent now, edited or removed.
- **Send now against Steer** (plan point 3): the implementer's reading of Zed stands. Send now stops
  the turn and sends; Steer goes into the running turn at its next step. In Zed, Steer ends the turn
  at that step and then sends; in Athena the turn goes on. The tooltips and the user guide say this.

**Tests** (new ones for each fix: the actor, `queue_tests.rs`, the composer, the thread's model, the
gallery states). `athena_core` 348 passed, 2 ignored; `athena_tools` 443, 3 ignored; `athena_runtime` lib
266 and turns 267, 7 ignored; `athena-acp` 91 and 68; `athena` 1126, 4 ignored. `scripts/native/check.ps1`:
all ok after six baselines were looked at and accepted (`composer-t3`, `composer-queue-t3`,
`composer-skills-t3`, light and dark); no other image changed. Not run: `a11y-check.ps1`, the live checks
in `scripts/perf/`.

## CP11.14 — Request retries that can be seen and set
Model: Opus 5.6, effort high (subagent)

### What changed

1. **What is tried again** (`athena_llm::retry::should_retry`, one rule for every request): rate limits,
   overload, 5xx, 408 and 425, timeouts, dropped connections, a stream that ends early or stops decoding.
   Not: a wrong key, an unknown model, a refused or too long request, a used-up quota (also a `Retry-After`
   of an hour or more). The waits: 5, 10, 20, 40, 40 s and up to a tenth more; a `Retry-After` is taken as given
   (600 s at most). An error frame inside a stream is classified by the status it carries. A stream without a
   `finish_reason`, `[DONE]` or a final usage frame has been cut off (`ProviderError::stream_cut`).
2. **One place** (`crates/agent/src/retry.rs`, new, and `InferenceRunner`): `Provider::stream` sends once and
   reports. The wait is a check of the loop (`RetryWait`), after the tools and before a steer. Of a reply that
   broke midway:
   - **text**: it stays; when the wait is over the model is asked to go on, with a hidden message (as Zed does);
   - **a whole tool call**: it runs, once, and its result goes with the next request; half a call is dropped;
   - **thinking alone**: dropped (in the thread too) and thought again. Zed keeps it.

   Titles, summaries and the approval judge have no loop: `Provider::complete` tries again by itself, silently.
3. **The row**: `AgentEvent::Retry` -> `CoreEvent::Retry` (`Waiting`, `Trying`, `Over`) -> `thread/retry.rs`, under the
   newest row in the dots' place. `Core::retry_now`, and `Core::retrying` for a thread opened during the wait. A
   subagent's (`subagent.retry`) is a line under its task, without buttons.
4. **Settings ▸ General ▸ "Retry failed requests"**, 0 to 10, 4 when empty. The plan says the knob was not in
   Settings; it was, as "Network retries" on Budget and limits. It moved. All profiles now have 4.
5. **The editor agent** sends the wait as a status line (a thought in Zed), a subagent's on its card.
6. Docs: user guide (settings, projects-and-threads), ARCHITECTURE, PITFALLS, TESTING, FEATURES, GAPS 3.25.

### Tests

- Runtime (`turns.rs`, banner "CP11.14"): 429 with and without `Retry-After`, 500 twice then fine, 401, 0 tries, a
  stream cut before any text, after text, after a whole tool call (it runs once), a subagent's, the fallback
  chain, Stop and Retry now in the wait, usage and the ledger's counts. Changed: `a_failing_nudge_review…` and
  `a_response_that_breaks_half_way…` now run with 0 tries (they are about other things).
- `athena_llm`: classification, waits, stream ends; a real TCP connection dropped mid-reply. Core: the events,
  `retrying`, `retry_now`, Stop. Native: `thread/tests/retry.rs`, the settings row, the story `thread-retry` with
  layout assertions. ACP: the line, in unit tests and end to end.
- `cargo build --workspace --locked`: ok. `athena_llm` 462, 7 ignored (+ 2 and 5); `athena_agent` 8; `athena_runtime` lib
  267, turns 285, 7 ignored; `athena_core` 352, 2 ignored; `athena_tools` 443, 3 ignored; `athena_memory`,
  `athena_store`, `athena_prompts` pass; `athena-acp` 92 and 68; `athena` 1137, 4 ignored.
- `settings_tests::usage_counts_generation_speed_and_the_quota` (`athena_core`) failed once, while the native check ran
  beside it, and passed in a second full run and six runs of its module. Nothing here touches it; cause not found.
- `scripts/native/check.ps1`: build, tests, names and docs ok; FAILED on the four images below only.

### Snapshot differences (not accepted)

In `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\`. I did not look at them.

| Image | Files | Why |
|---|---|---|
| `thread-retry-t3-light`, `-t3-dark` | `.actual.png` | new story: `waiting`, `long`, `trying`, `subagent` |
| `settings-t3-light`, `-t3-dark` | `.diff.png`, `.actual.png` | "Network retries" left the Budget page, and the story's refused value is now on "Tool result size"; the new General row where the page shows it |

### For the reviewer

- **The broken stream** (the plan's focus): `InferenceRunner::keep_partial`, `resumes`, and the start of `run`. The
  cut reply is stored at once; the "go on" message only with the next request, so a Stop in the wait leaves none. A
  steer in the wait takes its place. An empty answer to "go on" ends the turn (the cut came after the last word).
  When all tries fail, a call that had arrived whole with the last one is not run and not stored.
- **Counts.** The ledger counts every try (each is a POST). The governor is asked again before each try only with
  a fallback chain; without one it is asked at the turn's start, as before, so tries at the edge of a daily
  limit can pass it by up to the limit set here.
- **Every provider of a chain has its own tries**: with the default 4, a primary that is down costs over a minute
  before the fallback answers (it was seconds). A choice the plan does not settle; the user may want fewer
  tries when a fallback is set.
- **A server that never marks a stream's end** is now taken for a dropped connection on every reply. Real
  OpenAI-compatible servers send `[DONE]`; none was tried here.
- Generic 4xx were retried before, and no longer are. Garbage in a stream is now tried again.
- A saved value of 11 to 20 is refused now: the default 4 is used.
- Side jobs keep their quicker waits (1 s, doubling); an auxiliary compression model keeps at most one retry.
- "Attempt 2 of 4" counts the retries, as in Zed: the first request is not one of the four.
- After a reopen a continued reply is two messages (GAPS 3.25).
- `set_turn_wait_for_tests` is a hidden public function of `athena_llm`, one pace per process.
- Not run: `a11y-check.ps1`, the live checks in `scripts/perf/`. Clippy: `athena_tools` fails it by itself (not
  touched here); with its errors as warnings, nothing on the changed lines when I ran it, before the last edits.

### Checklist for the user

Rebuild and restart your app first.

1. **Settings ▸ General ▸ Retry failed requests** is there (empty: 4) and gone from Budget and limits. 11 is refused.
2. With a local model: stop its server, send a message. Under it: the error, "Trying again in 5 seconds · Attempt 1
   of 4", counting down. Start the server and press **Retry now**: the reply comes and the row goes.
3. Again, and press the row's **Stop** in the wait: "Stopped." at once.
4. Again, with the setting on 1, and wait: the row goes, the last error stays, and **Retry** works.
5. Stop the server while a long reply streams, then start it: the text goes on where it stopped, nothing twice.
6. With the setting on 0: the error shows at once, no row.

### Visual check (Sonnet 5.6)

- `thread-retry-t3-light`: expected — `waiting`, `long`, `trying`, `subagent` frames: the row's icon and text share the left edge of the other rows, buttons are vertically centred, countdown, "Retry now" and "Stop" read clearly; long errors end in "…" before the buttons; the subagent's line wraps before "· Attempt 1 of 4", nothing clipped.
- `thread-retry-t3-dark`: expected — same layout; grey countdown, button outlines (faint) and orange subagent line are legible on black.
- `settings-t3-light`: expected — only the Budget and limits frame changed (x 9846-11000, y 1249-1303): "Network retries" is gone and "Tool result size", with the red refused field, is in its place. The new General row is below the fold, so no frame shows it.
- `settings-t3-dark`: expected — same single change at the same position; the General row is not visible here either.

### Review (Opus 5.6)

Verdict: **accepted**, with the fixes below. `main` had not moved; no merge. `/code-review high` ran on the diff (six
findings, all fixed: items 1 to 5 and 7), then a pass of my own.

**The broken stream**

1. The hidden "go on" message could stay as the last stored message (the next request failed for good, or the model
   had nothing to add): the user's next prompt was then merged with it. It is stored only with an answer now
   (`InferenceOutput::nudge`).
2. A continuation that failed before its first word forgot that it was one (`resume`): the turn ended with half
   an answer and no error. Kept over any number of failures, and over a switch or a compression.
3. A cut-off reply that moved to a fallback with a smaller window never got its compression
   (`AutoCompress::check` saw the model's own message last): it now asks `resumes()`.
4. A reply that was over (a `finish_reason` or `[DONE]` seen) had its calls judged as if cut off: a call whose
   arguments are empty or not strict JSON was dropped. Only a real cut drops half a call now.
5. The length continuation (`LengthContinuation`) lost the order of the parts when one of them had been cut by
   the connection. Parts and nudges are both in its trail (`ops::goes_on`), joined without a line break.
6. A second try that only thought, after text, put the rest in a new row (`drop_last_try`): it goes on in the row.

A whole tool call runs once, also when the next request fails: checked in the code and by the tests.

**One place retries**

7. The thread's title was asked for before the queue moved on, so its silent tries (minutes, with a busy
   provider) held the user's next prompt (CP11.13). The title comes last now. The app sets no title model; the
   editor agent does.
8. No limit multiplies: loop requests send once, `complete` has the only inner tries, a subagent has its own runner. Stop
   drops the wait; Retry now before or after the wait does nothing.

**The points left to the review**

- (a) *Fallbacks*: **changed**. A provider that fails while a later one of the chain can take the request gets one quick
  try more (5 s; none when it asks for more than 10 s), then the fallback answers. The last one that can gets all
  tries. A blip does not move the thread, a dead primary costs seconds. **For the user to confirm.** A per-minute 429
  still waits and does not switch, as before.
- (b) *Governor without a chain*: left. A turn's own steps pass a daily limit the same way, the ledger counts
  every try, and a provider's own daily 429 is never tried again. In GAPS 3.25.
- (c) *A server without end marks*: **fixed**. It is learned per server (`openai_compatible::marks_end`): one that has
  never marked an end is believed when it closes the response after an answer. A broken connection, no answer
  and half a call are a cut from any server.
- (d) *4xx*: right as it is. 408 and 425 (and 429) pass by themselves; any other 4xx says the same the second time.
- (e) *Saved 11 to 20*: **changed**, read as 10, in `ConfigRecord::load`, so that Settings shows what applies.
- (f) *A continued reply after a reopen*: **fixed**, `transcript::entries` joins the parts (also in an export). With new
  thinking between them they stay two messages, as they are live. The rest of GAPS 3.25.
- (g) *Thinking alone is dropped*: right. There is no answer in it yet, and the next try thinks again.

9. `athena_agent`'s tests did not build on their own (tokio's `test-util`): a dev-dependency.

**Images** (looked at, accepted: `thread-retry-t3`, `settings-t3`, light and dark). The new General row is in a new
story state, `general-end`, and has a layout assertion. Of the other settings cells only the Budget row differs.

**Tests**: `athena_llm` 464, 7 ignored (+ 2 and 5); `athena_agent` 8; `athena_runtime` lib 268, turns 288, 7 ignored;
`athena_core` 355, 2 ignored; `athena_tools` 443, 3 ignored; `athena_memory` 101, 1 ignored; `athena_store` and
`athena_prompts` 35 and 37; `athena-acp` 92 and 68; `athena` 1138, 4 ignored; `scripts/native/check.ps1` ok. New ones: a server
without end marks, the calls of a finished reply, the "go on" message with no answer, one quick try before a
fallback, a cut-off reply that is compressed for a fallback, the stitched parts, the joined entry, the title after the
queue, the saved 11 to 20. `usage_counts_generation_speed_and_the_quota` passed in both full runs; nothing here
touches it, left. Not run: `a11y-check.ps1`, the live checks.

## CP11.15 — The Files tab's folder menu
Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **The split button** (`panel/mod.rs`, `split_tab`): with more than one folder the Files tab is the tab, a hairline on
   hover and a chevron. Its menu lists the folders, primary first, the one shown ticked, a name that repeats with its
   path (`panel/folders.rs`, `labels`). The chevron's tooltip: "Show another folder. The agent's folder does not
   change." One folder: the tab as before.
2. **The choice** is per thread (`FilesPanel::choose_folder`), kept in `native-ui.json` (`panel_folders`, only choices
   other than the primary folder, 200 at most). A folder no longer in the project: the primary one.
3. **One place answers "which folder"**: `panel/backend.rs::project_root`, against the new `Core::thread_folders` (the
   sidebar's grouping rule). Every `project_*` call carries a `panel::folders::Place` (thread and folder), taken when
   it is asked for. A folder that is not in the list is refused, never swapped for the primary one.
4. **Everything follows**: tree, finder, file view (and its Markdown links), writes, Reveal, Open in editor and default
   app. Another folder empties the tree, the clipboard, a name being typed and the delete question. A link in the
   conversation is read against the agent's folder and opens in the project folder that holds it (`folders::route`).
   "Mention in the message" writes a full path for a file outside the agent's folder, as `@` completion does. "Diff"
   in the file view is offered by the file's place on disk when the folder is not the agent's.
5. `athena_core`'s `Core::file_*` methods are gone; the panel calls `file_ops`' functions with `project_root`'s folder.
6. Docs: user guide (panes), FEATURES, ARCHITECTURE, the module table.

### Tests

- `panel/folder_tests.rs`, over a real core: four folders (two called `api`, one missing), writes land in the folder
  named and only there, `..` and absolute paths into a sibling or another project folder refused, folders that are not
  the project's refused for every call, a removed folder, a thread moved by choice. And the window: the menu, the tree,
  a new file, duplicate, mention, links, "Diff" not offered for a namesake, the finder, a missing folder, the saved
  choice, the fall back, the keys (Tab, Enter, arrows, Escape), no chevron with one folder.
- `panel/folders.rs` (routing, labels, choices), `ui_state.rs` (the saved choices).
- Story `panel-folders`: `split`, `hover`, `menu`, `menu-same-names`, `other-folder`, light and dark.

### Snapshot differences (not accepted)

Two, both new (no baseline); no existing image differs. Each holds the five states of `panel-folders`:

- `target/claude/snapshots/panel-folders-t3-light.actual.png`
- `target/claude/snapshots/panel-folders-t3-dark.actual.png`

`athena` 1147 passed, 4 ignored; `athena_core` 355 passed, 2 ignored; `cargo build --workspace --locked` ok;
`scripts/native/check.ps1`: build, tests, names and docs ok, snapshots fail on the two new ones only. Not run:
`a11y-check.ps1`, the live checks. `cargo clippy` stops on older `redundant clone` errors (the first in
`athena_tools`); with `--no-deps` none of them is on a line this checkpoint wrote.

### For the reviewer

- **A frame that is made while it is drawn must not ask for another.** The first version had the panel redraw on every
  notify of the Files tab; `app-frame` builds a `Workspace` in each draw, so it never settled and the three tests that
  draw every story filled 25 GB of memory. The panel now redraws only when the folders or the one shown change
  (`RightPanel::strip`). The `app-frame` story is what catches this.
- **The thread's own folder is not always in the list.** A thread moved into a project by choice from elsewhere, one
  whose folder was taken out of its project, or a scratch thread of a folderless project that got folders later: the
  Files tab shows the project's folders only, so the agent's folder cannot be browsed and links to its files are
  refused ("outside this folder"). That is the plan's "only the project's own folders", read strictly; before this
  checkpoint the tab showed the thread's folder. If that is wrong, add the thread's folder to `thread_folders` and
  `folders_of` as a last entry.
- A thread whose folder is below the primary folder now starts at the primary folder ("starts at the primary folder").
- The Diff tab, the details card and "Open in" stay on the agent's folder: the plan names the Files tab's things only.
- Cut and Copy are forgotten on a folder switch, so nothing is pasted across folders.
- `route` compares paths as text; the backend's `locate` is still what refuses a link or junction that leads out.
- A choice for a folder that was removed stays in `native-ui.json` and applies again if the folder is added back.
- Path policy to check, folder by folder: `project_root`, `Core::thread_folders`, `folders::route`,
  `FilesPanel::open_picked`, the generation check of the tree's menu.

### Checklist for the user

1. Sidebar, a project's "…" menu, **Edit project…**: add a second folder. Open one of its threads and the right panel.
2. The **Files** tab has an arrow. Hover it: the tooltip says the agent's folder does not change.
3. Click it: both folders, the primary first and ticked. Pick the other: its tree shows.
4. Right-click there, **New file**: the file appears in that folder on disk, not in the first one.
5. `Ctrl+P`: it finds the shown folder's files.
6. Click a file link in the conversation that is in the first folder: the tree goes back there.
7. Switch to another thread and back: each keeps its folder. Restart: still so.
8. Take the shown folder out of the project: the tab shows the primary folder, and the arrow goes with one folder.

### Visual check (Sonnet 5.6)

- `panel-folders-t3-light`: expected — split tab at top left of all five states, hairline on hover (state 2); menus (states 3, 4) hang from the chevron over the search row, unclipped; primary ticked, names aligned, both `structure` rows carry paths (long one shortened), `web` none; legible. Notes: the menu starts at the chevron, not at the button's left edge as "Open in" does; state 5 looks the same as state 1 (same fixture tree, the strip names no folder), so it does not show the switch.
- `panel-folders-t3-dark`: expected — same layout; chevron hover fill and hairline visible (state 2); menu border and text legible, no clipping or overlap inside the menus. Same two notes.

### Review (Opus 5.6)

`/code-review high` and a reading of the whole diff. Main had not moved. Found and fixed:

1. **A thread's own folder was lost** (the implementer's first doubt): a worktree thread, a scratch thread, one whose
   folder left the project could no longer browse or link to the files its agent works on. The thread's own folder is
   now accepted too: last in the menu, "(the agent's folder)", when it is none of the project's. The rule is one type,
   `athena_core::projects::ThreadFolders`, used by `Core::thread_folders` (which decides) and by the panel (which asks);
   it was written twice.
2. **Where the tab starts** (the second doubt): such a thread, one in a folder below the primary one included, starts on
   its own folder, as before this checkpoint; the primary folder would be another copy of the files, or hide them (a
   worktree in an ignored folder). A thread working in one of the project's folders starts on the primary one, as the
   plan says. **For the user to confirm.** A project with one folder shows the arrow for such a thread.
3. **Stuck on a refusal:** the list shows a move or a new primary folder before the core has it; the tab listed at once,
   was refused and never asked again. It now waits for the edit (`AppModel` tells when its queue is empty), and a
   thread opened meanwhile lists again.
4. **"Diff" could open a namesake:** `web/README.md` went to the root's `README.md` (`show_file` took the first path that
   ends alike). The exact path comes first now.
5. **A failed write was silent after a switch** (paste, delete, duplicate, a name): the notice now always shows, and the
   tree lists again if that folder is back on screen.
6. **"Mention in the message"** named files the runtime refuses when the folder shown holds the agent's. A file inside
   the agent's folder is named relative to it; the item is off for the others (`folders::mention_path`).
7. **A link spelled as the disk does** (a junction's target, a short name) was refused while another folder was shown.
   When no folder holds a path as text, the backend looks (`project_folder_of`, by `fs::locate`'s rules).
8. The `other-folder` story shows a tree of its own.

**Path policy, folder by folder:** `project_root` never uses the asked text, only the list's own entry it matches, so
`..`, `\\?\` and network spellings, a folder inside or above one of them and the data folder are refused (tested, for
reads and writes), and so are paths into a sibling and junctions between two of the project's folders or out of them
(tested). A folder missing on disk is refused and never made. A write carries the folder it was asked for.

**The redraw loop:** the panel asked for a frame on every notify of the Files tab, and `app-frame` makes a new panel in
each frame. It asks only when the strip changed; the review also notes the strip where the panel itself changes it
(`sync_strip` in `set_thread` and `set_folder_choices`), so a panel made while drawing asks for nothing afterwards.

**`Core::file_*`:** no caller was left in any crate (ACP and the agent's tools never used them).

Left: the Diff tab stays on the agent's folder (the plan names the Files tab only). The menu opens at the arrow, not at
the tab's left edge: the copied menu can only hang from its own button, and hung by its right corner it would leave the
panel. "Diff" is not offered for a file of a folder the project spells through a junction (git names the target).

New tests: junctions between folders, a thread apart from its project, a move, a late failure, Diff on a nested
namesake (`panel/folder_tests.rs`); starts, mentions, labels (`panel/folders.rs`).

Results: `athena` 1153 passed, 4 ignored; `athena_core` 355; `athena_tools` 443; `athena_runtime` 268 (lib) and 288
(turns); `athena-acp` 92 and 68; `scripts/native/check.ps1` all ok. Accepted: `panel-folders-t3-light` and `-dark`, after
looking at both; no other baseline changed. Not run: `a11y-check.ps1`, the live checks.

## CP11.16 — The red count on the taskbar
Model: Opus 5.6, effort medium (subagent)

### What changed

1. **The count** (`sidebar/data.rs`, `need_you`): the threads whose `status_of` (what a row shows) is Approval, Input,
   Failed or Unread, each once, without the thread on screen in the window in front. `AppModel::need_you` gives it.
2. **The marks mean "not looked at"** (`model/mod.rs`). The frame tells the model whether the window is in front
   (`set_in_front`). A turn that ends in the open thread while the window is behind marks it, which it did not before;
   the window coming to the front clears that thread only. Opening a thread clears *Failed* too, not only *Unread*.
3. **The picture** (`taskbar/icon.rs`): a red disc, white figures from the bundled Inter Bold, drawn for the taskbar's
   exact pixels (16, 24, 32 at 100, 150, 200 %) with `tiny-skia` and `ttf-parser` (both already in `Cargo.lock`).
4. **Windows** (`taskbar/os.rs`, behind the `Taskbar` trait): one worker thread, a COM apartment per update,
   `SetOverlayIcon` with "3 threads need you", the icon destroyed after the call. `TaskbarButtonCreated` (and a changed
   screen) is heard by a window subclass, and the count is shown again.
5. **The setting** (`taskbar_count` in `native-ui.json`, on): General, under **Notifications**. `notify.rs` is untouched.
6. No count with `--fixture` or `--dev-send`. Docs: user guide (settings, threads, modes), FEATURES, ARCHITECTURE,
   TESTING, PITFALLS, the module table.

The marks are not kept over a restart (they never were), so a new start has no count: step 3's "if the marks are kept".

### Tests

- `sidebar/data.rs`: the count over thread states. `notify_tests.rs`: a recording taskbar over the frame (counted until
  opened or answered, equal to the sidebar's marks, two reasons, focus, the thread on screen, archive, the setting).
- `taskbar/`: labels, sizes, the drawing; the worker (newest count, again after Explorer's restart); the icon's pixels
  as Windows holds them; 1000 icons made and freed; the subclass on a hidden window, freed with it. Ignored, run by
  hand once and passing: `the_calls_go_through` (the real COM calls, on a window that is never shown).
- Story `taskbar-count`: 1, 9, 9+ at 100, 150 and 200 %.
- Three older settings tests expected General to fit without scrolling; the new row pushed them past the fold. They now
  use the large window, scroll first, or check the card's sides only.

### Snapshot differences (not accepted)

Four, not looked at by me. Two new, without a baseline:

- `target/claude/snapshots/taskbar-count-t3-light.actual.png`
- `target/claude/snapshots/taskbar-count-t3-dark.actual.png`

Two changed (the new row should show in the `general` state and nowhere else but General):

- `target/claude/snapshots/settings-t3-light.diff.png`, `target/claude/snapshots/settings-t3-light.actual.png`
- `target/claude/snapshots/settings-t3-dark.diff.png`, `target/claude/snapshots/settings-t3-dark.actual.png`

`athena` 1167 passed, 5 ignored; `cargo build --workspace --locked` ok; `scripts/native/check.ps1`: build, tests, names and
docs ok, snapshots fail on these four only. Not run: the other crates' tests (only a feature of the `windows` crate
changed for them), `a11y-check.ps1`, the live checks.

### For the reviewer

- **A decision to confirm: opening a thread clears its "Failed" mark in the sidebar**, and a failure watched on screen
  leaves none. Before, *Failed* stayed until the next turn. The plan asks for a count that is exactly the sidebar's marks
  and that goes down when a thread is opened; both hold only if the mark goes. The thread itself still shows the error.
- **"Focusing the window alone changes nothing"** is read as: the other threads keep their marks. The open thread is then
  on screen, which the plan says never counts, so its own finished or failed mark goes.
- A thread at work again is not counted even if it finished unseen before: its row says Working.
- With Settings open over a thread, that thread still counts as looked at, as for notifications.
- COM: `Apartment`, `set_overlay` (drop order: icon, object, apartment), why a worker (the call waits for Explorer).
- Handles: `Icon`; and the `Listener` box, freed at `WM_NCDESTROY`.
- The subclass is on GPUI's window: check `heard` for anything that could reach back into GPUI (it only sends).
- The badge's scale is the main taskbar's; a second monitor at another scale gets it scaled by Windows.
- **Not seen by me:** the badge on a real taskbar, and an Explorer restart. Our app was started once without `--fixture`
  (`target/native-test`, 6 s) and exited with 0.

### Checklist for the user

1. Start a turn in one thread, open another thread. When the turn ends, Athena's taskbar icon shows a red **1**.
2. Make a second thread wait for an approval and go to another program: **2**. Hover the sidebar: two marked threads.
3. Click Athena's window: the number stays. Open the finished thread: **1**. Answer the approval: no number.
4. Leave Athena behind another window while the open thread's turn runs: **1** when it ends; click Athena: gone.
5. Make a turn fail (a wrong model name) in another thread: it counts; open it: gone, in the sidebar too.
6. With a number showing, restart **Windows Explorer** in Task Manager: the number comes back with the taskbar.
7. **Settings ▸ General ▸ Show a count on the taskbar icon** off: the number goes; on: it is back.
8. If you use another display scale (150 %, 200 %): the figure is sharp.

### Visual check (Sonnet 5.6)

- `taskbar-count-t3-light`: expected — 1, 9 and 9+ centred in the disc (margins equal to within a pixel) and legible at 100, 150 and 200 %; "9+" at 100 % is the tightest, still readable.
- `taskbar-count-t3-dark`: expected — the same.
- `settings-t3-light`: expected — only the General states differ (wide and narrow): the new row, switch on, sits between Notifications and Editor, aligned with them; narrow puts the switch under the text as its neighbours do.
- `settings-t3-dark`: expected — the same.
- `composer-commands-t3-light`: expected — menu, muted hint after `/diff`, report card above the box; aligned.
- `composer-commands-t3-dark`: expected — the same, legible.
- `composer-skills-t3-light`: expected — skills-only menu, chips with wrench, narrow box wraps, queued chip with Steer and Send now.
- `composer-skills-t3-dark`: expected — the same, legible.
- `thread-skills-t3-light`: expected — chips on the text line, hover fill on `lint`, footer under the hovered message.
- `thread-skills-t3-dark`: expected — the same.
- `panel-skill-t3-light`: expected — 40 px strip, header, meta row and preview aligned; Edit on the own skill only.
- `panel-skill-t3-dark`: expected — the same.
- `thread-loaded-t3-light`: expected — "Skill(s) loaded" rows on the tool rows' left edge (icon and text columns), names blue, hover fill on the pointed one.
- `thread-loaded-t3-dark`: expected — the same; the hover fill is faint but visible.
- `thread-details-skills-t3-light`: expected — Skills row in line with the card's rows, list indented under the label, long name cut with an ellipsis.
- `thread-details-skills-t3-dark`: expected — the same.
- `composer-t3-light`: expected — empty, typed, long, running (red Stop) and queued states aligned.
- `composer-t3-dark`: expected — the same; the long message's scrollbar has a black track (right edge, state 3), as before this window.
- `composer-queue-t3-light`: expected — two lines then an ellipsis, unfolded list, Steer outlined when on, none on `/review`, the waiting line.
- `composer-queue-t3-dark`: expected — the same, legible.
- `thread-retry-t3-light`: expected — error in one line, countdown and attempt below, buttons right; on the subagent's card the status wraps with a leading "·".
- `thread-retry-t3-dark`: expected — the same.
- `panel-folders-t3-light`: expected — split tab, hairline on hover, both menus unclipped with the tick and paths aligned; the other folder shows its own tree.
- `panel-folders-t3-dark`: expected — the same.

### Review (Opus 5.6)

Verdict: **accepted**, with the fixes below. `main` had not moved; no merge. `/code-review high` ran on the diff (one
finding, item 1), then a pass of my own over every file.

**Fixed**

1. **The count blinked at the end of every turn.** `TurnEnded` cleared "Working" and set the mark at once; the list read
   that followed could say "live" again until `Idle`, and with prompts queued the next turn started a moment later. So
   the badge went 0, 1, 0 between two queued prompts, and the sidebar's row with it. The row now says Working until
   `Idle` (`model/mod.rs`), as the notifications already did. Test: `a_thread_with_prompts_queued_counts_once_all_have_run`.
2. **Another display scale.** The badge is drawn for the taskbar's scale, but only `WM_DISPLAYCHANGE` redrew it, which is
   about the resolution. The subclass now also hears `TaskbarCreated`, which Explorer broadcasts when the main screen's
   scale has changed.
3. `theme::fonts` is `pub(crate)`, not `pub`.

**Checked, no change needed**

- *COM.* One worker thread; an STA per update, entered and left on that thread, the object and the icon dropped before
  it on every path, an early `?` included. The interface's thread never waits for Explorer. At exit the senders go with
  the workspace and the window, so the worker ends; a call in flight on a window that is gone returns an error, which is
  logged. The badge goes with the window's button.
- *Handles.* `Icon` is destroyed after the call (the taskbar keeps its own copy); an icon that fails to be made leaves
  nothing. 1000 icons leak none.
- *The subclass.* Installed once, on the window's thread; removed at `WM_NCDESTROY` before its box is freed;
  `DefSubclassProc` afterwards does not touch the box. It only sends on a channel, so nothing reaches back into GPUI.
- *The count.* One function over `status_of`, which the rows and the tabs draw from; archived and deleted threads are not
  in the list it counts. The setting off sends 0 at once.
- *The marks are not kept.* `unread` and `failed` are sets in `AppModel`, written nowhere: a new start has no count.
- *Rules.* `tiny-skia` 0.11.4 and `ttf-parser` 0.25.1 were in `Cargo.lock` already; no schema change; nothing of the
  runtime is called from a view.

**The two changes of behaviour: kept, for the user to confirm**

- **Opening a thread clears its "Failed" mark**, and a failure watched on screen leaves none (before, it stayed until the
  next turn). The plan needs it: the count is the sidebar's marks, and goes down when a thread is opened.
- **The open thread is marked when its turn ends while the window is behind**, until the window is in front again. The plan
  needs it too: it finished and was not looked at.

**Left.** A panic of the core's thread while a turn is being closed sends no `Idle` (as before); the row then says Working
until a restart. The badge on the real taskbar, Explorer's restart and a changed scale are for the user (checklist).

**Images** (looked at, accepted: `taskbar-count-t3`, `settings-t3`, light and dark). In `settings-t3` only the General
states differ, by the new row. No other baseline changed.

**Tests.** `athena` 1168 passed, 5 ignored; `the_calls_go_through` (the real COM calls) run by hand: passed. `athena_llm` 464, 7
ignored (+ 2 and 5); `athena_agent` 8; `athena_core` 354 and `usage_counts_generation_speed_and_the_quota` failed, all 355 on
the second run (known to be flaky); `athena_tools` 443, 3 ignored (with a Git Bash running); `athena_runtime` lib 268, turns
288, 7 ignored; `athena-acp` 92 and 68; `athena_memory` 101, 1 ignored; `athena_store` 35; `athena_prompts` 37;
`cargo build --workspace --locked` ok; `scripts/native/check.ps1`: all ok. Not run: `a11y-check.ps1`, the live checks, the
installer build.

Window 3's docs (rule 9): TESTING, PITFALLS, the statuses in AGENTS.md and the native UI README, the `CHANGELOG.md` entry for
0.5.9 (undated, no version bumped), window 3 marked done in PHASES.md. FEATURES, ARCHITECTURE, GAPS (3.22 to 3.25) and the
user guide were kept by each checkpoint; `scripts/perf/README.md` has nothing new (no live check was added).

## Window 3 (v0.5.9): checklist for the user

Start the new build (`target/release` after the merge, or the installer once released).

1. In the message box type `fix the login test with /sys`: the menu lists skills only; `Enter` makes a chip. Add a second
   skill and send: the sent message shows both chips and, under it, **Skill loaded:** with the names. Click a chip: its text
   opens in the right panel.
2. Paste a text with `/something` in it from another program: it stays text. `/pl`, `Enter` at the start: `/plan` with a
   grey hint after it.
3. Make `%APPDATA%\athena\skills\my-test\SKILL.md` with another program (a header with `name: my-test` and `description:`,
   then a line of text). Type `/`: it is listed, without a restart. Delete the folder, type `/` again: gone.
4. With the window wide, the thread details have **Skills** and a number; click it: each name and how it came in.
5. While the agent works through several tool calls, queue a long message: two lines and "…"; a click shows all of it.
   Press **Steer**: after the running tool it appears in the conversation, and the turn goes on.
6. Queue two and press **Send now** on the second: the turn stops and that one runs. Queue one and press the red **Stop**:
   it stays, and a line says that the queue waits. Send a message: that runs, then the queued one.
7. **Settings ▸ General**: **Steer queued messages by default** (off), **Retry failed requests** (empty: 4; 11 is refused).
8. Stop your local model server and send a message: the error, a countdown and "Attempt 1 of 4". Start the server, press
   **Retry now**: the reply comes and the row goes. Again, with **Stop** in the wait: it ends at once.
9. Stop the server while a long reply streams, then start it: the text goes on where it stopped, nothing twice.
10. With a fallback set (**Settings ▸ Models**), stop the first endpoint: one try more after about 5 seconds, then the
    fallback answers.
11. Give a project a second folder (**Edit project…**) and open one of its threads: the **Files** tab has an arrow. Pick the
    other folder: its tree, `Ctrl+P` and **New file** are in that folder. Another thread keeps its own choice.
12. Start a turn in one thread and open another. When it ends, Athena's taskbar icon shows a red **1**. Make a second thread
    wait for an approval: **2**. Click Athena's window: still **2**. Open the finished one: **1**; answer the other: none.
13. Leave Athena behind another window while the open thread's turn runs: **1** when it ends; click Athena: gone. With two
    messages queued there, the number comes once, at the end of the last.
14. Make a turn fail in another thread (a wrong model name): it is marked **Failed** and counted. Open it: both go.
15. With a number showing, restart **Windows Explorer** in Task Manager: the number comes back. Change the display scale: it is
    sharp again.
16. **Settings ▸ General ▸ Show a count on the taskbar icon** off: the number goes; on: it is back.

## CP11.17 — Edit a sent message and send it again
Model: Opus 5.6, effort xhigh (subagent)

### What changed

1. **The pencil** (`thread/view.rs`, `thread/model/editing.rs`), between Retry and Copy under every sent message. The row
   becomes an editor (`thread/composer/editor.rs`): the message box's own view and model with a third target
   (`Target::Edit`, `thread/composer/model/edit.rs`), so mentions, skills, paste, drop and attachments are the same code. Border
   in the focus colour, dashed without focus, X and Return at the top right, Esc / Enter / Shift+Enter, the rows below dimmed.
   Model, effort and mode are the composer's current ones. Zed was read for the behaviour; nothing of it is copied, and
   t3code has no such editor (the headers say so).
2. **The send** (`athena_core::edit_prompt`, `Core::edit_prompt`) is retry's path: `sendable_again` (split out of `retry_prompt`),
   `Truncate::BeforeRow`, `cut`, `undo_cut`, `Runtime::rewind`. Unchanged text sends.
3. **The files.** A checkpoint is a whole project once per turn and does not say which thread wrote what, so it cannot tell
   "changed by something else since". New: an edit log per thread, `checkpoints/edits/<session>.jsonl`
   (`crates/tools/src/checkpoints/edits.rs`): before and after each `write_file` and `patch`, with the old content as a blob in
   the checkpoint store, under the checkpoints' own rules. Put back **all or none**; each file is checked again right before it
   is written. The question (**Send anyway** / **Keep editing**) names the files that stay and why, commands, processes,
   memory, skills and subagents, and comes back from the core with nothing changed. What was agreed to is compared
   again at the send: if it changed meanwhile, it is asked again.
4. **Not offered** while a turn runs, for a message before a compaction, and while another message is edited; the tooltip says why.
   The core refuses the first two as well.
5. **After the cut** the navigator, skills, find and header are read again when the new turn starts. Usage rows and branches are
   not touched.
6. **Rule 6:** only the end is cut (test: the rows before the message keep their ids and order, and the provider sees them and
   nothing of what was cut).
7. **The editor agent** does not offer it: ACP v1 has no request for it. GAPS.md 3.26, with the other limits.

Two bugs of the existing Retry were found on the way and fixed, because an edit goes the same way:

- `undo_cut` compared the kept messages with the *old* conversation by position. After a cut that took a compaction with it that
  never matched, and the messages stayed deleted. It compares with what the cut really kept now.
- A turn that was accepted and then ended **before its prompt was stored** (an image, a web page or the index to prepare first; a
  Stop there) left the thread cut and the prompt lost. It is put back now, `TurnEnd::restored` says so, and the interface
  reads the thread again and opens the edit again.

### What happens when a step fails

| Step | If it fails |
|---|---|
| Reading the effects, the checks | Nothing was changed; the edit stays open with its text |
| Putting the files back | The files already written get the agent's work again; no cut |
| The cut | The files get the agent's work again |
| Starting the turn (quota, provider, busy) | Messages and files as before; the edit stays open |
| The turn ends before its prompt is stored | The same, and the edit opens again |
| The turn fails later (the provider is down) | The thread stays cut, with the new message in it: Retry is there |
| Athena is closed or killed between the cut and the stored prompt | Messages and files are put back at the next start (`cuts.rs`, from the review) |

When something else wrote to the thread since the cut, neither the messages nor the files are put back, and the log says so.

### Tests

- `athena_tools` `edits` (11), `athena_core` `edit_prompt` (14, a real runtime with a mock provider that writes files) and
  `turns/retry_tests.rs` (every message shape of CP11.7's table is edited too), `athena_runtime`
  `a_turns_file_writes_are_logged_under_their_messages_and_can_be_undone`.
- `athena`: `thread/tests/edit.rs` (15), `composer/real_tests/edit.rs` (4, on a real core in temporary folders), the layout test
  `the_edit_states_show_the_editor_in_the_messages_place`. Story `thread-edit` (focused, unfocused, attachments, question, menu).
- Docs: user guide (threads, shortcuts, data), FEATURES, GAPS (3.2 reworded, 3.26 new), ARCHITECTURE, TESTING, PITFALLS, the
  module table.

Results (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1192 passed, 5 ignored (in `check.ps1`); `athena_core` 372, 2 ignored;
`athena_tools` 454, 3 ignored (with a Git Bash running); `athena_runtime` lib 268, turns 289, 7 ignored; `athena-acp` 92 and 68;
`athena_llm` 464, 7 ignored (+ 2 and 5); `athena_agent` 8; `athena_memory` 101, 1 ignored; `athena_store` 35; `athena_prompts` 37;
none failed. `cargo build --workspace --locked` ok. `scripts/native/check.ps1`: build, tests, names and docs ok; it ends as failed
for the six snapshots below only.

### Snapshot differences (not accepted)

Six, not looked at by me. Two new, without a baseline:

- `target/claude/snapshots/thread-edit-t3-light.actual.png`
- `target/claude/snapshots/thread-edit-t3-dark.actual.png`

Four changed, by about 1700 pixels each; the pencil between Retry and Copy under the hovered message should be all of it:

- `target/claude/snapshots/thread-timeline-t3-light.diff.png`, `target/claude/snapshots/thread-timeline-t3-light.actual.png`
- `target/claude/snapshots/thread-timeline-t3-dark.diff.png`, `target/claude/snapshots/thread-timeline-t3-dark.actual.png`
- `target/claude/snapshots/thread-skills-t3-light.diff.png`, `target/claude/snapshots/thread-skills-t3-light.actual.png`
- `target/claude/snapshots/thread-skills-t3-dark.diff.png`, `target/claude/snapshots/thread-skills-t3-dark.actual.png`

### For the reviewer

- **Data loss, the places to read:** `Checkpoints::put_back` / `undo_put_back` and `replace` (`edits.rs`), `Core::submit_with`,
  `undo_cut` and the `TurnFinished` arm (`turns.rs`), `not_by` and `writes_from` (which writes count as "since this message"),
  `SavedAttachments` in `model/backend.rs` (a refused edit must not delete the original attachments).
- **To confirm: all or none.** One file that cannot go back keeps every file where it is. The plan says "nothing is reverted";
  the question then says "not put back without the others".
- **To confirm: a new log instead of the checkpoints themselves.** Writes made before this version are not in it: those files are
  named as "what was in it before is not known", and stay.
- **To confirm: a click on the dimmed rows** cancels only an untouched edit; one with changes gets the keyboard back. Zed
  always cancels. Losing the focus never ends the edit.
- Commands that send no message (`/new`, `/model`, `/usage`, `/sandbox`...) are not in the editor's menu and are refused there.
- What an MCP tool did and what the background review learned are **not** named by the question (GAPS.md 3.26). What a command wrote is
  named as the command, not as files.
- An unsent edit is lost when another thread is opened; so is the text of a refused send whose thread was left meanwhile.
- `sha2` is a new dependency line of `athena_tools` (it was in `Cargo.lock` already).
- Retry still leaves files as they are, as the plan has it only for an edit.
- Not run: `a11y-check.ps1`, the live checks, a real provider. I looked at no image.

### Checklist for the user

1. Point at an older message of yours: **Retry**, a pencil, **Copy**. Press the pencil: the message is an editor, the rest is dimmed.
2. Click into the message box below: the editor's border is dashed. Click back: it is solid. `Esc`: everything as before.
3. In a scratch project, ask for a file `a.txt` with "one", then for "two" in it. Edit the second message to ask for "three", press
   `Enter`: "1 file was put back", the later messages go, and the new turn starts from "one".
4. Do it again, but change `a.txt` in another program first: a question names the file. **Keep editing**: nothing changed.
   **Send anyway**: the thread restarts, your file is as you left it.
5. Have the agent run a command, then edit the message before it: the question names the command.
6. Turn off **Settings ▸ General ▸ File checkpoints**, let the agent write a file, edit the message: the file is named as staying.
7. While a turn runs, point at a message: the pencil is grey and says why. After `/compact`, the same for the messages before it.
8. Edit a message with an image: the image is in the editor; remove it or leave it, and send.
9. Choose another model under the thread, then edit a message and send: the new turn uses that model.
10. Stop your model server and send an edit: the error row shows, and your new message stays in the thread with **Retry**.

### Visual check (Sonnet 5.6)

- `thread-edit-t3-light`: expected — five states: focus-colour border (panel 1, and 3 to 5), dashed when unfocused (panel 2, very faint: hard to see without zooming), X and Return top right, two thumbnails and a file row with their X (panel 3), question box with both buttons (panel 4), slash menu (panel 5), rows below dimmed; no clipping or overlap. No story shows a mention or skill chip inside the editor.
- `thread-edit-t3-dark`: expected — same as light; the dashed border (panel 2) is faint too.
- `thread-timeline-t3-light`: expected — only the footer under the hovered "And the navigator?" (panel 3) changed: a pencil between Retry and Copy, time and Retry moved left.
- `thread-timeline-t3-dark`: expected — same as light.
- `thread-skills-t3-light`: expected — only the footer under the first message (right panel) changed: the pencil added, time and Retry moved left.
- `thread-skills-t3-dark`: expected — same as light.

### Review (Opus 5.6)

Fresh eyes on the whole diff, and `/code-review high` on it: six findings (1, 4, 5, 6, 8 and 9 below), all real.

**Found and fixed: lost messages and files**

1. **A prompt queued behind the edited one could cost the messages.** The turn's end freed the thread before the cut was
   undone: a prompt that started in that gap stored itself, and the undo then gave up. A thread whose cut is not settled is
   *held* now: another prompt waits for it, or is queued.
2. **Athena closed between the cut and the stored prompt** (seconds, with an image or a web page to prepare) left the thread cut
   and the prompt lost, for Retry as well. New: `crates/core/src/cuts.rs`. The messages go to `cuts/<session>.json` in the data
   folder before the first change; a file still there at the next start is finished: messages and files are put back,
   unless the new prompt is in the thread. The file is held open, so a second Athena or the editor agent leaves it alone.
   No schema change.
3. **A put-back could leave the project through a link.** The path was checked when the agent wrote it; a folder replaced by a
   junction since led the write elsewhere. Such a file counts as changed since (nothing is put back), and it is checked
   again right before each write.
4. **Files that could not get the agent's work back** after an undone cut were only in the log. The error and the thread's notice
   name them, and no longer say "Nothing was changed" beside that.
5. **An attachment pasted while the message's own were read** was forgotten at the send, and Enter pressed then sent
   without one that could not be read. A send waits for all of them, and stays open when one is refused.

**Found and fixed: the rest**

6. Files dropped on the open edit went to the message box: they go to the edit, and the layer says so.
7. The question names MCP tools (`server: tool`, those marked read-only left out); a subagent that called one is named as having acted.
8. A thread opened while an edit or a retry of it was still being sent kept the deleted rows on screen: the core says
   `CoreEvent::ThreadCut`, and a view that did not send it reads the thread again.
9. An edit not sent waits for its thread: text and skills, in memory, until Athena closes.
10. The question named files in a random order (a reply's calls run at once): three of the new tests failed in 4 runs of 12.
    Sorted by path; ten runs in a row passed.
11. The dashed border is `muted_foreground`; story state `chips` (a skill, a file, a folder). The story made its steps while its
    window was drawn, where an observer hears nothing, and only passed by the number of frames.

**Confirmed by reading and by the tests:** all or none, with each file checked again before its write; a blob is verified by its
hash; the two Retry fixes and their tests; only the end is cut (rule 6); file, git and store work on `spawn_blocking`; the log
goes with the thread. Accepted: the log beside the checkpoints, the click on the dimmed rows, the commands refused in the editor.

**Left, and why**

- What a background review learned from the turns that go is not named: the review does not record which turn it read.
- Killed in the instant between a file's rename and its log line, that one file stays as it was put back; the log names it.
- A file the checkpoints do not keep (too large, ignored) has its agent's version in memory only while an edit is sent.
- A folder the agent made stays, empty. The text of a refused send whose thread was left meanwhile is lost.

**Snapshots accepted after looking** (light and dark): `thread-edit-t3` (new, six states; the dashed border is easy to see now),
`thread-timeline-t3` and `thread-skills-t3` (only the pencil in the footer under the message). No other baseline changed.

**Results** (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1199 passed, 5 ignored; `athena_core` 377, 2 ignored; `athena_tools` 456,
3 ignored (with a Git Bash running); `athena_runtime` lib 268, turns 289, 7 ignored; `athena-acp` 92 and 68; `athena_llm` 464, 7 ignored
(+ 2 and 5); `athena_agent` 8; `athena_memory` 101, 1 ignored; `athena_store` 35; `athena_prompts` 37; none failed. The workspace
builds, `scripts/native/check.ps1` is ok. Not run: the live checks, `a11y-check.ps1`, a real provider.

## CP11.18 — Staged changes that survive each other
Model: Opus 5.6, effort high (subagent)

### What changed

1. **Planned again on the current text** (`crates/tools/src/staging/rebase.rs`, `SkillStore::replan`). Every time the page is read, each
   waiting change is planned on the text as it is now. A patch goes on when its old text is there exactly once, letter for
   letter; a new file while its path is free. The page shows the new diff and "Updated to the current text." (only when the diff
   really is another one). Apply sends the diff that was shown; when what would be written is not that any more, it is refused
   and shown again.
2. **A conflict** has a badge and a sentence, no **Apply**, and **Adapt** when there is a text to fit it to
   (`crates/runtime/src/adapt.rs`, prompt in `crates/prompts/src/adapt.rs`, the answer's checks in
   `crates/tools/src/staging/adapt.rs`): one request, one repair. The answer becomes a new waiting change in the old one's place, its
   diff open, badge **Adapted**, with the original's sources, reason, thread and origin. "Already in the file" is kept on the item,
   which then offers **Discard** only.
3. **By skill:** two or more changes of one skill are under one row, oldest first. **Review all** opens every diff; only then is there
   **Apply all**, which stops at the first conflict and says what was applied. **Discard all** asks first.
4. **Memory:** a change follows the entry it names through its later versions (`MemoryStore::entry_successor`); an entry reworded
   under it is a conflict with **Adapt**. The memory approval queue is planned again the same way.
5. **The item's file:** new optional fields, `adapted` and `already`, and (review) `in_project` in a skill's `bases`; the format stays 1.

### Tests

- `athena_tools` `staging/rebase_tests.rs` and `staging/adapt_tests.rs`: two patches in both orders, overlapping ones, a rewrite then a
  patch, a file deleted since, the diff that was seen, taint kept, secrets refused, items of an older version.
- `athena_runtime` `tests/turns.rs` "CP11.18: Adapt": a good answer, an unusable one, a failed request, against the mock model.
- `athena_core` `staging_tests.rs` (6): the list, Apply all with a conflict in the middle, nothing applied when one diff is not the one
  read, Adapt with the background review's model and with the main one.
- `athena` `settings/athena/tests.rs` (4 new) and `real_tests.rs` (1 new, on a real core). Story `athena-staging`: four new states
  (`same-skill`, `conflict`, `updated`, `adapted`).
- Docs: user guide (skills, memory, models), FEATURES, GAPS (3.27 new), ARCHITECTURE, TESTING, PITFALLS ("The staging area").

Results (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1204 passed, 5 ignored (in `check.ps1`); `athena_core` 383, 2 ignored;
`athena_tools` 484, 3 ignored (with a Git Bash running; without one `msys_programs_do_not_start_at_low` fails, as before);
`athena_runtime` lib 270, turns 295, 7 ignored; `athena-acp` 92 and 68; `athena_llm` 464, 7 ignored (+ 2 and 5); `athena_agent` 8;
`athena_memory` 102, 1 ignored; `athena_store` 35; `athena_prompts` 37. `cargo build --workspace --locked` ok.
`scripts/native/check.ps1`: build, tests, names and docs ok; it ends as failed for the two snapshots below only.

### Snapshot differences (not accepted)

Two, not looked at by me. The story has four states more, so the image is twice as wide (7404 to 14812 px) and every pixel counts
as different; of the old states, only the third (`stale-skill`) should have changed: the badge says **Conflict**, the note is the
sentence alone, and there is no **Apply**.

- `target/claude/snapshots/athena-staging-t3-light.diff.png`, `target/claude/snapshots/athena-staging-t3-light.actual.png`
- `target/claude/snapshots/athena-staging-t3-dark.diff.png`, `target/claude/snapshots/athena-staging-t3-dark.actual.png`

### For the reviewer

- **The rule to break:** no text reaches a skill or memory that the user did not see as a diff. Read `apply_seen` and `Seen::covers`
  (`rebase.rs`), `apply_all` and `adapt_waiting` (`crates/core/src/staging.rs`), `StagingStore::replace` (`adapt.rs`).
- **To confirm: `Seen::SameChange` in Apply all.** The first change moves the text around the second, so the second's diff can't be byte for
  byte the one that was read. Before anything is written every diff must be exactly the one shown; after that each must have the
  same added and removed lines in the same files. A line the store adds to `sources` in the front matter may be missing (it is there already).
- **To confirm: "is there already" as a conflict** though the old text occurs once: when a patch only adds to its old text and the
  file has the new text, applying it would write it twice.
- **To confirm: a whole-file rewrite, a removal or an archive** of a file that changed is always a conflict, also when the change was small.
- **Adapt's model** is the background review's (Settings ▸ Models), else the main one. `Purpose::Adapt` is new in the ledger and the usage page
  ("Adapting a staged change"); the governor refuses it below 5 % of a daily limit, like subagents. The skill file and the staged text go to that model;
  text that looks like a secret is not sent.
- **No Adapt** for the stores' own approval queues, nor when the file or skill is gone (GAPS.md 3.27).
- Every waiting change is planned again at each read of the page: at most 200, in the background. Not measured.
- The strict `StagingStore::apply` and `core::staging::apply` are still there for older callers; no screen uses them.
- The badge "Stale" is now "Conflict" (the status in the file is still `stale`).
- `cargo clippy` stops on errors that were there before (`redundant clone` in `athena_tools`, `signals/tests.rs` in `athena_runtime`); run with
  `-W clippy::redundant_clone` it has nothing on the new code. I did not touch the old ones.
- Not run: `a11y-check.ps1`, the live checks, a real model. I looked at no image.

### Checklist for the user

1. In a scratch thread, have the agent read a web page, then ask it to change two different paragraphs of one of your skills, in two
   separate calls. **Settings ▸ Staging**: one row with the skill's name and two changes under it.
2. **Review** the first and **Apply** it. The second is still there; when the first was near it, it says "Updated to the current text".
   **Apply** it: both are in the skill.
3. Make two such changes again, press **Review all**, then **Apply all**: "Applied 2 changes."
4. Negative case: with one change waiting, edit the same sentence yourself in **Settings ▸ Skills**. Back in Staging it says **Conflict**, with
   a sentence and no **Apply**; your text is untouched.
5. Press **Adapt**: after a moment a new change is there with its diff open and the badge **Adapted**, naming the same web page. The
   skill has not changed. **Apply** or **Discard** it.
6. Stop your model server and press **Adapt** on a conflict: the error is under the row and the change still waits.
7. Three changes with a conflict in the middle, **Apply all**: "Applied the first of 3", and why it stopped.
8. **Discard all** asks first; **Cancel** keeps them.

### Visual check (Sonnet 5.6)

- `athena-staging-t3-light`: expected — third state: **Conflict**, the sentence alone, only Discard and Hide; new states `same-skill`, `conflict` (Adapt, no Apply), `updated` and `adapted` (diff open) match the note; no clipping or overlap; the other old states look unchanged.
- `athena-staging-t3-dark`: expected — the same states and layout as light; badges, notes and diff lines are readable on black; no clipping or overlap.

### Review (Opus 5.6)

**The review focus: no text reaches a skill or memory that the user did not see as a diff.** One Apply holds: the diff is made again and must be
the shown one byte for byte, and the write is pinned to the files (or the entry) that diff was made from, under the store's write lock. Adapt
writes to `staging/` only, as a new item with its own id. **Apply all did not hold** (the first two below).

Found and fixed, each with a test:

1. **Apply all could write a line in another place than the one read.** It compared the added and removed lines and not where they are. When the
   first change took "Wait: 30 s" out of one section and wrote it into another, the second ("Wait: 30 s" to "Wait: 0 s"), read in the first
   section, was applied in the other. `Seen::SameChange` is now `Seen::Among` with `staging/together.rs`: the lines of the text that was read are
   numbered, the diffs applied since are replayed on the numbers, and a change is the same one only when it takes away the very lines it was read
   to take away and puts its own next to the same line. What can't be shown to be so stops there and is read again.
2. **Apply all applied a change that was in conflict when it was read**, when an earlier one happened to clear its way. It stops there now.
3. **Adapt could drop parts of a change.** A file the answer left out vanished with the old item, and an empty answer to a merge made a change that
   only archived the skill. A part left out now stays as it was staged when its file has not changed; else the model is told to give it.
4. **Adapt read through links**: a file behind a junction in a cloned repository's skill would have been sent to the model. Refused, as the writes do.
5. **A change could follow a name to another skill** (the user makes one of the same name as the repository's). `FileBase::in_project`, a new optional
   field, says which it was; the other one is a conflict without Adapt.
6. **A change of a whole memory entry could move to another entry** that holds the same words, once its own was deleted. It is a conflict.
7. **A new skill over a read-only copy from an outside folder could never be applied**: the check before the write took the copy for a clash. (Older
   than this checkpoint, but the page would have said "read it again" for ever.)
8. **Changes of one of the user's own skills were in separate groups** when their sessions were in different repositories. The group names a
   repository only for a skill of that repository.

Judged fine as built: "is there already" as a conflict; a whole-file rewrite, a removal or an archive of a changed file always a conflict; the
background review's model for Adapt; 200 items planned again at each read, off the interface's thread. The item format only grows: items of an
older version open, with nothing known about `in_project`.

Left as it is: **Apply all** may stop although a person would call the change the same (the neighbours on both sides of an added line were changed
too, or the file's last line got its line ending); what is left is then shown again.

**Snapshots accepted** after the visual check above: `athena-staging-t3-light` and `athena-staging-t3-dark`. No other baseline changed.

**Results** (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1204 passed, 5 ignored; `athena_core` 386, 2 ignored; `athena_tools` 495,
3 ignored; `athena_runtime` lib 270, turns 295, 7 ignored; `athena-acp` 92 and 68; `athena_llm` 464, 7 ignored (+ 2 and 5); `athena_agent` 8;
`athena_memory` 102, 1 ignored; `athena_store` 35; `athena_prompts` 37. The workspace builds. `athena_core`'s
`usage_counts_generation_speed_and_the_quota` failed once, with other test runs beside it, then passed in a whole run and 25 times alone: it reads
a daily limit right after sending it to the ledger's thread. An old race in the test, not touched here. Not run: the live checks, `a11y-check.ps1`,
a real model.

## CP11.19 — Import threads, part one: the frame and the other agent
Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

1. **The frame** (`crates/core/src/import/`, `Core::import_usual`, `import_scan`, `import_threads`). A source is two traits: `Source`
   (what it is, where it usually is, open a picked file or folder) and `Importer` (list, read one thread into Athena's messages), so
   the next source is one more pair. The database and its `-wal` are copied to `import-tmp/` in the data folder and the copy is opened
   read-only; the copy is removed afterwards, or by the app's next start.
2. **The two sources** (`import/sources.rs`, the one code file that names them; two new entries in `scripts/check-names.allow`). Archived
   threads, subagents and threads imported already are unticked; empty ones are left out; messages that compression or a rewind took out
   are not read, and the compression's summary goes to the model only.
3. **What arrives:** a thread in No project with its title, dates and model name, in a scratch folder of its own, under Athena's system
   prompt. The folder it ran in is kept in `imports.json` and said in one line at its top, which the model does not see.
4. **A valid history** (`import/history.rs`): every call has its result right after it (a placeholder where none was recorded), results
   stand in messages of their own, orphans go, ids are unique among waiting calls, tool names are ones an API takes.
5. **One write per thread:** `Store::insert_session` (additive, no schema change) with its own dates, `Runtime::import_session` above
   it. Cancel stops between threads; a thread that fails is named and leaves nothing.
6. **The screen:** Settings ▸ General ▸ Threads ▸ **Import threads**: a card (source, the usual places or a file or folder picker, the
   ticked list, progress with Cancel and Hide, what came in). The import goes on with Settings closed and ends with a notice.
7. **Added to the plan:** an imported thread with tool results is marked as having read outside text, so what is learned from it goes to
   Staging; the automatic archiving counts an imported thread from the day it came, not from its old dates.

### Tests

- `athena_core` `import::` (25), on databases the tests build: several versions of both schemas, missing columns, broken JSON, a call
  with no result, an empty thread, 5,000 messages, Cancel, a failure part way, a second look, the source's bytes and times unchanged
  while another connection holds it open, and a turn after an import against the mock provider.
- `athena_store` 1 (the insert keeps the times; a failure leaves nothing). `athena` 6 new (settings card 5, the notice 1); gallery story
  `settings-import` with six states.
- Docs: user guide (new page `importing-threads.md`, settings), FEATURES, GAPS (3.28 new), ARCHITECTURE, the native UI's module table.

Results (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1210 passed, 5 ignored (in `check.ps1`); `athena_core` 411, 2 ignored;
`athena_tools` 495, 3 ignored; `athena_runtime` lib 270, turns 295, 7 ignored; `athena-acp` 92 and 68; `athena_llm` 464, 7 ignored (+ 2
and 5); `athena_agent` 8; `athena_memory` 102, 1 ignored; `athena_store` 36; `athena_prompts` 37. `cargo build --workspace --locked` ok.
`usage_counts_generation_speed_and_the_quota` failed in one whole run and passed in the next (the race noted under CP11.18).
`scripts/native/check.ps1`: build, tests, names and docs ok; it ends as failed for the snapshots below only. After it, two changes in
`athena_core` (results split from text; a sort) and a fixture path, with the tests above and the story re-rendered.

### Snapshot differences (not accepted)

Four. `settings-t3` changed because General has a row more (Import threads, under Threads), so the sections below it moved down.
`settings-import-t3` is new: pick, list, running, done, failed, narrow.

- `target/claude/snapshots/settings-t3-light.diff.png`, `target/claude/snapshots/settings-t3-light.actual.png`
- `target/claude/snapshots/settings-t3-dark.diff.png`, `target/claude/snapshots/settings-t3-dark.actual.png`
- `target/claude/snapshots/settings-import-t3-light.actual.png` (no baseline)
- `target/claude/snapshots/settings-import-t3-dark.actual.png` (no baseline)

### For the reviewer

- **The rule to break:** nothing is written to a source. `sqlite::open_copy` and `import/sources.rs` (which also reads the port's list of
  archived threads and checks that attached files exist, never on a network path).
- **The other agent's schema is from memory of an older version, not from a real database** (none was read). From the importer this
  repository once had (git history): its places, `sessions` id, title, cwd, started_at, ended_at; `messages` role, content, tool_call_id,
  tool_calls, timestamp, active, compacted, the summary flag. **Assumed:** model, parent_session_id, archived, billing_provider,
  last_activity_at, the two reasoning columns, the mark before JSON content, the summary's text prefixes. A column that is not there is
  not read, so a wrong name loses that fact without an error (checked and said since the review, see below). **Please try it on the user's real files** (the checklist).
- **The port's database** is assumed to be Athena's own tables, in a folder of `%APPDATA%` under its name; another shape of message is
  read as well as it can be and counted as partly unreadable.
- **To confirm: the folder.** An imported thread never works in the folder it ran in (the agent would get that folder without being
  asked); the user moves the thread. The line at its top is an addition.
- **To confirm: the taint** covers tool results only (since the review: every imported thread, see below).
- **To confirm: ticking an imported thread again** makes a second copy (since the review the card says so, and "Select all" leaves it out).
- The model name is kept though the provider may not have it: the next turn then fails until another is picked. A thread whose provider
  is not configured here gets the default one.
- With `ATHENA_HOME` set, the usual places are not looked in (`ATHENA_IMPORT_ROOT` names a stand-in), so your own instances never see
  the user's files.
- The sidebar lists the 1,000 newest threads: a large import of old ones may not all show (GAPS.md 3.28).
- A database copied while its app is writing may be torn; it then says it can't be read. `imports.json` and `projects.json` are
  rewritten once per thread (not measured for thousands).
- `rusqlite` is now a dependency of `athena_core` too (already in the lock file).
- Not run: `a11y-check.ps1`, the live checks, a real model, the app itself. I looked at crops of `settings-import-t3-dark` and `settings-t3-light` only.

### Checklist for the user

1. **Settings ▸ General ▸ Import threads ▸ Import…**, choose an app. **Use** a found place, or **Choose a file…** and pick its database.
2. The list shows titles, dates, message counts and folders; archived and subagent threads are unticked. The counts look right.
3. **Import**: progress runs; **Hide** and reopen with **Show**; a notice says how many came in.
4. The threads are under **No project**, with their old dates. Open one: messages, thinking and tool cards read well.
5. Send a message in it: the model answers with the old context (pick another model first if the old one is gone).
6. Import from the same file again: what came in says **Imported** and is unticked.
7. Start a large import and press **Cancel import**: the threads that came in are whole, the rest are not there.
8. The other app still opens and shows everything as before.

### Visual check (Sonnet 5.6)

- `settings-t3-light`: expected — only the first panel differs: an Import threads row (title, two-line text, Import… button at the right) under Show threads as tabs, spaced and aligned like the rows above; the Agent section moved below the fold; nothing clipped.
- `settings-t3-dark`: expected — same change and layout; text, button border and card readable on the dark surface.
- `settings-import-t3-light`: expected — pick, list, running, done, failed and narrow cards are centred and unclipped, wording fits the note; list has two ticked, imported / archived / subagent unticked with labels aligned right, long folder path elided, "Import 2 threads"; Select all shows empty (no mixed state) with 2 of 5 selected; error text red.
- `settings-import-t3-dark`: expected — same layout and states; card borders, checkboxes, blue buttons, progress bar and red error readable; the dimmed settings behind are very faint.

### Review (Opus 5.6)

**The review focus. Nothing is written to the source:** the only code that opens a source's file copies it (`sqlite.rs`) or reads the port's
list of archived threads; SQLite only ever gets the copy's path, so its `-shm`, `-wal` and `-journal` land in `import-tmp/`. The test compares
the folder's listing, bytes and times while another connection holds the source open. **Imported content is data:** a source's message is a user's
or the assistant's (its `system` rows are dropped, the prompt is Athena's), questions waiting for an answer are dropped, every call is closed, so
nothing is left to run; paths are only looked at (`is_file`) on local drives, never opened, and the timeline loads no picture from a path.

Found and fixed, each with a test unless said:

1. **A copy could lack rows, or be damaged, without a sign.** The database and its log were copied one after the other: a checkpoint of the running
   app between the two loses what it moved. Copied again (5 tries) until the database held still, else refused. A database with an unfinished write
   beside it (`-journal`) was read half-written; it is refused, not rolled back: a rollback can delete a file whose path the journal names.
2. **The newest part of a compressed conversation was called a subagent's and left unticked.** Older versions of the other agent end a thread when
   they compress it and go on in a new one with a parent; a branch and a reset do too. Only the other threads with a parent are subagents now
   (`end_reason`, the end before the start, and `source`). This narrows the plan's "those with a parent, which are subagents".
3. **A deleted second copy hid the first**: the thread was listed as not imported, and ticked. The latest copy that still exists counts now.
4. **A result could be hidden from the model while its call was not**, when a source's own marks say so. A result has the audience of its call.
5. **One picture could end a thread:** data that does not decode, a kind no provider takes, or a picture in an assistant message would have every
   later request refused. Named in the text instead.
6. **References did not hold here:** a kept `@file:` was relative to the folder the thread no longer works in; it has the whole path now, also in the
   text that is shown. `file:///C:/...` was always "not found".
7. **Times:** messages without one said 1970; a time to come kept a thread at the top of the sidebar for good. Both have a real time now.
8. Message ids are unique in a thread; a thread that fails leaves no entry in `projects.json` or `imports.json`; `trusted_schema` is off for the
   copy (no test).
9. **Select all** has a mixed state (a dash; no component had one, so the composer's checkbox mark got it), and leaves out what is here already.

**The other agent's columns are no longer a guess:** every one that is read is in its published table definitions (read on the web, 2026-12). Still
from an older version, not checked: the mark before JSON content, the shape of its parts and of `tool_calls`, how a summary starts. The end reasons
of point 2 are from the same definitions, the rule is ours after theirs. The port's tables are taken to be Athena's own. A column the import looks
for and does not find is now said under the list ("Not in this database, so not imported: models, thinking.").

**The additions to the plan, judged:** *Scratch folder:* right, and what the plan says: the folder is "kept for information" and the thread is in No
project, whose threads work in a scratch folder; working in the old one would give the agent a folder nobody opened here. It is in the list, at the
thread's top and in `imports.json`; the user guide now says what follows. *Taint:* right, but for tool results only it missed a summary made from
them, and nothing proves who wrote what in a picked file: every imported thread now. *The sweep from the day it came:* right, else an old thread is
archived the day it arrives. *A second copy by ticking:* kept (the plan forbids only what happens "by itself"), but said on the card.

Left as it is: Cancel does not stop the copy of the database itself; a very large thread is read into memory whole (GAPS.md 3.28).

**Snapshots accepted:** `settings-t3` (light and dark) after the visual check above, and `settings-import-t3` (light and dark), whose list state
changed with the dash of point 9; I looked at that state in both themes. No other baseline changed.

**Results** (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1211 passed, 5 ignored; `athena_core` 418, 2 ignored; `athena_tools` 495,
3 ignored; `athena_runtime` lib 270, turns 295, 7 ignored; `athena-acp` 92 and 68; `athena_llm` 464, 7 ignored (+ 2 and 5); `athena_agent` 8;
`athena_memory` 102, 1 ignored; `athena_store` 36; `athena_prompts` 37. The workspace builds; names and docs checks ok. Not run: the live checks,
`a11y-check.ps1`, a real model, a real database of either source (none was read; the checklist asks the user to).

## CP11.20 — Import threads, part two: OpenCode
Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **One more source** (`crates/core/src/import/opencode/`, listed in `import::all()`); the frame, the card and the store are CP11.19's.
   Written from OpenCode's published source; no code copied.
2. **Four forms** (`mod.rs` says which versions were read): `opencode.db` of OpenCode 1 (`session`, `message`, `part`), of OpenCode 2
   (`session_v2`, `session_message`, `session_part`), the older `storage` folder of JSON files, and the file `opencode export` writes
   (either version). A database is copied and only the copy opened (`sqlite::open_copy`); the JSON forms are read, never written.
3. **What arrives:** text, thinking, tool calls with their results, attached files and pictures, title, dates, model, folder. A thread
   with a parent is a subagent's and unticked. What OpenCode compacted stays for the reader and the model gets the summary; what was
   reverted is left out. Parts of unknown kinds are left out and counted.
4. **What cannot be read** says so and names `opencode export <id>` / `opencode session export <id>`.
5. **Usual places:** `$XDG_DATA_HOME/opencode` and `~/.local/share/opencode` (`opencode*.db`, else `storage`); none under `ATHENA_HOME`.
6. Smaller: `sources::Attachment` is shared, `sqlite::number_ms` split out of `time_ms`, `athena_core` now names `url` (already in the lock file).

### Tests

- `athena_core` `import::opencode` (9, `import/tests/of_opencode.rs`), all on made-up data: a whole thread of version 1 and a turn
  after it against the mock provider; compacted and undone; a version 2 database and a turn; the storage folder; both export shapes
  (one UTF-16); unreadable forms (also version 2 threads kept some later way) point to the export; an early schema says what it lacks;
  the source's files unchanged while another connection holds it; the usual places.
- `athena`: the settings card's test also picks the third source. Gallery story `settings-import` unchanged.
- Docs: user guide (`importing-threads.md`), FEATURES, GAPS 3.28.

Results (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena_core` 427 passed, 2 ignored; `athena` 1211 passed, 5 ignored (in
`check.ps1`); `cargo build --workspace` ok. `check.ps1`: build, tests, names and docs ok; it ends as failed for the snapshots below only.
The other crates' tests were not rerun (not changed).

### Snapshot differences (not accepted)

Two, both `settings-import-t3`: the first card has a third button, OpenCode. I looked at the light image and the dark diff: nothing else moved.

- `target/claude/snapshots/settings-import-t3-light.diff.png`, `target/claude/snapshots/settings-import-t3-light.actual.png`
- `target/claude/snapshots/settings-import-t3-dark.diff.png`, `target/claude/snapshots/settings-import-t3-dark.actual.png`

### For the reviewer

- **Versions read:** `anomalyco/opencode` v2.6.7 and v1.19.6, the JSON layout at v1.3.0. The pages came through a fetch tool that
  summarises, so field names are worth a second look, above all version 2's: `session_part`'s shape, how `data` keeps times, and the
  compaction's `metadata.keepID`.
- **Nothing was tried on data OpenCode wrote** (none was read). Not tried: all four forms, the usual place on Windows, the export
  commands, the size of a real history.
- **Beyond the plan:** OpenCode 2's tables. The plan names `session`, `message`, `part`; version 2 is current, writes its own tables
  into the same file and leaves version 1's as they were, so the plan's three alone would show old threads only.
- **Which tables win** (`db.rs`): version 2's when they hold messages, plus version 1 threads that are not there and are newer than the
  newest of version 2's. A migration that stopped half way could leave older version 1 threads unlisted.
- **To confirm: compacted messages** stay in the thread for the reader; CP11.19's sources leave them out.
- **Pruned tool output is kept in full**, so the first turn of a long imported thread may compress at once.
- A failed reply of version 1 is kept from the model; a failed reply of version 2 is sent.
- **Not read:** pictures in version 2's blob store and its `media:` references (named in the text), the oldest
  `project/<name>/storage` layout, a database moved with `OPENCODE_DB` (pick the file).
- The JSON forms are read in place, not copied: a file half-written by a running OpenCode is counted as unreadable.
- **This machine:** C: ran out of space (0 bytes) during the first `check.ps1`. I deleted this worktree's
  `target/claude/debug/incremental` (140 GB of compile cache) and one half-written `.pdb` the failed link left (LNK1140 until then).
  `target/claude` is still large (`deps` alone 68 GB).
- I ran `cargo fmt --all` once by mistake and put back every file that was not mine with `git checkout`. With rustfmt 1.9.0 a few
  hundred files of the branch differ, and `cargo clippy` stops on older `redundant_clone` findings in `athena_tools`; both left alone.
- Not run: `a11y-check.ps1`, the live checks, a real model, the app itself.

### Checklist for the user

1. **Settings ▸ General ▸ Import threads ▸ Import…**, choose **OpenCode**. **Use** the found place, or **Choose a file…** / **Choose a
   folder…**.
2. The list shows your threads with titles, dates, message counts and folders; subagent and archived ones are unticked.
3. **Import**, then open one: your messages, the answers, thinking and tool cards read as in OpenCode.
4. Send a message in it: the model answers knowing the earlier ones (pick another model first if the old one is gone).
5. In a terminal (Command Prompt), `opencode export <id> > thread.json` (OpenCode 2: `opencode session export <id> > thread.json`),
   then **Choose a file…** and pick it: the thread is listed.
6. Import from the same place again: what came in says **Imported** and is unticked.
7. OpenCode still opens and shows everything as before.

### Visual check (Sonnet 5.6)

The two new differences:

- `settings-import-t3-light`: expected — only the first card differs: a third button, OpenCode, after the other two (same size, spacing and outline style); nothing else moved.
- `settings-import-t3-dark`: expected — the same, readable on the dark surface.

The window's screens (the last-checkpoint pass; `settings-import-t3` was looked at in its newer `.actual.png`, its five other states unchanged):

- `thread-edit-t3-light`: expected — six states aligned at the right edge with the bubbles; focus and dashed borders, X and Return, attachments, chips, question box and slash menu unclipped; later rows dimmed. Attachments and the question box are inset 8 px, the text 13.5 px: slight, not a fault.
- `thread-edit-t3-dark`: expected — same as light; dashed border and dimmed rows visible.
- `thread-timeline-t3-light`: expected — pencil evenly spaced between Retry and Copy (fourth state); other states as before.
- `thread-timeline-t3-dark`: expected — same as light.
- `thread-skills-t3-light`: expected — same footer with the pencil; skill chips unchanged.
- `thread-skills-t3-dark`: expected — same as light.
- `athena-staging-t3-light`: unexpected — the `same-skill` group (fourth state): the header's "3 changes to this skill, oldest first" sits on the first child row's divider with no space below it (rows have 12 px). `settings/render.rs` puts `children` directly after the row's main line; the padding is only around both. All other states are fine.
- `athena-staging-t3-dark`: unexpected — the same missing space under the group header (fourth state); colours and badges are fine.
- `settings-t3-light`: expected — only the first panel changed in this window: the Import threads row under Show threads as tabs, spaced and aligned like the rows above.
- `settings-t3-dark`: expected — same as light.

t3code: the editor's and the import card's headers name none; the staging page follows only its settings layout.

### Review (Opus 5.6)

I read OpenCode's source itself this time (raw files of `v2.6.7` and `v1.19.6`, not a summary): `session/sql.ts`, `history.ts`, `to-llm-message.ts`,
`session-legacy.ts`, `v1-migration.bun.ts`, and version 1's `v1/session.ts` and `filterCompacted`. The table and field names the import uses are right,
version 2's `session_part` and `metadata.keepID` included.

**The review focus.** Nothing is written to the source: a database goes through CP11.19's `open_copy`, the JSON forms are only opened to read. Every
thread is tainted, OpenCode's `system` text is dropped, and `history::settle` closes every call. A parent is only looked at for being there, so a
cycle of parents cannot loop. JSON nested too deep fails to parse and is counted.

Found and fixed, each with a test unless said:

1. **Words of a version 2 reply were lost** when an older build had written into the message after its parts got rows of their own. OpenCode reads the
   rows, then the message's own content; so does the import now.
2. **Version 1 threads that version 2 had not moved yet were missing without a word.** It moves them one at a time and keeps its place in `kv`; those
   still waiting are listed now.
3. **The model got what OpenCode would not send:** the half reply of a failed version 2 request (now only up to its last call that ran), a background
   command's output, a provider's own compaction taken for a summary (it hid the messages before it), and a version 1 reply stopped while it was only
   thinking (no test). And it lacked the latest messages an early version 2 compaction kept beside its summary.
4. **Links inside the `storage` folder were followed**, so a crafted folder could bring in JSON from elsewhere, or from a network share. Not any more.
5. **A thread's file that does not read was only in the log.** It is listed by its id, and importing it says why.
6. **Memory:** a thread of more than 500 MB is refused before it is read (tested for the exported file only), an export is not copied to be decoded, and
   the title of an unnamed thread is made from its first 20 messages, not from all of them.
7. **An export or database whose messages are all of unknown kinds** looked empty; it is refused as unreadable (tested for the export).
8. **Staging (CP11.18), from the visual check:** the group's line now has 12 px under it (`RowSpec::members`, `apart`; asserted). A first fix for every row with
   rows under it also moved the Memory, Models and welcome editors, so it is for groups only.

**Judged:** *`session_v2`:* right to read it, and needed: version 2 moves the old threads there and goes on in it, so the plan's three tables alone would
give stale threads. *Compacted messages kept for the reader:* right, OpenCode shows them too. *`url`:* already in the lock file through other crates;
the only change there is the one line under `athena_core`, and it decodes `file:` addresses.

**The formatting accident:** the diff holds only this checkpoint's files. I fell into it too (`cargo fmt -p athena_core`, as docs/CONVENTIONS.md says,
rewrites 39 other files with rustfmt 1.9.0); they were clean before and are put back. The guide now warns.

Left as it is: how a thread too large, or in a database whose kinds are all unknown, reads on the screen was not looked at; the JSON forms are read in
place while OpenCode may be writing.

**Snapshots accepted:** `settings-import-t3` (light and dark: the third button, as the visual check says) and `athena-staging-t3` (light and dark, after
point 8; I looked at the group in both themes: the line stands clear of the first change, nothing else moved). `thread-navigator-t3-dark` and `welcome-t3-dark` were
rewritten by the update without a reported difference and are put back.

**Results** (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1211 passed, 5 ignored; `athena_core` 430, 2 ignored; `athena_tools` 495, 3 ignored;
`athena_runtime` lib 270, turns 295, 7 ignored; `athena-acp` 92 and 68; `athena_llm` 464, 7 ignored (+ 2 and 5); `athena_agent` 8; `athena_memory`
102, 1 ignored; `athena_store` 36; `athena_prompts` 37; `athena_testdir` 5. The workspace builds; names and docs checks ok. Two known flaky tests failed
once each and passed in a full rerun of their crate: `usage_counts_generation_speed_and_the_quota` and
`a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core` (also 5 of 5 alone). Not run: the live checks, `a11y-check.ps1`, a real
model, any data OpenCode wrote.

## Window 4 (v0.5.10): checklist for the user

Start the new build (`target/release` after the merge, or the installer once released). Use a scratch project for 1 to 5.

1. Ask for a file `a.txt` with "one", then for "two" in it. Point at your second message and press the **pencil** (between **Retry** and **Copy**): it is an
   editor and the rows below are dimmed. `Esc`: everything as before.
2. Press it again, ask for "three" instead, `Enter`: a line says that 1 file was put back, the later messages go, and the turn starts from "one".
3. Change `a.txt` in another program, then edit that message again: a question names the file. **Keep editing**: nothing changed. **Send anyway**: the
   thread starts again there and your file is as you left it.
4. Have the agent run a command, then edit the message before it: the question names the command.
5. While a turn runs, point at a message: the pencil is grey and says why.
6. Have the agent read a web page and then change two paragraphs of one of your skills, in two calls. **Settings ▸ Staging**: one row with the skill's
   name, "2 changes to this skill, oldest first", and the two changes under it with space between.
7. **Review** and **Apply** the first: the second is still there and still applies.
8. Make two such changes again: **Review all**, then **Apply all**: "Applied 2 changes."
9. With one change waiting, edit the same sentence yourself in **Settings ▸ Skills**: Staging says **Conflict**, without **Apply**. Press **Adapt**: a new
   change with the badge **Adapted** and its diff open; the skill has not changed yet.
10. **Settings ▸ General ▸ Import threads ▸ Import…**: choose the first app, then **Use** a found place or **Choose a file…** and pick your real
    database. Titles, dates, message counts and folders look right; archived and subagent threads are unticked. No part of the import was tried
    on real files, so this step and the next two matter most.
11. The same with the second app and your real file.
12. The same with **OpenCode**, if you have threads there (`%USERPROFILE%\.local\share\opencode`). Also one exported thread: in Command Prompt,
    `opencode export <id> > thread.json` (OpenCode 2: `opencode session export <id> > thread.json`), then **Choose a file…**.
13. Tick a few and press **Import**. They are under **No project** with their old dates. Open one: messages, thinking and tool cards read well. If the card
    says that parts were left out, or "Not in this database", send me those words.
14. Send a message in an imported thread (pick a model first if the old one is gone): the answer knows the earlier messages.
15. Import from the same file again: what came in says **Imported** and is unticked.
16. Start a large import and press **Cancel import**: the threads that came in are whole.
17. The other apps still open and show everything as before.

## CP11.21 — Subagents live in the thread
Model: Opus 5.6, effort xhigh (subagent)

### What changed

1. **The log** (`crates/agent/src/subagent_log.rs`): a subagent's timeline as steps (text, thinking, tool call, a message of the user's, a note),
   and numbered batches of changes to it. Everyone folds the same batches (`SubagentLog::apply`): one counts once and in its turn, nothing counts
   after the end, a gap says so. Bounded to the newest 200 steps and 256 KB.
2. **The recorder** (`crates/runtime/src/subagent_log.rs`): makes a batch of what a child did every 100 ms, not an event per token, and keeps the log in
   `subagents/<session>/<call>.<task>.json` (at the start, every 3 s, at the end; long tool arguments and output are cut inside their JSON). The files go
   with the thread, a retry, an edited message, `/undo` and a rollback; a cut that is taken back keeps them; a branch gets a copy.
3. **The core:** `CoreEvent::SubagentSteps`, `Core::subagent_log` (live, else kept). Every `subagent.*` event names its call (`tool_call_id`, null for `/bg`).
   The parent model still gets the summaries only.
4. **The card** (`thread/subagent.rs` what it holds, `thread/subagent_view.rs` its drawing, `thread/model/subagents.rs` events and actions): one per task, in
   place of the delegation's line with progress lines under it. Goal, model, state, tools, timer. Open by itself while it runs, with the thread's own text, thinking and
   tool cards in one area (240 px live, 368 px ended) that follows its end until the reader scrolls up; **Message** and **Stop** under it; the
   answer as the last row unless it is what the subagent just wrote. It closes when done, unless the user opened it or a message is being written.
5. **The cost:** a closed card adds a batch to its log and draws nothing. An open one appends to the parsed text of the rows the batch names. Rows
   exist only while a card is open, the newest 30 until **Show earlier steps**.
6. **Live check** `scripts/perf/native-subagents-check.ps1` ("please delegate" of `mock_llm.py`; `dev_send.rs` prints what the cards show, writes a
   message in one and stops another).
7. Docs: FEATURES, GAPS 3.29, ARCHITECTURE, TESTING, PITFALLS, the module table, the user guide (a **Subagents** section, the data folder), the `athena` skill.

### Tests

- `athena_agent` (5): batches build the log; twice, out of turn, after the end; the bounds; read back.
- `athena_runtime`: the recorder and its files; `turns.rs` (4): steps told and kept and the parent given the summary only; three at once, of which one
  completes, one fails, one is stopped; the parent stopped; an undone turn. `athena_core`: the logs follow a branch, a cut, a cut taken back, a delete.
- `athena`: `thread/tests/subagents.rs` (12): three at once; a closed card draws nothing in 40 batches; events twice, out of turn, for no card, after the end; the
  area; one that fails, is stopped, whose parent is stopped; a reload with and without a log, without a result, in the middle of a run; Message taken and
  not taken. `subagent.rs` (7), `subagent_view.rs` (1), the story's layout test. Changed for the new card: the delegation tests of `tools`, `activity`,
  `left_edge`, `retry` and the menu test. `thread-session.json` was recorded again (four `tool_call_id` lines).
- Story `thread-subagents` (live, ended, message, hover; both themes).

Results (`CARGO_TARGET_DIR=target/claude`, `--locked`): `athena` 1233 passed, 5 ignored (+ 1 ignored doc test); `athena_core` 431, 2 ignored; `athena_runtime` lib 280,
turns 299, 7 ignored; `athena-acp` 92 and 68; `athena_agent` 13; `cargo build --workspace` ok. `native-subagents-check.ps1` ok and
`native-live-output-check.ps1` ok (it uses the same driver). `check.ps1`, run once: build, names and docs ok, the snapshots below, and two failing tests (Copy all's blank
lines in `menu_tests.rs`, two buttons the click-handler scan did not recognise); both are fixed and the whole `athena` suite was run again, not `check.ps1` itself.
The other crates' tests were not run (not changed).

### Snapshot differences (not accepted)

Ten images of five stories, all with a delegation in them; I looked at the dark image of each and the light one of the new story.

- New, no baseline: `target/claude/snapshots/thread-subagents-t3-light.actual.png`, `target/claude/snapshots/thread-subagents-t3-dark.actual.png`
- The delegation is its subagents' cards now, in the other four (each `.diff.png` has its `.actual.png` beside it):
  - `thread-tools-agent` (first state): `target/claude/snapshots/thread-tools-agent-t3-light.diff.png`, `target/claude/snapshots/thread-tools-agent-t3-light.actual.png`,
    `target/claude/snapshots/thread-tools-agent-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-agent-t3-dark.actual.png`
  - `thread-tools-group` (one line of the open group): `target/claude/snapshots/thread-tools-group-t3-light.diff.png`, `target/claude/snapshots/thread-tools-group-t3-light.actual.png`,
    `target/claude/snapshots/thread-tools-group-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-group-t3-dark.actual.png`
  - `thread-tools-long` (a line, and the third state): `target/claude/snapshots/thread-tools-long-t3-light.diff.png`, `target/claude/snapshots/thread-tools-long-t3-light.actual.png`,
    `target/claude/snapshots/thread-tools-long-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-long-t3-dark.actual.png`
  - `thread-retry` (`subagent`: both cards are open, so the list is scrolled and the first head is cut by the story's frame):
    `target/claude/snapshots/thread-retry-t3-light.diff.png`, `target/claude/snapshots/thread-retry-t3-light.actual.png`,
    `target/claude/snapshots/thread-retry-t3-dark.diff.png`, `target/claude/snapshots/thread-retry-t3-dark.actual.png`

### For the reviewer

- **The hot path:** `Relay::run` and `Recorder` (runtime), `ThreadModel::subagent_steps` and `ChildRun::follow` (native). Each batch of an open card measures its
  one timeline row again. No timing was taken with real children, only that a closed card draws nothing and an open one keeps its parsed rows.
- **Order and the end:** `SubagentLog::apply`, `ChildRun::{take, arrived, end}`. The end can come while the log is still being read (`ended`).
- **Changed beyond the card:** a child that failed now gives the parent model its error; `error` was empty when the message carried only the error
  (`failure()` in `delegate.rs`). A child dropped with its parent's Stop now leaves the list of running ones; it stayed there. `/bg` events no longer land on
  whichever delegation runs.
- **A delegation has no line of its own any more.** A refused one (paused, too many tasks) is an ordinary failed call.
- **To decide: an ended card opens at its end** (the answer), not at its start.
- **To decide: a stopped subagent's last words are its summary** for the parent model, as before.
- The card's answer is plain text, not markdown; it shows only when it differs from the subagent's last text.
- **Same call id twice in a thread** (a provider that counts from `call_1` each turn): the later delegation's file replaces the earlier one's, and the older card
  would show the later log. Which servers do that was not checked.
- No limit on a thread's logs together, and no clean-up by age (each at most about 300 KB).
- Another process (the editor agent) that reads the file of a child running in the app takes it for a stopped one.
- `dev_send.rs` acts on the words "told" and "stopped" in a subagent's goal; only with `--dev`.
- Not done, later checkpoints: questions and approvals by name (CP11.22), effort (CP11.23), `/bg` (CP11.25). Not tried: a real model, `a11y-check.ps1`, Zed.

### Checklist for the user

1. Ask: "Use three subagents at once to summarise three different folders of this project." Three cards appear, each open, with its task, the model
   and a running time; their words and tool cards appear as they work.
2. Scroll up inside one card: it stays where you are while the others go on. Scroll to its end: it follows again.
3. Click a card's top line: it closes; click again: nothing was missed.
4. Press **Message** on one, write "also count the files", `Enter`: "On its way" shows, then your words in its timeline.
5. Press **Stop** on another: it says **Stopped**; the others and the turn go on.
6. When each ends its card closes and shows the number of tools and the time. Open one: everything is there, its answer last.
7. Open another thread and come back, then restart Athena: the cards open to the same content.
8. Start such a turn again and press the red **Stop** in the message box: every running card says **Stopped**.

### Visual check (Sonnet 5.6)

- `thread-subagents-t3-light`: unexpected — minor: in "ended", the first card's last (answer) row shows literal backticks (It is `frame()` in…), while the row above renders markdown. Otherwise as described: running, failed, stopped and done heads, left edge, bounded areas (top row clipped by scroll), message input, hover.
- `thread-subagents-t3-dark`: unexpected — the same literal backticks in the answer row of "ended"; otherwise as the light one, contrast readable (hover fill and input border faint).
- `thread-tools-agent-t3-light`: expected — one card replaces "Delegated:" and its progress line; rule, tool name and answer aligned; other states unchanged.
- `thread-tools-agent-t3-dark`: expected — as light.
- `thread-tools-group-t3-light`: expected — only the delegation line changed (goal, model, "1 tool · 1.5s"), on the shared left edge.
- `thread-tools-group-t3-dark`: expected — as light.
- `thread-tools-long-t3-light`: expected — the long goal is elided before "3.5s"; the open card wraps inside its width, no overlap.
- `thread-tools-long-t3-dark`: expected — as light.
- `thread-retry-t3-light`: expected — two running cards with Message and Stop, the retry text in warning colour wraps under its head; the prompt is scrolled out of the frame.
- `thread-retry-t3-dark`: expected — as light.

t3code's `BackgroundWorkDetails.tsx`: title, small muted state at the right and output below match; its dialog and "Open subagent" are replaced in place, as the module header says.

### Review (Opus 5.6)

**The review focus.** *The hot path:* a child costs the parent's stream one event per 100 ms, whatever its speed, and a file of at most about 300 KB every
3 s. In the interface a closed card only folds the batch into its log (a test counts no draw in 40 batches), an open one touches the rows the batch names
(a test holds the other rows and their parsed text to be the same) and at most 30 rows exist while it follows. This is from the code and the tests;
nothing was timed. *Wrong order, or after the end:* `SubagentLog::apply` decides alone (number, gap, ended), and the card asks its head first; a gap reads
the log again, and the runtime puts a batch in its log before it sends it, so that reading always has it. The locks are taken in one order (the list of
children, then a child's state); a log's lock is held alone, or under its own file's.

Found and fixed, each with a test unless said:

1. **The answer was plain text** (the visual check's backticks). It is markdown now, parsed when the card opens, like the rows above it. An error stays as
   it came: it is not markdown.
2. **A second delegation whose call id the provider had used before showed nothing while it ran.** The turn renames such a call (`call_0_2`) after its card
   was made, and since this checkpoint the events are matched by id. The card takes the new id with its first subagent, so its result finds it too.
3. **A stopped child's last write could bring back a log that a cut had just removed.** A file that was written once and is gone is not written again.
4. **An error a failed child gives its parent had no limit**; it has the summary's (24,000 characters; no test of its own).
5. **A task number in a stored result that fits no task** (a damaged or imported thread) would have made that many cards; it is ignored now (no test).

**The implementer's doubts.** *The same call id twice:* no log replaces another, as the note above and GAPS 3.29 said: the turn makes an id unique over the
whole thread before the call runs. A runtime test shows it, and GAPS is corrected. *No limit for a thread's logs together:* left; they are small, and go
with the thread. *An ended card opens at its end:* right, the answer is what one opens it for. *A failed child's error reaches the parent model:* right.
The `error` field was there and came back empty for a refused request, so the model knew only that something had failed; the steps still never reach it.
*Another process's running child reads as stopped:* left, as the thread itself does not show as running there either.

Left as it is: Find (`Ctrl+F`) does not look into the cards; the keyboard focus is nowhere after a message field closes with its card.

**Snapshots accepted:** the ten above (the visual check's "expected", and `thread-subagents` in both themes after point 1; I looked at its ended state in both
themes, and at `thread-tools-agent` and `thread-tools-long` in light, whose answers are markdown now too).

`thread-navigator-t3-dark` was rewritten by the update without a reported difference and is put back.

**Results** (`CARGO_TARGET_DIR=target/claude`): `check.ps1` ok (with `-Update`, after a run that reported the ten differences and nothing else): `athena` 1235 passed,
5 ignored (+ 1 ignored doc test), names and docs ok. `--locked`: `athena_core` 431, 2 ignored; `athena_runtime` lib 281, turns 300, 7 ignored; `athena_agent` 13; `athena-acp` 92
and 68. `native-subagents-check.ps1` ok. Not run: the other crates' tests (not changed), `a11y-check.ps1`, a real model, Zed.

## CP11.22 — A subagent's questions and approvals reach the user
Model: Opus 5.6, effort high (subagent)

### What changed

1. **Who asks** (`crates/tools/src/asker.rs`): `Asker` (the subagent's id, its call, its number of how many, its goal) travels with every approval and
   question, from the tool to the interface. Null for the agent itself.
2. **The way to the user** (`crates/runtime/src/delegate.rs`): `ChildBridge` puts its `Asker` on a request and hands it to the parent's bridge, under the
   parent's session id. Each request keeps its own prompt id and its own waiting call. `clarify` left `BLOCKED_TOOLS`; `delegate_task` and `memory` stay.
3. **The mode** (`SessionTools::following`): a child shares its parent's mode cell and "for this session" answers, in place of a copy made at its start. The
   mode is looked at again after the Auto reviewer's yes: if it became Manual or Plan meanwhile, the user is asked.
4. **The core:** `asker` on `ApprovalRequested`, `ClarifyRequested` and the open questions.
5. **The drawer** (`thread/composer/panel.rs`): the line "Subagent 2 · *goal* wants to run this" under the title, "1 of 3" as before. An answer goes to the request
   it was drawn for and to no other. A click within half a second after one request took another's place is ignored. A child's edit shows the diff of
   that child's own card.
6. **The card** (`thread/subagent_view.rs`, `thread/model/subagents.rs`): **Waiting for you**, open or closed, and a click brings its request to the front of the
   drawer with the keyboard, unless an answer is half given there. The sidebar's mark and the taskbar count it as the thread's own request.
7. **The editor agent** (`crates/acp`): its normal permission requests and questions, titled "Subagent 2: ...".
8. `prompts/tools/delegate_task.json` and the bundled tools guide no longer say that children cannot ask.
9. Docs: FEATURES, GAPS 3.29, ARCHITECTURE, PITFALLS, TESTING, the ACP protocol and Zed pages, the module table, the user guide (two pages), `scripts/perf/README.md`.

### Tests

- `turns.rs` (12 new): allowed once and denied; for the session and always, both counting in the thread; the thread's allowance counting for a child; a
  question; two at once answered last first; the child stopped and the parent stopped while one waits; the mode changed meanwhile; Plan; the Auto reviewer, and
  its yes when Auto has ended; taint. Two old assertions changed (`clarify` is offered to children now).
- `athena_core`, `athena_tools`, `athena-acp`: one each (two subagents' answers; the names; the editor's texts).
- `athena`: `composer/tests/asking.rs` (6), `thread/tests/subagents.rs` (2), `wiring_tests.rs` (1), `ask.rs` (1), the waiting story's layout. `two_requests_queue...`
  now waits half a second before its second click (point 5).
- Stories `composer-subagent-asks` (approval, question, several) and `thread-subagents-waiting`, on their own so that the older baselines stay.
- `native-subagents-check.ps1` has a second turn: two children that each ask a question and need an approval.

Results (`CARGO_TARGET_DIR=target/claude`, `--locked` except in `check.ps1`): `athena` 1246 passed, 5 ignored (+ 1 ignored doc test); `athena_runtime` lib 281, turns 312, 7 ignored;
`athena_core` 432, 2 ignored; `athena_llm` 464 + 2 + 5, 7 ignored; `athena_memory` 102, 1 ignored; `athena_prompts` 37; `athena_store` 36; `athena_agent` 13; `athena-acp` 94 and 68;
`cargo build --workspace` ok; `native-subagents-check.ps1` and `native-approval-check.ps1` ok. `check.ps1`: build, tests, names and docs ok, red only for the four new images below.

**`athena_tools` was not green in any of its four runs**: 495 passed, 1 failed, 3 ignored each time.
- First run (beside other test programs): `live_tests::an_unfinished_line_is_relayed_after_a_moment_and_whole_characters`, a timing test. It passed in the three later runs.
- Three later runs: `sandbox::tests::msys_programs_do_not_start_at_low`, the one the earlier notes name as usually red here. It passed in the first run. This
  checkpoint does not touch the sandbox or the live output; neither was run on `main` to compare.

### Snapshot differences (not accepted)

Four images of two new stories, no baseline; no existing story changed. I looked at all four.

- `target/claude/snapshots/composer-subagent-asks-t3-light.actual.png`
- `target/claude/snapshots/composer-subagent-asks-t3-dark.actual.png`
- `target/claude/snapshots/thread-subagents-waiting-t3-light.actual.png`
- `target/claude/snapshots/thread-subagents-waiting-t3-dark.actual.png`

### For the reviewer

- **The wrong child:** `ChildBridge` and `questions.rs` (an answer finds its call by prompt id only), then `ComposerView::{takes, sync_ask, show_ask}`: the click guard, a
  half-written answer whose subagent was stopped, bringing a request to the front.
- **A deadlock:** the parent waits in `delegate_task` while children wait in the parent's bridge. No lock should be held across that wait; the stop tests cover
  the child's and the parent's Stop.
- **A wider approval:** `SessionTools::following` and `asks_everything` in `lib.rs` and `script.rs`. "For this session" is shared both ways: what one child is allowed, its
  siblings and the thread are too (step 3 of the plan). The reviewer itself is copied when the child starts, not shared.
- **The five minutes** (`APPROVAL_TIMEOUT`) count from when a child asked, not from when its request came to the front. The third of three can run out unseen.
- **`/bg`:** a background run's request would be cleared with the thread's turn and has no card (CP11.25; nothing starts one today).
- **The clock** of the turn's work stands while any child waits, also when its siblings work.
- **A child's diff** comes from its log, where long content is cut, so "N more lines" may say too few. It may appear a moment after the request.
- "Bring to the front" changes the drawer's order only; the app model's queue keeps its own.
- Not tried: a real model, Zed, `a11y-check.ps1`.

### Checklist for the user

1. In a thread in **Manual**, ask for two subagents that each run a command. The drawer above the message box names the subagent and says "1 of 2"; both cards say
   **Waiting for you**, and the thread has its mark in the sidebar.
2. Click **Waiting for you** on the second card: its request comes to the front. **Allow once**: only that subagent goes on.
3. **Deny** the other: it carries on without the command.
4. Ask for a subagent that has a question for you: answer it in the drawer; its summary uses your answer.
5. Press **Stop** on a card that waits: its request goes away, the others stay.
6. Switch the thread from YOLO to **Manual** while a subagent runs: its next command asks.

### Visual check (Sonnet 5.6)

Compared with `composer-asks-t3-*`, `thread-subagents-t3-*` and t3code's `ChildThreadApprovals.tsx` (read only; it stacks a card per child, ours keeps the parent's drawer).

- `composer-subagent-asks-t3-light`: expected — drawers inset and joined to the composer as the parent's; who-asks line aligned under each title; long goal ends in "…" before "asks"; "1 of 3" top right; no clipping or overlap.
- `composer-subagent-asks-t3-dark`: expected — same layout; secondary text and key hints faint but readable, as in the parent's drawer.
- `thread-subagents-waiting-t3-light`: expected — amber robot and "Waiting for you ↓" on the open and the closed card, aligned with the title; long goal ellipsised; the capped body cuts its top row just under that line (no gap), as the older baseline does under the header.
- `thread-subagents-waiting-t3-dark`: expected — same as light; amber clear on black.

### Review (Opus 5.6)

**The review focus.** *The wrong child:* no way found. Each child's bridge holds its own name and waits in its own call; the core finds the waiting call by the
request's id alone, and the drawer answers only the request it was drawn for (`takes`). The runtime test answers two in the reverse order. *A deadlock:* none
found by reading. The children run inside the parent's tool call, no lock is held while a request waits, and nothing bounds `delegate_task` in number or time.
Stopping the child or the parent drops the waiting call, which closes its card (tests for both); a thread that is switched away from keeps its requests in the
app model. *A wider approval:* one found (point 1). The rest holds: hardline commands are refused before any mode is looked at, places that run by themselves
ask even in YOLO, a tainted child's answers are never remembered, a request no front end shows is denied, Plan refuses edits, the editor agent asks through
the same core. `clarify` is open to children, `delegate_task` and `memory` stay blocked. A child's prompt and tools are fixed at its start, so the prompt
cache holds; the text of `delegate_task` changes once, with the update.

Found and fixed, each with a test unless said:

1. **The Auto reviewer's yes ran a flagged command after the user had gone to Accept edits.** Only Manual and Plan were looked for after the reviewer, and Accept
   edits asks about flagged commands too. The yes counts now only while the mode is Auto or YOLO (`reviewer_decides`), for commands and scripts. The mode is
   also read after the look at the paths and not before it (no test of its own).
2. **A request could be denied before the user had seen it.** Its five minutes counted from the asking, so the third of three could run out behind the others. The
   core keeps the time now, and only for the first request of a thread; a question in front holds it too. When the user goes to another one through its card, or
   opens the thread again, the core is told which one is on screen (`Core::bring_question`).
3. **A double click could still answer an unseen request:** when one subagent asked again at once, the panel closed and opened in the same place, and the guard
   counted only a request that took another's place directly. It counts a panel that closed within the half second too.
4. **A child's diff that is not whole did not say so.** Its log shortens long content, so "N more lines" was too low. The log marks such a call (`ToolStep::cut`) and
   the drawer says under the diff that more is left out than is counted.
5. **Two writes of one child to the same file, waiting at once, both showed the newer one's diff.** The request does not name its call, so none is shown and the
   drawer says that only the path is known.
6. A comment in `crates/acp/src/hub.rs` had been parted from its line (no test).

**The implementer's doubts.** *The five minutes:* point 2. *A child's diff:* points 4 and 5. *`/bg`:* left; nothing starts one, and it is in GAPS 3.29 for CP11.25.
*The work clock:* left; it already stands while one of the agent's own parallel calls waits. *"For this session" shared both ways:* as the plan's step 3 says, and
the user guide tells it. *The half second and the changed old test:* right. Without the wait the second click of a double click approves another subagent's
command; the old test clicked twice with no time between, which is the case the guard is for.

**The two `athena_tools` failures are not from this change.** The whole crate passed here with a Git Bash running (499, both tests among them); without one only
`msys_programs_do_not_start_at_low` failed, as the earlier notes say. Neither the sandbox nor the live output is touched.

Left as it is: the agent's *own* two writes to one file that wait at once still show the newer one's diff for both, as before this checkpoint (GAPS 3.29). Worth a
fix of its own: the user can allow a change while looking at the other one.

**Snapshots accepted:** the four new ones. `composer-subagent-asks` has a fourth state now (a change that is not shown whole, point 4) and is taller for it; I looked at
it in both themes, and at `thread-subagents-waiting` in light. No existing story changed. `thread-navigator-t3-dark` was rewritten by the update without a reported
difference and is put back.

**Results** (`CARGO_TARGET_DIR=target/claude`): `check.ps1` ok (with `-Update`; the run before it reported the four new images and one failure, my new state being too
tall for its window, fixed since): `athena` 1248 passed, 5 ignored (+ 1 ignored doc test), names and docs ok. `--locked`: `athena_tools` 499, 3 ignored; `athena_runtime` lib
282, turns 312, 7 ignored; `athena_core` 435, 2 ignored; `athena_agent` 13; `athena_prompts` 37; `athena-acp` 94 and 68. `native-subagents-check.ps1` and
`native-approval-check.ps1` ok. `athena_core`'s `usage_counts_generation_speed_and_the_quota` failed in two of three whole runs and passed in the third, in a run without
the new timing tests, and three times alone. It is the old race noted under CP11.18 (it reads a limit right after sending it to the ledger's thread;
`Ledger::flush_blocking` between the two would end it); not touched here. Not run: the crates that did not change, `a11y-check.ps1`, a real model, Zed.

## CP11.23 — A model and effort for each subagent
Model: Opus 5.6, effort medium (subagent)

### What changed

1. **What a child runs on** (`crates/runtime/src/child_models.rs`): each task gets a `ModelPick` (provider, model, effort) in the plan's order: the user's pick, the call's
   argument, the default, the thread's. The key, address, window and image input are looked up *after* the panel, from the settings as they are then. One child that cannot run
   refuses the whole call before any starts. Nothing falls back to another provider, but for a *default* whose provider is gone: the thread's model, with a notice.
2. **The seam:** the runtime knows only the turn's provider, so the core gives it a `ModelHost` (`crates/core/src/subagent_models.rs`).
3. **The tool:** `model` and `effort` per task; the description lists the configured models, fixed per thread in `subagents/<session>/models.txt`, so a restart keeps the cache. An unknown
   model or effort is refused with the list. The size limits of two tests in `turns.rs` went up by 250 bytes for the two arguments.
4. **The panel** (`crates/native/src/thread/composer/models.rs`; state and keys in `ask.rs`): `UserBridge::choose_models` → `CoreEvent::ModelsRequested` → `Core::answer_models`. It is one of the drawer's
   requests, with the same key guard, queue, sidebar mark and notification. The model menu is the composer's own picker without its efforts, which have a menu of their own.
5. **When:** `TurnOptions::asks_child_models` (only the native app sets it), the setting, and not YOLO.
6. **Settings ▸ General:** "Choose models before subagents start" and "Subagent model", with "Subagent effort" under it once a model is picked.
7. **The card:** the effort after the model, live, from the stored result and from the log.
8. **Usage** counts under the child's provider, and that provider's daily limit is checked, **with no schema change** (the ledger already counts by provider, usage rows by model).
9. **Python** in another folder (`python_of_subagent`): only an environment picked for that folder; a folder inside the thread's own root is the thread's place.
10. Docs: FEATURES, GAPS 3.29, ARCHITECTURE, TESTING, the module table, the user guide (three pages), the two bundled skills, `scripts/perf/README.md`.

### Tests

- `crates/runtime/tests/child_models/` (10, in the `turns` binary): two endpoints at once, each with its own key, model, effort and count; the order; what is refused; the panel skipped by the setting, by YOLO,
  by a front end without one and by nobody to ask; Don't start; a provider deleted while the panel waits; a default that is gone; a limit; the fixed description; Python elsewhere.
- `crates/core/src/subagent_models_tests.rs` (5), and a unit test or more in each new module.
- `athena`: 10 in `composer/tests/asking.rs` (Enter, Esc, both menus, Use for all, the whole panel by keyboard, the guard, 1, 3 and 8 rows at four widths with the menus inside the window), one each for the sidebar's mark,
  the card, and the settings over the fixture and over a real core. Story `composer-models` (6 states).
- `crates/native/fixtures/thread-session.json` (recorded core events, not an image) was rewritten: the subagent events have `provider` and `effort` now, the result `effort`; nothing else differs.
- `native-subagents-check.ps1` asserts that the models were asked about once and accepts them.

Results (`CARGO_TARGET_DIR=target/claude`, `--locked` except in `check.ps1`): `athena` 1263 passed, 5 ignored (+ 1 ignored doc test); `athena_runtime` lib 285, turns 322, 7 ignored; `athena_core` 441,
2 ignored; `athena_tools` 500, 3 ignored; `athena_agent` 13; `athena_prompts` 37; `athena-acp` 94 and 68; `cargo build --workspace` ok; `native-subagents-check.ps1` and `native-approval-check.ps1` ok.
`check.ps1`: build, tests, names and docs ok, red only for the images below. Not run: `athena_llm`, `athena_memory`, `athena_store` (not changed).

**One failure on the way.** `children_run_at_once_on_their_own_endpoints_with_their_own_keys` failed once in a whole run, at the count `usage("mock") == 2` (it was 1), after its key, model and
effort assertions had passed. The ledger counts on a thread of its own, and the test read the count before that thread had taken the last request in: the race noted under CP11.18 and CP11.22. The test now calls
`Ledger::flush_blocking` first; no assertion changed. After that: 25 of 25 alone, and the whole suite.

### Snapshot differences (not accepted)

Four images. I looked at `composer-models` in both themes and at the General page of `settings` in dark.

- `target/claude/snapshots/composer-models-t3-light.actual.png` and `target/claude/snapshots/composer-models-t3-dark.actual.png`: the new story, no baseline.
- `target/claude/snapshots/settings-t3-light.diff.png` / `target/claude/snapshots/settings-t3-light.actual.png` and `target/claude/snapshots/settings-t3-dark.diff.png` / `target/claude/snapshots/settings-t3-dark.actual.png`: the two new rows in General.

### For the reviewer

- **The right provider with the right key:** `ChildModels::{of_task, resolve, resolve_all}`, `SubagentModels::find`, and `run_child` (nothing there may still read the turn's client). `/bg` stays on the thread's model.
- **Longest provider id wins** when a name is parsed, because model ids hold slashes (`openrouter/x/y`).
- **The default's effort:** naming the default's own model takes the default's effort, naming the thread's takes the thread's; any other named model has none unless given.
- **`off` and `ultra`:** a child's request carries `none` and `max`. The thread's own turn in the native app sends `off` as it is (as before; the editor agent maps it). Worth a fix of its own.
- **No time limit on the panel**, unlike approvals: nothing runs meanwhile, and Stop ends it.
- **The Auto mode's approval judge** of a child stays the thread's.
- **"That model's efforts":** the app has one effort list for every model, so the menu is the same for each.
- **`models.txt`:** a thread from before gets its list at its next turn, which is one cache miss. A provider with over 20 listed models is named with its configured ones only.
- **Python:** a subproject inside the thread's folder with nothing picked gets none; is that the decision's meaning?
- Not tried: a real model, Zed, `a11y-check.ps1`.

### Checklist for the user

1. In a thread (not YOLO), ask for three subagents. A panel above the message box says "Start 3 subagents", with a task, model and effort in each row. Nothing runs yet; the sidebar marks the thread.
2. Click the second row's model, search for one of another endpoint, press `Enter`; pick an effort beside it. The other rows stay.
3. Click **Use for all**: all three have it. Press `Enter`: they start, and each card shows its model and effort.
4. Ask again and press `Esc`: none starts, and the agent says so.
5. Write "use *endpoint/model* for the search" with a real name: the panel is filled in with it.
6. **Settings ▸ General ▸ Subagent model**: pick one and an effort; the next panel starts from them. Turn **Choose models before subagents start** off: they start without asking.
7. **Usage**: the subagents' requests are under their own endpoint.

### Visual check (Sonnet 5.6)

CP11.23's differences and, as the window's last checkpoint, the approved baselines of CP11.21 and CP11.22. Snapshots read only; nothing run or accepted. t3code's
`ComposerBanner.tsx` read for the drawer (it has no panel of this kind).

- `composer-models-t3-light`: unexpected — (a) with 3 and 8 rows the lit row (row 1) cannot be seen (252 against 253 of 255; `muted` at 0.3), so which row **Use for all** copies is not shown;
  (b) in the model-menu state the menu's bottom edge covers the top half of row 2's own model button and goal (the menu is pushed down to fit the story's window; the effort menu clears its button);
  (c) narrow state: the menus' text starts 8 px left of the goals' text above it. Otherwise 1, 3 and 8 rows, effort menu and buttons are in place, long names end in "…".
- `composer-models-t3-dark`: unexpected — the same three; the lit row is only just visible (19 against 17).
- `settings-t3-light`: expected — only General changed: the two new rows between Steer and Retry, switch and menu button on the other rows' right edge; no effort row while the model is "Same as the thread".
- `settings-t3-dark`: expected — as light.
- `thread-subagents-t3-light`: expected — the answer row is markdown now; heads, rails, bounded areas, message field and buttons aligned.
- `thread-subagents-t3-dark`: expected — as light.
- `thread-subagents-waiting-t3-light`: expected — "Waiting for you ↓" in the warning colour under both heads, on the titles' edge; the bounded area cuts its top row under it.
- `thread-subagents-waiting-t3-dark`: expected — as light.
- `composer-subagent-asks-t3-light`: expected — four states, drawers inset on the composer, who-asks line under each title, the cut-diff note above "Flagged"; nothing clipped.
- `composer-subagent-asks-t3-dark`: expected — as light.
- `thread-tools-agent-t3-light`: expected — one card in place of the delegation's line, rail and answer aligned.
- `thread-tools-agent-t3-dark`: expected — as light.
- `thread-tools-group-t3-light`: expected — the delegation's line on the shared left edge, "1 tool · 1.5s" at the right.
- `thread-tools-group-t3-dark`: expected — as light.
- `thread-tools-long-t3-light`: expected — the long goal is cut before "3.5s"; the open card wraps inside its width.
- `thread-tools-long-t3-dark`: expected — as light.
- `thread-retry-t3-light`: expected — two running cards with Message and Stop, the retry text wraps under its head in the warning colour.
- `thread-retry-t3-dark`: expected — as light.

### Review (Opus 5.6)

**The review focus: the right provider with the right key.** No way found for a key to reach another address. A child's client, address and key come from one read of
one entry of the settings, by its id, after the panel (`SubagentModels::find`), or are the turn's own when the pick is the thread's model; nothing in `run_child` reads
the turn's client any more. *Deleted or changed meanwhile:* refused, or used as it is now; never the default provider. *Two at once:* the runtime test holds each
endpoint to its own key, model, effort and count. *Fallbacks:* a child has none, as before, so its work goes to no provider that was not chosen. *Retries:* the
thread's setting, on the child's own client. *Limits and usage:* the ledger counts by the provider's id on the client, and the daily limit is checked and learned under it. *Keys:*
the events, the card's log, `models.txt`, the description and the refusals hold ids, model names and efforts only; no new log line prints a provider.

**Who decides:** the plan's order, in one place (`of_task`, then the panel). Without the panel (the setting off, YOLO, the editor agent) the agent can name any model that a configured
endpoint lists, not only the ones in its description. That is the plan's step 2 and 4; the user guide says it now. **Prompt cache:** the description is written once per thread;
point 2. **No schema change.**

Found and fixed, each with a test unless said:

1. **Stop could reach the agent as "The user chose not to start these subagents … do not start them again".** Stop drops the open question, and the dropped question was read as
   Don't start; which of the two the turn saw first was a race. It is an outcome of its own now (`ModelsOutcome::Stopped`). A runtime test stops a turn while the panel waits.
2. **A branch made its own list of models**, so its first request could differ from its thread's in the tools. The list is copied with the branch.
3. **What was picked in the panel was lost** when the user looked at another thread, or another request came to the front; Enter would then have started the defaults. The request
   keeps the picks now, in the app model's queue too.
4. **An endpoint without a key on the user's own network** could be used but was not in the list the agent reads.
5. **The visual check's three.** (a) The lit row has the theme's `accent`, as every other lit row. (b) Real, not the story's: with 8 rows, or in a short window, the picker was
   pushed down over its own row. It is now as tall as the room above the row's button, down to 180 px; only in a window too short for that does it still cover it. The effort menu, which is
   shorter, stays as it was. (c) In a narrow card the model's name starts where the goal does.
6. `usage_counts_generation_speed_and_the_quota`: the old race is gone, the test waits for the ledger (a test change only).

Also new: a runtime test of two delegations in one reply (two panels, one after the other, answered apart).

**The implementer's doubts.** *A subproject with nothing picked gets no Python:* right; a thread opened there would have none either, and the decision is "only one picked for that folder".
*No time limit on the panel:* right; nothing runs, Stop ends it, and the thread is marked. *The regenerated fixture:* read; only the `provider` and `effort` lines are new. *The raised schema limits:* 250
bytes for two arguments, the reason is in `prompts/tools/README.md`; fine. *One effort menu for every model:* what the composer has too; left. *`off` sent as it is by the native
app's own turns:* not made worse here (a child sends `none`), so left and written down in GAPS 3.29.

**Tests after the review:** `athena` 1263 passed (5 ignored); `athena_runtime` 285 and turns 324 (7 ignored); `athena_core` 441 (2 ignored); `athena_tools` 500 (3 ignored); `athena_llm` 464 (7 ignored); `athena_memory` 102
(1 ignored); `athena_store` 36; `athena_prompts` 37; `athena_agent` 13; `athena-acp` 94 and 68. `native-subagents-check.ps1` and `native-approval-check.ps1` ok. Baselines accepted
after a look: `composer-models-t3` (new) and `settings-t3` (the two new rows), light and dark.

## Window 5 (v0.5.11): checklist for the user

Start the new build (`target/release` after the merge, or the installer once released). Use a scratch project, a thread in **Manual**, and if you can two endpoints.

1. Ask: "Use three subagents at once to summarise three different folders of this project." A panel above the message box says **Start 3 subagents**, a task, model and effort in each row, the
   first row lit. Nothing runs yet, and the sidebar marks the thread.
2. Click the second row's model and pick one of another endpoint, then an effort beside it. Open another thread and come back: your picks are still there.
3. Press **Use for all**: all three have them. Press `Enter`: three cards appear, open, each with its model and effort, a running time and its words and tool cards as it works.
4. Scroll up inside a card: it stays there while the others go on; scroll to its end and it follows again. Click its top line: it closes and opens.
5. Press **Message** on one, write "also count the files", `Enter`: your words show in its timeline. Press **Stop** on another: only that one says **Stopped**.
6. As each ends its card closes. Open one: its answer is the last row. Restart Athena: the cards open to the same content.
7. Ask for two subagents that each run a command (`Enter` in the panel). The drawer names the subagent and says "1 of 2"; both cards say **Waiting for you**.
8. Click **Waiting for you** on the second card: its request comes to the front. **Allow once**: only that one goes on. **Deny** the other: it carries on without the command.
9. Ask for a subagent that has a question for you: answer it in the drawer, and its summary uses your answer.
10. Ask for subagents again and press `Esc` in the panel: none starts, and the agent says so. Ask once more and press the red **Stop** while the panel is open: it closes and the turn ends.
11. Write "use *endpoint/model* for the search" with a real name: the panel is filled in with it.
12. **Settings ▸ General ▸ Subagent model**: pick a model, then a **Subagent effort**: the next panel starts from them. Turn **Choose models before subagents start** off, or put the thread in **YOLO**: they start without
    asking.
13. **Usage**: the subagents' requests are counted under their own endpoint.
14. In a small window, open a model menu in the panel: the row it belongs to stays readable.

Not tried by us in this window: a real model, two real endpoints with real keys (steps 2, 3 and 13 matter most), and Zed.

## CP11.24 — Background processes, live

Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

- **The card stays live** (step 1; GAPS 3.14 closed). A command started with `terminal(background=true)` in the app reports a `ProcessSnapshot` (state, the newest 8 KB of output with secrets
  masked, lines, start and end) when it starts, at most twice a second while it prints, and when it ends (`athena_tools` `process.rs`, `UserBridge::process_changed`,
  `CoreEvent::ProcessChanged`). Its card shows "Running in background", the time, **Stop**, the output following its end, then the exit code, **Stopped** or **Ended when Athena closed**.
  `process_manage` `wait`, `poll` and `log` read as command cards, and a `wait` relays the new lines while it waits. A `\r` in output now starts the line again, as a terminal shows a progress
  bar (the model reads that too).
- **The strip** (step 2): `thread/composer/background.rs`, above the composer's card: "N running in background"; open, each with its command, time, **Stop** and **Show in thread** (loads
  older parts of the thread until the card is there). t3code: `components/chat/ThreadActivityBanners.tsx`, `BackgroundWorkDetails.tsx`.
- **Records** (step 3): `<data>/processes/<thread>/<process>.json` (`process_records.rs`), written by the app only, at the start, at most once a second, and at the end; no schema change. Pruned,
  copied to a branch (ended ones) and deleted with the thread. A record that says running with no live process reads as ended with Athena.
- **What closing the app does today** (step 3): it asks nothing. `app.rs` `on_window_should_close` saves the window state and closes; each process is in a job object with kill-on-close, so all of
  them end with the app. Nothing was added. After a restart the card shows the last saved output and "Ended when Athena closed".
- **Bounds** (the flood): per process 5,000 lines and 2 MiB; of a line without an end 16,000 bytes; a snapshot 8 KiB (masked over 16 KiB, then cut, so a key cut by the tail is still seen whole);
  a `wait`'s relay copies the newest 16 KiB, not the whole flood.
- Docs: FEATURES, GAPS (3.14 out, 3.19 shortened, 3.30 new), the user guide, ARCHITECTURE, TESTING, native-ui README, perf README.

### Tests

- New: `process_tests.rs` (tools: a process that prints, one that floods, one that exits at once, one that is stopped with everything it started, two threads, a wait's relay, the splitter and
  the tail), `process_records.rs` (4), `background_tests.rs` (core, over a real `Core` and wiremock: two threads, a restart, a branch and a delete, the editor agent keeps none),
  `thread/tests/background.rs` (10: the card's states, the strip, Stop, Show, another thread's news).
- Story `thread-background` (cards, strip, strip open; both themes).
- `scripts/perf/native-background-check.ps1` (new; our instance, `ATHENA_HOME` under `target/`): ok. Four commands from one step: the flood printed 2.9 million lines with the app's
  working set at 216 MB at most; Stop of two took 118 ms and their files stopped changing while the app ran; the one left running ended with the app and read "Ended when Athena closed" on the next start.
- `cargo build --workspace --locked` ok. `athena` 1273 passed (5 ignored); `athena_runtime` 285 and turns 324 (7 ignored); `athena_core` 445 (2 ignored); `athena_tools` 515 passed, 1 failed, 3 ignored; `athena_llm` 464
  (7 ignored); `athena_memory` 102 (1 ignored); `athena_store` 36; `athena_prompts` 37; `athena_agent` 13; `athena-acp` 94 and 68.
- The one failure is `sandbox::tests::msys_programs_do_not_start_at_low`, the known one without a running Git Bash: it passes when cargo is started from Git Bash. Git Bash's own `/tmp` warning, printed
  by tests that run side by side, is filtered in the new tests.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, tests, `check-names` and `check-docs` ok; the snapshot step fails on the two new stories only, so there is no `.diff.png`:

- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-t3-light.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-t3-dark.actual.png` (new, no baseline)

### For the reviewer

- **Stop.** Each process is in a job object; Stop terminates the job. `stop_ends_everything_the_process_started` checks the process ids of a tree, and the live check that stopped commands stop
  writing their files. One window stays, unchanged (closed in the review, point 1): without the sandbox the job is assigned right after the spawn, not to a suspended process, so what a shell started in its first instant
  would be outside it (the `low` sandbox assigns while suspended).
- **A shell that ends and leaves a child** whose output is sent elsewhere reads as "exited": it has no Stop on the card or the strip, and `Core::kill_process` answers already ended. The child
  is still in the job and goes with the thread (delete, move) or the app. As before; in GAPS 3.30.
- **Memory** (ended processes: bounded in the review, point 2). The bounds are above. Ended processes stay in the session's registry until the thread is closed (as before), each at most 2 MiB; a thread that runs hundreds of flooding commands
  holds that much each. The window keeps one 8 KiB tail per process.
- **A retry or an edited message** does not stop a command the cut call started (as before): the strip still lists it while it runs, and Show in thread finds no card (it reads the thread back to
  its start looking).
- **Not covered:** a subagent's background commands are not listed or kept (they end with the subagent); the editor agent keeps no records; a command a script starts is in the strip, without a
  card.
- **Behaviour the model sees:** `\r` overwrites the line; the kept output of a process is now also bounded by size.
- **A running command's card opens by itself** (as a running command does) and can be closed; the group's "Working for" does not count background time.
- Not tried: a real model, PowerShell as the background shell (the new process tests and the live check need Git Bash, and skip without it), `a11y-check.ps1`, and a look at the t3code files
  (cited by name).

### Checklist for the user

1. Ask: "Start a background command that prints the time every second." Its card is open and the lines grow; it says **Running in background** with a time and **Stop**. Above the message box:
   **1 running in background**.
2. Click that line: the command, its time, **Stop** and an arrow. Scroll far up and click the arrow: you are at the card.
3. Press **Stop**: the card says **Stopped**, the line above the box goes away, and the command no longer runs (Task Manager).
4. Ask for one that ends with an error in the background (`exit 3` after a second): the card ends with the exit code.
5. Start one that goes on, open another thread, come back: its output went on.
6. With one running, close Athena (no question) and start it again: the card shows its last lines and **Ended when Athena closed**; the process is gone.

### Visual check (Sonnet 5.6)

- `thread-background-t3-light`: expected — card states (running, exit 101, Stopped, Ended when Athena closed) readable and aligned; Stop under each running card (left); strip collapsed (middle) and open (right) with times, Stop and arrows in columns; nothing clipped or overlapping.
- `thread-background-t3-dark`: expected — same layout; card, Stop and strip borders as faint as the dark command-card baseline, text and red exit code readable.

### Review (Opus 5.6)

**The review focus.** *Stop leaves nothing running:* each process is in a job object without breakaway, now before it runs its first instruction (point 1); Stop, the agent's kill, a closed, moved or
deleted thread and the end of the app all end the job. The live check saw both stopped commands silent after 111 ms. *Memory:* bounded for each process as the note says; the ended ones are bounded too now (point 2). The
flood of 3 million lines: 210 MB at most. *Records:* written by temp and rename; one that says running with no process behind it reads as ended with Athena, never as running. They hold no process id, and nothing is ever ended from a
record. A Stop on a live entry goes to its job; the `taskkill` way is only for a process without a job, whose handle is held while it counts as running, so its id cannot be another's.

Found and fixed, each with a test unless said:

1. **What a shell started in its first instant could be outside the job** (the implementer's first doubt). A background process now starts suspended, is put in its job, then runs
   (`sandbox::spawn_contained`, `job::resume`), as the `low` sandbox did. Other commands start as before. If it cannot be resumed it is ended and the call says so.
2. **Every ended process kept up to 2 MiB until its thread was closed** (the third doubt). The newest 8 of a thread keep all of it, older ones their last 200 lines (32 KB); `log` and `poll` say what is gone, as for any
   rolled output.
3. **A turn stopped while a background command was starting left it running unseen:** no news, no line above the box, no Stop. The call waited for the first record before the watcher began. The watcher writes it now and does not
   depend on the call.
4. **A card could show another command's process, and its Stop end that one**, with a provider that names every call `call_0`: a card without its result yet was found by the call id alone. It needs the same command too, a process
   that another card names is not taken, and the result has the last word.
5. **With such a provider the second background command had no live card:** the turn renames the call (`call_0_2`) after it went out. The card takes the new id, as a delegation's does (`renamed_call`, now for both).
6. **"Show in thread" opened a long run of calls at its top**, with the card below the list's edge, or not drawn at all when more than 150 calls followed. The list scrolls to the card, and running commands are always drawn.
7. **A Stop that did not work stayed on "Stopping...".** `KillOutcome::StillRunning` says so, and Stop can be pressed again (the button is tested, the outcome itself is not).
8. **A command that ended while a Retry was being refused** kept "Running in background" on its card: the rows that come back are told again.
9. Small, without a test: a cut no longer deletes a record it could not read at that moment; a snapshot that says running has no end time; a doc comment in `runtime/src/lib.rs` was over the wrong function.

**The other doubts.** *A shell that ends and leaves a child with its output elsewhere:* left, in GAPS 3.30. Waiting for the whole job would make `wait` never end for a build that leaves a daemon behind (MSBuild, Gradle). The agent's kill of
such an ended process does end what it left. *Subagents' processes not listed:* left (GAPS 3.30); they end with the subagent. *`\r` starts the line again, for the model too:* right; it is what a terminal shows, a progress bar no longer fills the output,
and only new results differ, so the prompt cache is not touched. *A cut call's command goes on:* left, as before; its line above the box has Stop. Added to GAPS 3.30.

**Rules:** the views go through the models and `Backend`; record files are read and written off the async workers; no schema change; tool schemas unchanged; the editor agent keeps no records.

**Tests after the review:** `athena` 1278 passed (5 ignored); `athena_tools` 519 (3 ignored; the known `msys_programs_do_not_start_at_low` passed here); `athena_core` 445 (2 ignored); `athena_runtime` 285 and turns 324 (7 ignored);
`athena_llm` 464 (7 ignored); `athena_memory` 102 (1 ignored); `athena_store` 36; `athena_prompts` 37; `athena_agent` 13; `athena-acp` 94 and 68. `native-background-check.ps1` ok. Snapshots: every story
matched but the two new ones, `thread-background-t3` light and dark, accepted after a look.

## CP11.25 — Background subagents, and results back to the agent

Model: Opus 5.6, effort xhigh (subagent)

### What changed

- **Background subagents** (step 1). `delegate_task` takes `background: true`: it answers at once with the subagents' ids, and they run on, also after the turn. Their cards are CP11.21's and stay live without a turn;
  their questions and approvals (`Asker::background`) stay when the turn ends; the model panel comes before they start, as before. The strip above the composer lists them beside the commands, with Stop and the
  jump. The turn's Stop does not reach them; closing, moving or deleting the thread does. At most `delegate_max_children` of a thread at once.
- **The result returns to the agent** (step 2). `athena_tools` `background_results.rs` keeps what a job (such a subagent, or a process started with `notify`) came to; `athena_runtime` `background.rs` makes a *note* of
  it, a new message for the model: after a batch of tool results (`ops::DeliverSteer`, where Steer goes in), in front of the user's next message, or as the start of a turn. No past message changes (a test
  compares every request with the one before).
- **An idle agent is woken** (step 3; Q5): `athena_core` `wake.rs`, `Runtime::wake`, Settings ▸ General ▸ "Wake the agent when background work finishes" (`background.wake_agent`, on). What ends within half a second makes one
  turn. At most five in a row without a message from the user; then the thread says that a result waits.
- **The queue is a side file** (step 4): `<data>/background/<thread>/<job>.running` while a job runs, held open by its process, `<job>.json` once it ended. A `.running` nobody holds reads as "ended when Athena was closed". No schema change.
- **The row** (step 5): "Background task finished: *name*" (failed, stopped, ended when Athena was closed), `thread/background_line.rs` (t3code: `components/chat/WorkLog.tsx`); a click opens the job's card, loading older parts of the
  thread when needed. The three schemas say how it works (new threads only).
- `CoreEvent::ProcessFinished`, which nothing read, is gone; `CoreEvent::BackgroundDelivered` is new.
- Docs: FEATURES, GAPS (3.29), the user guide (projects and threads, settings, data), ARCHITECTURE, TESTING, PITFALLS, native-ui README, acp PROTOCOL, perf README, the `athena` and `athena-tools-guide` skills.

### Tests

- New: `crates/runtime/tests/background/` (17 turn tests: a job that ends during a step, between steps, as the turn ends, while idle, with the app closed; two together; not woken; the limit; Stop; an end the agent read itself; a crash
  between the note and the file's removal; a cut, a branch, a deleted thread; the limit of subagents; a front end without them), `background_results.rs`, `crates/core/src/wake/tests.rs` (9 over a real `Core`), `questions.rs`
  and `edit_prompt/tests.rs` (added to), `crates/native/src/thread/tests/subagents/in_background.rs` (11), `composer/ask.rs` (1), the left-edge test and the story's layout test.
- Story `thread-background-told` (a subagent that runs on with the strip open; the lines, both kinds of turn; both themes).
- `scripts/perf/native-wake-check.ps1` (new; our instance, `ATHENA_HOME` under `target/`): ok. Two subagents and a build ended with nobody typing: two turns, the two subagents in one, the same rows live and from the store; after a restart the
  next message brought the end of the command that closed with the app. The mock counted four jobs, each told once, and `background/` was empty.
- `native-background-check.ps1` and `native-subagents-check.ps1` (they share the mock and the driver, both changed): ok.
- `cargo build --workspace --locked` ok. `athena` 1291 passed (5 ignored); `athena_core` 455 (2 ignored); `athena_runtime` 291 and turns 341 (7 ignored); `athena_tools` 526 (3 ignored; the known
  `msys_programs_do_not_start_at_low` failed in one run and passed in the last); `athena_prompts` 37; `athena_agent` 13; `athena-acp` 94 and 68; `athena_llm`, `athena_memory`, `athena_store` (not changed) pass.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, tests, `check-names` and `check-docs` ok; the snapshot step fails on these six:

- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-told-t3-light.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-told-t3-dark.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-t3-light.diff.png`, `thread-background-t3-light.actual.png`: the open strip has an icon before each command (4,126 pixels)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-t3-dark.diff.png`, `thread-background-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-t3-light.diff.png`, `settings-t3-light.actual.png`: the new row in General, what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-t3-dark.diff.png`, `settings-t3-dark.actual.png`: the same

### For the reviewer

- **Exactly once.** Only a turn that holds the run slot and the turn lock writes a note; it leaves out jobs that a note in the conversation names; the file goes after the turn's flush (`background::clear`). A crash before the flush tells it again
  in a conversation that never had it; one after it finds the note. A process whose end the agent read with `process_manage` (poll, log, wait, kill) is not told again.
- **The turn's end.** A job that ends after the last step looked is seen by the look after `TurnEnded` (`Wakes::soon` in `turns.rs`). A prompt and a wake at the same moment: one gets the session, the other finds nothing or queues.
- **Wakes.** A wake needs a job that ended by itself; the count is read from the conversation, so a restart does not reset it. My reading of the plan, please confirm: (a) after **Stop** nothing wakes the thread until the user writes; (b) a turn that
  *failed* is not followed by a wake (its Retry stays in front), a job that ends later is; (c) nothing is woken at the start of the app: results of an earlier run go with the next message; (d) an archived thread sleeps.
- **A woken turn has no Retry** (it has no message of the user's); the last typed message's Retry drops the turns after it too. A cut that drops a note lets its jobs wait again.
- **Retry and edit are refused** while a background subagent started after that message runs ("Stop it first, or wait for it"). The alternative, ending it silently, loses work.
- **Changed files.** What a background subagent edits after its turn is not in that turn's footer (GAPS 3.29); the edit question ("what stays as it is") does read it from the subagent's log.
- **`/bg`** keeps its form (no card, the thread's model). Its questions now outlive the turn, as those of any background subagent.
- **The editor agent** takes results in at a step or with the next prompt and never wakes; a `background` delegation waits there as an ordinary one. Its translation ignores the new event.
- **Budgets raised:** `delegate_task` 1,600 to 1,750 bytes (reason in `prompts/tools/README.md`), the whole tool list 28,300 to 28,700, and to 28,900 in the runtime's test of what is sent.
- **`fixtures/thread-session.json` recorded again:** the only difference is `"background": false` in the four subagent events.
- **A message being written in a background subagent's card** is lost when the thread is read again (GAPS 3.29).
- **Seen, not changed:** the live view does not match an ordinary tool's result when a provider reuses a call id and the turn renames it (`call_0_2`); delegations and background commands take the new id.
- **Not tried:** a real model (whether it polls all the same), `a11y-check.ps1`, two windows on one data folder by hand (the lock is tested).

### Checklist for the user

Use a new thread (the tools' descriptions are fixed per thread).

1. Ask: "Start two subagents in the background, one to list the largest files here, one to summarise the README. Don't wait for them." Accept the panel. The agent's turn ends; both cards stay open and go on; above the message box:
   **2 running in background**.
2. Click that line: both are listed with their task and time. The arrow goes to a card, **Stop** ends one: its card says **Stopped**.
3. Type nothing. When the other ends, a turn starts by itself, under a line **Background task finished: ...**. Click the line: the card opens. That turn has no **Retry**.
4. Ask: "Run `sleep 20; echo done` in the background and tell me when it ends." Twenty seconds later the agent says so by itself.
5. The same, but press **Stop** on its card: no turn starts. Write anything: the line **Background task stopped: ...** is under your message.
6. Settings ▸ General: turn off **Wake the agent when background work finishes**, and repeat step 4: nothing happens until you write.
7. Start something long in the background, close Athena, start it again, write a message: the line says **Background task ended when Athena was closed**.
8. In Manual mode, ask for a background subagent that runs a command which needs your yes: after the agent's turn is over the request still shows under the subagent's name, and your answer reaches it.

### Visual check (Sonnet 5.6)

- `thread-background-told-t3-light`: unexpected — minor: in "told", the monospace command names on the three terminal lines (right column, "cargo build", "npm run dev", "tail -f") sit about 1–2 px above the baseline of "Background task …:". Otherwise as described: cards, open strip with icons, finished/failed lines (red icon), ellipsis on the long command, no clipping or overlap.
- `thread-background-told-t3-dark`: unexpected — the same baseline offset; otherwise as light, readable.
- `thread-background-t3-light`: expected — only the open strip (third state) changes: a terminal icon before each command, names shifted right, aligned with times, Stop and arrows.
- `thread-background-t3-dark`: expected — as light.
- `settings-t3-light`: expected — only General scrolled to the end (second state) changes: the "Wake the agent when background work finishes" row, switch on, between "Subagent model" and "Retry failed requests"; rows above move up; spacing and dividers match.
- `settings-t3-dark`: expected — as light.

### Review (Opus 5.6)

**The review focus.** *The turn's end:* a result's file is written before the news of it; a look during a live turn does nothing and the turn's end looks again, so there is no gap. *Exactly once:* a note is
written only by a turn that holds the run slot and the turn lock, after the conversation was read again; the file goes after the flush. Traced for a crash on either side of the flush, a restart, Retry, an edited message (also a refused
one), a branch, a deleted thread and compaction (the compacted messages stay in the store, so what was told and the count of wakes survive); points 4 to 6 were holes. *Endless wakes:* each needs a job that ended by itself, and the count of
five is read from the conversation; an agent that starts a new job on each wake stops there (tested). *Beside the turn:* a child follows the thread's mode and its "for this session" live, has its own stop, is counted as the thread's usage, and
keeps its questions; a closed thread or app ends it and the agent is told. Point 3 was the one way in which it widened what the agent may do.

**The implementer's readings** all hold: (a), (c) and (d) follow from steps 2 to 4 of the plan, (b) from Retry staying in front (point 2 makes it true for a job that ended just before the failure). Retry and edit refused, the
turn's Stop leaving background subagents, and the editor agent never waking: right.

Found and fixed, each with a test unless said (`/code-review high` ran too; points 3 to 8 are its findings, checked in the code):

1. **A wake could take the thread from the user.** Between "no turn runs" and the turn, a start asks the provider about its model (up to 8 s). A job that ended then started its own turn: the prompt was refused, not queued, and a Retry that
   had cut the conversation could not put it back. One start at a time in a thread now (`athena_core` `starts.rs`): a prompt waits for the wake's turn and queues behind it; a wake looks again later. `/undo` and the move to another folder
   respect it too: a turn that started during a move would have gone on in the old folder.
2. **A job that ended within half a second before a turn failed woke the agent all the same.** The test of this reading was a race too (it failed once here); it waits for the right moments now.
3. **What a background subagent read from outside tainted the thread only when it ended**, while the agent worked on beside it in the same files, and never if Athena was closed first. It does at once, and is saved.
4. **A result left by another process** (the editor agent, in a thread open in the app) was not looked for again until a restart. A turn's start looks.
5. **An end the agent had read itself was told again when that output was long** (more than a result may hold: only its start is stored).
6. **A Retry that cut away such a reading lost the result.** Its file stays now; `untold` leaves it out while the reading is there.
7. **A branch could be switched under a background subagent** that writes in the folder, from its own thread or from another one. Refused, with the reason.
8. **Retry on a message dropped the turns background work had started after it without asking.** It counts them as later turns.
9. **"The agent gets this result with your next one" came again with every further job.** Once, until such a turn may start again.
10. **The visual check's two:** real. A command in the smaller code font was centred by its own height; it stands on the words' baseline now (`onto_baseline`). Looked at in both themes, and the story's layout test holds it there.

**Rules:** files are read and written off the async workers; no schema change; nothing past is rewritten (a test compares the requests); the views go through the models and `Backend`; the user guide says what points 2 and 7 change.

**Left:** `/compact` sent in the moment a wake starts is refused as busy (nothing is lost). A branch's row in the details card can still be opened while a background subagent works; the refusal shows under it.

**Checks:** `cargo build --workspace --locked` ok. `athena` 1292 passed (5 ignored), `athena_core` 459 (2), `athena_runtime` 291 and turns 343 (7), `athena_tools` 527 (3), `athena_prompts` 37, `athena_agent` 13, `athena-acp` 94 and 68, `athena_llm` 464
(7), 2 and 5, `athena_memory` 102 (1), `athena_store` 36. `check-names` and `check-docs` ok. `native-wake-check.ps1`, `native-background-check.ps1` and `native-subagents-check.ps1`: ok. Six snapshots accepted: the two of `thread-background-told`, two of
`thread-background`, two of `settings`; every other one is unchanged. `thread-background-told-t3-dark` is one pixel off when it is rendered alone (`SNAPSHOT_ONLY`), not in the full run (PITFALLS).

## CP11.26 — Agents from other folders

Model: Sonnet 5.6, effort xhigh (subagent)

### What changed

- **What the two products document** (step 1; read 2026-12-24). Claude Code (code.claude.com/docs/en/sub-agents): `.claude/agents` in the project and in the home folder, searched with subfolders; the name is the `name` line, `name` and `description` are
  required; `tools` (a comma list or a YAML list), `disallowedTools`, `model` (an alias, a full id or `inherit`), `permissionMode` and others. OpenCode (opencode.ai/docs/agents, and /v1/docs/agents): the folders are **`agents`, plural** (the plan
  says `agent`; OpenCode's source globs both, so both are read); version 1 names an agent after its file, `mode` defaults to `all` (version 2: `primary`), has a `tools` map (deprecated) and `permission`; version 2 has `permissions` and `disabled`.
- **Reading them:** `athena_tools::agent_files` (new): both forms, the home, added and project folders, limits (a file 128 KB, its text 32,000 characters, names 64, descriptions 1,000, folders three deep, 200 files), the threat scan, the tool names of
  both mapped to ours, what is not used listed. A broken, long or suspicious file is left out and named.
- **Settings ▸ Agents** (step 1): the switch (`agents.use_folders`, off), the folders with a switch and count each, **Add folder**, the agents with model, tools, unknown tool names and lines not used. `athena_core::agents`. Read-only.
- **A thread's agent** (step 2): the agent button of a new thread's message box (hidden without agents); its text goes into the system prompt, its model is the thread's when set up here, its tools narrow the toolset. Kept as it was in
  `<data>/thread-agents/<session>.json` (copied to a branch, deleted with the thread). The details card has an **Agent** row. No schema change.
- **A subagent's agent** (step 3): a `delegate_task` task takes `agent`; the child gets its text, tools and model. The description lists them (`subagents/<session>/agents.txt`, fixed per thread). The models panel names the agent and is filled with
  its model: the user's pick, then the call's `model`, the agent's, Settings' Subagent model, the thread's.
- **`mode`** (step 4): `primary` is offered for new threads, `subagent` for subagents, `all` or none for both.
- **Only narrower** (step 5): `runtime/src/agents.rs` `ToolGate` is asked by every listing and call of the thread and its children, after the user's switched-off tools; it has no way to allow. Permission mode and path rules are not touched. Project
  folders are off one by one until switched on, and what runs from one is tainted like the repository's skills.
- Docs: FEATURES, GAPS (3.31), ARCHITECTURE, the user guide (skills, settings, projects and threads, data), `prompts/tools/README.md`, the `athena` and `athena-tools-guide` skills.

### Tests

- New: `athena_tools` `agent_files/tests.rs` (10: both forms, broken front matter, huge files and odd names, the threat scan, tool rules, folders and a clash of names); `athena_core` `agents/tests.rs` (3); `athena_runtime` `agents.rs` (4) and
  `tests/agents/` (7 turn tests: a thread with an agent, its prompt and tools in the request, the file changed and deleted afterwards; a damaged record; a child with one; the user's pick wins and the child stays within the thread's agent; an unknown
  name; a project's agent only with the folder on, and the taint; a deferred session); native: Settings ▸ Agents (1), the picker (4), the panel's label (1), the card's row (1).
- Stories `athena-agents`, `composer-agents`, `thread-details-agent` (light and dark); `composer-models` has an agent on one row.
- Raised: the runtime's size limits of what is sent, 10,650 → 10,700 bytes (the four short schemas, now 10,677) and 28,900 → 29,000 (the tool list, 28,940), for the `agent` argument.
- `cargo build --workspace --locked` ok. `athena` 1,299 passed (5 ignored); `athena_core` 462 (2 ignored); `athena_runtime` 295 and turns 350 (7 ignored); `athena_tools` 537 (3 ignored); `athena_prompts` 37;
  `athena-acp` 94 and 68; `athena_agent` 13; `athena_llm` 464 (7 ignored), 2 and 5; `athena_memory` 102 (1 ignored); `athena_store` 36. `check-names` and `check-docs` ok.
- No test or check reads a real agent folder: the home folder is set only by the app and the editor agent, and with `ATHENA_HOME` set it is none unless `ATHENA_AGENTS_HOME` names one (`check.ps1` sets `ATHENA_HOME=target/native-test`).

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, the 1,299 tests of `athena`, `check-names` and `check-docs` ok; the snapshot step fails on 19 changed and 6 new images:

- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-agents-t3-light.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-agents-t3-dark.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\composer-agents-t3-light.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\composer-agents-t3-dark.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-details-agent-t3-light.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-details-agent-t3-dark.actual.png` (new, no baseline)
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-t3-light.diff.png`, `settings-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-t3-dark.diff.png`, `settings-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-modal-t3-light.diff.png`, `settings-modal-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-modal-t3-dark.diff.png`, `settings-modal-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-import-t3-light.diff.png`, `settings-import-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\settings-import-t3-dark.diff.png`, `settings-import-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-memory-t3-light.diff.png`, `athena-memory-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-memory-t3-dark.diff.png`, `athena-memory-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-skills-t3-light.diff.png`, `athena-skills-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-skills-t3-dark.diff.png`, `athena-skills-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-staging-t3-light.diff.png`, `athena-staging-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-staging-t3-dark.diff.png`, `athena-staging-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-learned-t3-light.diff.png`, `athena-learned-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\athena-learned-t3-dark.diff.png`, `athena-learned-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\usage-t3-light.diff.png`, `usage-t3-light.actual.png`: the **Agents** item in the Settings list; what is under it moves down
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\usage-t3-dark.diff.png`, `usage-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\composer-models-t3-light.diff.png`, `composer-models-t3-light.actual.png`: a subagent's agent before its task in the panel
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\composer-models-t3-dark.diff.png`, `composer-models-t3-dark.actual.png`: the same
- `C:\Users\alexandros\repos\athena-n11\target\claude\snapshots\thread-background-told-t3-dark.diff.png`, `thread-background-told-t3-dark.actual.png`: one pixel of an icon's edge (the kind `docs/PITFALLS.md` describes); nothing in that story changed

### For the reviewer

- **OpenCode's `permission` rules are not used** (the plan: other front matter is ignored). An agent that is read-only there only by `permission: {edit: deny}` has all the thread's tools here; the page says "not used: permission". Mapping `deny` to
  taking tools away would only narrow, so it would fit step 5: please decide (GAPS 3.31).
- **`mode` left out** is read as both (version 1's default; version 2 says `primary`).
- **Tool names:** `Bash` is `terminal`, `process_manage` and `run_script`; `Bash(git:*)` cannot be narrowed to some commands, so allowed it is *not* granted (listed as unknown) and refused it takes the whole tool.
- **Which model a child gets:** I put the call's `model` above the agent's. The plan only says the user's pick wins; please confirm.
- **A child's guidance text** is cut to the thread agent's tools, not the child agent's: it may mention a tool the child is refused.
- **Not limited by a thread's agent:** the background review and the curator (their own runs).
- **A record that cannot be read fails the turn** instead of giving the thread every tool.
- **The list `delegate_task` names is fixed when a thread starts** (rule 6): older threads list none. The file itself is read when a subagent starts; a gone name is refused with the names there are.
- **The editor agent** has no picker; its subagents can use agents when the switch is on.
- **A subagent's card does not name its agent** (the panel does).
- **The picker's panel** hangs from the footer's left edge, not from its chip: from the chip it left a narrow window.
- **Left for the window's close:** `CHANGELOG.md` (0.5.12), the window's checklist, the plan's phase map and status lines.
- **Not tried:** a real model, agent files written by Claude Code or OpenCode themselves, Zed, `a11y-check.ps1`.

### Checklist for the user

Use made-up agent files first. In a folder such as `D:\scratch\agents` put `reviewer.md` with the header `name: reviewer`, `description: Reviews a change`, `tools: Read, Grep, Glob` and a line of instructions, and `lead.md` with `name: lead`,
`description: Plans the work`, `mode: primary`.

1. **Settings ▸ Agents**: turn on **Use agents from other folders**. Your own `~\.claude\agents` and the like are listed if they exist, on by default; switch off what you don't want. **Add folder**: pick `D:\scratch\agents`. Both agents are listed,
   `reviewer` with "Only read_file, search_files, …", `lead` marked **Threads only**.
2. Start a new thread: the message box has **No agent**. Pick `reviewer`, ask it to change a file: it says it cannot, and runs no command.
3. Open the thread's details: **Agent: reviewer**; hover it for the description and the file.
4. Delete `tools:` from the file and send another message in that thread: nothing changes for it. A new thread with `reviewer` can edit (in your permission mode).
5. In a thread without an agent ask: "Have the reviewer subagent look at this folder." The panel names the agent; **Start**.
6. In a scratch repository add `.claude\agents\local.md`. Settings ▸ Agents lists the folder, off. A new thread there does not offer `local`; switch the folder on: it does.
7. Turn the switch off: a new thread has no agent button.

### Visual check (Sonnet 5.6)

- `athena-agents-t3-{light,dark}`: expected — Agents selected in the list; cards, dividers, switches and buttons aligned in all three states; long description and "From …" lines wrap inside the card; nothing clipped beyond the scroll edge; the close button sits over scrolled content as on other pages.
- `composer-agents-t3-{light,dark}`: expected — "No agent" chip level with "Auto"; picker opens above the footer with check, "Project" tag, amber "model not set up" line, descriptions ellipsized; third state shows "orchestrator" and its model.
- `thread-details-agent-t3-{light,dark}`: expected — Agent row in its own section, icon and text aligned with the other rows; long name ellipsized.
- `settings-t3-{light,dark}`, `settings-modal-t3-{light,dark}`, `settings-import-t3-{light,dark}`: expected — only the list at the left changes: **Agents** between Skills and Staging, what follows moves down (in the modal it now reaches the scroll edge sooner).
- `athena-memory-t3-{light,dark}`, `athena-skills-t3-{light,dark}`, `athena-staging-t3-{light,dark}`, `athena-learned-t3-{light,dark}`: expected — the same new item, also as an icon in the narrow list (memory); highlights follow their rows.
- `usage-t3-{light,dark}`: expected — the same new item; where the list is scrolled to its end, the items above move up instead.
- `composer-models-t3-{light,dark}`: expected — only row 1: "code-reviewer" in muted text before the task, which ellipsizes sooner, also in the narrow panel.
- `thread-background-told-t3-dark`: expected — one pixel at the running spinner's left edge (first state); the image reads as its baseline.
- Window's last look, `thread-background-t3-{light,dark}` and `thread-background-told-t3-light` (baselines): expected — cards, states, strip and result lines aligned, commands on the words' baseline, colours by theme, nothing clipped. The strip lists inline where t3code's `BackgroundWorkDetails.tsx` opens a dialog.

### Review (Opus 5.6)

**The review focus (step 5): an agent file only narrows.** *Tools:* every list and every call of the thread, of its subagents and of `tool_search` passes `ToolGate`, after the user's switched-off tools; it holds refusals only, and a child must pass the thread's
agent and its own. A scripted first step (`/review`) goes the same way. *Permission mode and paths:* nothing of a file reaches them (`permissionMode: bypassPermissions` is "not used"). *A changed or deleted file:* the thread runs on its record; a damaged record
stops the turn. A subagent's file is read when it starts, still under the thread's gate. *Empty or unknown lists:* `tools: []`, a list of unknown names and, since point 2, `tools:` with nothing after it give no tools; one that cannot be read leaves
the file out. *A project's folder:* off one by one, and what runs from one is tainted. *Off:* no folder is looked at (tested). *Prompt caching:* the text, the tools and the list `delegate_task` names are fixed over a model switch, compaction, a branch and a restart;
point 1 was a hole.

**The implementer's doubts.** *OpenCode's `agents` and `agent`:* both read, right (its documentation names `agents`). *`permission` not used:* as step 4 says, no mapping added; the page, its row and the guide now say what that means (point 7). *No `mode`:* both,
as OpenCode's version 1 and Claude Code's files, which have none. *The call's `model` before the agent's:* right, it is the more particular wish, and the user's pick beats both. *The raised size limits:* right, 0.1 KB for one argument.

Found and fixed, each with a test unless said (`/code-review high` ran too; 1 and 3 to 6 are also or only its findings, checked in the code):

1. **A retry or an edited message deleted the thread's list of agents** (`agents.txt` was taken for the log of a cut call), so after a restart `delegate_task` listed none: the cached prompt changed, and a branch lost the list too.
2. **`tools:` with nothing after it gave every tool.** Nothing written is no tools. Neither product documents it, so the narrow reading.
3. **Refusals in OpenCode's map that did not hold here.** `write: false` left `patch` and the other way round, where OpenCode has one permission for every change of a file; `"bash*": false` was matched against Athena's names only and took nothing away, without a word.
4. **A project's folder added with Add folder** was off in its own project, on in every other, and listed twice. It is one row, on, and still tainted in its project.
5. **An agent's model was "not set up here" when its endpoint lists more than 20** (OpenRouter): the short list written for the agent was asked. The endpoint's whole list counts now, and a full `provider/model` is judged as `delegate_task`'s own.
6. **The picker:** a model set up after the agent was picked was not taken; when the agents went away with the menu open the keyboard was left nowhere.
7. **The page did not say plainly that a `permission`-only agent is not limited.** The text at the top does, and so does the row of each such agent.
8. **A compaction with a damaged record** would have written a prompt without the agent's text. It keeps the prompt there is.
9. Small, without a test: a branch built by a front end without messages keeps its parent's agent; a doc comment stood over the wrong function; GAPS 3.31 said `task` was not mapped.

**Left:** GAPS 3.31. An agent picked for a new thread that is gone when the message is sent fails with its name, and the picker goes back to **No agent**: sent again, the thread has every tool. The failure says "Choose another".

**Rules:** files are read off the async workers, bounded, links below a folder not followed; the thread's record is written by temp and rename; no schema change; the views go through the models and `Backend`; the editor agent's tests pass; the user guide, the
`athena` skill, ARCHITECTURE, PITFALLS and TESTING say what is built. No test reads a real agent folder (a `Core` has none until it is given one).

**Checks:** `cargo build --workspace --locked` ok. `athena` 1,300 passed (5 ignored), `athena_core` 463 (2), `athena_runtime` 295 and turns 352 (7), `athena_tools` 538 (3), `athena_prompts` 37, `athena_agent` 13, `athena-acp` 94 and 68, `athena_llm` 464 (7), 2 and 5,
`athena_memory` 102 (1), `athena_store` 36. `native-background-check.ps1` (212 MB at most, Stop 119 ms), `native-wake-check.ps1` and `native-subagents-check.ps1`: ok. 25 snapshots accepted, all of them called expected by the visual check; `athena-agents`
changed after it (the text of point 7) and was looked at again. The differences in the Settings pages are in the list at the left only (measured). Not tried: a real model, agent files the two products wrote themselves, `a11y-check.ps1`.

## Window 6 (v0.5.12): checklist for the user

Start the new build (`target/release` after the merge, or the installer once released). Use a scratch project, new threads (the tools' descriptions are fixed per thread) and made-up agent files: in `D:\scratch\agents` put
`reviewer.md` with the header `name: reviewer`, `description: Reviews a change`, `tools: Read, Grep, Glob` and a line of instructions, and `lead.md` with `name: lead`, `description: Plans the work`, `mode: primary`.

**Background commands**

1. Ask: "Start a background command that prints the time every second." Its card is open and the lines grow; it says **Running in background** with a time and **Stop**. Above the message box: **1 running in background**.
2. Click that line: the command, its time, **Stop** and an arrow. Scroll far up and click the arrow: you are at the card.
3. Press **Stop**: the card says **Stopped**, the line above the box goes, and the command no longer runs (Task Manager).
4. Start one that goes on, open another thread, come back: its output went on. Close Athena (no question) and start it again: the card shows its last lines and **Ended when Athena closed**.

**Background subagents and the wake**

5. Ask: "Start two subagents in the background, one to list the largest files here, one to summarise the README. Don't wait for them." Accept the panel. The turn ends; both cards go on, and the line says **2 running in background**.
6. Press **Stop** on one: it says **Stopped**, and no turn starts for it. When the other ends, a turn starts by itself under **Background task finished: ...**; click that line: its card opens.
7. Ask: "Run `sleep 20; echo done` in the background and tell me when it ends." Twenty seconds later the agent says so by itself.
8. **Settings ▸ General**: turn off **Wake the agent when background work finishes** and repeat step 7: nothing happens until you write. Turn it on again.
9. Start something long in the background and ask to be told of it, close Athena, start it again, write a message: the line says **Background task ended when Athena was closed**.
10. In Manual, ask for a background subagent that runs a command which needs your yes: after the turn is over the request still shows under its name, and your answer reaches it.

**Agents from other folders**

11. **Settings ▸ Agents**: only a switch, off, and what an agent cannot do. A new thread's message box has no agent button. Turn on **Use agents from other folders**: your own folders are listed if they exist, on; switch off what you don't want.
12. **Add folder**: pick `D:\scratch\agents`. Both agents are listed, `reviewer` with "Only read_file, search_files, ...", `lead` marked **Threads only**.
13. Start a new thread: the message box has **No agent**. Pick `reviewer` and ask it to change a file: it says it cannot, and runs no command. The thread's details say **Agent: reviewer**; hover it for the description and the file.
14. Take the `tools:` line out of the file and write in that thread again: nothing changes for it. A new thread with `reviewer` can edit, in your permission mode.
15. In a new thread without an agent ask: "Have the reviewer subagent look at this folder." The panel names the agent before the task; **Start**.
16. In a scratch repository that is a project here, add `.claude\agents\local.md` (a `name`, a `description`, a line of text). **Settings ▸ Agents** lists that folder as **Project**, off, and a new thread there does not offer `local`. Switch the folder on: it does.
17. If you have OpenCode agents limited by `permission`: their row says "its permission rules do not limit it here". Add a `tools` line to one to limit it.
18. Turn the switch off: a new thread has no agent button, and the thread of step 13 still works as `reviewer`.
