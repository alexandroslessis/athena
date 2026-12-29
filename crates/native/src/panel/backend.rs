//! The right panel's calls on `athena_core`, one function each (the [`crate::model::Backend`]
//! trait's `diff`, `revert_file`, `turn_base` and `open_in_editor` for the real core, kept out of
//! `model/backend.rs`). They block: the panel calls them from a background task.
//!
//! - **Working tree:** `athena_core::git_review::review_patch` (`git diff HEAD` and the untracked
//!   files as all-added diffs). Revert is `git_review::revert` (`checkout HEAD` then `clean`):
//!   destructive, nothing brings the file back.
//! - **This turn:** `review_patch("lastTurn", base)` with the working tree as it was when the turn
//!   started ([`turn_base`], taken by the thread model: a commit of the uncommitted changes then,
//!   else the commit `HEAD` was at; CP8.4). With no base (a turn from the store)
//!   the working tree's patch is answered with `narrowed` set, and the panel keeps only the files
//!   the turn's edit cards named. No revert here: "back to `HEAD`" would not be "back to before
//!   the turn".
//! - **Branch** (CP8.8): `review_stats("sinceBranch")`: since the merge-base with the default
//!   branch, committed or not, untracked files included. No revert.
//! - **Another folder of the project** (v0.5.16, the Diff tab's folder menu): the same three, of
//!   the repository that folder is in and only what is inside the folder ([`Within`]). The agent's
//!   own folder shows its whole repository, as before there was a menu. The folder is one that
//!   [`project_root`] accepts. The turn's base is of the agent's repository: in another one the
//!   turn is the files its edits named there ([`turn_elsewhere`]).
//! - **Hunk revert:** the core has none (`git_review::revert` is per file); not offered.
//!
//! **Two steps (CP8.8).** The tab asks for the list first ([`read_list`]:
//! `git_review::review_stats`, three `git` calls whatever the number of files, untracked files
//! counted in-process) and for the hunks of the files it opens later ([`read_files`]:
//! `git_review::review_files_patch`, compared with the same target). [`read_diff`] (the whole
//! patch) stays for the tests that compare the two.
//!
//! Paths in a patch are relative to the repository's root, not to the thread's folder (a thread
//! may work in a subfolder); [`repo_root`] is what they are resolved against.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use athena_core::Core;
use athena_core::file_ops;
use athena_core::files;
use athena_core::git::{self, GIT_TIMEOUT};
use athena_core::git_review;
use athena_core::project_path::below;
use athena_core::projects::path_key;

use super::folders::Place;
use super::fs::{self, Refused};
use crate::settings::editor::{Editor, Plan, plan};
use super::data::{
    DiffData, DiffList, DiffRequest, Entry, Revert, Scope, Status, TurnContext, absolute,
    find_program, names_file,
};

/// The thread's folder.
fn session_cwd(core: &Core, session: &str) -> Result<PathBuf, String> {
    let record = core
        .runtime()
        .store()
        .session(session)
        .map_err(|e| format!("{e:#}"))?
        .ok_or_else(|| "That thread no longer exists.".to_string())?;
    Ok(PathBuf::from(record.cwd))
}

/// The folder a diff is about: the one the agent works in, or another of the project's
/// ([`project_root`] says which it may be).
fn diff_root(core: &Core, session: &str, folder: Option<&str>) -> Result<PathBuf, String> {
    match folder {
        None => session_cwd(core, session),
        Some(folder) => root_said(core, &Place::of(session, folder)),
    }
}

/// The part of a repository a list keeps: a folder's path below the top (`web/`), empty for the
/// whole of it. Git says it, so a folder reached through a junction is known.
struct Within(String);

impl Within {
    fn of(folder: &Path) -> Self {
        Self(git::git_line(folder, &["rev-parse", "--show-prefix"]).to_lowercase())
    }

    fn holds(&self, path: &str) -> bool {
        self.0.is_empty() || path.to_lowercase().starts_with(&self.0)
    }

    /// `path` (below the repository's top) as the folder names it, when the folder holds it.
    fn below(&self, path: &str) -> Option<String> {
        self.holds(path)
            .then(|| path.chars().skip(self.0.chars().count()).collect())
    }
}

/// The changed files of the folder the Files tab shows, by their path in its tree (CP12.13):
/// the working tree against `HEAD` with the untracked files, as the Diff tab's "Working tree".
/// Nothing outside a repository. Blocks.
pub fn tree_changes(core: &Core, at: &Place) -> Result<HashMap<String, Status>, String> {
    let folder = root_said(core, at)?;
    let within = Within::of(&folder);
    let keep = |path: &str| within.holds(path);
    let list = stats(&folder, "uncommitted", None, &keep, Revert::None)?;
    Ok(list
        .entries
        .into_iter()
        .filter_map(|entry| Some((within.below(&entry.path)?, entry.status)))
        .collect())
}

/// What the turn is in `folder`, another of the project's than the agent's `own`. In the same
/// repository it is the same turn. In another one its base means nothing, and only the files it
/// edited there count (`src/a.rs` of the agent's folder is not that folder's `src/a.rs`).
fn turn_elsewhere(own: &Path, folder: &Path, turn: &TurnContext) -> TurnContext {
    let (mine, top) = (repo_root(own), repo_root(folder));
    if path_key(&mine.to_string_lossy()) == path_key(&top.to_string_lossy()) {
        return turn.clone();
    }
    let inside = |named: &String| {
        let parts = below(&files::resolve(named, Some(own)), &top)?;
        let parts: Vec<_> = parts.iter().map(|p| p.to_string_lossy()).collect();
        Some(parts.join("/"))
    };
    TurnContext {
        base: None,
        files: turn.files.iter().filter_map(inside).collect(),
    }
}

/// The top of the repository `cwd` is in (`cwd` itself when git does not say).
pub fn repo_root(cwd: &Path) -> PathBuf {
    let top = git::git_line(cwd, &["rev-parse", "--show-toplevel"]);
    if top.is_empty() {
        cwd.to_path_buf()
    } else {
        PathBuf::from(top.replace('/', "\\"))
    }
}

/// What a turn's changes are compared with, read as the turn starts: the working tree as it is
/// now. With uncommitted changes that is a tree of them ([`worktree_snapshot`]: the tracked files
/// as they are, staged or not), else the commit `HEAD` is at. Comparing with `HEAD` alone counted
/// every change made before the turn as the turn's (CP8.4, finding 30: a turn that edited nothing
/// showed the working tree's changed files). `None`: not a repository, or nothing to compare with.
pub fn turn_base(core: &Core, session: &str) -> Option<String> {
    let cwd = session_cwd(core, session).ok()?;
    base_of(&cwd)
}

/// [`turn_base`] for a folder: what `NativeHooks::starting` takes just before a turn starts, so
/// the turn's first edit can never be in it (read after `TurnStarted`, it raced with that edit).
pub fn base_of(cwd: &Path) -> Option<String> {
    if !cwd.is_dir() {
        return None;
    }
    let head = git_limited(cwd, &["rev-parse", "HEAD", "HEAD^{tree}"], None);
    let mut head = head.as_deref().unwrap_or("").lines().map(str::trim);
    let (commit, tree) = (head.next().filter(|s| !s.is_empty()), head.next());
    match worktree_snapshot(cwd) {
        // Nothing uncommitted: `HEAD` itself (what the card compared with before CP8.4).
        Some(snapshot) if Some(snapshot.as_str()) == tree => commit.map(str::to_string),
        Some(snapshot) => Some(snapshot),
        None => commit.map(str::to_string),
    }
}

/// How long each `git` of [`worktree_snapshot`] may take: it runs before every turn, which waits
/// for it, so a huge repository or a hung `fsmonitor` costs at most this (then the turn compares
/// with `HEAD`). It took about 0.2 s on this repository (2026-12-02).
pub const SNAPSHOT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// A tree of the working tree's tracked files as they are now (staged or not; untracked files are
/// not in it), made in a private copy of the index (`GIT_INDEX_FILE`): `git add -u` then `git
/// write-tree`. Nothing the user has changes: not the folder, not the index (not even its stat
/// cache: `git stash create`, used first, rewrote it and took `index.lock`, which a time-limit
/// kill would have left behind), not the stash list, no ref. What it leaves is loose objects no
/// ref points to (the changed files' blobs and their trees), which git's own `gc` removes. Works
/// with no commit yet, in a merge with conflicts (the copy resolves them as the files are) and in
/// a worktree. `None` when git cannot.
pub fn worktree_snapshot(cwd: &Path) -> Option<String> {
    let index = git_limited(cwd, &["rev-parse", "--git-path", "index"], None)?;
    let index = cwd.join(index.trim().replace('/', "\\"));
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let copy = std::env::temp_dir().join(format!(
        "athena-turn-base-{}-{}.index",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    // No index yet (a new repository): an empty one.
    if index.is_file() && std::fs::copy(&index, &copy).is_err() {
        return None;
    }
    let tree = git_limited(cwd, &["add", "-u"], Some(&copy))
        .and_then(|_| git_limited(cwd, &["write-tree"], Some(&copy)));
    let _ = std::fs::remove_file(&copy);
    let mut lock = copy.into_os_string();
    lock.push(".lock");
    let _ = std::fs::remove_file(lock);
    tree.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// `git args` in `cwd` within [`SNAPSHOT_TIMEOUT`], on the index `index` when given: its output
/// when it succeeded.
fn git_limited(cwd: &Path, args: &[&str], index: Option<&Path>) -> Option<String> {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    match git::run_limited(&mut command, SNAPSHOT_TIMEOUT) {
        git::Ran::Exited(true, out, _) => Some(out),
        git::Ran::TimedOut => {
            tracing::warn!("git {} took over {SNAPSHOT_TIMEOUT:?}: the turn compares with HEAD", args.join(" "));
            None
        }
        _ => None,
    }
}

/// The diff of `request.scope` as a patch.
pub fn read_diff(core: &Core, request: &DiffRequest) -> Result<DiffData, String> {
    let cwd = diff_root(core, &request.session, request.folder.as_deref())?;
    if !cwd.is_dir() {
        return Ok(DiffData {
            note: Some("The thread's folder no longer exists.".to_string()),
            ..DiffData::default()
        });
    }
    match request.scope {
        Scope::WorkingTree => tree(&cwd, Revert::ToHead),
        // The two steps at once: every file's hunks since the branch left its trunk.
        Scope::Branch => {
            let list = read_list(core, request)?;
            let patch = read_files(core, request, &list, &list.entries)?;
            Ok(DiffData {
                patch,
                note: list.note,
                skipped: list.skipped,
                revert: Revert::None,
                narrowed: false,
            })
        }
        Scope::Turn => match &request.turn.base {
            Some(base) => match git_review::review_patch(&cwd, "lastTurn", Some(base)) {
                Ok(patch) => Ok(from_patch(&cwd, patch, Revert::None, false)),
                // The base is gone (history rewritten, the repository replaced): what the
                // working tree has, narrowed to the turn's own files.
                Err(_) => narrowed(&cwd, request),
            },
            None => narrowed(&cwd, request),
        },
    }
}

fn tree(cwd: &Path, revert: Revert) -> Result<DiffData, String> {
    let patch = git_review::review_patch(cwd, "uncommitted", None)?;
    Ok(from_patch(cwd, patch, revert, false))
}

/// The working tree's patch for a turn whose base commit is not known.
fn narrowed(cwd: &Path, request: &DiffRequest) -> Result<DiffData, String> {
    let mut data = tree(cwd, Revert::None)?;
    data.narrowed = true;
    if request.turn.files.is_empty() {
        data.patch.clear();
        data.note = Some("No edits of the latest turn are known.".to_string());
    } else {
        data.note = Some(
            "Showing the working tree's changes to the files the latest turn edited.".to_string(),
        );
    }
    Ok(data)
}

fn from_patch(
    cwd: &Path,
    patch: git_review::ReviewPatch,
    revert: Revert,
    narrowed: bool,
) -> DiffData {
    let note = (patch.patch.trim().is_empty() && git::repo_status(cwd).is_none())
        .then(|| "This folder is not a git repository.".to_string());
    DiffData {
        patch: patch.patch,
        note,
        skipped: patch.untracked_skipped,
        revert,
        narrowed,
    }
}

/// The changed files of `request.scope` with their counts and no hunks (see the module's "Two
/// steps").
pub fn read_list(core: &Core, request: &DiffRequest) -> Result<DiffList, String> {
    let cwd = diff_root(core, &request.session, request.folder.as_deref())?;
    if !cwd.is_dir() {
        return Ok(DiffList {
            note: Some("The thread's folder no longer exists.".to_string()),
            ..DiffList::default()
        });
    }
    if request.folder.is_none() {
        return list_of(&cwd, request, &Within(String::new()));
    }
    let within = Within::of(&cwd);
    let mut request = request.clone();
    if request.scope == Scope::Turn {
        let own = session_cwd(core, &request.session)?;
        request.turn = turn_elsewhere(&own, &cwd, &request.turn);
    }
    let mut list = list_of(&cwd, &request, &within)?;
    // A file moved out of the folder is one of its changes too.
    list.retain(|e| within.holds(&e.path) || e.original.as_deref().is_some_and(|o| within.holds(o)));
    Ok(list)
}

/// [`read_list`] in the folder `cwd`; of the untracked files only those `within`.
fn list_of(cwd: &Path, request: &DiffRequest, within: &Within) -> Result<DiffList, String> {
    let inside = |path: &str| within.holds(path);
    match request.scope {
        Scope::WorkingTree => stats(cwd, "uncommitted", None, &inside, Revert::ToHead),
        Scope::Branch => {
            let mut list = stats(cwd, "sinceBranch", None, &inside, Revert::None)?;
            if list.target.is_none() && list.note.is_none() {
                list.note = Some(
                    "No default branch to compare with (origin/HEAD, main or master).".to_string(),
                );
            }
            Ok(list)
        }
        Scope::Turn => match &request.turn.base {
            Some(base) => {
                // An untracked file counts when the turn's edits named it (one that was already
                // there is not the turn's), and is never read otherwise.
                let named = &request.turn.files;
                let keep =
                    |path: &str| within.holds(path) && named.iter().any(|n| names_file(n, path));
                match stats(cwd, "lastTurn", Some(base), &keep, Revert::None) {
                    Ok(list) if list.target.is_some() => Ok(list),
                    // The base is gone (history rewritten, the repository replaced).
                    _ => narrowed_list(cwd, request),
                }
            }
            None => narrowed_list(cwd, request),
        },
    }
}

/// The working tree's list, which the header and the details card count from too
/// (`model::backend::git_state`).
#[cfg(test)]
pub(crate) fn working_tree(cwd: &Path) -> Result<DiffList, String> {
    stats(cwd, "uncommitted", None, &|_| true, Revert::None)
}

/// `review_stats` as the tab's list.
fn stats(
    cwd: &Path,
    scope: &str,
    base: Option<&str>,
    keep: &dyn Fn(&str) -> bool,
    revert: Revert,
) -> Result<DiffList, String> {
    match git_review::review_stats(cwd, scope, base, keep)? {
        Some(stats) => Ok(DiffList {
            entries: stats.files.into_iter().map(entry_of).collect(),
            skipped: stats.untracked_skipped,
            revert,
            target: Some(stats.target),
            top: Some(stats.top),
            ..DiffList::default()
        }),
        None => Ok(DiffList {
            note: git::repo_status(cwd)
                .is_none()
                .then(|| "This folder is not a git repository.".to_string()),
            revert,
            ..DiffList::default()
        }),
    }
}

/// The working tree's list for a turn whose base is not known, narrowed to the files the turn's
/// edits named.
fn narrowed_list(cwd: &Path, request: &DiffRequest) -> Result<DiffList, String> {
    let named = &request.turn.files;
    if named.is_empty() {
        return Ok(DiffList {
            narrowed: true,
            note: Some(
                match request.folder {
                    None => "No edits of the latest turn are known.",
                    Some(_) => "The latest turn edited no file of this folder.",
                }
                .to_string(),
            ),
            ..DiffList::default()
        });
    }
    let keep = |path: &str| named.iter().any(|n| names_file(n, path));
    let mut list = stats(cwd, "uncommitted", None, &keep, Revert::None)?;
    list.retain(|e| keep(&e.path) || e.original.as_deref().is_some_and(keep));
    list.narrowed = true;
    list.note =
        Some("Showing the working tree's changes to the files the latest turn edited.".to_string());
    Ok(list)
}

fn entry_of(stat: git_review::ChangeStat) -> Entry {
    Entry {
        status: match stat.status {
            'A' => Status::Added,
            'D' => Status::Deleted,
            'R' => Status::Renamed,
            'C' => Status::Copied,
            'U' => Status::Conflicted,
            _ => Status::Modified,
        },
        path: stat.path,
        original: stat.original,
        added: stat.added as usize,
        removed: stat.removed as usize,
        binary: stat.binary,
        truncated: false,
        untracked: stat.untracked,
        size: stat.size,
    }
}

/// The hunks of `files`, compared with what `list` was read against.
pub fn read_files(
    core: &Core,
    request: &DiffRequest,
    list: &DiffList,
    files: &[Entry],
) -> Result<String, String> {
    if let (Some(top), Some(target)) = (&list.top, &list.target) {
        let asked: Vec<git_review::PatchFile> = files
            .iter()
            .map(|f| git_review::PatchFile {
                path: f.path.clone(),
                original: f.original.clone(),
                untracked: f.untracked,
            })
            .collect();
        return git_review::review_files_patch(top, target, &asked);
    }
    // A list that came whole (this thread's): its sections again.
    let whole = DiffList::from_data(read_diff(core, request)?);
    Ok(files
        .iter()
        .filter_map(|f| whole.sections.get(&f.path).cloned())
        .collect())
}

/// `path` as a git pathspec that means that file from the repository's top.
fn pathspec(path: &str) -> String {
    format!(":(top,literal){path}")
}

/// Whether the file `path` names is still what the user was shown: it is still among git's
/// changes, and (when the diff named its blob) its content is still that blob. A diff read
/// earlier and a file changed since (the agent, an editor) must not be discarded unseen.
fn still_as_shown(cwd: &Path, path: &str, seen: Option<&str>) -> Result<(), String> {
    let spec = pathspec(path);
    let (_, listed) = git::git_timed(
        cwd,
        &["status", "--porcelain", "--untracked-files=all", "--", &spec],
        GIT_TIMEOUT,
    )?;
    if listed.trim().is_empty() {
        return Err(format!(
            "{path} has no changes to revert now (the list was out of date); nothing was done."
        ));
    }
    let Some(seen) = seen else {
        return Ok(());
    };
    let file = absolute(&repo_root(cwd), path);
    let now = if file.is_file() {
        let name = file.to_string_lossy().into_owned();
        match git::git_timed(cwd, &["hash-object", "--", &name], GIT_TIMEOUT)? {
            (true, out) => out.trim().to_string(),
            (false, _) => return Err(format!("{path} could not be read; nothing was done.")),
        }
    } else if file.exists() {
        // A folder (a nested repository, a submodule): not a file this panel reverts.
        return Err(format!("{path} is not a file; nothing was done."));
    } else {
        "0".repeat(40)
    };
    if now.starts_with(seen) {
        Ok(())
    } else {
        Err(format!(
            "{path} changed after the diff was read; look at it again before reverting. Nothing was done."
        ))
    }
}

/// Puts a changed file back, as the request's scope allows. `seen`: the file's blob id as the
/// shown diff named it ([`super::data::blob_of`]).
pub fn revert(
    core: &Core,
    request: &DiffRequest,
    path: &str,
    seen: Option<&str>,
) -> Result<(), String> {
    match request.scope {
        Scope::WorkingTree => {
            let cwd = diff_root(core, &request.session, request.folder.as_deref())?;
            let spec = pathspec(path);
            still_as_shown(&cwd, path, seen)?;
            git_review::revert(&cwd, Some(&spec))?;
            // `revert` does not say whether it worked: ask git whether the file still differs.
            let (_, left) =
                git::git_timed(&cwd, &["status", "--porcelain", "--", &spec], GIT_TIMEOUT)?;
            if left.trim().is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "{path} could not be reverted (it is still changed)."
                ))
            }
        }
        Scope::Turn => Err("A file cannot be reverted from the turn's diff.".to_string()),
        Scope::Branch => Err("A file cannot be reverted from the branch's diff.".to_string()),
    }
}

/// Opens `path` (as the diff of `folder` names it) at `line`: in the user's editor (Settings ▸ General) or,
/// with Automatic, the first editor found on this machine (`athena_core::editors`), else with the
/// system's default program (`athena_core::open_file`, which shows an executable in Explorer
/// instead of running it). The name of what opened it.
pub fn open_in_editor(
    core: &Core,
    session: &str,
    folder: Option<&str>,
    path: &str,
    line: Option<u32>,
    editor: &Editor,
) -> Result<String, String> {
    let cwd = diff_root(core, session, folder)?;
    // A diff's path is relative and inside the repository; anything else is not opened.
    let relative = Path::new(path);
    if relative.is_absolute()
        || relative.has_root()
        || relative
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(format!("{path} is not a file of this repository."));
    }
    let file = absolute(&repo_root(&cwd), path);
    if !file.is_file() {
        return Err(format!("{} does not exist.", file.display()));
    }
    launch_editor(core, &file, line, editor)
}

/// Opens the thread's folder in the editor (the details card's "Open in": an editor takes the
/// folder as a project, the system's default shows it in Explorer); the name of what opened it.
pub fn open_folder(core: &Core, session: &str, editor: &Editor) -> Result<String, String> {
    let cwd = session_cwd(core, session)?;
    if cwd.as_os_str().is_empty() || !cwd.is_dir() {
        return Err(format!("The folder {} is not on disk.", cwd.display()));
    }
    launch_editor(core, &cwd, None, editor)
}

/// [`open_folder`] for a folder that has no thread yet (the new-thread screen, CP12.10).
pub fn open_project_folder(core: &Core, folder: &Path, editor: &Editor) -> Result<String, String> {
    if !folder.is_dir() {
        return Err(format!("The folder {} is not on disk.", folder.display()));
    }
    launch_editor(core, folder, None, editor)
}

/// Pushes the thread's branch to the upstream it has (`athena_core::git_review::push_upstream`:
/// that branch alone, never forced, no tags, no new upstream, no prompt, a time limit). What
/// happened, as a sentence; git's refusal (credentials in URLs masked) otherwise.
pub fn push(core: &Core, session: &str) -> Result<String, String> {
    let cwd = session_cwd(core, session)?;
    if cwd.as_os_str().is_empty() || !cwd.is_dir() {
        return Err(format!("The folder {} is not on disk.", cwd.display()));
    }
    git_review::push_upstream(&cwd)
}

/// Starts the editor on `file` (see [`open_in_editor`]); the name of what opened it. The editors
/// found are the core's list of this session (looked for once, again when the menu opens).
fn launch_editor(
    core: &Core,
    file: &Path,
    line: Option<u32>,
    editor: &Editor,
) -> Result<String, String> {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let find = |name: &str| find_program(&path_var, name);
    let installed = core.editors(false);
    if let Plan::Run(command) = plan(editor, &installed, &find, file, line)? {
        use std::os::windows::process::CommandExt as _;
        Command::new(&command.program)
            .args(&command.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(git::CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("{} did not start: {e}", command.editor))?;
        return Ok(command.editor);
    }
    let plan = athena_core::open_file::plan(&file.to_string_lossy())?;
    athena_core::open_file::run(&plan)?;
    Ok("the default app".to_string())
}

// --- the Files tab --------------------------------------------------------------------------------

/// **The one place that answers "which folder"** (CP11.15): the folder of `at`, which the Files
/// tab's paths are inside of (and the Diff tab's, when it is not the agent's own). It accepts only the folders of the thread's project and the thread's
/// own (`Core::thread_folders`), whatever `at` asks for: a
/// folder named in `native-ui.json`, or one taken out of the project since it was shown, is
/// refused, never swapped for another, so a write cannot land where it was not asked for.
fn project_root(core: &Core, at: &Place) -> Result<PathBuf, Refused> {
    // The app's own data folder is never shown, even in a project that holds it.
    fs::keep_out(core.data_dir());
    let folders = core
        .thread_folders(&at.session)
        .map_err(|e| Refused::Unreadable(format!("{e:#}")))?;
    let folder = match &at.folder {
        None => folders.start(),
        Some(asked) => folders.find(asked),
    };
    let Some(folder) = folder else {
        return Err(Refused::NotInProject);
    };
    let folder = PathBuf::from(folder);
    if folder.is_dir() {
        Ok(folder)
    } else {
        Err(Refused::NoFolder)
    }
}

/// [`project_root`] for the calls that answer with a sentence.
fn root_said(core: &Core, at: &Place) -> Result<PathBuf, String> {
    project_root(core, at).map_err(|r| r.message())
}

/// Which of the thread's folders holds the file `path` names (absolute), by the view's own rules
/// ([`fs::locate`]: a folder reached through a junction is known by both spellings, and a path
/// outside is refused before the disk is asked); the deepest of nested ones.
pub fn project_folder_of(core: &Core, session: &str, path: &str) -> Option<String> {
    let folders = core.thread_folders(session).ok()?;
    folders
        .list
        .into_iter()
        .filter_map(|folder| {
            let root = project_root(core, &Place::of(session, &folder)).ok()?;
            let rel = fs::locate(&root, path).ok()?.rel;
            Some((rel.len(), folder))
        })
        .min_by_key(|(len, _)| *len)
        .map(|(_, folder)| folder)
}

/// A folder's entries (see [`fs::list_dir`]).
pub fn project_list(
    core: &Core,
    at: &Place,
    dir: &str,
    inherit_ignored: bool,
) -> Result<fs::Listing, Refused> {
    fs::list_dir(&project_root(core, at)?, dir, inherit_ignored)
}

/// One file read and classified (see [`fs::read_file`]).
pub fn project_read(core: &Core, at: &Place, path: &str) -> Result<fs::FileRead, Refused> {
    fs::read_file(&project_root(core, at)?, path)
}

/// A file of the shown folder, whole, for the clipboard (see [`fs::copy_file`]).
pub fn project_copy(core: &Core, at: &Place, path: &str) -> Result<fs::Copied, String> {
    fs::copy_file(&root_said(core, at)?, path)
}

/// The finder's index (see [`fs::index_files`]).
pub fn project_index(
    core: &Core,
    at: &Place,
    emit: &mut dyn FnMut(Vec<String>) -> bool,
) -> Result<fs::IndexSummary, Refused> {
    fs::index_files(&project_root(core, at)?, fs::INDEX_LIMIT, emit)
}

/// Opens a file of the shown folder in the editor. The same rules as the view (inside the
/// folder, no credentials, no link out), then [`launch_editor`]: the default-app fallback shows an
/// executable in Explorer and never runs it.
pub fn project_open(
    core: &Core,
    at: &Place,
    path: &str,
    line: Option<u32>,
    editor: &Editor,
) -> Result<String, String> {
    let root = root_said(core, at)?;
    let file = fs::locate_file(&root, path).map_err(|r| r.message())?;
    launch_editor(core, &fs::plain(&file.abs), line, editor)
}

/// The absolute path of `path` in the shown folder, for "Copy path" (the same rules as the
/// view: inside the folder, no credentials, no link out).
pub fn project_abs(core: &Core, at: &Place, path: &str) -> Result<String, String> {
    let root = root_said(core, at)?;
    let found = fs::locate(&root, path).map_err(|r| r.message())?;
    Ok(fs::plain(&found.abs).to_string_lossy().into_owned())
}

// The writes (CP10.11) are `athena_core::file_ops`', in the folder `project_root` answers.

/// A new empty file, or a folder, `name` in the folder `dir`; its path.
pub fn project_new(
    core: &Core,
    at: &Place,
    dir: &str,
    name: &str,
    folder: bool,
) -> Result<String, String> {
    let root = root_said(core, at)?;
    let made = if folder {
        file_ops::new_folder(&root, dir, name)
    } else {
        file_ops::new_file(&root, dir, name)
    };
    made.map_err(|e| e.message())
}

/// Renames `path` to `name`; its new path.
pub fn project_rename(core: &Core, at: &Place, path: &str, name: &str) -> Result<String, String> {
    file_ops::rename(&root_said(core, at)?, path, name).map_err(|e| e.message())
}

/// Pastes `items` into `dest` (copied, or moved when `cut`); the new paths.
pub fn project_paste(
    core: &Core,
    at: &Place,
    items: &[String],
    dest: &str,
    cut: bool,
) -> Result<Vec<String>, String> {
    file_ops::paste(&root_said(core, at)?, items, dest, cut).map_err(|e| e.message())
}

/// A copy of `path` beside it; its path.
pub fn project_duplicate(core: &Core, at: &Place, path: &str) -> Result<String, String> {
    file_ops::duplicate(&root_said(core, at)?, path).map_err(|e| e.message())
}

/// Moves `path` to the Recycle Bin.
pub fn project_delete(core: &Core, at: &Place, path: &str) -> Result<(), String> {
    file_ops::delete(&root_said(core, at)?, path).map_err(|e| e.message())
}

/// Shows `path` in Explorer (selected in its folder; a folder opens), by the view's rules.
pub fn project_reveal(core: &Core, at: &Place, path: &str) -> Result<(), String> {
    let root = root_said(core, at)?;
    let at = fs::locate(&root, path).map_err(|r| r.message())?;
    let target = fs::plain(&at.abs);
    // A folder opens in Explorer; anything else is shown selected in its folder.
    let plan = if target.is_dir() {
        athena_core::open_file::plan(&target.to_string_lossy())?
    } else {
        athena_core::open_file::reveal_plan(&target.to_string_lossy())?
    };
    athena_core::open_file::run(&plan)
}

/// "Open in default app": `path` of the shown folder opened with what Windows associates with
/// it (`athena_core::open_file::open_default`), by the view's rules. Blocks.
pub fn project_open_default(core: &Core, at: &Place, path: &str) -> Result<(), String> {
    let root = root_said(core, at)?;
    open_default_in(&root, path, athena_core::open_file::system_open)
}

/// [`project_open_default`] below `root`, with the opener given (the tests').
pub(crate) fn open_default_in(
    root: &std::path::Path,
    path: &str,
    opener: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    let at = fs::locate(root, path).map_err(|r| r.message())?;
    athena_core::open_file::open_default(&fs::plain(&at.abs), opener)
}
