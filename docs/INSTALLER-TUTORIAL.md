# Tutorial: making a release

A step-by-step guide to turning the code on `main` into a GitHub Release with
`Athena_<version>_x64-setup.exe` attached: the file you download and run on any computer to install
or update Athena. All commands are for **PowerShell**, run from the repository folder (for example
`C:\Users\<you>\repos\athena`).

---

## Part 1: one-time setup (the computer that builds and publishes)

1. **Git**, with the repository cloned and your GitHub access working (`git push` must work).
2. **Rust:** install [rustup](https://rustup.rs). The repository pins the Rust version
   (`rust-toolchain.toml`) and rustup downloads it on the first build.
3. **Visual Studio Build Tools** with the "Desktop development with C++" workload and the
   Windows 11 SDK (Rust needs Microsoft's linker on Windows).
4. **The GitHub CLI** (`gh`), signed in as the account that owns the repository:
   ```powershell
   winget install GitHub.cli
   ```
   Close and reopen PowerShell so `gh` is found, then:
   ```powershell
   gh auth login        # GitHub.com > HTTPS > log in with a web browser, follow the prompts
   gh auth status       # should say "Logged in to github.com"
   ```
5. **NSIS**, which builds the installer:
   ```powershell
   winget install NSIS.NSIS
   ```
   The build finds `makensis` on `PATH`, in `Program Files\NSIS` (where winget puts it) or under
   `%LOCALAPPDATA%\tauri\NSIS\`, and says how to install it if it is missing.

## Part 2: make a release

### Step 1: get the code you want to ship

```powershell
git checkout main
git pull
git status           # "nothing to commit, working tree clean"
```

The release is built from the commit you are on, and it must be pushed (the script checks).

### Step 2: raise the version

Every release is a new version (the tag `v0.5.0` can only be used once). One command updates the
places that must agree (`crates/native/Cargo.toml`, `crates/acp/Cargo.toml`, `Cargo.lock`) and
commits it:

```powershell
powershell -NoProfile -File scripts\bump-version.ps1 -Version 0.5.0 -Commit
```

Use `0.5.1` for a small fix, `0.6.0` for a new feature, `1.0.0` when you call it stable.

### Step 3: write the notes in CHANGELOG.md

Add a section at the top of [CHANGELOG.md](../CHANGELOG.md) for the version: what is new in plain
words, one bullet each, and any known limits. Commit it, then push both commits:

```powershell
git add CHANGELOG.md
git commit -m "Changelog for 0.5.0"
git push
```

(`release.ps1 -Notes <file>` takes a Markdown file for the release page; without it GitHub lists
what changed since the last release by itself. Copy the changelog section into a file outside the
repository, such as `C:\temp\notes.md`, if you want the same text there.)

### Step 4: check before publishing

```powershell
powershell -NoProfile -File scripts\release.ps1 -DryRun
```

This runs the checks that need no `gh`, builds nothing, and prints the `gh` command it would run.
It stops with a plain message if something is wrong (see the table below).

### Step 5: build and publish

```powershell
powershell -NoProfile -File scripts\release.ps1 -Notes C:\temp\notes.md
```

(Leave out `-Notes ...` for GitHub's generated list. Add `-Draft` to create the release unpublished
and look at it on github.com first; you publish it with its "Publish release" button.)

What it does, in order: checks `gh` is installed and signed in, the working tree is clean, you are
on `main`, `main` is pushed, the version numbers agree and the tag is free (all before the long
build); builds the release `athena.exe` and `athena-acp.exe` and the installer
(`scripts\build-installer.ps1`, into `target\release-build\installer\`); writes `Athena_<version>_x64-setup.exe.sha256` next to it; creates
the release `v<version>` on your commit with both files attached and prints its address. If the
upload fails after a successful build, fix the cause and rerun with `-SkipBuild`.

### Step 6: try it

1. On the release page, under "Assets", download the installer.
2. Close Athena if it is running, double-click the installer and click through it. It installs for
   your user only (no administrator prompt).
3. Start **Athena** from the Start menu and check: your threads are there, Settings > Providers
   lists your endpoint, a short message gets an answer.

Installing over an existing copy updates it in place. Your settings and threads live in
`%APPDATA%\athena`, outside the install folder, so installing, updating and uninstalling never
touch them.

## Part 3: install it on another computer

The installer puts `athena.exe` (the app) and `athena-acp.exe` (what an editor such as Zed starts to
use Athena; see [acp/ZED.md](acp/ZED.md): `command` is the full path of `athena-acp.exe`, no
arguments) in `%LOCALAPPDATA%\Programs\Athena` for your user, with a Start menu shortcut (and a
desktop shortcut if you tick it on the components page).

Open the repository's **Releases** page on GitHub, pick the newest release and download
`Athena_<version>_x64-setup.exe` under "Assets". Run it. For a private repository, the computer
needs a GitHub login with access to it.

Optional integrity check: download the `.sha256` file too, then in PowerShell
`(Get-FileHash .\Athena_<version>_x64-setup.exe).Hash` should equal the hash in that file (ignore
upper/lower case).

To remove Athena: **Settings** > **Apps** > **Installed apps** > **Athena** > **Uninstall**. It
removes the program, its shortcuts and its registry entries, and keeps `%APPDATA%\athena` (delete
that folder yourself if you want your threads and settings gone too).

## Building the installer without publishing

To try an installer before releasing (or to install a build of your own on this computer):

```powershell
powershell -NoProfile -File scripts\build-installer.ps1
```

It builds the release exes into `target\release-build` (several minutes the first time) and prints
where the installer is: `target\release-build\installer\Athena_<version>_x64-setup.exe`. Nothing
is published.

## If something goes wrong

| Symptom | Fix |
|---|---|
| `release.ps1`: "The GitHub CLI is not installed" or "not signed in" | Part 1, step 4. |
| `release.ps1`: "You are on '...'. Releases are made from main." | `git checkout main`. |
| `release.ps1`: "The working tree has uncommitted changes" | Commit or stash them. |
| `release.ps1`: "main and origin/main differ" | `git push` (or `git pull`); the release is built from what GitHub has. |
| `release.ps1`: "The tag v... already exists" | You already released that version: raise it (Step 2). |
| `release.ps1`: "... disagrees with crates/native/Cargo.toml" or "Cargo.lock disagrees" | Use `scripts\bump-version.ps1`, don't edit the numbers by hand. |
| The build: `linker 'link.exe' not found` | Part 1, step 3 (Visual Studio Build Tools). |
| The build: "Access is denied" writing the exe | A copy of the app built into that same folder is running; close it, or use `-TargetDir` with another folder. |
| `build-installer.ps1`: "NSIS (makensis) was not found" | Part 1, step 5; close and reopen PowerShell after installing. |
| `release.ps1`: "CHANGELOG.md has no '## ...' section" | Step 3. |
| The installer: "Athena is running ... Close it, then click Retry" | Close Athena, and any editor (Zed, t3code) that uses `athena-acp.exe`, then Retry. |
| Windows SmartScreen warns about an unknown publisher | The installer isn't code-signed. Click "More info" > "Run anyway". |
| A release was published with a mistake | On the release's page, "Edit" to fix the notes, or "Delete" it, then also `git push origin --delete v<version>` so the tag is free, and release again (raise the version if you had already told anyone). |
