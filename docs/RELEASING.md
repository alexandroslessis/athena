# Releasing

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

Nothing else holds it: both exes' VERSIONINFO resource (`crates/native/build_resource.rs`, shared
by both crates' `build.rs`; Task Manager and the file's Properties show "Athena" and the version)
and the installer (its file name, the "Installed apps" entry, its own version resource) take it
from those files when they are built.

```powershell
powershell -NoProfile -File scripts/bump-version.ps1 -Version 0.5.0 -Commit   # commits "Version 0.5.0"
git push
```

The script wants `X.Y.Z`, fails when a file's layout changed (no silent skip), and keeps line
endings. Without `-Commit` it only edits; review with `git diff`. Run it from a clean tree. Write
the release's notes in [CHANGELOG.md](../CHANGELOG.md) (a `## X.Y.Z` section) before releasing:
`release.ps1` checks it is there.

## Build the installer

```powershell
powershell -NoProfile -File scripts/build-installer.ps1 [-TargetDir <folder>] [-SkipCargo]
```

1. Finds NSIS's `makensis`: on `PATH`, then `%ProgramFiles(x86)%\NSIS`, `%ProgramFiles%\NSIS`,
   then `%LOCALAPPDATA%\tauri\NSIS` (where Tauri's CLI left NSIS 3 on the development machine). If
   there is none it stops: `winget install NSIS.NSIS` (or https://nsis.sourceforge.io).
2. Reads the version from `crates/native/Cargo.toml` (`crates/acp` must agree).
3. Builds the release `athena.exe` and `athena-acp.exe` (`cargo build --release --locked`) into
   `-TargetDir` (default `target\release-build`; agents use `target\claude`). `-SkipCargo` uses the
   exes already there (it still checks their version).
4. Runs `makensis` on [`installer/athena.nsi`](../installer/athena.nsi) and writes
   `<TargetDir>\installer\Athena_<version>_x64-setup.exe`, printing its path as the last line.

What the installer does (the script's header says the same):

- A **per-user** install, no administrator prompt, into `%LOCALAPPDATA%\Programs\Athena` (or the
  folder chosen on its Directory page or with `/D=`): `athena.exe`, `athena-acp.exe`, `athena.ico`,
  `LICENSE.txt`, a `notices` folder (the third-party notices and the licence texts), and
  `uninstall.exe`.
  The app treats itself as installed when `uninstall.exe` lies beside it (`is_installed` in
  `crates/native/src/app_id.rs`).
- A **Start menu** shortcut (`Athena.lnk`) and, if chosen, a **desktop** shortcut, both carrying the
  application id `Athena.LocalAgent` (`APP_USER_MODEL_ID` in `app_id.rs`, which the running app
  sets on itself, so the taskbar groups its window with the shortcut), and the id's display name
  and icon under `HKCU\Software\Classes\AppUserModelId\Athena.LocalAgent`, so notifications are
  headed "Athena". The test `app_id::tests::the_installer_registers_this_id_and_installs_what_exists`
  keeps the script's id, exe names and repository files true.
- The **"Installed apps"** entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Athena`
  (name, version, publisher, icon, install folder, size, uninstall commands).
- **Updates:** a newer installer installs over the folder of the last install (read from that
  entry); if the user picks another folder, the old install is uninstalled first. A desktop
  shortcut that exists is kept. An older installer over a newer install asks first (Yes/No); a
  silent run goes ahead, so a script can roll back on purpose.
- It will not replace or remove a running `athena.exe` or `athena-acp.exe` (an open editor counts):
  Retry/Cancel; a silent run fails with exit code 2 and changes nothing.
- Installing, updating and uninstalling never touch the data folder (`%APPDATA%\athena`) or the
  keys in Credential Manager. The uninstaller removes only the files it installed (never the whole
  folder, which may be one the user chose), the shortcuts that start this install's `athena.exe`
  (an `Athena.lnk` the user made for another copy stays) and both registry keys.
- Silent: `Athena_<version>_x64-setup.exe /S [/DESKTOP] [/D=C:\folder]` (`/D=` last, unquoted);
  `uninstall.exe /S` (it copies itself to `%TEMP%` and returns at once; the removal finishes a
  moment later).

**One app at a time per data folder.** `athena.exe` takes `<data>\app.lock`; a second copy says
Athena is already open and exits. `athena-acp.exe` does not take the lock. An installed copy and a
copy built from the repository share `%APPDATA%\athena`.

Unsigned installers make Windows SmartScreen warn about an unknown publisher; code signing is not
set up.

## Smoke test before publishing

You can't run the installer against the user's data, nor leave anything behind on their machine.

1. `powershell -NoProfile -File scripts/native/check.ps1` and the test suites in
   [TESTING.md](TESTING.md) pass on the commit to release.
2. Build the installer into `target\claude` and try it in a scratch folder, as CP9.5 did
   ([native-ui/progress/phase-9.md](native-ui/progress/phase-9.md), CP9.5, "The installer test"):
   check first that no `Athena` uninstall entry, `Athena.lnk` or `Athena.LocalAgent` key exists
   (stop if one does: it is the user's); install with `/S /DESKTOP /D=<repo>\target\claude\install-test\Athena`;
   check the files, the uninstall entry, both shortcuts and their application id; start the
   installed `athena.exe` once with `ATHENA_HOME` pointing under `target\claude` and stop that
   process by its id; run `uninstall.exe /S`, wait, and check that the files, shortcuts and both
   registry keys are gone.
3. Give the user a checklist for installing on another computer (install, start from the Start
   menu, set up the endpoint, send a prompt, point an editor at `athena-acp.exe`, uninstall).

## Publish (a GitHub Release)

```powershell
powershell -NoProfile -File scripts/release.ps1 [-Notes notes.md] [-Draft] [-DryRun] [-SkipBuild] [-TargetDir <folder>]
```

`release.ps1` stops at the first problem. In order:

1. **Checks:** the version in `crates/native/Cargo.toml` equals `crates/acp/Cargo.toml` and both
   `Cargo.lock` entries; `CHANGELOG.md` has a `## <version>` section; you are on `main`; the tree
   is clean; `HEAD` equals `origin/main` (after a fetch); the tag `v<version>` is free locally and
   on GitHub; the `-Notes` file exists; `gh` is installed and signed in.
2. **Build:** runs `build-installer.ps1` into `-TargetDir` (default `target\release-build`), then
   checks that `<TargetDir>\installer\Athena_<version>_x64-setup.exe` exists and that its own
   version is the release's.
3. **Publish**: writes `<installer>.sha256` and runs `gh release create v<version> <installer>
   <sha256> --title "Athena <version>" --target <HEAD>` with `-Notes <file>`, or GitHub's generated
   notes.

`-DryRun` asks nothing of the network (no fetch: it compares with `origin/main` as last fetched;
no `gh`; no look at GitHub's tags), reports every failed check instead of stopping at the first,
builds nothing, prints the `gh` command, and exits 1 if a check failed (from a branch, "not on
main" is then expected). `-SkipBuild` publishes an installer already in `-TargetDir` (a rerun after
a failed upload). `-Draft` creates the release unpublished for a last look on github.com.

Notes:

- A release is made from a pushed `main`, so "built from" is always a commit anyone can check out.
- Versions are used once: a mistaken release is edited or deleted on GitHub (delete its tag too:
  `git push origin --delete v<version>`), then the next one gets a new number.
- Binaries live in the release's assets, not in git.
- Not done: building the release in GitHub Actions on a tag push, code signing, and an in-app
  updater.
- The release scripts do not depend on the repository's name.
