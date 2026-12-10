# Phase 9 progress (Athena)

Worktree: the repository folder's `-n9` sibling   Branch: native/p9-athena   Base: 1e1ba8f (`main`
11925c0 + the Phase 9 plan)

Condensed in CP9.5 (the plan's step 4): the CP9.1 and CP9.2 sections below keep what a later
reader needs and call the project Athena grew out of "the original project" and its name "the old
name" (written `<old>` inside code names, e.g. `<old>_core` for what is now `athena_core`). The
full record, with every review and the visual check's lines, is this file at commit 50bf721
(`git show 50bf721:docs/native-ui/progress/phase-9.md`). CP9.3 and CP9.4 are as their reviews left
them.

## CP9.1 — Retire the Tauri app and the old code
Model: Opus 5.5 (subagent); review Opus 5.5. Verdict: built and reviewed (steps 1, 2, 4; the
installer deferred to CP9.5 by the user's decision of 2026-12-09).

- **The ACP agent moved to `crates/acp`.** It drives the old page's **gateway** in-process
  (`Gateway::call(...)`) and translates its event frames (`acp/translate.rs`), so the gateway and
  its helpers (`gateway/`, `hub.rs`, `transcript.rs`, `commands.rs`, `attachments.rs`) moved with
  it, trimmed to the **13 methods** the ACP server calls (`session.create`, `session.resume`,
  `session.delete`, `session.rewind`, `session.interrupt`, `prompt.submit`, `approval.respond`,
  `clarify.respond`, `config.set`, `model.options`, `commands.catalog`, `slash.exec`,
  `image.attach_bytes`). Gone with the page: the WebSocket, the REST router, file tickets, the
  replay epoch, the app's background jobs, and the page-only handlers. Kept on purpose:
  `Gateway.viewing` (editor thread switches feed the idle review) and `install_review_route`.
  `session/list` calls `Gateway::session_list` on a blocking thread (it was a REST route).
  `tests/acp.rs` (68 black-box tests on the real exe) unchanged but for the exe's arguments.
  Rewriting the ACP agent onto `athena_core` is its own checkpoint after v0.5 (GAPS F1).
- **Deleted** (1,055 files): the rest of `crates/desktop` (Tauri app, page server, REST, patches,
  plugin, NSIS template, icons), `crates/app` (the frozen GPUI-era app), `crates/markdown`,
  `highlight`, `themes`, `vendor/zed` (26 crates), `vendor/async-task` and `[patch.crates-io]`
  (GPUI Kit's scheduler now builds on crates.io's `async-task` 4.7.1, the same version),
  `assets/fonts|icons|themes`, the pinned original commit and its port map, the scripts that built
  from or checked the original project or Zed, the WiX installer of the GPUI-era app, the 43 page
  live checks and `perf.ps1`.
- **`Cargo.lock`:** 1,250 → 959 packages; **no kept package changed version or source** except
  `async-task` (path patch → crates.io), checked by comparing both locks with `tomllib`.
- **The installer:** the only one was Tauri's NSIS bundle; with Tauri gone there was none, so
  `build-installer.ps1` stopped with an explanation until CP9.5, and `app_id.rs`'s test of the old
  template was deleted (CP9.5 brings a new one).
- Checks: `cargo build --workspace --locked`, every test suite, `scripts/native/check.ps1` (no
  snapshot changed), the native live checks and the a11y check, the ACP probe: all ok, apart from
  the known timing race `a_powershell_timeout_kills_the_process_tree_and_removes_the_script`
  (passes alone).

## CP9.2 — Athena: the rename
Model: Sonnet 5.5 (subagent); review Opus 5.5. Verdict: built and reviewed.

- **Crates and binaries:** `<old>_*` became `athena_*` (agent, core, llm, memory, prompts,
  runtime, store, testdir, tools); the native app's package became `athena` (lib `athena_native`,
  `athena.exe`), the gallery `athena-gallery`, the ACP agent `athena-acp`. `Cargo.lock`: only our
  11 package names changed (948 third-party packages identical).
- **Data and config (clean break, no migration):** `%APPDATA%\athena`; `ATHENA_HOME` and every
  `ATHENA_*` variable; `.athena` folders and `ATHENA.md` / `.athena.md` in projects; Credential
  Manager service `athena`; app id `com.athena.app` (changed in CP9.5); git branch prefix
  `athena/`; export prefix `athena-`. The OpenRouter key variable for real-model tests is
  `athena_or_api_key`.
- **Deleted:** the importer of the original project's data (core, the `/` command, the settings
  row), the original project's prompt folder (the 13 texts in use moved to `prompts/text/`), the
  duplicate root `skills/`, three skills about operating the original project, two tests that
  needed its clone, and all 59 source-citation headers that named its files.
- **Model-visible text** re-read: the identity prompt, steer note, review and curator prompts, plan
  rules, the Windows shell hint, the tools guide skill (`athena-tools-guide`), skill metadata key
  `metadata.athena`, `_athena_home.py`, the setup text of the pdf/office/youtube/google-workspace
  skills; 17 skills' paths rewritten to the real data folder.
- **Icons:** `assets/athena/` (the pack) → `scripts/make-app-icon.py` →
  `crates/native/assets/athena/athena.ico` (16 to 256 px) and `mark.svg`; the icon is resource 1 of
  both exes (`embed-resource`); the in-app mark beside "Athena" in the title bar and sidebar and
  above the welcome title (`BRAND_BLOCK` measured, 114 px).
- **The names check:** `scripts/check-names.ps1` with `scripts/check-names.allow` (path, pattern,
  reason per entry; an entry that allows nothing is an error), run by `scripts/native/check.ps1`.
  `TEMPORARY:` entries must name the checkpoint that removes them; `-Strict` ignores them.
- **Review fixes:** a real bug from the blind rename (`path_policy.rs` expanded the wrong variable
  for the data folder; fixed, its test passes); wrong claims left in skills (a fabricated quote, a
  gateway the app does not have) removed; about 45 headers that cited the original's files reworded
  to say what the module does.
- **Snapshots:** 48 accepted after the reviewer looked at each diff (the name, the mark, the
  deleted importer's toast, and fixture project and crate names).
- Checks: build without warnings, every test suite (apart from the machine's known
  `msys_programs_do_not_start_at_low` and the timing race), `scripts/native/check.ps1`, the live
  checks, the a11y check and the ACP probe: ok.
- Left: inherited skills that still mention features Athena lacks (`cronjob` in the price and competitor monitors, Telegram in maps and google-workspace; no scheduled jobs, GAPS 3.6). The application id and a VERSIONINFO resource were left to CP9.5 (done there).


## CP9.3 — Docs of the repository

Model: Sonnet 5.5 (subagent)

Docs and scripts only; no product code changed.

What changed:
- `README.md`: a human front page (what Athena is, what it can do, install and build today, where the data lives, a
  tour, status, link to `docs/user/`, one acknowledgement paragraph). The paragraph is the only place it names the
  project Athena grew out of; the permanent allow entry in `scripts/check-names.allow` matches that paragraph's
  wording only.
- `AGENTS.md`: rewritten for one app (nine ground rules; `CLAUDE.md` unchanged and still points at it).
- `scripts/check-docs.ps1` (new): every relative markdown link and every backticked repository path in the root `*.md`
  files, `scripts/perf/README.md` and `docs/**/*.md` must exist (progress notes are exempt: they are a dated record).
  Run at the end of `scripts/native/check.ps1`.
- `scripts/check-names.allow`: temporary entries for README, AGENTS, GAPS, PLAN, FEATURES and `docs/` removed; the
  README entry is permanent and narrow; two temporary entries remain, both for CP9.5 (`CHANGELOG.md`, this note).

Inventory:
| Document | Action | Reason |
|---|---|---|
| `README.md`, `AGENTS.md`, `GAPS.md`, `FEATURES.md` | rewritten | one app; GAPS keeps the seven open decisions of the Phase 8 trial and the follow-up "rewrite the ACP gateway onto `athena_core`" |
| `docs/ARCHITECTURE.md` | rewritten (head) and pruned | no page, gateway, REST or patches; the runtime sections kept |
| `docs/PITFALLS.md` | pruned and reworded | 4 sections about the Tauri page, protocol and live checks removed (2,242 to 2,075 lines) |
| `docs/TESTING.md`, `CONVENTIONS.md`, `WORKFLOW.md`, `RELEASING.md`, `INSTALLER-TUTORIAL.md` | rewritten | the page checks, protocol rules and the Tauri bundle are gone; the installer is marked "arrives with CP9.5" |
| `docs/acp/README.md`, `PROTOCOL.md`, `ZED.md`, `T3CODE.md`, `TESTING.md` | rewritten or edited | `athena-acp.exe`, no citations of the other agent |
| `docs/native-ui/README.md`, `PHASES.md`, `reference/t3code/README.md` | rewritten compactly | 1,088-line plan became a phase map; paths verified |
| `scripts/perf/README.md` | edited | the diff-open numbers now live in it |
| `docs/user/README.md` | new stub | the user guide is CP9.4 |
| `PLAN.md`, `docs/backend/` (18 files), `docs/opencode/`, `docs/GAPS-PLAYBOOK.md`, `docs/acp/PHASES.md`, `docs/native-ui/progress/phase-0..8.md` | removed | history of finished or abandoned work; git keeps it; keeping it would need allow-list entries |
| `docs/native-ui/progress/phase-9.md`, `CHANGELOG.md` | kept | CP9.5 |

Tests: `cargo build --workspace --locked`, `scripts/check-names.ps1` (clean), `-Strict` (hits only in `CHANGELOG.md`
and this note), `scripts/check-docs.ps1` (clean), `scripts/native/check.ps1` without `-Update`, and
`scripts/clean-test-temp.ps1`: see the final report of the checkpoint for the results.

Deviations: PORTING.md was already gone (CP9.1). The progress notes are exempt from the link check. Phase 8 is
written as done (the user's trial ended); `docs/native-ui/PHASES.md` says so.

For the reviewer:
1. About 50 comments in `crates/` still cite deleted docs (`docs/backend/PHASES.md`, `progress/phase-N.md`,
   `PORTING.md`), and `.claude/skills/checkpoint/SKILL.md` still points at `docs/backend/PHASES.md`. Product code
   and the skill were out of scope; they need a sweep.
2. `crates/core/src/lib.rs` still describes the Tauri gateway in its header; `crates/native/src/thread/composer/data.rs`
   cites a deleted `crates/desktop` path.
3. `docs/acp/*`: the installed exe folder `%LOCALAPPDATA%\Athena\` is an assumption until CP9.5.
4. `RELEASING.md`: `release.ps1` still looks for the installer under the old bundle path; CP9.5 settles it.
5. README claims were checked against code (modes, settings sections, themes, keys, scratch folders, project skills
   in `.agents/skills`, keyless web tools, MCP not configurable). Skim them for tone.
6. The names allow entry for README matches one line; check it is narrow enough.

### Review (Opus 5.5)

Verdict: **CP9.3 built and reviewed.**

1. **The "stalled" snapshot step is slow, not hung, and not caused by CP9.3.** A full
   `scripts/native/check.ps1` (no `-Update`) on this tree renders 138 images in 320 s; the log
   grows one `snapshot:` line every few seconds, with long gaps on the big stories and the
   harness's "has been running for over 60 seconds" line, which read as a hang. The implementer's
   runs were stopped mid-way (one at about image 66, one at image 4). The first full run of this
   review (2026-12-09, 22:34 to 22:42) and the final one after the fixes both ended "native check:
   all ok" (no snapshot changed, names and docs checks ok). The step's message now says "about six
   minutes, do not stop it", and TESTING.md gives the times.
2. **Docs checked against the code** (over 30 claims): keys (`Ctrl+K`, `Ctrl+N`, `Ctrl+Alt+B`,
   `Ctrl+,`, `Ctrl+P`, JetBrains defaults), the five modes, settings sections, themes (t3code, One,
   Ayu, `<data>\themes`), keyless web tools, `run_script` languages, memory tiers and threat scan,
   `.agents\skills`, `scratch\`, keyring service `athena`, first-run page, daily limits per
   endpoint, fallbacks, text size and density, steer, retry, branch, pin, diff scopes and revert,
   toolchain 1.98.1, GPL-3.0-or-later, GPUI Kit link, every data-folder file name in ARCHITECTURE,
   the runtime's 4 workers, every `cargo -p` name and script path in the docs. Fixed: README's diff
   scopes (the Branch scope was missing) and `memory.db` in the data table; native-ui README's
   "tree-sitter code view" (the app uses syntect); FEATURES' "terminal in a sandbox" (the sandbox is
   optional); `acp/PROTOCOL.md`'s "the page's `@` mentions".
3. **Removed material.** Nothing of lasting value was lost except two things, now kept: Phase 8's
   accessibility gaps (GAPS.md 3.12; the a11y tests and two comments point at it) and the
   pointer to the Backend v2 plan and the old phase notes, which ~30 module headers cite for their
   reasons and measurements (ARCHITECTURE.md, top: `git show 35f1ca2:...`). The seven open user
   decisions of Phase 8 are GAPS.md D1 to D7, matching the old list. The Phase 8 user checklists
   and the Backend v2 try-out checklist were for the trial and the Tauri page: history.
4. **Comments (comment-only, `crates/`).** Every reference to a deleted doc or crate path fixed:
   `crates/core` headers that named `crates/desktop` files (the page's JSON) trimmed, and
   `crates/core/src/lib.rs` now describes the app and the editor agent; "`docs/backend/PHASES.md`"
   became "the Backend v2 plan", "`progress/phase-N.md`" "the native Phase N note" (or GAPS.md 3.12),
   the "PORTING.md row `diverged`" clauses dropped; the `ground rule N` numbers in ~25 comments
   renumbered to the new AGENTS.md (blocking 7→5, schema 6→4, caching 8→6, copy 3→1, backend
   1→2); a few sentences broken by CP9.2's citation removal repaired (`script.rs`,
   `script_guard.rs`, `provenance.rs`, `taint.rs`, `runtime/deferred.rs`, `review_once.rs`).
   `crates/native/Cargo.toml`: the toast crate's comment. Left: about 20 historical mentions of
   the Tauri page in `crates/core` and `crates/native` comments, and the page's vocabulary in
   `crates/acp` (it still speaks those shapes; GAPS F1), and `.claude/skills/checkpoint/SKILL.md`,
   which still names the backend plan (the orchestrator's own skill: for the user or CP9.5).
5. **check-docs** does what its header says; on a scratch repository it failed (exit 1) on a
   broken link, a missing top-level path and an unknown `thread/gone.rs`, ignored a fenced one, and
   passed once fixed. The progress-note exemption is sensible (a dated record). Wired after the
   names check in `check.ps1`.
6. **PHASES.md** coherent: Phases 0 to 8 done, CP9.1 to CP9.3 built and reviewed.

Checks (CARGO_TARGET_DIR=target/claude): `cargo build --workspace --locked` ok;
`scripts/check-docs.ps1` ok (24 documents, 547 links and paths); `scripts/check-names.ps1` ok;
`-Strict`: 72 hits, only in `CHANGELOG.md` and this note (CP9.5); `scripts/native/check.ps1`
without `-Update`: all ok (909 tests in 159 s, 138 snapshots unchanged in 320 s, about ten
minutes in all); `scripts/clean-test-temp.ps1`: 14 folders, 12 MB, removed. No process of ours left.

## CP9.4 — User docs and the Athena skill

Model: Sonnet 5.5 (subagent)

Docs, the skill, and tests that keep both true; no product code changed.

What changed:
- `docs/user/`: the stub README became the index of eleven pages, each written for a person using
  the app, task by task, quoting the labels the code shows (verified in `crates/native/src` and
  `crates/core/src`, see "For the reviewer"):
  `getting-started.md` (install, the welcome page, a first thread, the layout),
  `providers-and-models.md` (adding and changing an endpoint, base URLs of Ollama, LM Studio,
  llama.cpp and OpenRouter, keys in Credential Manager, the model picker and the cached model list
  with its refresh, image input per model, side jobs, fallbacks),
  `modes-and-approvals.md` (the five modes, approvals and their keys, questions, revoking
  "Always allow", the sandbox, toolsets), `projects-and-threads.md` (projects with and without
  folders and the scratch folder, the sidebar's and the header's menus, archive, retry, branch, the
  navigator, thread details, project instruction files), `skills.md`, `memory.md`, `panes.md`
  (diff scopes and revert, files and the finder, terminal and drawer, the editor setting),
  `settings.md` (appearance in detail, a map of every page), `shortcuts.md` (from
  `keymap.rs` `COMMANDS` and the context bindings of the palette, finder, files tree, sidebar,
  settings, header, composer, approval panel and terminal), `editors.md` (Zed and t3code over
  ACP, from `docs/acp/`), `data-and-troubleshooting.md` (the data folder's files, backup, starting
  over, common errors with their real messages, logs). No pictures: every step names a label.
- The skill `athena`, `assets/skills/autonomous-ai-agents/athena/SKILL.md`: bundled by
  `crates/tools/src/skills.rs`'s `RustEmbed` folder like the others and copied into
  `<data>\skills\autonomous-ai-agents\athena\` by the seeding every start runs (`Runtime::new` →
  `seed_bundled_in_background`), so existing installs get it on their next start. Name: `athena`,
  because the sibling agent skills are named after their product (`claude-code`, `codex`) and the
  `athena-` prefix is already the narrower tools reference (`athena-tools-guide`). Written from
  the code after reading the original project's equivalent once for its shape (a hub: key paths, a
  routing table, hard rules): which case the agent is in (using the app, or a source checkout), the
  data folder and every file in it, how to add an endpoint, change a model, write a skill, a memory
  entry, a theme (the file tools refuse the data folder, so settings go through the Settings
  screen and themes through the user), how the crates fit and where a tool, a setting, a bundled
  skill, a theme or a shortcut goes, the build/test/check commands, and the AGENTS.md rules an
  agent changing Athena follows. It points at `docs/user/` and `docs/ARCHITECTURE.md` and says an
  installed app ships no docs. No relative links (it is installed far from the repository).
- `scripts/check-docs.ps1` now also checks the `athena` skill (its backticked repository paths, and
  any relative link that leaves the skill's folder is a miss); the other bundled skills stay
  unchecked on purpose (text from elsewhere, paths relative to the skill or the data folder). The
  header says so. Tried: a made-up path and a `../../../../README.md` link in the skill both fail it.
- `README.md` links every page of the guide; `AGENTS.md`'s task table points at the guide and the
  skill (keep both true), its "Where things are" names the skill.

Tests:
- `athena_tools` `skills::tests::the_athena_skill_is_bundled_and_installed`: in the bundle, name
  `athena`, a "Use when" description, runs on Windows, points at `docs/user/` and
  `docs/ARCHITECTURE.md`, none of the old words, a clean `Scope::Strict` threat scan, no link out
  of its folder; seeded into a temp skills folder, found under its category, the same bytes,
  `skill_view` works.
- `athena_tools` `index::tests::the_athena_skill_comes_for_athena_and_not_for_ordinary_work`: four
  messages about Athena rank it first; seven ordinary ones ("fix the failing cargo test...", "add a
  settings page to my web app", "change the theme of my website"...) score it under the 5.0
  pre-injection threshold. The description was tuned for this: the first wording (settings,
  models, themes, tools) scored 5.4 to 6.7 on ordinary messages.
- `athena` `keymap::tests::the_user_guide_lists_every_shortcut`: the guide's "Everywhere" table
  has one row per command with its title, the shown key and its other keys (`include_str!` of the
  page).
- `athena_runtime` `curator/tests.rs`: the stale "40 skills" comment of
  `bundled_skills_do_not_cluster` now says 38 (the test passes with the new skill: no cluster).

Checks (CARGO_TARGET_DIR=target/claude): `cargo build --workspace --locked` ok;
`cargo test -p athena_tools -p athena_prompts -p athena_core -p athena_runtime --locked
--no-fail-fast`: all pass (`athena_tools` 378, `athena_core` 198, `athena_prompts` 37,
`athena_runtime` 264 + `turns` 259; the machine's known `msys_programs_do_not_start_at_low` failed
in one earlier run and passed in this one); `scripts/check-names.ps1` ok; `-Strict`: 72 hits, only
in `CHANGELOG.md` and this note; `scripts/check-docs.ps1` ok (36 documents);
`scripts/native/check.ps1` without `-Update`: "native check: all ok", no snapshot changed;
`scripts/clean-test-temp.ps1`: 2 folders, 1.3 MB, removed. No process of ours left.

Deviations:
- Tests were added beside the docs (the skill's bundling, its retrieval, the shortcuts table);
  they are the guard that keeps the docs and the skill true, not product code.
- The skill's description is narrower than first planned (it names endpoints, skills and memory,
  not settings, models, themes or tools) because of pre-injection (above); the agent still sees the
  skill in its skills list and loads it for any Athena task.
- No pictures.

For the reviewer:
1. Labels to spot-check against the code (all were looked up, some are easy to get wrong): the
   welcome page ("Welcome to Athena", **Add endpoint**, **Add folder**, **Start**, **Start without a
   model**); the endpoint form (**Name**, **Base URL**, **Default model**, **API key**, **Context
   window**, **Daily request limit**, **Ask the server for its models**, **Test connection**, **Save
   changes**, **Make default**, **Remove**); the approval choices; the sidebar menus (**Rename**,
   **Pin**, **Archive**, **Move to project**, **Copy thread ID**, **Delete…**; the project's **Edit
   project…**, **Rename project**, **Color**, **Remove project…**); the header menu (**Branch from
   latest reply**, **Export as Markdown…**); the diff scopes; the settings sections and rows in
   `settings.md`.
2. **The starting mode is Accept edits, not Manual** (`model/backend.rs` `mode_of`: the default
   `approvals.mode` "manual" maps to Accept edits; a pick is forgotten when the thread is unloaded,
   e.g. after a restart). `modes-and-approvals.md` says so. Worth a look whether that is intended.
3. **`/rollback` is named by the UI but nothing reaches it**: Settings ▸ General ▸ File checkpoints
   ("so /rollback can put it back") and the diff's revert note ("so /rollback can undo it"), but
   `Runtime::rollback` has no caller outside its tests and `/rollback` is not in the `/` menu. The
   user guide does not mention `/rollback`. A product fix or a GAPS entry is for the orchestrator.
4. `docs/ARCHITECTURE.md` "Startup" says the app's stderr log is filtered by `RUST_LOG`; the app's
   subscriber (`crates/native/src/lib.rs` `log_to_stderr`) is fixed at WARN. The user guide says
   "warnings and errors". Not changed here.
5. A remote endpoint with no key: `ProviderSettings::ready` treats any host other than localhost /
   127.0.0.1 as needing a key; the guide says to type any text as the key. Plausible from the
   code, not tried against a real LAN server.
6. Not verifiable here: the llama.cpp and OpenRouter base URLs (external defaults), the t3code and
   Zed steps (copied from `docs/acp/`, not re-run), Windows Credential Manager's menu path.
7. The skill's paths are repository paths and only make sense in a source checkout; it says so and
   tells the agent an installed app has no docs. Read it once for tone and for anything a model
   could misuse (it tells the agent never to ask for a key in chat, and that settings go through
   the Settings screen because the file tools refuse the data folder).

### Review (Opus 5.5)

Verdict: **CP9.4 built and reviewed.**

1. **The guide checked against the code** (over 60 claims, every page; all of the providers
   page): the welcome page, the endpoint form and its buttons (`settings/pages.rs` `providers`,
   `endpoint_form`), the key mask and Credential Manager service `athena` (`core/src/endpoints.rs`,
   `providers.rs`), the ten-minute model list (`model/models.rs` `REFRESH`), the image settings,
   side jobs, fallbacks, the five modes and their descriptions, the approval choices, keys and the
   Manual/Plan pair, the sandbox rows, the ten toolsets, the sidebar, project and header menus,
   retry's warnings, the diff scopes and revert, the Files toolbar, the editor setting, every
   settings section and the Appearance rows (90 to 140 %, Ayu Mirage, Inter/Consolas), the memory
   page and the `§` file format, project instruction files (`prompts/src/system.rs`), the data
   folder's files, the "already open" lock, the ACP refusal text and Zed/t3code steps against
   `docs/acp/` and `crates/acp` (`default_mode` ids, `logs\acp.log`). The base URLs match the
   form's placeholder (`http://localhost:11434/v1`) and the servers' defaults (LM Studio 1234,
   `llama-server` 8080, OpenRouter `https://openrouter.ai/api/v1`); a URL without `/v1` is retried
   with it (`endpoints::validate`). Fixed:
   - **A remote server without a key**: the advice was right but its reason wrong. A turn runs
     without a key (`NoAuth`); what a non-`localhost` endpoint without a key loses is the model
     listing (`picker_ids`: only the default model) and its place as a fallback. Both pages say so.
   - Troubleshooting quoted a message that does not exist ("Could not send: no provider"): now the
     real toast, "Could not send the message" / "No provider is configured".
   - `panes.md`: revert in **This thread** is not "cannot be undone" (a checkpoint is taken).
   - `modes-and-approvals.md`: moving a thread to another project also forgets its mode (the
     session is evicted, `sessions.rs` `move_session`).
2. **The skill**: a good map (cases, data folder, how each change is made, crate map, commands
   with real package names, the AGENTS.md rules). Paths and commands checked (`athena-gallery`,
   `prompts/tools/`, `toolsets.rs`, `model-overrides.json`, `SOUL.md`, `api_key_env`, the path
   policy's refusal and the terminal flag); no 8-word run in common with the other project's skill;
   seeding is the generic manifest rule (an edited copy is never overwritten). Fixed: a thread's
   scratch folder is the one writable place in the data folder.
3. **The implementer's findings.** (a) Confirmed (`model/backend.rs` `mode_of`); product unchanged;
   GAPS D6 now states it, and its "`config.json`" was wrong (`approvals.mode` is in
   `desktop-config.json`). (b) Fixed as text: Settings ▸ General ▸ File checkpoints now says "so
   Revert file can put it back" (true: `changes::revert_file` needs the thread's checkpoint) and the
   diff's revert question "Its current version is kept as a checkpoint first."; two comments
   likewise; GAPS 3.2 records that `Runtime::rollback` has no caller. Snapshots
   `settings-t3-light/dark` accepted after looking at them (only that line differs; a first,
   longer wording wrapped and was cut off at the story's edge, so it was shortened). (c)
   ARCHITECTURE.md: the app is fixed at WARN; `RUST_LOG` filters the editor agent's log only.
4. **check-docs** covers `docs/user/` (under `docs/`) and the skill (tracked or not: `ls-files
   --others`); skipping the other bundled skills is right (their paths are relative to the skill
   or the data folder).

Checks (CARGO_TARGET_DIR=target/claude): `cargo build --workspace --locked` ok; `cargo test -p
athena_tools -p athena_core -p athena_prompts -p athena_runtime --locked`: all pass (378, 198, 37,
264 + `turns` 259; the two known flaky tools tests passed this time); `check-docs.ps1` ok (36
documents, 641 links and paths); `check-names.ps1` ok; `-Strict`: hits only in `CHANGELOG.md` and
this note; `scripts/native/check.ps1` without `-Update`: "native check: all ok" after the two
accepted snapshots (a first run failed only on them, before acceptance); `clean-test-temp.ps1`: 4
folders, 2.6 MB, removed. No process of ours left.

## CP9.5 — Release readiness and the repo rename

Model: Sonnet 5.5 (subagent)

Uncommitted in the phase worktree. Nothing tagged, pushed or published; no version changed (0.4.6
stays; 0.5.0 is proposed).

### What changed

1. **The installer** (the user's decision: standalone NSIS, per-user).
   - `installer/athena.nsi` (new, written fresh; adapted from the old Tauri template's registry
     entries, shortcut-id macro and uninstall order; only NSIS's own includes and System plugin):
     installs `athena.exe`, `athena-acp.exe`, `athena.ico`, `LICENSE.txt`,
     `notices\THIRD_PARTY_NOTICES.md`, `notices\licenses\*.txt` and `uninstall.exe` into
     `%LOCALAPPDATA%\Programs\Athena` (no admin; `RequestExecutionLevel user`). Pages: welcome (says
     the data folder is never touched), components (app required; Start menu shortcut on; desktop
     shortcut off, or `/DESKTOP`, kept on update when one exists), directory, progress, finish
     ("Start Athena"). Both shortcuts carry the AppUserModelID; `HKCU\Software\Classes\AppUserModelId\<id>`
     gets DisplayName "Athena" and IconUri; `HKCU\...\Uninstall\Athena` gets DisplayName, DisplayIcon,
     DisplayVersion, Publisher "Athena", InstallLocation, UninstallString, QuietUninstallString,
     EstimatedSize, NoModify, NoRepair. Updates go to the last install's folder (`InstallDirRegKey`);
     a different folder uninstalls the old one first (its uninstaller, silently, in place). A
     running `athena.exe`/`athena-acp.exe` (open for write fails) stops install and uninstall with
     Retry/Cancel; silent runs exit 2 and change nothing. The uninstaller deletes only its own files
     (never `RMDir /r $INSTDIR`), both shortcuts and both registry keys; never the data folder. The
     installer carries its own version resource ("Athena installer", the version).
   - **Install folder:** `%LOCALAPPDATA%\Programs\Athena` (the per-user convention Zed and Ollama use
     on this machine), not the `%LOCALAPPDATA%\Athena` the ACP docs had assumed; `docs/acp/T3CODE.md`,
     `ZED.md` and `docs/user/editors.md` now name it.
   - **Application id: `Athena.LocalAgent`** (was `com.athena.app`, never registered). Reasons
     (also in `app_id.rs`'s header): Microsoft's `Company.Product` form; reverse-DNS would claim a
     domain we do not own; a short generic id could be shared by another "Athena" app on the same
     machine, merging taskbar buttons and notifications; it is fixed from v0.5 on (a change orphans
     the registered name).
   - **Test restored:** `app_id::tests::the_installer_registers_this_id_and_installs_what_exists`
     reads the script (`include_str!`): `APPID` equals `APP_USER_MODEL_ID`, the AppUserModelId key
     and `WriteUninstaller "$INSTDIR\uninstall.exe"` are there (what `is_installed` relies on),
     `PRODUCTNAME` is "Athena", `MAINEXE`/`ACPEXE` are the `[[bin]]` names of `crates/native` and
     `crates/acp`, and every `"${ROOT}\..."` file or folder the script takes exists.
   - `scripts/build-installer.ps1` rewritten: finds `makensis` (PATH, `%ProgramFiles(x86)%\NSIS`,
     `%ProgramFiles%\NSIS`, `%LOCALAPPDATA%\tauri\NSIS`; else exit 1 with
     "winget install NSIS.NSIS"), reads and cross-checks the version, `cargo build --release
     --locked` of the two bins into `-TargetDir` (default `target\release-build`; `-SkipCargo`
     reuses, still checking the exes' version), then `makensis` →
     `<TargetDir>\installer\Athena_<version>_x64-setup.exe` (path printed last).
   - **VERSIONINFO** on both exes: `crates/native/build_resource.rs` (new) writes the `.rc` into
     `OUT_DIR` with the icon and a VERSIONINFO block from `CARGO_PKG_VERSION` (ProductName
     "Athena", CompanyName "Athena", FileDescription "Athena" / "Athena editor agent",
     OriginalFilename, LegalCopyright "GPL-3.0-or-later"); `crates/native/build.rs` and the new
     `crates/acp/build.rs` `include!` it. `crates/native/assets/athena/athena.rc` deleted (generated
     now). `crates/acp` gains the build-dependency `embed-resource = "3"` (already in the lock; the
     lock gains that one edge). `athena-acp.exe` now also has the app icon.
   - `scripts/release.ps1`: installer path `<TargetDir>\installer\...` (the old Tauri bundle path is
     gone); checks the built installer's version equals the release's; new check that
     `CHANGELOG.md` has a `## <version>` section; `-DryRun` now reports every failed check without
     stopping, asks nothing of the network (no fetch, no `ls-remote`, no `gh`) and exits 1 when a
     check failed. `scripts/bump-version.ps1`: header says nothing else holds the number.
2. **Whole-phase pass.** `scripts/check-names.allow`: both `TEMPORARY:` entries gone.
   - `CHANGELOG.md` rewritten: the 0.5.0 entry, and the old entries collapsed into one "Before
     Athena (0.1 to 0.4.x)" paragraph that does not use the old name (no allow entry).
   - This note **condensed** (the plan's step 4) instead of allow-listed: CP9.1 and CP9.2 rewritten
     short with "the original project" / "the old name" / `<old>_*`; the full text stays in git
     (50bf721). Cleaner than an allow entry: a whole-file allowance would let any later slip in this
     file pass, and the plan asked for the condensed record anyway.
   - One new, **non-temporary** entry: `docs/RENAMING.md` (it must name the old folder, repository,
     worktrees and variable; the user deletes the file and the entry together after the rename;
     the check fails if the file goes and the line stays, so it cannot be forgotten).
3. **Version:** 0.5.0 proposed, not set. `CHANGELOG.md` `## 0.5.0 (not released yet): Athena`:
   what users must do (set up again, rename `.athena`/instruction files, uninstall the old app,
   delete old data and keys), one app, the editor agent, the installer, the user guide, the
   `athena` skill, the trial's fixes, known limits.
4. **`docs/RENAMING.md`** (new, for the user, to delete after): merge first; close the app,
   editors, terminals; `git worktree remove` the n8 and n9 worktrees and `prune`; `gh repo rename
   athena` or the web page; `git remote set-url origin .../athena`; `Rename-Item` the folder; then
   the coding assistant's per-project memory folder (rename before the first session in the new
   folder), the `target` folders, shortcuts and terminal profiles, the env var
   `athena_or_api_key`, and the old app, data folder and Credential Manager entries; last, delete
   the file with its allow line and AGENTS.md mention.
   `.claude/skills/checkpoint/SKILL.md`: names and paths only: the native plan only (one table),
   worktrees `athena-n<N>`, a sentence that the Backend v2 plan is in git
   (`git show 35f1ca2:docs/backend/PHASES.md`), the `<backend: ...>` placeholders removed, "the
   Tauri app's tests" → "the ACP tests", "*Roles and models* table" → the plan's "How the work is
   run" (Models), "ground rule 10 (... PORTING.md ...)" → "ground rule 9 (FEATURES.md, GAPS.md,
   ...)". The process is unchanged.
5. **Docs:** `docs/RELEASING.md` (the installer, what it installs and registers, updates, silent
   use, the smoke test as done here, the release flow and `-DryRun`) and
   `docs/INSTALLER-TUTORIAL.md` (NSIS setup, no "arrives with CP9.5", install folder, uninstall,
   building without publishing, new troubleshooting rows) rewritten; `README.md` Install section and
   status line, `docs/user/getting-started.md` Install, `docs/user/editors.md` and the ACP docs'
   install path; `AGENTS.md` (`installer/` row, `RENAMING.md`, names check comment); `GAPS.md` F2
   removed (done); `PHASES.md` CP9.5 "built; under review" (the phase is **not** marked done).

### The installer test (this machine, 2026-12-10)

Built: `scripts/build-installer.ps1 -TargetDir target\claude` →
`target\claude\installer\Athena_0.4.6_x64-setup.exe` (23.4 MB; NSIS 3 from
`%LOCALAPPDATA%\tauri\NSIS`). For the upgrade path a second installer of the same exes labelled
0.4.5 (`makensis /DVERSION=0.4.5`, `target\claude\installer-old\`). The script (scratch, not in
the repository) first stopped if any `Athena` uninstall key, `Athena.LocalAgent` key, Start menu
or desktop `Athena.lnk`, or `%LOCALAPPDATA%\Programs\Athena` existed (none did), and recorded that
`%APPDATA%\athena` did not exist. Everything installed under `target\claude\install-test`. Results,
all ok (0 failures):
1. "0.4.5" `/S /DESKTOP /D=...\A\Athena`: exit 0, uninstall entry 0.4.5.
2. 0.4.6 `/S /D=...\B\Athena`: exit 0; A's install was uninstalled and folder A removed; B holds
   the 6 files and 5 of 5 licence texts; `athena.exe` VERSIONINFO "Athena"/"Athena"/0.4.6,
   `athena-acp.exe` "Athena"/"Athena editor agent"/0.4.6; uninstall entry: DisplayName Athena,
   DisplayVersion 0.4.6, Publisher Athena, DisplayIcon `B\athena.exe,0`, InstallLocation B,
   UninstallString and QuietUninstallString, EstimatedSize 89,647 KB, NoModify/NoRepair 1; exactly
   one "Athena" entry; AppUserModelId key DisplayName Athena, IconUri `B\athena.ico`; Start menu and
   desktop `Athena.lnk` → `B\athena.exe`, each with `System.AppUserModel.ID` = `Athena.LocalAgent`
   (read through Shell.Application).
3. 0.4.6 `/S` again with no `/D=`: went to B (registry), not `%LOCALAPPDATA%\Programs\Athena`; the
   desktop shortcut kept.
4. Started the installed `athena.exe` once with `ATHENA_HOME=target\claude\install-test\home`:
   running, window title "Athena", Product/Description "Athena"; it wrote its data (sessions.db,
   memory.db, index.db, skills, app.lock, native-ui.json, requests.json) into that folder;
   `%APPDATA%\athena` still absent. While it ran: the installer `/S` → exit 2, `athena.exe` not
   replaced; `uninstall.exe /S _?=B` → exit 2, files kept. Then stopped that process by its id.
5. `uninstall.exe /S`: folder B gone, uninstall entry and AppUserModelId key gone, both shortcuts
   gone, `%LOCALAPPDATA%\Programs\Athena` never made, `%APPDATA%\athena` still absent, no
   `athena`/`Au_` process left. `target\claude\install-test` deleted afterwards.
Not tried (needs a person): the GUI pages (components page, directory page, finish page's "Start
Athena", the Retry dialog), the taskbar grouping and a notification headed "Athena" from the
installed app.

### The whole-phase checklist for the user

On this computer, after the merge (or on another one). Close any Athena built from the repository
first: an installed copy and a build share `%APPDATA%\athena`.

1. **Build the installer:** in PowerShell in the repository,
   `powershell -NoProfile -File scripts\build-installer.ps1`. It ends with the path
   `target\release-build\installer\Athena_0.4.6_x64-setup.exe` (0.5.0 once the version is raised).
2. **Install:** double-click it. SmartScreen may say "Windows protected your PC": **More info** >
   **Run anyway**. No administrator prompt appears. The welcome page says your data in
   `%APPDATA%\athena` is never touched. On **Choose Components** tick **Desktop shortcut** if you
   want one; **Install** goes to `C:\Users\alexandros\AppData\Local\Programs\Athena`. Finish with
   **Start Athena** ticked: Athena opens.
3. **Where it went:** Start menu: **Athena** with the alpha icon; desktop shortcut if ticked;
   **Settings > Apps > Installed apps**: "Athena", version 0.4.6, publisher Athena. Task Manager
   shows "Athena" (not "athena.exe") with the icon, and Athena's taskbar button groups with the
   Start menu shortcut when you pin it.
4. **First run:** **Welcome to Athena** (the alpha mark above the title). **Add endpoint**: e.g.
   Ollama, Base URL `http://localhost:11434/v1`, a model; **Test connection**, **Add endpoint**;
   **Add folder** (a scratch repository); **Start**. Top left of the window: the sidebar toggle,
   the alpha and **Athena**, the alpha's foot on the same line as the letters' (CP9.5 review).
5. **A thread:** `Ctrl+N`, ask "list the files here and summarise the README". Tool cards appear,
   an approval panel above the message box when the mode asks; the reply streams. While it runs,
   switch to another window: when it waits for you, the taskbar flashes and a notification headed
   **Athena** (with the icon) appears.
6. **Skills:** **Settings** (`Ctrl+,`) > **Skills**: the built-in list includes **athena** (under
   autonomous-ai-agents). In a thread ask "how do I add an endpoint to Athena?": the answer should
   point at Settings > Providers (the agent may load the athena skill for it; a skill-view card shows
   when it does).
7. **Memory:** ask "remember that I prefer short answers"; **Settings > Memory** shows the entry
   with **Edit** and **Delete**.
8. **The panes:** `Alt+0` opens **Diff** (after the agent edited a file: the file, **Diff scope**
   This turn / This thread / Working tree / Branch); `Alt+1` **Files** (tree, viewer, `Ctrl+P`
   finder); `` Ctrl+` `` the terminal drawer.
9. **Settings:** **Appearance**: theme, **text size** and density change at once; **About**:
   version 0.4.6, **Copy the notices**.
10. **ACP from an editor:** in Zed's settings put
    `"command": "C:\\Users\\alexandros\\AppData\\Local\\Programs\\Athena\\athena-acp.exe"` under
    `agent_servers` ([docs/user/editors.md](../../user/editors.md)); Agent panel > **New Athena
    Thread**; a prompt answers, and the thread shows in Athena's sidebar.
11. **The running guard:** with Athena open, run the installer again: it says "Athena is running
    ... Close it, then click Retry"; close Athena, **Retry**: it updates in place (same folder, your
    desktop shortcut kept).
12. **Uninstall:** close Athena and Zed. **Installed apps > Athena > Uninstall**: the confirm page
    says your data is kept. Afterwards the program folder, the Start menu and desktop shortcuts and
    the Installed apps entry are gone; `%APPDATA%\athena` is still there (delete it yourself if
    you want).
13. **The rename:** follow `docs/RENAMING.md` after the merge.

### Tests

All with `CARGO_TARGET_DIR=target/claude`:
- `cargo build --workspace --locked`: ok. Release build of `athena` + `athena-acp`: 8 min 15 s.
- `cargo test --workspace --locked --no-fail-fast`: every suite passes (`athena` 911 + 3 ignored,
  incl. the two `app_id` tests; `athena-acp` 89 + 68; `athena_agent` 7; `athena_core` 198;
  `athena_llm` 478 + 1 + 4; `athena_memory` 101; `athena_prompts` 37; `athena_runtime` 264 +
  `turns` 259; `athena_store` 35; `athena_testdir` 5; `athena_tools` 378). The two known flaky
  `athena_tools` tests passed this time.
- `scripts/native/check.ps1` (no `-Update`): "native check: all ok" (911 tests; 138 snapshots
  unchanged, 324 s; names and docs ok). A first run failed only on check-docs (a backticked
  `notices\...` install path in RELEASING.md); reworded, rerun clean. **No snapshot baseline
  changed or accepted.**
- `check-names.ps1` and `-Strict`: both ok (984 files, 23 covered hits); no `TEMPORARY:` entry left.
  `check-docs.ps1`: ok (37 documents, 646 links and paths).
- `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1`: ok.
- ACP probe (Node from the main checkout's `tools\node`) against `target/claude/debug/athena-acp.exe`
  on an empty `target/acp-home`: `initialize` answers (`agentInfo` athena / Athena / 0.4.6),
  `session/new` refuses with "Athena has no model set up...", the agent exits 0 when the probe
  closes its input (the probe itself exits 1 on that refusal, as before).
- `build-installer.ps1`: builds (above); with `LOCALAPPDATA`/`ProgramFiles` pointed at a missing
  folder it exits 1 with the "winget install NSIS.NSIS" message. `release.ps1 -DryRun -TargetDir
  target\claude`: reports the 4 expected problems from this branch (no `## 0.4.6` changelog
  section, not on main, uncommitted changes, ahead of origin/main), prints the `gh` command with
  the `installer\` path, exits 1; nothing fetched. `bump-version.ps1 -Version 0.4.6`: no change.
- `clean-test-temp.ps1`: 8 folders, 4.6 MB, removed. No process of ours left; no shortcut or
  registry entry left; `%APPDATA%\athena` never created.

### Deviations

- The application id changed to `Athena.LocalAgent` (the task allowed choosing a better one).
- The install folder is `%LOCALAPPDATA%\Programs\Athena`, not the `%LOCALAPPDATA%\Athena` the ACP
  docs had assumed (docs updated).
- `athena-acp.exe` now carries the app icon too (the shared resource script); the gallery exe gets
  the VERSIONINFO as well (same `compile_for`).
- `release.ps1` gained two checks (CHANGELOG section, installer version) and a network-free
  `-DryRun`; not asked, small.
- One new non-temporary allow entry (`docs/RENAMING.md`), by necessity.
- The PHASES plan's step 6 visual check of every screen with the name or icon is not done by me
  (the orchestrator's visual-check step); no screen changed in this checkpoint.

### For the reviewer

1. `installer/athena.nsi`: the `EnsureNotRunning` approach (a running exe cannot be opened for
   writing) is tested silently only; the Retry dialog in the GUI was not seen. The `SetShortcutAppId`
   macro writes `VT_LPWSTR` with a `SysAllocString` buffer (the old template used `VT_BSTR`);
   verified by reading the id back from both shortcuts.
2. The relocated-update path runs the old uninstaller with `_?=` (in place) and then deletes it;
   an old install whose uninstaller refuses (running app) is checked first, so it should not leave
   two entries. Downgrades are allowed silently (no prompt). Decide whether that is fine.
3. The uninstaller deletes `Athena.lnk` in Start menu and desktop by name without checking its
   target (the old template checked); only one Athena install exists at a time, so I judged it
   enough.
4. `crates/native/build_resource.rs` is `include!`d by `crates/acp/build.rs` across crates; the
   `rerun-if-changed` lines name it. `athena.rc` is deleted; `scripts/make-app-icon.py` never wrote
   it (check).
5. The app-id test parses the script's `File "${ROOT}\..."` lines; a file added with another form
   (e.g. `File /r`) would not be checked.
6. `.claude/skills/checkpoint/SKILL.md`: only names and paths changed; the reviewer brief still
   says "protocol shapes unchanged unless ported" (there is no protocol rule in AGENTS.md now). I
   left it, as process text.
7. `CHANGELOG.md` 0.5.0: the trial items are summarised from PHASES.md's Phase 8 paragraph and the
   commit titles; check the wording against what the user saw. The "Before Athena" paragraph
   avoids the old name entirely.
8. `docs/RENAMING.md`: the steps were written, not run (they touch GitHub and the folder). The
   per-project memory folder name follows the assistant's path rule as seen on this machine.
9. Not tried by me: the installer's GUI pages, taskbar grouping with the pinned shortcut, a
   notification headed "Athena" from the installed app, ACP from Zed with the installed exe.

### Visual check (Sonnet 5.5)

Committed baselines in `crates/native/snapshots/` (no snapshot changed in CP9.5; these are the
CP9.2 brand baselines), the pack in `assets/athena/`, the in-app `crates/native/assets/athena/mark.svg`
(the pack's glyph path without the black square, tinted to the theme's text colour: no black box
on dark), and t3code's `reference/t3code/app-sidebar_closeup-dark.png` (toggle, then the wordmark;
ours: toggle, mark, "Athena", same place). The `.ico` was not previewable and was skipped.

- app-frame (t3-light): ok — title bar left: toggle, α, "Athena" in both panes; mark dark on light, same size as the sidebar's; no old name.
- app-frame (t3-dark): ok — same, mark white on black, no box behind it.
- title-bar (t3-light): ok — thread title bar only ("structure / halo"); no brand expected, none shown.
- title-bar (t3-dark): ok — same.
- sidebar (t3-light): issue (minor) — top left of every pane: the α sits about 2 logical px above the text baseline of "Athena" (centred on the cap height and the toggle icon, so it reads slightly raised next to the lowercase letters); otherwise size, contrast, spelling, weight fine; no clipping.
- sidebar (t3-dark): issue (minor) — same raised α as light; contrast fine.
- welcome (t3-light): ok — α above "Welcome to Athena", left-aligned with the title, larger by design (brand block); all three panes incl. narrow; no overlap.
- welcome (t3-dark): ok — same, white glyph, no box.
- settings (t3-light): ok — nav group heading "Athena" (Memory, Skills, Staging, Review results), muted, spelled right; General page has no brand; no old name in any pane.
- settings (t3-dark): ok — same.
- settings-modal (t3-light): ok — dimmed title bar behind the modal keeps α + "Athena"; nav heading "Athena"; scaled pane (third) not clipped.
- settings-modal (t3-dark): ok — same.
- settings-modal-narrow (t3-light): ok — dimmed α + "Athena" in the title bar, icon rail; nothing overlaps.
- settings-modal-narrow (t3-dark): ok — same.
- empty-states (t3-light): ok — third pane: sidebar brand as in sidebar (same raised α).
- empty-states (t3-dark): ok — same.
- toast (t3-light): ok — no brand in toasts; the deleted importer's toast is gone; no old name.
- toast (t3-dark): ok — same.
- athena-skills (t3-light): ok — nav heading "Athena"; fixture path `...\Roaming\athe…` middle-truncated as intended.
- palette (t3-light): ok — fixture project "athena" in a thread row; no old name.

### Review (Opus 5.5)

Reviewed the whole diff and every new file (`installer/athena.nsi`, `build_resource.rs`,
`crates/acp/build.rs`, `docs/RENAMING.md`), the scripts, the docs and the checklist. The
implementation is sound; fixes below.

**Fixed**
1. **Downgrades now ask.** `.onInit` compares the installed `DisplayVersion` with the installer's
   (`WordFunc` `VersionCompare`): an older installer over a newer install asks Yes/No ("...Replace
   it with the older x? Your data folder is not touched."); No quits. A silent run goes ahead (a
   scripted rollback stays possible). Script header and `docs/RELEASING.md` say so.
2. **The uninstaller checks a shortcut's target.** New macro `DeleteShortcutTo` loads the `.lnk`
   (`IShellLink` + `IPersistFile`, `GetPath` with `SLGP_RAWPATH`) and deletes it only when it starts
   this install's `athena.exe`; otherwise it keeps it and says so in the details. Reason: an
   `Athena.lnk` on the desktop may be the user's own (to a build in `target\release`, say); it is
   cheap to be right. Tested both ways (below).
3. **The α in the brand row** (visual check's minor issue): measured in the baselines its foot was
   at y 72, the letters' baseline at 76 (device px, scale 2), i.e. 2 logical px high. New
   `design::icons::brand_mark_in_text` draws the mark `size / 8` lower (`relative().top`, so no
   layout moves; the layout tests still pass); used by the sidebar's and the title bar's brand rows
   (the welcome page's mark above its title is unchanged). Now foot and baseline are both at 76.
   16 snapshots changed, every difference inside the brand row (checked by script: changed pixels
   only in the top 100 px at the brand's x positions); I looked at before/after crops of sidebar
   light/dark, app-frame, settings-modal (incl. its scaled pane), settings-modal-narrow,
   empty-states, sidebar-more/-containers/-waiting, and accepted those 16 (app-frame, empty-states,
   settings-modal, settings-modal-narrow, sidebar, sidebar-more, sidebar-containers, sidebar-waiting;
   t3-light and t3-dark each).
4. `.claude/skills/checkpoint/SKILL.md`: the reviewer brief's "protocol shapes unchanged unless
   ported, store schema frozen" named rules AGENTS.md no longer has; now the current ground rules
   (copy never depend, schema only on purpose, no blocking, prompt caching, the old name kept out).
5. Phase 9 marked done 2026-12-10 in the PHASES.md map, CP9.5 "built and reviewed";
   `docs/native-ui/README.md` status and AGENTS.md status line updated; the user checklist (item 4)
   gains the α-on-the-baseline look.

**Checked, no change**
- Per-user install: `RequestExecutionLevel user`, every key HKCU, `InstallDir
  $LOCALAPPDATA\Programs\Athena`, `InstallDirRegKey` for updates, relocated update runs the old
  uninstaller in place first, running-app guard by open-for-write (both exes, both folders), silent
  exit 2. `SetShortcutAppId` with `VT_LPWSTR` reads back correctly.
- The application id `Athena.LocalAgent` is the same in `app_id.rs` (process id and toasts in
  `notify.rs` when installed), the installer (shortcuts and the `AppUserModelId` key), PITFALLS and
  RELEASING; `com.athena.app` remains only in history text. The restored test pins id, product
  name, uninstaller name, exe names and the files. Its `File` parsing covers every `File` line the
  script has now (implementer's point 5: a `File /r` would not be checked; acceptable).
- VERSIONINFO from `CARGO_PKG_VERSION` in both exes (read back from the installed files). Minor,
  left: `athena-gallery.exe` (a dev tool) shares the app's script, so its OriginalFilename says
  `athena.exe`. `athena.rc` is not written by `scripts/make-app-icon.py` (only `athena.ico` and
  `mark.svg`), so deleting it is right.
- `release.ps1 -DryRun -TargetDir target\claude`: offline, lists the 4 expected problems on this
  branch, exit 1. Note for the release: the `## 0.5.0 (not released yet): Athena` heading satisfies
  the changelog check; drop "(not released yet)" when releasing.
- Names: `check-names.ps1` and `-Strict` ok, no `TEMPORARY:` entry; the permanent entries are the
  licence texts and notices, the model catalogue's vendor ids, the README acknowledgement
  (pattern-narrow) and `docs/RENAMING.md` (until the user deletes it). CHANGELOG 0.5.0: accurate
  (keyring service `athena`, `.athena.md`/`ATHENA.md`, GAPS 3.1/3.2 as known limits); the older
  history paragraph is honest.
- `docs/RENAMING.md`: order is safe (merge, close, worktrees removed and pruned before the folder
  rename, `gh repo rename`, `remote set-url`, `Rename-Item`, the assistant's project folder before
  the first session in the new folder, `target`, the env var, the old app, data and Credential
  Manager entries, then the file and its allow line together).

**The installer test, again** (this machine, scratch script outside the repository; release build
into `target\claude`, `build-installer.ps1 -TargetDir target\claude` with the fixed script,
23.4 MB): preconditions (no `Athena` uninstall key, no `Athena.LocalAgent` key, no Start menu or
desktop `Athena.lnk`, no `%LOCALAPPDATA%\Programs\Athena`; `%APPDATA%\athena` absent) held.
`/S /DESKTOP /D=target\claude\install-review\A\Athena`: exit 0; 6 files and 5 licence texts; the
uninstall entry's DisplayName, DisplayVersion 0.4.6, Publisher, DisplayIcon, InstallLocation,
UninstallString, QuietUninstallString, EstimatedSize, NoModify, NoRepair; the AUMID key's
DisplayName and IconUri; both shortcuts → the installed `athena.exe` with
`System.AppUserModel.ID` = `Athena.LocalAgent`; VERSIONINFO of both exes and of the installer.
Started the installed `athena.exe` with `ATHENA_HOME` under `target\claude`: window "Athena", its
`sessions.db` there; `uninstall.exe /S` while it ran → exit 2, files kept; stopped that process by
its id. Replaced the desktop `Athena.lnk` with one to Notepad, then `uninstall.exe /S`: folder,
both registry keys and the Start menu shortcut gone, the Notepad shortcut kept (then deleted by the
test); `%LOCALAPPDATA%\Programs\Athena` never made; `%APPDATA%\athena` still absent; no process,
no `Athena*` entry under `HKCU\Software\Classes`, `AppUserModelId` or the notification settings
left. 37 checks, 0 failures. Not tried (needs a person): the GUI pages, the downgrade question, the
Retry dialog, taskbar grouping, a toast from the installed app.

**Verification** (`CARGO_TARGET_DIR=target/claude`)
- `cargo build --workspace --locked`: ok. `cargo test --workspace --locked --no-fail-fast`: 29
  suites, 2835 passed, 0 failed (the two known flaky `athena_tools` tests passed).
- `scripts/native/check.ps1` (no `-Update`): build and `athena` tests ok, names and docs ok; the
  snapshot step reported exactly the 16 brand-row differences of fix 3, accepted as above; the
  snapshot test rerun alone afterwards: ok (319 s).
- `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1`: ok. ACP probe on an
  empty `target/acp-home`: `initialize` answers (0.4.6), `session/new` refuses with "Athena has no
  model set up...", the agent exits 0.
- `check-names.ps1` and `-Strict`: ok (984 files, 23 covered). `check-docs.ps1`: ok (37 documents,
  646 links and paths). `release.ps1 -DryRun`: as above. `clean-test-temp.ps1`: 8 folders, 4.6 MB,
  removed. No process of ours left; `%APPDATA%\athena` never created.

**For the user:** the whole-phase checklist is above ("The whole-phase checklist for the user").
Decide the release: version **0.5.0** is proposed, not set (`scripts/bump-version.ps1 -Version
0.5.0 -Commit`, drop "(not released yet)" from the CHANGELOG heading, then `scripts/release.ps1`).
After the merge, the repository rename is `docs/RENAMING.md`.
