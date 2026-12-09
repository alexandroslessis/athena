# Phase 9 progress (Athena)

Worktree: C:\Users\alexandros\repos\hermes-rs-n9   Branch: native/p9-athena   Base: 1e1ba8f (`main` 11925c0 + the
Phase 9 plan)

## CP9.1 — Retire the Tauri app and the old code
Model: Opus 5.5 (subagent)

Uncommitted (staged for the reviewer: `git diff --cached -M`). Every name stays as it was (the rename is CP9.2).

### What was done

1. **What the kept crates took from `crates/desktop`.** Nothing in Rust: `crates/core`, `native`, `runtime`, `tools`,
   `memory`, `store`, `prompts`, `llm`, `agent` and `testdir` have no dependency on `hermes-desktop`, and no
   `include_str!`/`include_bytes!` reaches into it. Comments name its files (history; CP9.3). One test did read its
   files: `crates/native/src/app_id.rs` checked the NSIS template's `NATIVE_AUMID` and the Tauri overlay's resource list
   (see "The installer").
2. **The ACP agent moved to `crates/acp`** (package `hermes-acp`, lib `hermes_acp`, binary `hermes-acp`, version 0.4.6
   like the app). The ACP server does not call `hermes_core` directly: it drives the page's **gateway** in-process
   (`Gateway::call("session.create" | "prompt.submit" | ...)`) and translates the page's event frames
   (`acp/translate.rs`). So "what it still needs" was the gateway and its helpers, moved with it: `gateway/`, `hub.rs`,
   `transcript.rs`, `commands.rs`, `attachments.rs`. Then trimmed to what the ACP server calls:
   - `Request`/`SERVED`/`dispatch` keep the 13 methods the server calls (`session.create`, `session.resume`,
     `session.delete`, `session.rewind`, `session.interrupt`, `prompt.submit`, `approval.respond`, `clarify.respond`,
     `config.set`, `model.options`, `commands.catalog`, `slash.exec`, `image.attach_bytes`); 67 page-only methods, their
     param types and handlers are gone (handlers found by the compiler's dead-code warnings, removed round by round).
   - Gone with the page: the WebSocket (`connection`, `handle`), the REST router (`Gateway::rest`, `rest.rs`'s `Rest`;
     the config record is read through `core.config()` as `Rest` did), file tickets, the replay epoch,
     `Gateway::new`/`schedule` (the app's background jobs; the ACP gateway never ran them), the projects, foreign-session
     (Hermes importer), delegation, staging, insights and requests handlers, `paths.rs`, `files.rs`, `export.rs`,
     `projects.rs`, `staging.rs`, the upload helpers in `attachments.rs`, `hub::is_approval`.
   - Kept on purpose: `Gateway.viewing` (switching an editor's thread notes "left"/"viewed" to the runtime, which the
     idle review uses) and `install_review_route`.
   - `session/list` called the REST route `GET /api/profiles/sessions`; it now calls `Gateway::session_list` (the same
     function the route ran) on a blocking thread (`gateway/rows.rs`, was `gateway/rest.rs`).
   - `server::log_missing` and `wants_git_bash` moved to `lib.rs`; log targets `hermes_desktop::*` are `hermes_acp::*`.
   - The exe no longer needs `--acp` (it never parsed it); the test harness and `scripts/acp/acp-probe.mjs` stop passing it.
   - Tests moved with the code: `tests/acp.rs` unchanged but for the exe's arguments and the log target; the gateway's
     budget and `/sandbox` tests kept (`config.get`/`delegation.status` calls replaced by reading the core's config
     record and the runtime's budget), its staging tests (methods gone) and `rpc_table_tests.rs` (the page's method
     table against a fixture, a Hermes-frontend contract test) deleted; the `rpc.rs` parse tests rewritten over the 13
     methods; `attachments.rs`'s upload-route tests replaced by one over `image_from_base64` + `image_paths`.
3. **Deleted** (inventory below). Workspace `Cargo.toml`: members `["crates/*"]` (no `vendor/zed/*`, no exclude, no
   default-members); the workspace dependencies of the deleted crates and the vendored-Zed block gone, keeping, exactly
   as they were, the 17 third-party entries kept crates use (`anyhow`, `chrono`, `futures`, `http`, `image`,
   `parking_lot`, `regex`, `schemars`, `serde`, `serde_json`, `tempfile`, `thiserror`, `tracing`, `tracing-subscriber`,
   `url`, `uuid`, `windows`: same versions and features, so nothing that builds changes); `[patch.crates-io]` gone;
   `[profile.dev.package]` loses `gpui_macros`, `derive_refineable`, `ui_macros` (packages that no longer exist).
4. **Scripts.** `bump-version.ps1` sets `crates/native/Cargo.toml`, `crates/acp/Cargo.toml` and both `Cargo.lock`
   entries (run with 0.4.6: no change). `release.ps1` reads the version from `crates/native/Cargo.toml`, checks
   `crates/acp` and both lock entries, no webapp build (`-DryRun` passes its version checks and stops, as it must, at
   "not on main"). `build-installer.ps1`: see below. `scripts/perf/README.md` rewritten to what is left.
   `scripts/acp/acp-probe.mjs` points at `hermes-acp.exe`.
5. **Docs**, only where they would mislead now (CP9.3 rewrites): `AGENTS.md` (a Phase 9 banner; what the project is;
   read-next rows for `PORTING.md` and the patches gone; the commands; package names; "where things are": `crates/acp`,
   `scripts/native`, `scripts/acp`, no `crates/desktop`, no `target/hermes-src`; rule 9's live check and the
   "own instance" bullet no longer name `perf.ps1`; a note over the ground rules that 1, 2, 4, 5 and 10's
   `PORTING.md`/patch parts are about what is gone). One-paragraph banners on `README.md`, `docs/ARCHITECTURE.md`,
   `docs/TESTING.md`, `docs/RELEASING.md`, `docs/INSTALLER-TUTORIAL.md`, `docs/acp/README.md`, `docs/acp/TESTING.md`;
   `docs/acp/TESTING.md` and `docs/acp/ZED.md` commands use `hermes-acp`. `vendor/SOURCES.md`: the Zed block and the
   async-task section gone, the GPUI Kit, themes and Hermes notes say what changed. `THIRD_PARTY_NOTICES.md`: the rows
   for the vendored Zed crates, Zed's `assets/` and the async-task fork removed (that code is no longer in the
   repository; GPUI from crates.io keeps its row in the native table; no snapshot shows this file, the About page only
   copies it). `.gitignore`: `/crates/desktop/gen`, `/vendor/*/target` gone. `crates/native/Cargo.toml`: the comment
   about `crates/highlight`'s tree-sitter clash says the crate is gone.

### The installer (blocker, not solved here)

**There is no installer build after this checkpoint.** The installer was Tauri's NSIS bundle: `build-installer.ps1`
ran `npx @tauri-apps/cli@2 build --config tauri.native.conf.json` in `crates/desktop`, which rendered the Handlebars
template `crates/desktop/nsis/installer.nsi` with Tauri's own NSIS include files (`utils.nsh`, `FileAssociation.nsh`,
language files) and its `nsis_tauri_utils` plugin, around `hermes-desktop.exe` as the main binary, with
`hermes-native.exe` and the notices added as resources (CP8.1). CP8.1 did not give the native app an installer of its
own; the only other installer file, `installer/hermes-rs.wxs` + `scripts/build-msi.ps1` (WiX), packaged the frozen GPUI
app `hermes-rs.exe` from `crates/app` and is deleted with it. The plan's step 3 ("use the installer tool the native
installer already uses") has no Tauri-free tool to use, and writing a new installer (a plain NSIS script driven by
`makensis`, or WiX) would be inventing one, which this checkpoint was told not to do. So:
- `scripts/build-installer.ps1` stops with an explanation (exit 1) and names what a replacement must do: install
  `hermes-native.exe` and `hermes-acp.exe`, put the application id `com.hermes-rs.native` on the Start menu shortcut
  and in the registry (`crates/native/src/app_id.rs`), ship the notices.
- `release.ps1` keeps its checks and stops at the build step.
- The old template is in git at 1e1ba8f (`crates/desktop/nsis/installer.nsi`); NSIS 3.13 is on this machine under
  `%LOCALAPPDATA%\tauri\NSIS` (downloaded by Tauri's CLI).
- `app_id.rs`'s test that read the NSIS template and the Tauri overlay is deleted; its module doc says an installer that
  replaces the bundle must register the same id.

**Decision for the user / orchestrator:** a new installer before v0.5 (a plain NSIS script adapted from the template,
without Tauri's helpers; or WiX), as a checkpoint of its own (CP9.5 builds and installs one, so it is needed by then).

### Inventory

| Path | Files | Why |
|---|---:|---|
| `crates/desktop/src/acp/`, `src/bin/hermes-acp.rs`, `tests/acp.rs` | 11 | **Moved** to `crates/acp/` (the ACP agent, kept by the user) |
| `crates/desktop/src/gateway/` (mod, rpc, sessions, settings, slash, turn, usage, attachments, tests, rest → rows), `hub.rs`, `transcript.rs`, `commands.rs`, `attachments.rs`, `lib.rs` | 15 | **Moved** to `crates/acp/src/` and trimmed: the engine the ACP server drives |
| `crates/desktop/src/gateway/{projects,delegation,rpc_table_tests}.rs` | 3 | Deleted: page-only handlers and the page's method-table contract test |
| the rest of `crates/desktop` (main.rs, server.rs, rest.rs, terminal.rs, the REST modules, `hermes_import.rs`, `paths/files/export/projects/staging.rs`, patches, plugins, placeholder, nsis, icons, `tauri*.conf.json`, `build.rs`, README, tests/fixtures) | 58 | Deleted: the Tauri app (page server, REST, patches, plugin, NSIS, icons, its tests, the importer's page side) |
| `crates/app` | 26 | Deleted: the frozen GPUI-era app (nothing depends on it) |
| `crates/markdown`, `crates/highlight`, `crates/themes` | 19 | Deleted: used only by `crates/app` (`cargo tree`/manifests: no kept crate, `crates/native` included, depends on them) |
| `vendor/zed` (26 crates) | 449 | Deleted: used only by `crates/app`, `markdown`, `highlight`, `themes` |
| `vendor/async-task` + `[patch.crates-io]` | 11 | Deleted: Zed's fork for the vendored scheduler; `gpui-pre-scheduler` (GPUI Kit) now builds on crates.io's `async-task` 4.7.1, the same version (it is published against crates.io's, and uses only `Builder::metadata`/`spawn`, which upstream has) |
| `assets/fonts`, `assets/icons`, `assets/themes` | 420 | Deleted: Zed's assets copied by `vendor_zed.py`, read only by `crates/app`, `crates/themes` and the vendored Zed (the native app bundles its own under `crates/native/assets/`). `assets/skills` stays (embedded by `hermes_tools`) |
| `HERMES_COMMIT`, `PORTING.md` | 2 | Deleted: the pinned Hermes commit and the port map |
| `scripts/build-hermes-webapp.ps1`, `contract.mjs`, `hermes-update-report.mjs`, `extract_hermes_prompts.py`, `vendor_zed.py`, `make-app-icon.py` | 6 | Deleted: they build from, check or copy from Hermes's or Zed's commits (`make-app-icon.py` made the Tauri icon from Hermes's exported icon) |
| `scripts/build-msi.ps1`, `installer/hermes-rs.wxs` | 2 | Deleted: the GPUI app's MSI (built `crates/app`); the native installer never used them |
| `scripts/perf/*.mjs` (43), `perf.ps1`, `make-hermes-db.py` | 46 | Deleted: they drive the Tauri page (DevTools, `/api`, port 47810) or seed the importer's check |
| `count.ps1` | 1 | Deleted: a 50-second counter, unused |
| `scripts/__pycache__/` | 1 | Deleted (`vendor_zed`'s bytecode, tracked by mistake) |
| `tools/node` | — | Not in the repository (ignored, per checkout); none in this worktree. Kept where it is: `scripts/acp/acp-probe.mjs` needs Node |

Kept scripts and why: `scripts/perf/mock_llm.py` (the native live checks' provider), `native-thread-check.ps1`,
`native-approval-check.ps1`, `scripts/native/check.ps1` and `a11y-check.ps1` (the native checks; none of them used
`perf.ps1` or Node), `scripts/acp/acp-probe.mjs` (the ACP hand probe), `mock-error-provider.py` (a failing provider for
the error card, any front end), `trim-model-registry.py` (`crates/llm`'s catalogue), `clean-test-temp.ps1`,
`build-installer.ps1` (now the explanation), `release.ps1`, `bump-version.ps1`.

**`Cargo.lock`** (`cargo build --workspace` once, then `--locked`): 1,250 packages before, 959 after. 292 removed (the
deleted crates, Tauri, axum, wry, the vendored Zed and what only they pulled in), 1 added (`hermes-acp`). **No kept
package changed version.** Changed entries: `async-task` 4.7.1 went from the path patch to crates.io (source and
checksum added); about 50 entries' dependency lists lost a version suffix (`"indexmap 2.14.0"` → `"indexmap"`,
`"schemars 1.0.4"` → `"schemars"`, ...) because the other version of that crate left the lock; and a few lost an
optional dependency only a deleted crate's features turned on (`bitflags`/`bytes`/`deranged`/`slotmap` → serde,
`log` → `value-bag`, `time` → `time-macros`, `hashbrown` → `allocator-api2`/`equivalent`, `lyon` → `lyon_extra`,
`tower` → `tracing`, `tower-http` → five, `icu_normalizer` → three, two `objc2` ones). The comparison script read both
locks with `tomllib`. `crates/acp` dropped `hermes_agent`, `hermes_memory` and `base64`, which it no longer used.

### Tests

All with `CARGO_TARGET_DIR=target/claude`:
- `cargo build --workspace --locked`: ok, no warnings.
- `cargo test -p hermes-acp`: lib 89, `tests/acp.rs` 68, all pass.
- `cargo test --locked` for `hermes_core` 478 (7 ignored), `hermes_runtime` 265 + `turns` 259 (7 ignored),
  `hermes_llm` 203 + 1 + 4, `hermes_memory` 101 (1 ignored), `hermes_store` 37, `hermes_prompts` 35,
  `hermes_agent` 7, `hermes_testdir` 5: all pass.
- `cargo test -p hermes_tools`: 376 pass, 1 fails: `script::tests::a_powershell_timeout_kills_the_process_tree_and_removes_the_script`
  ("before" not in the output after the 2 s timeout). It passes alone (twice, 4 s) and fails in the full run with
  either TEMP: a timing race under load, in a crate this checkpoint does not touch.
- `scripts/native/check.ps1` (no `-Update`): all ok (909 unit/layout tests; snapshots: **none changed**, none new).
- `scripts/perf/native-thread-check.ps1`, `native-approval-check.ps1`, `scripts/native/a11y-check.ps1`: ok.
- `bump-version.ps1 -Version 0.4.6`: no change. `release.ps1 -DryRun`: version checks pass, stops at "not on main".
  `build-installer.ps1`: exits 1 with its explanation.
- `clean-test-temp.ps1`: 8 folders, 4 MB, removed with `-Delete`. No process of ours left.

### Deviations

- The plan's step 3 (a working installer for the one app) is not done: see "The installer".
- The gateway (listed as part of the Tauri app to drop) survives inside `crates/acp`, trimmed to 13 methods, because the
  ACP agent is built on it. Replacing it by calls to `hermes_core` (the native app's way) would let `crates/acp` drop
  Hermes's `tui_gateway` shapes altogether; that is a rewrite of `acp/server.rs` and `acp/translate.rs` (about 2,000
  lines), not part of this checkpoint.
- The Hermes importer's **core** side stays (`crates/core/src/hermes_import.rs`, used by the native settings' import
  page and `/import-hermes`): the plan's step 2 names the desktop's importer; removing a native feature is a product
  change for CP9.2 (which must remove "Hermes" anyway) or a decision of the user's.
- `THIRD_PARTY_NOTICES.md` rows for code no longer in the repository removed (not asked; they named deleted paths).

### For the reviewer

1. `crates/acp/src/gateway/`: the dispatch keeps exactly the 13 methods `acp/server.rs` calls (`grep -n '\.call(' crates/acp/src/acp/server.rs`)
   — check none is missing (a missing one answers -32601 at run time; the 68 black-box tests cover them all but
   `image.attach_bytes` only through the image tests).
2. The dead-code removal was by script over the compiler's warnings: read `git diff --cached -M crates/acp/src/gateway/`
   for anything removed with a neighbour (doc comments of the next item), and the module docs rewritten for what is left.
3. `Gateway.viewing` kept on purpose (thread switches in an editor feed the idle review); `starts` (the admission gate)
   kept; `replay_epoch`, `file_tickets`, `rest` gone.
4. `session/list` goes through `Gateway::session_list` directly instead of the REST route: same function, now on
   `spawn_blocking` (the route did the same through `rest_blocking`).
5. `Cargo.lock`: the claims above (no version changed; `async-task` source) — `git diff --cached Cargo.lock`, or compare
   the two locks with any TOML reader.
6. `[patch.crates-io]` removal puts GPUI Kit's scheduler on upstream `async-task`: the native tests, snapshots and live
   checks below ran on it.
7. The installer decision (above) needs the user. (Decided 2026-12-09: a standalone NSIS installer in CP9.5; see
   the review.)
8. Docs are fixed only where they would mislead now; `docs/ARCHITECTURE.md`, `TESTING.md`, `RELEASING.md`,
   `INSTALLER-TUTORIAL.md`, `WORKFLOW.md`, `CONVENTIONS.md`, `PITFALLS.md`, `GAPS.md`, `FEATURES.md`, `PLAN.md`,
   `docs/backend/`, `docs/opencode/`, the older progress notes and many module comments still name `crates/desktop`,
   the page or `PORTING.md` (CP9.3). `GAPS.md`/`PORTING.md` rows were not updated (`PORTING.md` is deleted).

### Review (Opus 5.5)

Verdict: **CP9.1 built and reviewed** (steps 1, 2, 4). Step 3's installer is **deferred to CP9.5 by the user's
decision** (2026-12-09: a standalone NSIS installer, per-user, the app and the ACP binary, Start menu and desktop
shortcuts, an uninstaller, adapted from the old Tauri template; written into PHASES.md CP9.5 step 1 with the
`makensis` check and how to get it).

What was checked:
1. **Gateway and ACP.** The 13 methods in `rpc::SERVED`/`dispatch` are exactly the 13 the ACP server calls (every
   method string in `crates/acp/src/acp/`). Each moved file compared with `git show 1e1ba8f:crates/desktop/src/...`:
   only whole functions were removed (page-only handlers, the socket, REST, tickets, replay epoch, `schedule`);
   the kept functions' bodies are unchanged except `Rest`'s config getters replaced by `core.config()` (the same
   object `Rest::with_config` held) and `crate::rest::VERSION`/`query_param` moved into the crate. `call` (admission
   release), `new_for_acp` (`core.start(false)`), `install_review_route` (still called by `acp/mod.rs`), `viewing`
   and `wants_git_bash` behave as before. `session/list`'s `session_list` is the route's function unchanged, now
   on `spawn_blocking`. `acp/server.rs`, `translate.rs`, `controls.rs`, `history.rs`, `permissions.rs`, `prompt.rs`,
   `tools.rs` and `transcript.rs` are unchanged but for the log call and `session/list`; `tests/acp.rs` (68 tests)
   changes only the exe, `--acp` and the log target, so it still tests the real exe on pipes. No doc comment was left
   on the wrong item.
2. **Deletions.** Every item of step 2 is gone (checked on disk); `tools/node` was never tracked. `assets/fonts`,
   `icons`, `themes`: nothing in `crates/native`, `crates/acp` or `scripts` references them (every `include_str!` /
   `include_bytes!` points into `crates/native/assets/`; no `build.rs` left; the installer scripts are gone);
   `assets/skills` stays. 1,055 files deleted, the moved ones as renames.
3. **Cargo.** Both locks compared with `tomllib`: 1,250 → 959 packages, one added (`hermes-acp`), **no kept package
   changed version or source** except `async-task` 4.7.1 (path patch → crates.io). Members `crates/*`, no
   `default-members`/`exclude`/`[patch]`; every `[workspace.dependencies]` entry is used by some crate.
4. **Notices.** Goose, models.dev, Hermes (prompts, skills), GPUI Kit, GPUI (`gpui-pre*`), Alacritty, AccessKit,
   syntect, Lucide, Inter, the t3code Zed path and the One/Ayu themes keep their rows and licence texts; only the rows
   for the removed vendored Zed, Zed's `assets/` and the async-task fork went (nothing ships them now).
5. **Scripts.** `build-installer.ps1` exits 1 with a plain message (now naming CP9.5); `release.ps1 -DryRun` passes its
   version checks and stops at "not on main"; `bump-version.ps1` covers `crates/native`, `crates/acp` and both lock
   entries.

Fixed in review:
- `crates/acp/src/attachments.rs`: the replacement upload test only asserted "not 200"; it now asserts 400 and the
  exact refusal text (as the deleted route test did), plus 400 for data that is not base64.
- `crates/acp/src/gateway/mod.rs`: an over-long doc line left by the move, rewrapped.
- `scripts/build-installer.ps1`: writes its message to stderr and exits 1 (no PowerShell error record), and says the
  installer comes in CP9.5. `AGENTS.md`'s banner and "read next" row say the same.
- `docs/native-ui/PHASES.md`: CP9.1 status; **follow-ups**: the Hermes-specific code CP9.2 must delete or rename
  (the importer in core, `/import-hermes` and the native import page deleted; `prompts/hermes/`, the Hermes skills,
  `.hermes`/`HERMES_*`, the threat pattern, the `//! Hermes:` headers), and the decision that rewriting the ACP
  gateway onto `hermes_core` is its own checkpoint after v0.5, not CP9.2 (with the evidence); CP9.5 step 1 holds the
  installer.
- Not fixed (CP9.3 by plan): docs and comments that still describe the page; the `app_id.rs` installer test is gone
  until CP9.5's installer brings its replacement (written into CP9.5).

Checks (CARGO_TARGET_DIR=target/claude): `cargo build --workspace --locked` ok; `cargo test --workspace --locked`:
every suite passes (`hermes-acp` 89 + 68, `hermes-native` 909, `hermes_core`, `hermes_runtime` 265 + `turns` 259,
`hermes_llm`, `hermes_memory`, `hermes_store`, `hermes_prompts`, `hermes_agent`, `hermes_testdir`) except the known
`hermes_tools` timing race `a_powershell_timeout_kills_the_process_tree_and_removes_the_script`, which passes alone;
`hermes-acp` re-run after the test fix: 89 + 68 ok; `scripts/native/check.ps1` (no `-Update`): all ok, no snapshot
changed; `native-thread-check.ps1`, `native-approval-check.ps1`, `a11y-check.ps1`: ok; `scripts/acp/acp-probe.mjs`
against our `hermes-acp.exe` on an empty data folder: `initialize` answers, `session/new` refuses with the "no model
set up" message as it should, the agent exits 0 when the probe closes its input. `clean-test-temp.ps1`: 6 folders,
2.6 MB, removed. No process of ours left.
