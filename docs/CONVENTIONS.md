# Conventions

How code in this repo is written. The goal: a change by any agent reads as if the same person
wrote the whole tree. When this file and the surrounding code disagree, match the surrounding
code and mention it.

## Where new code goes

- **A capability the interface needs** (git, files, settings, skills, memory, usage...):
  a typed call on `athena_core::Core` in `crates/core/src/<area>.rs`, plain functions taking what
  they need (a `&Path` data folder, a store handle) and returning typed values. When the interface
  must react later, add a `CoreEvent`. The native UI reaches it only through the one `Backend` seam
  in `crates/native/src/model/` (AGENTS.md rule 3).
- **Agent behaviour** (what happens in a turn, a new tool's semantics): `crates/runtime` (turn
  machinery) or `crates/tools` (a tool). Expose a small method on `Runtime` and call it from the
  core; the core is the only caller of the runtime.
- **The interface**: a view under `crates/native/src/<area>/`, reading a model; the model calls the
  core. A new component or screen gets a gallery story and a snapshot (docs/TESTING.md).
- **Prompt text**: `prompts/text/`, `prompts/identity.md`, tool schemas in `prompts/tools/`, loaded
  and assembled by `crates/prompts/src/*.rs`. Never inline a long prompt in Rust.
- **Per-thread or per-feature persistent data**: a JSON side file in the data folder with a tiny
  struct that loads it, mutates under a `Mutex` and writes it back whole (pattern: `branches.json`,
  `projects.json`, `native-ui.json`). Not a store schema change (AGENTS.md rule 4).
- **Settings**: keys in the config record (`crates/core/src/config.rs`; defaults there), read with
  `self.config.value("a.b")`; if the runtime needs a key, apply it in `Core::apply_settings()`
  (`crates/core/src/settings.rs`). A setting that changes what the model sees applies from the next
  turn or session (AGENTS.md rule 6). The settings screen lists it in `crates/native/src/settings/`.

## Module header

Every module starts with a `//!` doc comment that says, in plain sentences:

1. What it is from the user's point of view (which screen, command or tool).
2. How it works in one or two sentences, and any decision a reader would otherwise question, with
   the reason.
3. For a native module that copies a layout from t3code, a `t3code:` line naming its source (or
   `t3code: none`). Code copied from Goose or Zed is also listed in `vendor/SOURCES.md` and
   `THIRD_PARTY_NOTICES.md` and keeps its licence header (AGENTS.md rule 1).

A module that holds several submodules lists them in a table in its header (see
`crates/native/src/sidebar/mod.rs`).

## Comments

- Comments say **why**, not what: the constraint, the decision, the bug it avoids.
- Full sentences, plain words, no jargon the user would not know. Name the screen element the user
  sees (`Settings > Memory`).
- Doc comments (`///`) on every `pub` item and on non-obvious private ones.
- No commented-out code, no TODO without a [GAPS.md](../GAPS.md) entry.

## Rust style

- Edition 2024, the toolchain pinned in `rust-toolchain.toml`. `anyhow::Result` with
  `.context("doing x")` inside modules; a typed error only where a caller must tell cases apart.
- Errors the user sees are readable sentences that say what failed and what to do; use
  `format!("{error:#}")` for an anyhow chain.
- Typed structs for our own files, events and APIs; `serde_json::Value` only where the shape is
  not ours (a provider's reply, a tool's arguments).
- No `unwrap()` / `expect()` outside tests except on truly impossible states (and then say why).
  Locks: `.lock().unwrap_or_else(|e| e.into_inner())`, so a panic in one thread does not poison
  the app.
- Blocking work from async: `tokio::task::spawn_blocking` (AGENTS.md rule 5). Never hold a lock
  across `.await`. The interface thread never waits on I/O.
- Don't shadow a function name with a local variable (`let detail = ...` while `detail()` is in
  scope gives the confusing E0618 "expected function").
- Keep functions short enough to read; extract helpers rather than nesting matches four deep.
- Windows first: paths through `Path` / `PathBuf`, never string concatenation with `/`; child
  processes get `CREATE_NO_WINDOW` (see `crates/core/src/git.rs`) so no console flashes.
- Animation in the interface goes through `crates/native/src/design/motion.rs`.

## Formatting

- The crates are **rustfmt-clean** with default settings. Run `cargo fmt -p <crate>` for each
  crate you changed before committing (the package names are in AGENTS.md, "Commands"), and check
  with `cargo fmt -p <crate> -- --check`. **Not true at the moment (2026-12-23):** with rustfmt 1.9.0
  a few hundred files differ (39 in `athena_core` alone), so even `cargo fmt -p` rewrites files you did
  not touch. Look at `git status` afterwards and put back those that were clean before.
- Don't run a bare `cargo fmt` or `cargo fmt --all`: it reformats crates you did not touch and
  buries your change in noise.
- A formatting-only change is its own commit; never mix it into a feature commit.
- Clippy: `cargo clippy -p <crate>` on what you changed; fix new warnings in your code.
- JS and PowerShell helper scripts: match the neighbouring file (`scripts/acp/acp-probe.mjs`: ES
  modules, 2-space indent, no semicolons).
- Markdown: wrap at about 100 columns, sentence-case headings, tables for maps.

## Dependencies

- Prefer what is already in `Cargo.lock`. Shared dependencies are declared in the root
  `Cargo.toml` `[workspace.dependencies]`.
- A new crate needs a reason in the commit body. Never a git dependency, never a dependency on
  Goose's or Zed's crates (one exception: GPUI Kit and its `gpui-pre*` crates, pinned exactly,
  AGENTS.md rule 1): copy the code and cite it.

## Naming

- Crates: `athena_<area>` (the app is `athena`, the editor agent `athena-acp`). Modules and files:
  the feature, lowercase (`git.rs`, `workspace.rs`).
- Functions mirror the action (`list`, `save`, `validate`, `activate`, `delete`).
- Constants for magic values, with a doc comment saying where the number comes from (a default, a
  measured limit).
- Side files: kebab-case JSON in the data folder (`native-ui.json`).
- Tests are named as sentences (`a_disabled_toolset_is_not_offered`); see docs/TESTING.md.
- The name of the project Athena grew out of never appears in a file or file name:
  `scripts/check-names.ps1` fails on it (AGENTS.md rule 7).

## Commits

- One feature (or one fix) per commit, building and tested. Subject: an area, then what changed,
  lower case, as in `git log` (`native p9 cp9.2: Athena, the rename (...), reviewed`); outside a
  phase, a short plain sentence.
- Body: what the user can now do, then how (decisions and why), then the checks that passed, then
  the `Co-Authored-By:` trailer the session gives you.
- Never commit secrets, the data folder, `target/` or build outputs. Don't push unless asked.
- Docs updated in the same commit as the feature (AGENTS.md rule 9).

## User-facing text

- Labels, errors and descriptions shown in the app are short and plain, with no exclamation marks.
- When something isn't available, say so and what to do instead.

## Windows and PowerShell

- PowerShell 5.1 has no `&&` or `||`: chain with `;` and `if ($?)`. Run `cargo` and the scripts from
  PowerShell; Git Bash is for `git` and POSIX tools.
- Build into `target/claude` (`$env:CARGO_TARGET_DIR = "target/claude"`), never into the user's
  `target/debug`.
- Scripts are run as `powershell -NoProfile -File scripts/<name>.ps1`; use
  `-ExecutionPolicy Bypass` when a script is blocked.
- Files have LF line endings. More: [PITFALLS.md](PITFALLS.md), "Shell and tooling (Windows)".
