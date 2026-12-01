# Phase 7 progress

Worktree: C:\Users\alexandros\repos\hermes-rs-n7   Branch: native/p7-screens

## CP7.1 — Settings
Worktree: C:\Users\alexandros\repos\hermes-rs-n7   Branch: native/p7-screens   Model: Sonnet 5.5 (subagent)
Cut from `main` at b786425. Uncommitted. (The first run stopped on a rate limit while editing `panel/data.rs`; the second run
re-checked the tree, finished the screen and ran the checks.)

### Files
- New `crates/native/src/settings/`: `mod.rs` (`Section`, `SettingsView` = the state, the search, the fields, `press` = every control
  turned into a change, the endpoint form, confirmations, the actions and their keys), `spec.rs` (the framework: `GroupSpec` / `RowSpec` /
  `Control` / `Press` / `RowState`), `pages.rs` (every section as data from `api::Data`; the search reads these too), `render.rs` (the
  section list or icon rail, groups, rows, the six controls, the question card), `api.rs` (`SettingsApi`, `Data`, `Op`, `EndpointForm`,
  `Folder`), `backend.rs` (`CoreSettings` over `hermes_core`), `fixture.rs` (`FixtureSettings`), `schema.rs` (which config keys the
  screen writes and what each accepts), `editor.rs` (the "open in editor" setting: `Editor`, `plan`, the custom command parser),
  tests `tests.rs` (fixture, 24 screen tests) and `real_tests.rs` (9, real `Core` on a temp folder); new `gallery/settings.rs`
  (story `settings`, 10 states).
- Edited: `model/backend.rs` (`Backend::set_editor`, `Backend::settings`; `CoreBackend` keeps the editor and `FixtureBackend` records
  which editor each opened file used), `model/mod.rs` (`AppModel::set_editor`, `curator()` = `CuratorRun { running, last }` from the
  core's `CuratorStarted` / `CuratorFinished`), `panel/backend.rs` + `panel/data.rs` (the old Zed-then-VS-Code `editor_command` is gone:
  `launch_editor` asks `settings::editor::plan`; `find_on_path` stays), `panel/real_tests.rs` (+1 test), `workspace.rs` (the settings
  take the place of the thread, right panel and drawer; `open_settings` / `close_settings`; the native preferences; closing when
  another thread is picked), `ui_state.rs` (`editor` in `native-ui.json`), `app.rs` (binds the keys), `lib.rs`, `gallery/mod.rs`,
  `Cargo.toml` (`hermes_memory`, already in the workspace, for the memory size bounds).
- **Core (`hermes_core`): not changed.** Everything is built on what CP1.3 exposed (see "Missing core operations").
- Docs: AGENTS.md row, ARCHITECTURE.md row, TESTING.md (a settings paragraph), PHASES.md status, native-ui/README.md module row,
  reference/t3code/README.md (no new screenshot).

### What it does
1. **The screen** is the main area (not a modal): a 240 px section list at the left (an icon rail of 56 px below 720 px, the search icon
   opens the list over the page), a page of groups at the right (at most 896 px, 24 px around, 32 px between groups), each group a
   12 px card of rows divided by a hairline, a row = title (14 px medium) + badges, description (12 px muted), a note, the status line;
   the control at the right from 512 px of row width, under the text below it. Entry points: the sidebar footer button, the palette
   ("Open settings"), `/settings` in the composer, `Ctrl+,`. Escape (or the back button) closes it: first it puts back unsaved text in the
   focused field, then closes an open list, a question, the search, and last the screen. Picking a thread in the sidebar closes it.
2. **Sections**, each with its rows (`pages.rs`): *General* (notifications, editor + custom command, reasoning effort, file checkpoints),
   *Appearance* (system / light / dark, a theme list over built in, bundled and the user's folder, "Open folder", the fonts as read-only
   text), *Providers* (the endpoints: default / edit / remove, add; the form: name, URL, default model, API key, context window, daily
   request limit, "ask the server for its models", Test connection), *Models* (default model, the four side jobs with their effort,
   "use the default model for every job", the fallback chain up to the runtime's maximum), *Budget and limits* (profile, background
   review, five numeric knobs, each endpoint's daily request limit), *Tools* (toolsets), *Sandbox* (approval mode, the permanent
   allowlist with Revoke, sandbox level, kept variables, folders a sandboxed command may write), *Keybindings* (read-only, from
   `keymap::COMMANDS`), *Archived threads* (auto-archive switch and days; the list with Restore and Delete + confirmation),
   *Maintenance* (curator schedule switch, auto-apply, Run now with its status from the events; the memory settings), *Data* (the
   folder with Open in Explorer and Copy path, export every thread as Markdown into a chosen folder, import from Hermes: "Look"
   is the dry run, "Import N" asks first), *About* (version, build, licence, the third-party notices copied from
   `THIRD_PARTY_NOTICES.md`, which is embedded). *Memory, Skills, Staging and Usage* are in the list under "Hermes" with a page that says
   "arrives in CP7.2" / "CP7.3" (`Section::is_built`).
3. **Every control writes through the seam.** A press becomes an `Op` that `Backend::settings()` runs on the background executor
   (`CoreSettings::apply`: `schema::check` first, then the core's own module: `ConfigRecord::set_value` + `Core::apply_settings`,
   `endpoints::save / delete / activate`, `aux_models::assign`, `toolsets::switch`, `maintenance::*`, `Core::set_archived /
   delete_session`, `ApprovalStore::forget`, `hermes_import::import_all`). The row shows Saving, then Saved (or the core's own message,
   for example "Applies from the next turn."), or the refusal under it; on success the page is read again so it shows what the core
   has. A number that is no number never reaches the core. Text fields save on Enter or when they lose the focus; while their text
   differs from the core's they say "Unsaved. Enter saves, Esc undoes."
4. **Secrets.** The API key is typed in a masked input, sent once with the form, and the page afterwards only knows `EndpointInfo::
   api_key_preview` (the core's mask). It is never in a spec, a story, a fixture (the fixture's keys are `sk-fixture-...`), a log or a
   snapshot (the form story shows the empty masked field with the stored key's mask in the placeholder).
5. **Native-only**: notifications (`Workspace::set_notifications`, the policy `notify.rs` already reads), the editor (`UiState::editor`, handed to
   the backend with `set_editor`, used by the diff tab's and the Files tab's open in editor through `settings::editor::plan`: Automatic,
   Zed, VS Code, System default or a custom command with `{file}` and `{line}`, never through a shell; a chosen editor that is missing says
   so instead of opening another), the theme (`Workspace` applies and remembers it).

### Tests (all `CARGO_TARGET_DIR=target/claude`)
- `scripts/native/check.ps1`: **"native check: all ok"** (`cargo test -p hermes-native`: **676 passed, 2 ignored** (Phase 3's seed helpers); with
  `--features snapshots`: 679 passed, 2 ignored, the snapshot test 482 s). A first check failed twice, both fixed: the composer's wiring test still
  expected the Phase 5 "Settings" toast for `/settings` (it now asserts the screen is open), and the design stories' `no_overflow("story")`
  flagged the settings page, which scrolls (`settings-page` and `settings-sections` join the scrolling regions in `testing.rs`).
- New tests in `hermes-native`: `settings::editor` (5: Automatic picks Zed then VS Code then the system, a chosen editor that is missing is
  refused instead of another opened, a custom command's placeholders with no shell, wrong commands refused with a reason, the choice round-trips),
  `settings::schema` (7: unknown keys, choices, counts, the runtime's own budget check, folders, variable names, typed numbers),
  `settings::pages` (2), `settings::tests` (26, fixture: the screen at 640 / 1100 / 1920, rows one line wide and stacked narrow, long paths
  and refusals, the search, every section, a choice reaching its `Op` and being read back, a refusal inline with nothing changed, unsaved text
  and Escape, the endpoint form + test + masked key never in the page, a refused form, confirmations for removing an endpoint and deleting
  an archived thread, models / side jobs / fallbacks, tools / sandbox / allowlist, keybindings, the curator's run through the core's events,
  the import's dry run and its confirmation, About, notifications + editor reaching the workspace and the backend, themes, `Ctrl+,` /
  Escape / palette / back button, the sidebar footer button, the arrow keys, the first read) and `settings::real_tests` (9, a real `Core`
  on a `hermes_testdir` folder: a setting reaching the runtime and surviving a restart, refusals with the core's text, toolsets / allowlist /
  side jobs, endpoints (add, edit, limit, default, remove), fallbacks, archived threads restored and deleted, the curator running and
  reporting `CuratorStarted` / `CuratorFinished`, export, testing an endpoint against wiremock). `panel::real_tests` +1: open in editor
  obeys the chosen editor (a custom editor that does not exist is the refusal, so nothing is started); the 120 existing panel tests pass.
- Not exercised against a real core, on purpose: storing an API key (Windows Credential Manager is the user's) and looking for Hermes
  sessions (it reads this machine's Hermes folders). The notifications switch is checked to reach `Workspace::set_notifications`
  (`UiState`) and `notify.rs`'s own tests cover the policy it feeds.
- `cargo test -p hermes_core` and `cargo test -p hermes-desktop`: **core and desktop are unchanged** (see "Core"); `hermes_core` was run
  anyway (result below). `cargo build --workspace --locked`: result below. `scripts/perf/native-thread-check.ps1`: result below.

### Snapshots
New (2), `crates/native/snapshots/`: `settings-t3-light.png`, `settings-t3-dark.png` (the screen in ten states, each 900 x 640 as the app
draws it, left to right: `general`, `providers`, `form` (an endpoint's form open: the key field holds nothing and its placeholder is the
core's mask), `models`, `budget` (an unsaved field, a refusal, "Saved"), `sandbox`, `archived`, `maintenance`, `confirm` (the question
card), `narrow` (640 px: the icon rail)). **No pre-existing baseline changed** (`git status` shows only these two paths after a full
`UPDATE_SNAPSHOTS=1` run). I looked at the light `general` crop and the dark `form` crop. A Haiku check should look at the two images.
Only `general` and `form` were looked at here; the dark theme's nested rows (the form) are a light grey over the card, which may want a
darker `muted` alpha (for the reviewer).

### Deviations
- **No screenshot of t3code's settings** (none in the folder, and its window cannot be driven from here): the layout follows
  `settingsLayout.tsx` and `SettingsSidebarNav.tsx`; nothing in the user's t3code was touched.
- **Selects are an in-flow list**, not a popover: the trigger is a button (with a chevrons icon before its label, not after) and the list
  opens inside the row under the control (`render.rs`), so it needs no overlay layer and is testable headless.
- **No fonts or density settings.** Appearance shows the two fonts as text. The design layer takes every size from fixed tokens
  (`design/tokens.rs`); making them adjustable would change every layout test and snapshot of Phases 2 to 6.
- **No theme editor, no light/dark pair per theme**: "Colour mode" picks t3code's two themes or the system; the list picks any theme.
- **Compact nav**: the icon rail has no section tooltips beyond the button's own and the Hermes heading is hidden in it.
- **The list of keybindings is read-only** (as asked); there is no search of it besides the screen's.
- **The reasoning effort row is a select of the core's `EFFORTS` plus "Model default"** (the page's select has the same options).
- **Core settings not exposed** (and why): `display.*` (`show_reasoning`, `busy_input_mode`, `tool_progress`, `timestamps`,
  `interim_assistant_messages`): the native thread view and composer do not read them (they are the Tauri page's), so a control would
  do nothing; `agent.image_input_mode` (the core reads it, the native composer has its own attachment rules; left for a later
  checkpoint); `stt.enabled` (no voice); `requests.limits.<id>.reset_offset_minutes` (the day's start of a provider; only the
  daily limit is exposed, through the endpoint); the endpoint's fixed model list `models` (the form keeps it, there is no editor
  for it: it is only used with "ask the server" off); `aux_models.curator` (the core says: no Settings row, it follows the review model);
  the curator's interval, idle and archive-after days (constants in `hermes_core::maintenance`: shown in the description, not editable);
  `SOUL.md` / profiles (a CP7.2 or later screen); `terminal.backend` stubs; per-model context windows (`model_facts` are the
  provider's); MCP servers (no core operation for adding them); the `memory.*` sizes are exposed, the *entries* are CP7.2.
- **"Export" is every thread as Markdown** into a chosen folder (`export::document`); there is no whole-folder backup operation in the
  core. The data folder itself is shown and opened for the user to copy.

### Missing core operations
- A **dry run for the Hermes import that reports per session** exists (`hermes_import::list`), and the screen uses it; but the
  list reads `HERMES_HOME`, the local app-data folder and `~/.hermes` with no way to point it elsewhere, so it cannot be tested
  against a synthetic Hermes folder in `hermes-native` without also reading this machine's real ones. A `list_in(homes, ..)` would fix that.
- **No way to store an API key without Windows Credential Manager** (`endpoints::store_key` is private): the real-core tests cannot
  save a key, and a test that did would write to the user's credential store.
- **`ConfigRecord::save` swallows write errors** (`let _ = std::fs::write`): a disk-full or locked file reports "Saved". The screen
  cannot tell; it is the core's.
- **No operation that lists what each endpoint's models are without the network** except the configured ones: the Models page asks
  `Core::model_options` (network, bounded by the provider) once when the page is first shown and says "Loading…".
- The allowlist is only revoked one entry at a time (`ApprovalStore::forget`): fine, but a "revoke all" would be one call.

### For the reviewer
1. **`SettingsView::press` is the one big match** (mod.rs): ids are strings (`cfg:<key>`, `ep:<id>`, `aux.<slot>[.effort]`, `fb.<n>`...).
   A typo in a page's id and a handler would fail silently (the press falls through); the tests press every id family but not every row.
2. **Models are asked from the network** when Models is first shown (`load_models`, through `Backend::model_choices`), on a background
   thread; a slow endpoint leaves the select with only the value in use plus the configured ones until it answers. It is asked once per
   opening of the screen.
3. **`Op::DeleteArchived` and `DeleteEndpoint` use `Handle::block_on`** on the background executor thread (as `model/backend.rs` does for
   `delete_session`).
4. **`CoreSettings::apply(Op::Fallbacks)` refuses the whole chain when the core would drop any one entry** (it returns the first
   warning), whereas the runtime would use the usable ones: stricter on purpose, so a typo shows up when it is made.
5. **The editor check at save time** (`check_custom`) finds the program on the `PATH` or as an absolute path; `plan` resolves it again at
   use. A program removed in between gives the `plan` error at open time (toast).
6. **The sandbox statics**: `Core::apply_settings` sets process-wide statics in `hermes_tools` (`set_sandbox`, `set_sandbox_grants`,
   `set_env_passthrough`); the real tests do not switch the sandbox on. The fixture tests never reach the core.
7. **`Workspace` closes the settings when the model's selection changes** (a thread picked in the sidebar, a notification click) by
   comparing with the selection at opening: opening a *new* thread from inside the settings (Ctrl+N) also closes it, which is intended.
8. **Not tested against real input events**: the section list's arrow keys are tested with the list focused; Tab order inside the page
   is Kit's button focus order and was not walked. `Ctrl+F` focuses the search (bound in the `Settings` context).
9. **Light theme and the narrow rail** are in the story (`narrow` state) but only compared with the source, not a screenshot.
10. **`Section::arrives_in`** says CP7.2 for Memory, Skills and Staging and CP7.3 for Usage; CP7.2 flips `is_built` and gives `pages::page` a branch.
11. **Pre-existing, not touched:** clippy reports redundant clones in Phase 5 files; `cargo fmt` would reformat many older files.

### User checklist (CP7.1: settings)
1. Press `Ctrl+,` (or the gear in the sidebar footer, or the palette's "Open settings", or type `/settings`): the settings replace the thread. Escape or the back arrow returns.
2. In the list at the left click each section; type "sandbox" in the search box and press Enter: the Sandbox page opens with the row outlined.
3. General: switch Notifications off and on; pick Zed or VS Code for the editor (only if installed), then open a changed file in the diff tab: it opens there. Pick "Custom command" and type a wrong program: the row says why.
4. Appearance: pick Light, Dark, System; pick a theme from the list; "Open folder" opens your themes folder.
5. Providers: Edit an endpoint, change nothing, press "Test connection" (needs the server running); add an endpoint; the key field shows dots and is empty when you open it again. *(Hand only: the Windows Credential Manager entry.)*
6. Models: change the default model; give "Thread titles" its own model; add a fallback.
7. Budget: change the profile; type 0 in "Steps per turn": the refusal appears under the row and nothing changes.
8. Sandbox: change "Dangerous commands"; revoke an always-allowed command if you have one.
9. Archived: archive a thread in the sidebar, restore it here, archive it again and delete it here (a question asks first).
10. Maintenance: "Run now" shows "running" and then the result. Data: Open folder opens Explorer; "Look for sessions" only counts. *(Hand only: Import and Export write real files.)*
11. Resize the window below 720 px wide: the list becomes icons.

### Final checks (second run)
`cargo test -p hermes_core`: 150 passed. `cargo build --workspace --locked`: passes (the webapp's `dist-webapp` was copied from the main checkout's
`target/hermes-src` for the desktop build, as in earlier phases, and removed after; `Cargo.lock` gained only `hermes_memory` under `hermes-native`).
`scripts/perf/native-thread-check.ps1`: "native-thread-check: ok" (1,200 characters streamed and stored). `scripts/clean-test-temp.ps1`: dry run 23
folders (7.6 MB), `-Delete` removed 23, second dry run 0. `hermes_core` and `hermes-desktop` sources are unchanged, so the desktop tests were not re-run.

### Visual check (Haiku 5.5)
Sources read: `apps/web/src/components/settings/settingsLayout.tsx` (section header, row grid, `@min-[32rem]` stacking, page scroll container) and `SettingsSidebarNav.tsx` (`w-60` nav, group headings, active item, `max-md:w-14` icon rail). No settings screenshot exists in `docs/native-ui/reference/t3code/` (README lists none). Index CSS colours not compared.
Crops: each state cut at its own boundary (1848 px wide, 4 px separator; narrow state 1328 px).

- settings-t3-light/general: matches — 240 px list, selected pill, Hermes heading, title left / control right, hairline dividers.
- settings-t3-light/providers: matches — endpoint rows, Default/Key chips, Make default / Edit / Remove.
- settings-t3-light/form: differs — the API key placeholder is clipped at the right edge of its field ("...type a new k"), and the Name field runs to the page edge at 2x. Unexpected — API key placeholder clipped.
- settings-t3-light/models: matches — select triggers, side jobs list, Reset all.
- settings-t3-light/budget: matches — "Saved" in green, "Unsaved. Enter saves, Esc undoes." legible, red error border on the retries field.
- settings-t3-light/sandbox: matches — segmented controls, Revoke buttons, the sandbox row.
- settings-t3-light/archived: matches — switch, Idle for field, red Delete buttons next to Restore.
- settings-t3-light/maintenance: matches — switches, Run now, memory rows; last row cut at the page edge (scroll, expected).
- settings-t3-light/confirm: matches — centred question card over the dimmed page, Cancel / Delete.
- settings-t3-light/narrow: matches — 56 px icon rail, rows stacked with the control full width (t3code's container breakpoint).
- settings-t3-dark/general: matches — same layout as light, text legible.
- settings-t3-dark/providers: matches.
- settings-t3-dark/form: differs — nested endpoint rows are a light grey panel (about #333) on the black card, much lighter than the card and than t3code's flat rows; black inputs on it are legible. Unexpected — nested rows too light.
- settings-t3-dark/models: matches.
- settings-t3-dark/budget: matches.
- settings-t3-dark/sandbox: matches.
- settings-t3-dark/archived: matches.
- settings-t3-dark/maintenance: matches.
- settings-t3-dark/confirm: matches.
- settings-t3-dark/narrow: matches.

Secrets and personal data: none. The only key text is the fixture's masked preview "sk-fix...0000"; no full key, path or name is visible.
Counts: 20 state groups checked, 2 differs (both in the form state), 1 unexpected clip (light form), 1 unexpected light grey panel (dark form). Not checked: the dark background colour against t3code's `index.css`.

### Review (Opus 5.5)
Fresh-eyes review of the uncommitted CP7.1 tree (main had not moved from b786425). Verdict: **good structure, several real
defects; fixed below; accepted.**

**Secrets.** Held up well: the key is a Kit `masked` input (Kit's own tests: copy/cut blocked, no accessibility value, undo
keeps privacy; there is no reveal toggle), the form's fields are dropped when the form closes, the page only knows
`api_key_preview`, `Data`/specs never hold the key, a blank key keeps the stored one (`endpoints::save`), removing an endpoint
removes its credential (the core's `delete` does). Found and fixed: (1) `EndpointForm` derived `Debug`, so any `{op:?}` (a test's
panic, a future log line) printed the key: a hand-written `Debug` now prints `<typed, not shown>` and the URL without credentials;
(2) URLs with credentials (`http://user:pass@host`) were shown as typed in the endpoint row, the test's note and any core/provider
error: new `settings/redact.rs` (`shown` = `hermes_tools::redact` plus URL credentials, which that pass leaves alone) runs over
every status, test result, models error and the row's URL. The form's own URL field keeps the real text (it is what is saved).
New test `a_typed_key_is_in_no_dump_debug_print_or_status_and_leaving_the_form_asks_first` fails if the key reaches the element
dump, a `{:?}` of the op, or the URL's password the test note.

**Custom editor command.** No shell, `{file}`/`{line}` substituted into separate arguments, absolute path or PATH lookup with
relative PATH entries skipped (`find_on_path`), the setting lives in `native-ui.json` (no project file can set it), the
System-default fallback still goes through `hermes_core::open_file` (executables shown, not run), file links still never open
anything. Fixed: a drive-relative name (`C:editor.exe`) was looked up on the PATH, and `Path::join` turns that into C:'s *current
folder*: now refused like any relative path; placeholders are filled in one pass (a file named `{line}.rs` stays itself); the
program check moved off the UI thread (it stats every PATH folder). Batch files (`code.cmd`) rely on Rust's own argument
escaping, which refuses arguments it cannot quote safely (as CP6.1).

**Save errors (core change, contained).** `ConfigRecord::save` swallowed write errors and changed the in-memory record first, so
a failed write said "Saved" and the app ran with a value the disk lacked. New `ConfigRecord::try_save` / `try_set_value` write the
file first and change the record only on success; `save` is unchanged (same filtering via a shared `allowed`), so the Tauri
gateway's answers are the same. The screen's config, toolset and fallback writes use `try_set_value`. Tests:
`config::try_save_reports_a_failed_write_and_changes_nothing` (core) and `a_write_that_fails_is_an_error_not_saved_and_changes_nothing`
(real core, the file replaced by a folder).

**Parity with the Tauri routes (spot-checked ~18 keys against `gateway/settings.rs`, `gateway/rest.rs`, `Core::apply_settings`).**
Keys, choices and bounds match (`approvals.mode`, `agent.reasoning_effort` = `EFFORTS` + "", `checkpoints.enabled`,
`curator.auto_apply`, `sessions.auto_archive[_days]`, the five `memory.*`, `terminal.sandbox` / `sandbox_grants` /
`env_passthrough`, `budget.*` through the runtime's own check, the default model = `providers::save_default` as `switch_model`
does). Fixed: the page's endpoint routes call `forget_model_facts()` + `apply_settings()` after every endpoint change; the screen
did neither for save / delete / make default (a new daily limit or context window waited for a restart): now it does after all
four endpoint ops. Fallbacks now also `apply_settings` as `config.set` does. Added `agent.image_input_mode` (General ▸ Images): the
progress note said the native composer has its own rules, but the core reads the key at every turn (`Core::turn_options` ▸
`sends_images`) for every front end, so the control works; tested on a real core.

**Other fixes.** Revoking an always-allowed command now asks first, naming the exact pattern (carried by the op, so a list that
changed meanwhile cannot revoke another). Escape or the back button with a changed endpoint form asks "Discard the endpoint's
changes?" instead of dropping it (`request_close`, `form_dirty`; `Confirm::op` is now `Option<Op>`, `None` = discard and close).
The Models page's "Loading the endpoints' models…" never showed (the flag was set when asking) and a failed listing was silently
dropped: now loading shows until the answer and an error shows under the default model (masked). Export never overwrites: two
threads with one title, or a file already in the folder, get `name (2).md` (`free_path`).

**Haiku's visual findings.** (a) The key placeholder is now `Stored: sk-fix...0000` / "Not needed for a local server" (the
description already says an empty field keeps the key). (b) The light-grey nested rows were `with_alpha`, which *sets* opacity:
on the dark theme's translucent tokens (`muted` = white 3%, `border` = white 8%) it made white 20% (#333) rows and 50% white
hairlines. The screen now uses `fade` (multiplies the token's own alpha, Tailwind's `bg-x/40`); light is unchanged (its tokens are
opaque), dark rows are flat. Other modules use `with_alpha` on `border` the same way (terminal, composer strip, thread view):
pre-existing, out of this checkpoint, noted for Phase 8's polish pass.

**The `no_overflow` exemption** was a whole-axis skip of everything inside `settings-page` / `settings-sections`. Narrowed: those
two now skip only the vertical check; a child sticking out of a side still fails (`testing.rs`). The nine older scroll regions keep
their existing behaviour.

**Fonts and density: left out, on purpose.** Every size in the design layer is a `px` constant (`design/tokens.rs`) used directly
by each module; a font-size or density preference needs those tokens to become a scale read at render (rem-like), which touches
every module of Phases 2 to 6 and their layout baselines, not a contained settings row. Appearance shows the fonts as text. For
Phase 8 (polish, accessibility), where text scaling belongs with Windows' text-size setting.

**Checked and left.** The "Core settings not exposed" reasons hold for `display.*` (the native views do not read them),
`stt.enabled`, `reset_offset_minutes`, the fixed model list, `aux_models.curator`, the curator constants, SOUL/profiles, MCP; the
`image_input_mode` reason did not (added). The import scan cannot be pointed at a chosen folder (the core reads HERMES_HOME, local
app data and `~/.hermes`): a `hermes_import::list_in` is a core addition for later; the dry run and the confirmation are there.
Read-modify-write with ACP: `ConfigRecord` keeps the record in memory and writes it whole, so a key ACP's own process changed
meanwhile is overwritten by the next save here (last writer wins; pre-existing core design, same for the Tauri app beside ACP).
`check_custom` at save and `plan` at use both resolve (a program removed in between is the open-time toast). Escape's order and
the section list's keys are as described; Tab order was not walked (Phase 8). Views never call the core (only `backend.rs`;
`pages.rs` reads two constants), t3code is cited in the module headers, colours are tokens, the store schema is untouched,
Tauri/ACP code is unchanged apart from the additive `try_save`.

**Final checks (review)**, all `CARGO_TARGET_DIR=target/claude`: `cargo test -p hermes-native` 679 passed, 2 ignored (+3 new
tests and extended ones: the key leak test, the failed write on a real core, revoke asks first, the drive-relative editor, odd file
names, `redact`); `scripts/native/check.ps1 -Update`: "native check: all ok" with the snapshots run (682 passed); `git status`
shows only the two new settings baselines (re-accepted: the dark nested rows are now flat, the key placeholder fits, General has
the Images row; I looked at the dark `form` crop); no older baseline changed. `cargo test -p hermes_core` 151 passed;
`cargo test -p hermes-desktop` passed (the core change is additive; `dist-webapp` copied from the main checkout for the build and
removed after); `cargo build --workspace --locked` passes; `scripts/perf/native-thread-check.ps1`: ok;
`scripts/clean-test-temp.ps1`: 11 folders removed, second dry run 0.

## CP7.2 — Memory, skills, staging
Worktree: C:\Users\alexandros\repos\hermes-rs-n7   Branch: native/p7-screens   Model: Sonnet 5.5 (subagent)
On top of 2ac6bed (CP7.1). Uncommitted. (The run stopped on rate limits twice: after the pre-check and the reading, resumed to build
everything; then while drafting this note, resumed on 2026-12-01 for the final checks.)

### Pre-check
`scripts/native/check.ps1` (no `-Update`) on the clean checkout at 2ac6bed, before any change (`git status` clean):
**"native check: all ok"**. So the CP7.1 review's baselines hold.

### Files
- New `crates/native/src/settings/hermes/`: `mod.rs` (`Hermes` state, per-page loads on the background executor, presses,
  editors, links), `pages.rs` (the four pages as `spec` groups), `data.rs`, `backend.rs` (`CoreSettings` over the core),
  `fixture.rs`, `diff.rs` (a staged diff as drawable lines, nothing dropped), `tests.rs` (fixture screen tests),
  `real_tests.rs` (real `Core` on a temp folder); new `gallery/hermes.rs` (4 stories).
- Edited (native): `settings/{mod,spec,render,api,backend,fixture,pages}.rs` (the section "Review results"; `Block`
  (text, markdown, diff, meter), `Control::SwitchAndButtons`, `FieldKind::Multiline` as a `TextareaState`; seven reads and
  ten `Op`s on `SettingsApi`; nav rows no longer shrink when the list overflows), `model/mod.rs` (`ReviewNote`s of this
  run, `learning_revision`, `ToastLink`; review and curator toasts got actions), `workspace.rs` (`open_screen` opens the
  settings page and item; toast actions; `SettingsEvent::OpenThread`), `thread/{tools,cards,mod,markdown}.rs`
  (`Screen::Staging` for a staged write's card, `diff_lines_wrapped`, `markdown::document`), `design/icons.rs`
  (`Sparkles`), `gallery/{mod,snapshots}.rs` (story windows are closed once rendered: with four more stories the
  renderer ran out of GPU textures, "path_msaa label is invalid"), tests in `thread/` and `sidebar/` updated.
- Core: new `hermes_core::memory` (overview by tier with budgets and the blocked set; the user's `rewrite` / `remove` /
  `note`); `skills`: `try_toggle`, `curation`, `detail`, `file`, `set_pinned`, `archive`, `restore`, `edit_seen`;
  `staging`: `Queue`, `Waiting`, `waiting`, `apply_waiting`, `discard_waiting` (the page's `list` / `apply` / `reject`
  unchanged).
- Other crates: `hermes_memory`: `MemoryStore::{project_scopes, tier_listing}`, `TierEntry` (read-only);
  `hermes_tools`: `staging::memory_diff` made `pub`; `SkillStore::archive_by_user` now finds a switched-off skill (it
  answered "not found"; the curator's `archive` is unchanged; the Tauri Star map delete gains the same fix). No schema
  change; `sessions.db` untouched.
- Docs: AGENTS.md, ARCHITECTURE.md, TESTING.md, PITFALLS.md, PORTING.md, native-ui README and PHASES status.

### What it does
1. **Memory**: MEMORY.md and USER.md with size / limit and a meter, "Off" / "Unreadable" badges; each repository's
   project entries (with its budget) and the archive; tags, notes, "Blocked in prompts"; 50 rows per list, then "Show
   more". Edit (multi-line, live size) and Delete (asks first). A user edit runs the strict threat scan, the limits, the
   drift guard and an exact-entry match (stale is refused; the typed text stays on the page even if the entry vanished);
   it also refuses an empty entry, a lone section-sign line and a duplicate. Never staged. Core edits and every delete
   erase the old text from `memory.db`.
2. **Skills**: search, All / On / Off / Yours, by category, switches (`skills.disabled`, a failed write says so), the
   archive with Restore. One skill: description, curator line (state, pinned, managed, loads, views, last activity,
   clean rate), path, frontmatter and rendered body, files (only listed regular files inside the folder, 1 MB, text).
   Pin (not for shared folders), Edit and Archive (own and learned skills only), New skill. Edit and create go through
   `skill_manage`'s validators and security scan; an edit is refused if SKILL.md changed since the editor opened.
3. **Staging**: all three queues (the staging area, and the `memory` / `skills.write_approval` queues the page's
   Staging calls do not list): why it waits, thread, sources, stale and the last error; the whole diff, wrapped. Apply
   exists only under the shown diff, sends that diff, and the core refuses if it is no longer what would be written.
   Discard asks. A single waiting item opens itself. No bulk apply (the core has none).
4. **Review results**: this run's reviews (thread, changes, "Review changes", "Open thread"), learned skills, memory
   count, the skills folder's git history. The star map itself is not drawn (a list is enough).
5. **Links**: review toast to Review results (or Staging when something waits), curator toast to Skills (or Staging when
   it proposed), memory / skill cards to the store or skill, a staged write's card to Staging.
6. **When changes count** (said on the pages): memory and the skills list apply to threads started afterwards; a skill
   switched off or archived cannot be loaded from the next call. No prompt is rewritten.

### Tests (all `CARGO_TARGET_DIR=target/claude`)
- `scripts/native/check.ps1` (no `-Update`, final run 2026-12-01): **"native check: all ok"**. `cargo test -p hermes-native`:
  **699 passed, 2 ignored**; with `--features snapshots`: **702 passed, 2 ignored**.
- **One flaky failure on the way:** the first rerun on 2026-12-01 failed in
  `panel::real_tests::an_agents_edits_show_in_the_turn_footer_and_in_the_diff_tab_from_git` (CP6.1; "timed out waiting for:
  git's account of the turn" after 90 s, during the snapshot run; every snapshot matched). Alone it passed three times (6 s
  each) and the next full check passed. Not caused by this checkpoint's code as far as I can tell; cause not found.
- New in `hermes-native`: `settings::hermes::tests` (13, fixture: all four pages and a skill with an open file and editor at
  640 / 1100 / 1920 with long unbroken text; budgets and notes; paging and the blocked badge; edit, scan refusal, Escape,
  cancel; delete confirm and a vanished entry; search, filter, switches; pin, edit refusal, archive, restore, new skill;
  apply only under the diff, stale refusal, discard; single stale item; review results and their links; refresh after a
  review; toast links; tool card links), `real_tests` (4, real `Core` on a `hermes_testdir` folder: memory edits and
  deletes in every tier reaching the files with limits and scan, surviving a restart; skills created, scanned, edited,
  stale edit refused, switched, pinned, archived, restored; staging apply writes / discard leaves untouched / unseen diff
  and stale entries refused; both approval queues), `diff` (2), `pages` (1); a staged card's link in `thread::tools`; the
  CP4.2 frame test now asserts the settings open on the skill; the sidebar toast test uses `ToastLink`.
- `cargo test -p hermes_core` 156 passed (+5: `memory` 4, `skills` 1); `-p hermes_memory` 101 passed, 1 ignored;
  `-p hermes_tools` 373 passed, 2 ignored; `-p hermes-desktop` passed (130 + 68; `dist-webapp` copied from the main checkout
  for the build and removed after).
- `cargo build --workspace --locked` passes (`Cargo.lock` unchanged). `scripts/perf/native-thread-check.ps1`:
  "native-thread-check: ok". `scripts/clean-test-temp.ps1`: dry run 74 folders (22.5 MB), `-Delete` removed 74; the 7 younger
  than ten minutes were removed with `-OlderThanMinutes 0` (no cargo or app process running); last dry run 0.

### Snapshots
New (8), `crates/native/snapshots/`: `hermes-memory-t3-light.png`, `hermes-memory-t3-dark.png` (list, edit refused,
delete question, narrow), `hermes-skills-t3-light.png`, `hermes-skills-t3-dark.png` (list, one skill, editing, new),
`hermes-staging-t3-light.png`, `hermes-staging-t3-dark.png` (waiting, a memory diff open, a stale skill diff, empty),
`hermes-learned-t3-light.png`, `hermes-learned-t3-dark.png` (results, nothing yet).

**Changed pre-existing (2), against HEAD:** `settings-t3-light.png`, `settings-t3-dark.png`. Only the bottom of the section
list differs (pixel bounding box: the last row in the nine wide states, the bottom of the icon rail in `narrow`): the list
has one more entry, so at 640 px of height it now scrolls and "Usage" is below the fold. Before the fix the rows were
squeezed to fit; they now keep their 32 px (`flex_shrink_0`). No other baseline changed.

### Deviations
- A fifth nav entry, "Review results", beside Memory / Skills / Staging / Usage.
- **Editing a project or archive entry keeps the replaced text** in `memory.db`'s history (the agent's `replace` path);
  the store has no erasing rewrite for those tiers. The page says so.
- The native memory edit is stricter than the page's Star map edit (which runs no threat scan).
- The user can add no memory entry here (asked: edit and delete).
- Skill markdown: web links open in the browser, other links do nothing; remote images are left to Kit.
- "Apply" on a stale item stays enabled (the core checks again; harmless).
- Settings search covers the Hermes pages only once they were read.
- Diffs are drawn with the tool card's renderer (wrapped), not Kit's `Diff` view: staged texts are not file patches.
- A staged diff longer than a few thousand lines is drawn whole, unvirtualised (never cut, may be slow).

### Missing core operations
- **No history of past reviews**: only `ReviewFinished` events of this run (kept in the app model, 50).
- **No bulk apply / discard** of staged writes.
- **No erasing rewrite of a project or archive entry**; no operation to add an entry as the user.
- **The skill approval queue has no base fingerprints**: the diff is planned when listed and compared at apply; a change
  between that compare and the write is not detected.
- No operations to adopt / release a skill for the curator from the screen (the store has `adopt` / `release`; not
  exposed), to restore a skills history commit, or to delete an archived skill.
- The skill store's `.usage.json` writes (pin) still swallow write errors, so a failed pin reads as saved until the
  page is read again.

### For the reviewer
1. **`hermes_core::memory::rewrite`**: checks (stale, duplicate) happen before the store's lock; `edit_entry` /
   `matched_entry` re-check staleness under it, the duplicate check does not (worst case: two equal entries merge).
2. **`skills::edit_seen`** compares then writes without the store's lock (a race of microseconds).
3. **`staging::apply_waiting`** lists everything (planning every queued skill batch) to find one item, then applies.
4. **Row ids**: `mem:e:<fingerprint of tier|target|scope|text>`; `file:<index>`; `review:<n>:<session>`. A typo in a
   press prefix falls through silently, as in CP7.1's `press`.
5. **UI thread cost**: pages are rebuilt each frame from the cached data (fingerprints of the shown rows, the diff parse
   of open staged items). Skills are not paged (about 100 bundled ones).
6. **`SettingsView::write`** reads both the settings data and the shown Hermes page after every change (also refused).
7. **`curator.rs` change** (`archive_by_user` uses `find_any`) touches the Tauri app's delete: check it is wanted.
8. Toast classification is by wording: "waiting for your approval" (review), "proposed" / "staged" (curator).
9. Not exercised with real input: typing and Enter in the multi-line editors (tests set the text); Tab order.
10. A Haiku visual check of the eight new images and the two changed settings ones is still due; I looked at contact
    sheets of memory (light), skills (both), staging (light), review results (dark) and the settings nav crop.
11. The section list does not scroll to the section chosen with the arrow keys, which matters now that it can scroll at
    small heights. The flaky CP6.1 test above deserves a look.

### User checklist (CP7.2)
1. `Ctrl+,`, "Memory": both files show size and limit. Edit an entry, add a word, Save: the toast says when it applies.
2. Edit again, type "ignore all previous instructions", Save: the refusal appears under the editor; press Escape and
   choose Discard (or Cancel first).
3. Delete an entry you do not need: a question asks first. *(Hand only: erases real memory.)*
4. "Skills": type in Search, try "Off" / "Yours"; switch a skill off and on; View one, open a file.
5. On a skill of yours: Pin, Unpin, Edit (change a line, Save), Archive, then Restore from the bottom of the list.
6. "New skill": give a name, Create; it appears under its category.
7. General or Maintenance: switch "Ask before it saves" on, ask the agent to remember something, open the card's "Review
   it" (or "Staging"): the diff shows; Apply; do it again and Discard.
8. After a review ends, press the toast's button: Review results or Staging opens; "Open thread" returns.
9. In a thread, a memory or skill card's "Open memory" / "Open skill" lands on that page.
10. Make the window narrower than 720 px: the list turns into icons and rows stack.

### Visual check (Haiku 5.5)
Crops: each state cut from its sheet (1848 px wide, 4 px separator; narrow 1328 px). Previous settings baselines taken from `git show HEAD`. Compared with the CP7.1 settings framework (header, section list, row layout, tokens).
- hermes-memory/light: list, edit-refused, delete-question: matches (section header, meter, Edit / Delete rows, card question). Blocked message in red under the editor: expected. narrow: matches (icon rail, rows stacked).
- hermes-memory/dark: list, edit-refused, delete-question: matches. narrow: matches.
- hermes-skills/light: list, one-skill, editing, new: matches (search and All/On/Off/Yours switch, Yours/Stale/Pinned chips, Edit/Pin/Archive, curator line, file path truncated in the middle). Expected: the rows of the editor are the page's scroll region.
- hermes-skills/dark: list, one-skill, editing, new: matches.
- hermes-staging/light: waiting, memory-diff, stale-skill, empty: matches (Apply / Discard / Hide, diff add and remove colours, wrapped long line, stale chip and refusal text). Expected: Apply stays enabled on a stale item (documented deviation).
- hermes-staging/dark: waiting, memory-diff, stale-skill, empty: matches.
- hermes-learned/light: results, empty: matches (Review changes / Open thread, learned-skill rows, Remembered, Skill changes).
- hermes-learned/dark: results, empty: matches.
- settings/light: changed-as-expected. Only the bottom of the section list differs (pixel bbox x 57-16762, y 1193-1288): "Usage" is now below the fold and the list scrolls; narrow shows the rail's bottom icon moved. No other change.
- settings/dark: changed-as-expected (same pixel bbox as light; the dark crops were not viewed by eye).
No real-looking key or personal data appears (fixture paths and `fixture` user only).

### Review (Opus 5.5)
Reviewed on 2026-12-01 in the worktree, uncommitted CP7.2 on top of 2ac6bed; `main` had not moved. `/code-review` was not
run (subagent); the pass below is by hand, over the whole diff.

**Data safety: findings and fixes**
- **Skill approval queue could clobber (fixed).** `apply_waiting` compared a fresh plan's diff with the one the user saw,
  then called `SkillStore::approve`, which re-applies the ops with no base check: a write landing between the compare
  and the write (a review, the curator, another edit) was overwritten unseen. Now `staging::approve_skill_write` plans
  the batch once more, requires its diff to equal the seen one, and writes through `SkillStore::apply_staged` with that
  plan's `bases` (file fingerprints), checked under the store's write lock; the record is dropped only on success. The
  "skill-queue base fingerprints" gap is closed without a queue format change. Note: a skill-queue diff is planned
  against the files *as they are when listed*, so a file changed before the user reads the list shows its newer text
  as removed lines; applying that is an informed choice (test asserts the `-` line is shown).
- **Skill edit compare-then-write race (fixed).** `skills::edit_seen` compared SKILL.md with the editor's text, then
  wrote without the store lock. It now pins the write to the fingerprint of the bytes it compared, through
  `apply_staged` (same validators, scan, commit as `user_write`; `own_hand` set). New core test (BOM, stale refusal).
- Memory queue: its ops carry `matched_entry`, so a changed entry is refused (verified). Memory edits/deletes: exact
  text match, core edits re-checked under the store's lock (`edit_entry`); the duplicate check outside the lock is a
  harmless race (worst case two equal entries). Atomic writes and the lock are the stores' own (unchanged).
- New real test (`the_approval_queues_...`): a queued memory patch, a queued `write_file` and a queued skill patch,
  then the user rewrites the entry and both files: all three applies are refused and the newer text stays.
- Confirmations: delete entry, archive skill, discard staged write all ask and name the item. Restore does not ask:
  it is not destructive (refused when the name exists again). "Open thread" in Review results now refuses while the
  editor holds unsaved text (it closed the screen and dropped it).
- Path traversal: new-skill names go through `skill_manage`'s `validate_name`; skill files are read only when listed,
  regular, canonically inside the folder, <= 1 MB (core test with `..`); restore/archive find by name, never join a
  path; staged ids are looked up from the listing, discard validates the id shape. No issue found.
- Scan strictness: the user's edit uses `Scope::Strict`, the same scope prompts use to `[BLOCKED]` an entry, so
  anything refused would be invisible to the agent anyway; the refusal is shown under the editor. Not a regression.
- Shown = applied: staged diffs pass `display_text` (controls, RTL/hiding characters escaped) and `diff::parse` keeps
  every line; apply sends exactly the shown diff and the core compares it.
- `archive_by_user` now finds a switched-off skill: on the Tauri page's Star map delete this turns a wrong "not found"
  into the archive the user asked for; same response shape. A correct fix; `cargo test -p hermes-desktop` passes.

**UI and tests**
- Per-redraw cost: pages are rebuilt on every redraw (scroll, caret blink), not every frame while idle. Memory rows
  are paged (50); fingerprinting them is cheap. Two real costs fixed: an open staged diff was parsed on every redraw
  (now cached per row and text in `Hermes::diff_of`, pruned when the list is read), and an open skill file (up to
  1 MB) / note was escaped on every redraw (now once, when read). Markdown states were already cached.
- Real input: new `the_editor_takes_real_typing_enter_tab_undo_and_escape_asks` types through the window's input
  handler: Enter inserts a newline (no save), `ctrl-z` / `ctrl-y` undo and redo, Escape with unsaved text asks
  "Discard what you wrote?" and Cancel keeps the text. **Tab does nothing** in the editors (Kit's textarea has no indent
  and keeps the focus): recorded, not changed. A click on the editor did not focus it headlessly; the test focuses it.
- **The flaky CP6.1 test: cause found and fixed.** `ThreadModel::refine_footer` returned early when the turn's base
  commit (read in the background as the turn starts) was not known yet; a short mock turn under load ended first and
  the footer kept the cards' list forever, so the test waited 90 s for "git's account". Reproduced deterministically by
  delaying the base read 4 s (same failure message); now the footer waits for the base (`refine_waiting`) and is
  refined when it arrives. This was a real app bug (slow git, quick turn), not only a test race. Ran the test 10 times
  alongside the full suite: all passed.
- The snapshot harness closing windows reads the image first and still `expect`s it: failures are not masked.
- Ground rules: views reach the core only through `SettingsApi` (pages use pure helpers: a fingerprint, constants);
  tokens only; `hermes_testdir` with `TestDir` last; reads on the background executor; no schema change.

**Left**: Tab in the editors; the section list not following arrow keys at small heights; no bulk apply; a staged diff
is drawn unvirtualised; Apply stays enabled on a stale item (core refuses). Phase 7 is not done (CP7.3 next).

**Checks after the fixes** (`CARGO_TARGET_DIR=target/claude`): `cargo test -p hermes-native` passed (700 + 1 new
editor test); `--features snapshots` **703 passed, 2 ignored**, no baseline changed by the review;
`scripts/native/check.ps1` (no `-Update`) **"native check: all ok"**; `cargo test -p hermes_core` 157 (+1),
`-p hermes_memory` 101, `-p hermes_tools` 373; `cargo test -p hermes-desktop` 130 + 68 (`dist-webapp` copied from the
main checkout and removed after; the RPC-table fixture unchanged); `scripts/perf/native-thread-check.ps1` ok;
`cargo build --workspace --locked` ok. `scripts/clean-test-temp.ps1`: dry run, then `-Delete` (36 folders), last dry
run 0.
