# Releasing: the Windows installer

> **Phase 9 CP9.1 (2026-12-09): there is no installer build right now.** This file describes the
> Tauri NSIS bundle, retired with the Tauri app; `scripts/build-installer.ps1` stops with an
> explanation. See `docs/native-ui/progress/phase-9.md` (CP9.1, "The installer").

(For people: the step-by-step version is [INSTALLER-TUTORIAL.md](INSTALLER-TUTORIAL.md). Keep the
two in step when the build changes.)

The app ships as an NSIS installer built by Tauri's CLI and published as a **GitHub Release**
(`v<version>`, with `Hermes_<version>_x64-setup.exe` and its `.sha256` attached). The old
`installer` branch is gone; installers are no longer stored in git history. Build and publish only
when the user asks for it.

**Publishing uses the GitHub CLI (`gh`)** with `scripts/release.ps1`; the step-by-step is
[INSTALLER-TUTORIAL.md](INSTALLER-TUTORIAL.md). Since 2026-12-01 `gh` is installed and signed in on
the machine agents work on. An agent bumps the version (`scripts/bump-version.ps1`), leaves the docs
true, and pushes and publishes only when the user asks for it.

## Build

Prerequisites: the webapp built at the current `HERMES_COMMIT` (`scripts/build-hermes-webapp.ps1`,
from PowerShell), Node in `tools/node`.

```powershell
# from the repo root, in PowerShell: both apps, into target\release-build (or -TargetDir)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1
```

The script builds `hermes-native.exe` in release, copies it to `target\native-bundle\`, then runs
Tauri's bundler (`npx @tauri-apps/cli@2 build --config tauri.native.conf.json`; `-TauriCli
<tauri.js>` runs a downloaded CLI). Output:
`<TargetDir>\release\bundle\nsis\Hermes_<version>_x64-setup.exe`. A plain `tauri build`
(without the overlay) still gives an installer with the Tauri app alone; `cargo build` needs
neither the staged native exe nor the overlay.

What `crates/desktop/tauri.conf.json` sets:
- `bundle.targets: ["nsis"]`, `installMode: "currentUser"` (no admin prompt, installs under
  `%LOCALAPPDATA%`), `webviewInstallMode: downloadBootstrapper` (fetches WebView2 if missing).
- `resources`: `../../target/hermes-src/apps/desktop/dist-webapp/` → `webapp/` next to the exe;
  `main.rs` `webapp_dist()` looks there first. If the webapp isn't built, the bundle fails or ships
  without a page — always build it first.
- Icons: `icons/icon.ico` (made by `scripts/make-app-icon.py` from Hermes's `icon-dark.png`).
- `version`: bump it here (and in `crates/desktop/Cargo.toml` to keep them equal) for a new
  release; the file name follows it.

The installed app uses the same data folder as a developer build (`%APPDATA%\hermes-rs`), so an
installed copy and a built copy share settings and sessions on one machine.

### The native app in the installer

`crates/desktop/tauri.native.conf.json` (merged over `tauri.conf.json` for installer builds only)
adds to the bundle: `hermes-native.exe`, `hermes.ico` and `notices\` (`THIRD_PARTY_NOTICES.md`,
the licence texts, Inter's OFL and the two theme licences). The template does the rest, and nothing
of it when `hermes-native.exe` is not in the bundle:

- a Start menu shortcut **Hermes (native)** beside **Hermes** (not for `/NS`; an update does not
  bring back one the user removed, except on the first install that has the native app);
- the AppUserModelID `com.hermes-rs.native` on that shortcut, and
  `HKCU\Software\Classes\AppUserModelId\com.hermes-rs.native` with `DisplayName` = "Hermes",
  so the native app's notifications are headed "Hermes" (the app sets the same id for its process
  and uses it for toasts when `uninstall.exe` lies beside it, `crates/native/src/app_id.rs`);
- before installing or uninstalling it asks to close a running `hermes-native.exe`;
- uninstalling removes the program, the notices, the shortcut and the registry key. The data folder
  (`%APPDATA%\hermes-rs`) is never touched.

An upgrade from an installer without the native app is the ordinary in-place update (same product,
same folder): it adds the new files and the shortcut.

**One app at a time per data folder.** Both apps use `%APPDATA%\hermes-rs` and take
`<data>\app.lock`: the second one to start says "Hermes is already open" and exits.
`hermes-acp.exe` does not take the lock.

**Versions.** The installer shows the Tauri app's version; `hermes-native`'s own package version
appears in the native app's About page. `scripts/bump-version.ps1` sets both (since 0.4.5).

**Custom NSIS template** (`nsis/installer.nsi`, set by `bundle ▸ windows ▸ nsis ▸ template`): the
desktop shortcut is removed from the installer — no "Add desktop shortcut" checkbox on the finish
page, and silent/passive installs don't create one (the Start menu shortcut is unchanged; the
uninstaller still cleans up a leftover desktop shortcut from an older install). The file is
Tauri's own template (copied from `tauri-bundler` at the CLI's version, `tauri-cli-v2.12.4`) with
those pieces taken out. When the Tauri CLI updates, refresh the copy against the new version's
template — a stale one can break the bundle — and re-check the changes still read honestly.

`scripts/build-msi.ps1` and `installer/hermes-rs.wxs` are the old WiX MSI for the frozen GPUI
app; not used for hermes-desktop.

## Smoke test before publishing

You can't run the installer against the user's data. Check what you can:
1. Run the built release exe as your perf instance (`$env:HERMES_PERF_EXE` = the release exe, or
   rely on perf.ps1 picking `target\claude\release`) and run `smoke.mjs` plus a couple of feature
   checks.
2. Confirm the bundle contains the webapp: the NSIS script lists `webapp\index.html`
   (`target/claude/release/nsis/x64/installer.nsi`).
3. Give the user a checklist for installing on the other computer (install, start from the Start
   menu, set up the endpoint, import Hermes sessions, send a prompt).

## What the installer contains

`hermes-desktop.exe` (the app), `hermes-native.exe` (the native app, see above), `webapp\`
(Hermes's frontend), `notices\`, `hermes.ico` and `hermes-acp.exe`, the console
program editors (Zed) start for ACP. Tauri bundles every binary of the package next to the main
one, so `hermes-acp.exe` (`crates/desktop/src/bin/hermes-acp.rs`) needs no setting of its own: a
`tauri build` builds and ships it. (Check: `<TargetDir>\release\nsis\x64\installer.nsi` has a
`File ... hermes-acp.exe` line under "Copy external binaries", and `File` lines for
`hermes-native.exe` and the notices.)

## Publish (a GitHub Release)

```powershell
powershell -File scripts\bump-version.ps1 -Version 0.3.0 -Commit    # the three version numbers
git push
powershell -File scripts\release.ps1 [-Notes notes.md] [-Draft]      # checks, builds, publishes
```

`scripts/release.ps1` refuses to start unless: `gh` is installed and signed in, the working tree is
clean, you are on `main` and it equals `origin/main`, `tauri.conf.json`, `crates/desktop/Cargo.toml`
and `Cargo.lock` carry the same version, and the tag `v<version>` is free. Then it builds the
frontend and the installer into `target\release-build` (`-TargetDir` changes it), writes the
SHA-256 file and runs `gh release create v<version> <installer> <sha256> --target <HEAD>` with
either `-Notes <file>` or GitHub's generated notes. `-DryRun` runs the checks and prints the `gh`
command; `-SkipBuild` publishes an installer that is already built (a rerun after a failed upload).

Notes:
- A release is made from a pushed `main`, so "built from" is always a commit anyone can check out.
- Versions are used once: a mistaken release is edited or deleted on GitHub (delete its tag too:
  `git push origin --delete v<version>`), then the next one gets a new number.
- Binaries live in the release's assets, not in git: the repository stops growing by ~22 MB per
  installer.
- Not done yet: building the release in GitHub Actions on a tag push (would need the Hermes clone at
  `HERMES_COMMIT`, Node, Rust 1.98.1 and the same two build commands), and Tauri's in-app updater.

## Updating Hermes before a release

See [PORTING.md](../PORTING.md#updating-hermes): report, port, patches, prompts, pin, rebuild,
check the missing-call log, check hiding. One commit per Hermes update.
