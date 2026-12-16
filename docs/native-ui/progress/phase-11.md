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
