# Copied sources

Where every piece of copied code came from. Edit it by hand. (The vendored Zed crates, Zed's
`async-task` fork and `scripts/vendor_zed.py` are gone since Phase 9 CP9.1; they are in git at
1e1ba8f.)

## Goose

Commit `b23d21cabd9b4de0c045dcdd731821a3a15c2bfc` from https://github.com/aaif-goose/goose
(Apache-2.0). Copied once on 2026-10-31 and adapted; not re-synced automatically.

| Goose source | athena location | Changes |
|---|---|---|
| `crates/goose-provider-types/src/` | `crates/llm/src/` | Kept only the OpenAI chat-completions format (removed anthropic, databricks, google, ollama, openai_responses, snowflake). Restored the thinking-signature retry check inline in `retry.rs`. 7 image-path tests ignored on Windows (`/`-rooted paths only). Removed later (2026-12-10) as never used here: the tool-call title, chain-summary, extension-name and external-dispatch metadata, the conversation effects nothing emitted, the CLI-provider hooks (`manages_own_context`), the `GOOSE_*` test variables (`GOOSE_PROVIDER_SKIP_BACKOFF` is `ATHENA_PROVIDER_SKIP_BACKOFF`). |
| `crates/goose-provider-types/build.rs` | `crates/llm/build.rs` | none |
| `crates/goose-provider-types/src/canonical/data/canonical_models.json` | `crates/llm/src/canonical/data/canonical_models.json` | Trimmed (Phase 14 CP14.2): 1,371 of 8,744 rows, 10 fields; `scripts/trim-model-registry.py`. The mapping report and `provider_metadata.json` are deleted. |
| `crates/goose-providers/src/{api_client,http_status,openai_compatible}.rs` | `crates/llm/src/` | Removed the Responses API streaming path; the TLS client-certificate code (behind features this crate never had, so never compiled) removed 2026-12-10, `ApiClient::new` / `with_timeout` replace `new_with_tls` / `with_timeout_and_tls`. |
| `crates/goose-agent/src/` | `crates/agent/src/` | `goose_provider_types` → `athena_llm`; `ToolOperation::run` executes a response's tool calls concurrently (`join_all`) instead of one by one. Phase 14 CP14.1 deleted the unused `skills` (with its `goose-sdk-types` copy) and `subagent` modules, the typed-tool registration and every `wasm32` branch. |
| `crates/goose/src/agents/state_machine/ops_{empty_response,exit_on_error,maxturns,remaining_tool_calls}.rs` | `crates/runtime/src/ops.rs` | Adapted to our session/effect types; max turns doesn't fire on a finished answer; unanswered calls name the available tools. |
| — | `crates/llm/src/discovery.rs` | New (athena): model discovery from `/models` with catalog fallback. |
| `crates/goose-context-management/src/` | (deleted) | Was `crates/agent/src/compaction/`; never called (the runtime has its own compression, `crates/runtime/src/compress.rs`), deleted in Phase 14 CP14.1. |

## GPUI Kit

`gpui-kit` **0.10.0** from crates.io (https://github.com/longbridge/gpui-kit, Apache-2.0), a
dependency of `crates/native`, pinned `=0.10.0` (the exception to "copy, never depend" in
AGENTS.md ground rule 1; upgrade on purpose). Not copied: it is an ordinary
locked dependency. It brings `gpui-base` 0.10.0, `gpui-component` 0.10.0, `gpui-kit-assets` 0.10.0
and GPUI as the `gpui-pre*` crates **0.3.12**, "a gpui-pre snapshot of zed@d2a4fb6" (Zed commit
`d2a4fb6`, per `gpui-pre`'s description). Features: `syntect` (code highlighting; the `tree-sitter`
features clashed with the deleted `crates/highlight`, see `crates/native/Cargo.toml`). Until Phase 9
CP9.1 the workspace's `[patch.crates-io]` put `gpui-pre-scheduler` on Zed's `async-task` fork; since
then it uses crates.io's `async-task` 4.7.1 (the same version), as published.

`crates/native` also depends directly on **`gpui-pre-wgpu` =0.3.12** (the same snapshot, already
in the lock through GPUI Kit), only under its `snapshots` feature, for the off-screen renderer the
snapshot tests use on Windows (`gpui-pre-platform` wires it on Linux only; docs/PITFALLS.md,
*Native UI*). Its `wgpu-hal` needs `gpu-allocator` built against `windows` 0.62; that entry in
`Cargo.lock` was set by hand (CP0.2).

### Copied from GPUI Kit: its menu (v0.5.2)

`gpui-component` 0.10.0 (the crate GPUI Kit re-exports as `component`), Apache-2.0, copied on
2026-12-11 because a menu row's height (26 px) and radius (the theme's 8 px, not concentric with
the 8 px menu around it at 4 px of inset) are set inside `PopupMenu::render` and cannot be changed
through Kit's API. Every menu of the app uses the copy; Kit's own `PopupMenu` is no longer used.

| GPUI Kit source | athena location | Changes |
|---|---|---|
| `src/menu/popup_menu.rs` | `crates/native/src/design/kit_menu/popup_menu.rs` | Row height and radius from `crate::design::menu::SMALL` (28 px, growing with the text size; 4 px, concentric); the menu's radius and inset named from the same shape; `init` (key bindings: Kit's own apply, the key context is the same), `set_action_context` and `with_menu_items` (Kit's app menu bar's) and the tests left out. |
| `src/menu/menu_item.rs` | `crates/native/src/design/kit_menu/menu_item.rs` | `SmallVec` children as a `Vec`; tests left out. |
| `src/menu/dropdown_menu.rs` | `crates/native/src/design/kit_menu/dropdown_menu.rs` | Builds the copied `PopupMenu`; tests left out. |
| `src/menu/context_menu.rs` | `crates/native/src/design/kit_menu/context_menu.rs` | Builds the copied `PopupMenu`; no longer keeps a focused text field's selection while its menu is open (Kit's private window state); tests left out. |

An upgrade of GPUI Kit compares these with the new version's `src/menu/`.

## alacritty_terminal (CP6.3)

`alacritty_terminal` **0.26.0** from crates.io (https://github.com/alacritty/alacritty,
Apache-2.0), a dependency of `crates/native` pinned `=0.26.0`, `default-features = false` (no
serde): the terminal view's grid, VT parser (`vte` 0.15.0), scrollback and selection. An ordinary
crates.io crate (no Zed or Alacritty code is copied); our renderer, input encoding, links and the
pump are written here (`crates/native/src/terminal/`). It added seven packages to `Cargo.lock`
(`alacritty_terminal`, `vte`, `cursor-icon`, `home`, `miow`, `rustix-openpty`, `signal-hook`; the
last two are Unix-only and not built on Windows). The lock was edited so that only those entries
and `athena`'s dependency line were added: a plain re-resolution also re-pointed existing
crates at other `windows-sys` versions (CP6.3 progress note); `cargo build --workspace --locked`
accepts it. Upgrade on purpose.

## python-environment-tools (CP11.4)

Commit `ecd5ad65` of https://github.com/microsoft/python-environment-tools ("pet", MIT,
© Microsoft Corporation; `licenses/MIT-python-environment-tools.txt`), the revision Zed pins. Its
locators for uv, venv, virtualenv and conda, copied once on 2026-12-16 into
`crates/core/src/python_env/pet/` and trimmed to Windows; not a dependency (it is not on
crates.io; AGENTS.md rule 1), not re-synced. Each file keeps pet's licence header and says what it
came from.

| pet source | athena location | Changes |
|---|---|---|
| `crates/pet-core/src/pyvenv_cfg.rs` | `python_env/pet/pyvenv_cfg.rs` | `LazyLock` for `lazy_static`; a version that does not parse is skipped (pet panics); the major/minor fields dropped. |
| `crates/pet-uv/src/lib.rs` | `python_env/pet/uv.rs` | The managed `uv python install` interpreters, the locator trait and its configuration left out; `pyproject.toml` read with `toml` 0.9, the member globs with `glob`. |
| `crates/pet-venv/src/lib.rs`, `crates/pet-virtualenv/src/lib.rs` | `python_env/pet/venv.rs` | Windows only; the version from `pyvenv.cfg` only (not from the creating interpreter's headers). |
| `crates/pet-conda/src/{lib,env_variables,environment_locations,environments,manager,package,conda_rc,utils}.rs` | `python_env/pet/conda.rs` | One module, Windows only; no `conda info` run for environments the files miss, no telemetry, no caches, no architecture; `.condarc` read with `serde_yaml` (pet: `yaml-rust2`); every variable and the home come from an injectable `Search`, the machine-wide folders (`C:\ProgramData`, `C:\`) only when it allows (tests never read the user's installs). |
| `crates/pet/src/{find,locators,resolve}.rs`, `crates/pet-core/src/{python_environment,os_environment}.rs`, `crates/pet-fs/src/path.rs`, `crates/pet-python-utils/src/executable.rs` | `python_env/pet/mod.rs` | The workspace search, the locators' order (conda, uv, venv, virtualenv), `resolve`, `find_executable`, `norm_case` (no casing asked of Windows), `expand_path`. **Never starts an interpreter**: pet falls back to running one it cannot identify; this copy reports it with no kind and no version. |

Zed's Python toolchain code (`crates/languages/src/python.rs`, `crates/toolchain_selector`,
`crates/language_core/src/toolchain.rs` at `dae18d9`) is GPL: its behaviour (the order, the names,
the scopes, the activation scripts, the words) is rebuilt in `crates/core/src/python_env/` and
`crates/native/src/thread/python_menu.rs`; none of its code is copied.

## Editor logos in `crates/native/assets/icons/` (CP11.2)

`editor-*.svg`: the SVG of each component of t3code's `apps/web/src/components/Icons.tsx` (Zed,
VS Code, VS Code Insiders, VSCodium, Cursor, File Explorer) and `JetBrainsIcons.tsx` (IntelliJ
IDEA, PyCharm, WebStorm, Rider, CLion, GoLand, RustRover, PhpStorm), MIT, © T3 Tools Inc.
(`licenses/MIT-t3code.txt`), read at `b387e3a1`. Changes: the JSX written as SVG (attribute names,
fixed ids for the generated ones), `width` and `height` of 16 added, Cursor's theme classes
replaced by a fill (the app tints it). Only the editors Athena finds are copied: Trae, Kiro,
Antigravity, RubyMine, DataGrip, DataSpell and Aqua are not. It replaces CP8.2.5's hand-drawn VS
Code and File Explorer glyphs.

## Themes and fonts bundled in `crates/native/assets/` (CP2.1)

- `assets/themes/one/one.json` and `assets/themes/ayu/ayu.json`: Zed's One (its port of Atom's
  One; MIT, copyright 2014 GitHub Inc., per `LICENSE` beside it) and Ayu (MIT, copyright 2016
  Ike Ku) theme families, theme data rather than code, copied unchanged from the repo's
  `assets/themes/` (filled from the vendored Zed by `scripts/vendor_zed.py`, both deleted in
  Phase 9 CP9.1). Gruvbox is not
  bundled: its licence file in Zed's tree still has the `<YEAR> <COPYRIGHT HOLDER>` placeholders.
- `assets/themes/delta/delta.json` (2026-12-11, v0.5.2; the dark default): a Zed theme file
  (schema v0.2.0, one dark theme "Delta") that the user supplied, copied unchanged. Its `author`
  field reads "Sampled from Zed Industries' Delta": the interface colours (surfaces, borders,
  text, icons, title and tab bars, editor chrome) were sampled from the look of Delta, and the
  code, terminal, status and player colours are One Dark's (88 of its keys are byte-for-byte One
  Dark's, from `assets/themes/one/one.json`, MIT, copyright 2014 GitHub Inc.). **Licence not
  confirmed** (checked 2026-12-11): Delta is not a published theme but Zed Industries' code
  forge for agents (https://delta.dev, announced at https://zed.dev/blog/introducing-delta);
  Zed's `assets/themes/` has only `ayu`, `gruvbox`, `one` and `LICENSES`, no Delta, and no theme
  or extension named Delta was found on zed.dev/extensions or GitHub. So there is no upstream file
  or `LICENSE` to put beside it: the colour values were sampled by the user from Delta's
  interface, and the name is Zed Industries' product name. Ask the user before a public release
  whether to keep the name.
- `assets/fonts/inter/`: Inter 4.001, static Regular, Bold, Italic and Bold Italic (SIL OFL 1.1,
  `OFL.txt`; copyright The Inter Project Authors), unmodified, taken from t3code's client bundle.
  Decision record: `crates/native/src/theme/fonts.rs`.
