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
