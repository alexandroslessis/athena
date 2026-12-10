# Renaming the repository to `athena` (for the user; delete this file afterwards)

Phase 9 renamed everything inside the repository. What is left names the repository itself: the
GitHub repository, the local folder and a few things on this machine that point at the folder.
Agents do not do these steps (they touch GitHub and folders outside the repository). Do them in
order, in a PowerShell window that is **not** inside the repository folder (for example from
`C:\Users\alexandros`).

The old names below: the GitHub repository `alexandroslessis/hermes-rs`, the folder
`C:\Users\alexandros\repos\hermes-rs`, its worktrees `hermes-rs-n8` and `hermes-rs-n9`.

## 1. Before you start

1. Merge Phase 9 into `main` first (the orchestrator asks you; `native/p9-athena` must be on
   `main`), and push if you want GitHub to have it before the rename.
2. Close everything that has the folder open: the app if it runs from `target\debug` or
   `target\release`, editors (Zed, VS Code, t3code), terminals, Explorer windows, and any coding
   assistant session started in the folder. A file held open makes the folder rename fail with
   "Access is denied" or "being used by another process".

## 2. Remove the worktrees

The two phase worktrees live beside the repository and are registered in it by path, so remove
them before moving anything (check first that nothing in them is uncommitted: `git -C <path>
status --short` prints nothing):

```powershell
git -C C:\Users\alexandros\repos\hermes-rs worktree list
git -C C:\Users\alexandros\repos\hermes-rs worktree remove C:\Users\alexandros\repos\hermes-rs-n8
git -C C:\Users\alexandros\repos\hermes-rs worktree remove C:\Users\alexandros\repos\hermes-rs-n9
git -C C:\Users\alexandros\repos\hermes-rs worktree prune
```

`worktree remove` refuses a worktree with changes (add `--force` only if you are sure). Their
branches (`native/p8-trial`, `native/p9-athena`) stay; delete them with `git branch -d <name>`
once merged. Each worktree's `target` folder goes with it (several GB).

## 3. Rename the GitHub repository

Either, from inside the repository folder:

```powershell
cd C:\Users\alexandros\repos\hermes-rs
gh repo rename athena
cd C:\Users\alexandros
```

or on github.com: the repository's **Settings** > **General** > **Repository name** > `athena` >
**Rename**. GitHub redirects the old address to the new one (web, clone, fetch and push), but
update the remote anyway so nothing depends on the redirect:

```powershell
git -C C:\Users\alexandros\repos\hermes-rs remote set-url origin https://github.com/alexandroslessis/athena
git -C C:\Users\alexandros\repos\hermes-rs remote -v      # both lines show .../athena
git -C C:\Users\alexandros\repos\hermes-rs fetch          # works without a redirect
```

## 4. Rename the folder

```powershell
Rename-Item C:\Users\alexandros\repos\hermes-rs athena
```

Then open the repository from `C:\Users\alexandros\repos\athena`. Future phase worktrees are
`C:\Users\alexandros\repos\athena-n<N>` (the `checkpoint` skill already says so).

## 5. What else on this machine names the old folder

- **The coding assistant's memory for this project** is kept per folder, in
  `C:\Users\alexandros\.claude\projects\C--Users-alexandros-repos-hermes-rs\` (the folder path
  with `\` and `:` turned into `-`). A session started in the renamed folder uses
  `C--Users-alexandros-repos-athena` and starts with no memory. To keep the notes, rename the old
  folder to `C--Users-alexandros-repos-athena` *before* the first session in the new folder (if
  that folder already exists, copy the old one's `memory` folder into it instead). The
  worktrees' folders there (`C--Users-alexandros-repos-hermes-rs-n8` and `-n9`) can be deleted.
  The memory notes name the old folder in places; that is harmless (they are notes, not paths the
  assistant opens).
- **`target` folders:** the renamed repository's `target` holds absolute paths of the old folder
  in Cargo's fingerprints. Cargo rebuilds what it needs, but the first build is slow and old
  incremental data stays: delete `target` (`Remove-Item -Recurse -Force
  C:\Users\alexandros\repos\athena\target`) for a clean start, or leave it and let Cargo rebuild.
- **Shortcuts, pinned folders and terminal profiles** that point at the old folder (a Start menu
  or taskbar shortcut to `target\release\...`, a Windows Terminal starting directory, Explorer's
  Quick access, an editor's recent projects): point them at the new folder or remove them.
- **Your environment variable for real-model tests:** the repository now reads
  `athena_or_api_key`, not `hermes_rs_or_api_key`. In **Settings** > **System** > **About** >
  **Advanced system settings** > **Environment Variables**, add `athena_or_api_key` with the same
  value under "User variables", then delete `hermes_rs_or_api_key`. Open a new terminal afterwards.
- **The old app and its data**, when you no longer need them (Athena never reads them):
  - uninstall the old app: **Settings** > **Apps** > **Installed apps**, the entry under its old
    name > **Uninstall**;
  - delete its data folder `%APPDATA%\hermes-rs` (copy out any memory notes or skills you want to
    keep first);
  - remove its stored API keys: **Control Panel** > **Credential Manager** > **Windows
    Credentials**, the generic credentials whose names contain the old app's name > **Remove**.

## 6. Afterwards

- `powershell -NoProfile -File scripts/check-names.ps1` in the renamed folder: it passes, and it
  fails once this file is deleted until its line in `scripts/check-names.allow` is removed too
  (an allow entry that allows nothing is an error). Delete both in one commit, with the mention of
  this file in AGENTS.md ("Where things are", the `docs/` row), which `scripts/check-docs.ps1`
  would otherwise report:

  ```powershell
  git rm docs/RENAMING.md
  # remove the docs/RENAMING.md line (and its comment) from scripts/check-names.allow and the
  # RENAMING.md mention from AGENTS.md, then
  git commit -am "Repository renamed to athena"
  ```

  (Or ask a coding assistant session in the renamed folder to do this step.)
