# Releasing

> **The installer arrives with CP9.5.** `scripts/build-installer.ps1` currently builds nothing: it
> prints an explanation and exits 1, so `scripts/release.ps1` stops at its build step. What works
> today: `scripts/bump-version.ps1`, and the checks at the start of `scripts/release.ps1`. The
> plan for the installer is in [native-ui/PHASES.md](native-ui/PHASES.md) (CP9.5, step 1) and
> [native-ui/progress/phase-9.md](native-ui/progress/phase-9.md) ("The installer"). Steps marked
> "arrives with CP9.5" describe the planned shape and are not yet true.

(For people: the step-by-step version is [INSTALLER-TUTORIAL.md](INSTALLER-TUTORIAL.md). Keep the
two in step when the scripts change.)

Athena ships as a per-user Windows installer attached to a **GitHub Release** (`v<version>`, with
`Athena_<version>_x64-setup.exe` and its `.sha256`). Installers are not stored in git. Build and
publish only when the user asks for it; an agent bumps the version, leaves the docs true, and
pushes and publishes only when asked. `gh` is installed and signed in on the machine agents work
on.

## The version

One number, kept in four places that must agree:

- `crates/native/Cargo.toml` (the app: its About page, the release's tag),
- `crates/acp/Cargo.toml` (the editor agent, which reports it to an editor),
- the two matching entries in `Cargo.lock` (`athena`, `athena-acp`), so `cargo build --locked`
  stays valid.

```powershell
powershell -NoProfile -File scripts/bump-version.ps1 -Version 0.5.0 -Commit   # commits "Version 0.5.0"
git push
```

The script wants `X.Y.Z`, fails when a file's layout changed (no silent skip), and keeps line
endings. Without `-Commit` it only edits; review with `git diff`. Run it from a clean tree. Write
the release's notes in [CHANGELOG.md](../CHANGELOG.md) before releasing.

## Build the installer (arrives with CP9.5)

`scripts/build-installer.ps1 [-TargetDir <folder>]` is to build the release `athena.exe` and
`athena-acp.exe` and run NSIS's `makensis` on a standalone script (the user's decision,
2026-12-09: no Tauri). Planned shape:

- `makensis` is found on `PATH` or under `%LOCALAPPDATA%\tauri\NSIS\`; if not, the script stops and
  says how to get it (`winget install NSIS.NSIS`).
- A **per-user** install (no administrator prompt, under `%LOCALAPPDATA%`) of `athena.exe`,
  `athena-acp.exe` and `notices\` (`THIRD_PARTY_NOTICES.md` and the licence texts).
- Start menu and desktop shortcuts carrying the application id `com.athena.app`
  (`APP_USER_MODEL_ID` in `crates/native/src/app_id.rs`), with the matching registry entry so
  notifications are headed "Athena"; the "Installed apps" entry; an `uninstall.exe`. The app
  treats itself as installed when `uninstall.exe` lies beside it (`is_installed`).
- It asks to close a running `athena.exe` before installing or uninstalling; uninstalling never
  touches the data folder (`%APPDATA%\athena`).
- A test replaces the one that checked the old script: the NSIS script registers the same
  application id and every file it names exists.
- Output name: `Athena_<version>_x64-setup.exe`; `release.ps1` looks for it under
  `<TargetDir>\release\bundle\nsis\` until CP9.5 settles the path, then follows the script.

**One app at a time per data folder.** `athena.exe` takes `<data>\app.lock`; a second copy says
Athena is already open and exits. `athena-acp.exe` does not take the lock. An installed copy and a
copy built from the repository share `%APPDATA%\athena`.

Unsigned installers make Windows SmartScreen warn about an unknown publisher; code signing is not
set up.

## Smoke test before publishing

You can't run the installer against the user's data. Check what you can:

1. `powershell -NoProfile -File scripts/native/check.ps1` and the test suites in
   [TESTING.md](TESTING.md) pass on the commit to release.
2. When the installer exists (CP9.5): build it into `target/claude`, install it to a scratch folder,
   start it once and confirm shortcuts, icon and the data folder name.
3. Give the user a checklist for installing on another computer (install, start from the Start
   menu, set up the endpoint, send a prompt, point an editor at `athena-acp.exe`).

## Publish (a GitHub Release)

```powershell
powershell -NoProfile -File scripts/release.ps1 [-Notes notes.md] [-Draft] [-DryRun] [-SkipBuild] [-TargetDir <folder>]
```

`release.ps1` stops at the first problem. In order:

1. **Checks** (work today): the version in `crates/native/Cargo.toml` equals `crates/acp/Cargo.toml`
   and both `Cargo.lock` entries; you are on `main`; the tree is clean; `main` equals `origin/main`
   (after a fetch); the tag `v<version>` is free locally and on GitHub; the `-Notes` file exists;
   `gh` is installed and signed in (`-DryRun` skips the `gh` checks).
2. **Build** (arrives with CP9.5): runs `build-installer.ps1` into `-TargetDir` (default
   `target\release-build`). Today this step fails with the installer's explanation.
3. **Publish**: writes `<installer>.sha256` and runs `gh release create v<version> <installer>
   <sha256> --title "Athena <version>" --target <HEAD>` with `-Notes <file>`, or GitHub's generated
   notes.

`-DryRun` runs the checks that need no `gh`, builds nothing and prints the `gh` command. `-SkipBuild`
publishes an installer already in `-TargetDir` (a rerun after a failed upload). `-Draft` creates
the release unpublished for a last look on github.com.

Notes:

- A release is made from a pushed `main`, so "built from" is always a commit anyone can check out.
- Versions are used once: a mistaken release is edited or deleted on GitHub (delete its tag too:
  `git push origin --delete v<version>`), then the next one gets a new number.
- Binaries live in the release's assets, not in git.
- Not done: building the release in GitHub Actions on a tag push, and an in-app updater.
- The repository rename (folder and GitHub repo to `athena`) is the user's, planned in CP9.5; the
  release scripts do not depend on the repository's name.
