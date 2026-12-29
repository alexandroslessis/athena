//! The diff over a real `athena_core::Core` and temporary git repositories (made with `git init`
//! in `athena_testdir` folders, a local identity, no network, nothing of the user's): the three
//! scopes' patches parse into the right files (modified, renamed, deleted, binary, untracked),
//! a revert really restores or removes the file on disk and only after its confirmation, a
//! thread in a subfolder of the repository, the missing-file and no-repository answers; and the
//! whole path the user takes: the mock provider's agent edits files in a repository (an edit
//! card, a new file, a change made by a terminal command), the turn footer lists them from git,
//! and the diff tab shows them.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, HeadlessAppContext, px, size};
use athena_core::Core;
use athena_runtime::RuntimeConfig;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::data::{DiffRequest, Revert, Scope, TurnContext, parse_patch};
use super::folders::Place;
use crate::model::{AppModel, Backend, CoreBackend, Selection};
use crate::testing::{draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::thread::model::RowKind;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

pub(super) fn git(cwd: &Path, args: &[&str]) -> String {
    let (ok, out) = athena_core::git::git(cwd, args);
    assert!(ok, "git {args:?} failed in {}", cwd.display());
    out
}

fn lines(n: usize) -> String {
    (1..=n).map(|n| format!("line {n}\n")).collect()
}

/// A repository with one commit of five files and a subfolder.
fn make_repo(repo: &Path) {
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.email", "test@example.com"]);
    git(repo, &["config", "user.name", "Test"]);
    git(repo, &["config", "core.autocrlf", "false"]);
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    std::fs::write(repo.join("b.txt"), "b1\n").unwrap();
    std::fs::write(repo.join("old.txt"), lines(20)).unwrap();
    std::fs::write(repo.join("gone.txt"), "bye\n").unwrap();
    std::fs::write(repo.join("logo.bin"), [0u8, 1, 2, 3]).unwrap();
    std::fs::create_dir(repo.join("sub")).unwrap();
    std::fs::write(repo.join("sub").join("x.txt"), "x\n").unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "first"]);
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

/// A core on a temporary data folder with a session whose folder is `cwd`.
pub(super) struct CoreWorld {
    pub(super) backend: Arc<CoreBackend>,
    pub(super) core: Arc<Core>,
    pub(super) session: String,
    // Drop order: the core, then the runtime that ran it, then the folders.
    _runtime: tokio::runtime::Runtime,
    _data: athena_testdir::TestDir,
}

pub(super) fn core_world(cwd: &Path, base_url: &str) -> CoreWorld {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = athena_testdir::tempdir().unwrap();
    std::fs::write(
        data.path().join("config.json"),
        json!({
            "providers": [{
                "id": "mock", "name": "Mock endpoint",
                "base_url": base_url,
                "models": ["mock"], "discover_models": false
            }],
            "provider": "mock", "model": "mock"
        })
        .to_string(),
    )
    .unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = runtime
        .block_on(async { Core::new(config, tokio::runtime::Handle::current()) })
        .unwrap();
    let provider = athena_runtime::ProviderConfig {
        id: "mock".into(),
        base_url: base_url.to_string(),
        api_key: Some("key".into()),
    };
    let (record, _) = core
        .create_session(athena_core::NewSession {
            provider,
            model: "mock".into(),
            cwd: cwd.to_path_buf(),
            title: Some("Diff".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    CoreWorld {
        backend: Arc::new(CoreBackend::new(core.clone())),
        core,
        session: record.id,
        _runtime: runtime,
        _data: data,
    }
}

fn request(world: &CoreWorld, scope: Scope, base: Option<&str>, files: &[&str]) -> DiffRequest {
    DiffRequest {
        session: world.session.clone(),
        folder: None,
        scope,
        turn: TurnContext {
            base: base.map(str::to_string),
            files: files.iter().map(|f| f.to_string()).collect(),
        },
    }
}

fn letters(patch: &str) -> Vec<(String, char)> {
    parse_patch(patch)
        .entries
        .iter()
        .map(|e| (e.path.clone(), e.status.letter()))
        .collect()
}

#[core::prelude::v1::test]
fn the_three_scopes_read_a_real_repository() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    let w = core_world(repo.path(), "http://127.0.0.1:9/v1");
    let before = w.backend.turn_base(&w.session).expect("a commit");
    assert_eq!(before, git(repo.path(), &["rev-parse", "HEAD"]).trim());

    // Working-tree edits of every kind.
    git(repo.path(), &["mv", "old.txt", "new name.txt"]);
    std::fs::write(
        repo.path().join("new name.txt"),
        lines(20).replace("line 3\n", "line three\n"),
    )
    .unwrap();
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    std::fs::write(repo.path().join("logo.bin"), [0u8, 9, 9, 9]).unwrap();
    std::fs::write(repo.path().join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(repo.path().join("brand new.txt"), "x\ny\n").unwrap();

    let tree = w
        .backend
        .diff(&request(&w, Scope::WorkingTree, None, &[]))
        .unwrap();
    assert_eq!(tree.revert, Revert::ToHead);
    assert!(!tree.narrowed && tree.note.is_none());
    let parsed = parse_patch(&tree.patch);
    assert!(parsed.unreadable.is_empty(), "{:?}", parsed.unreadable);
    let kinds = letters(&tree.patch);
    assert_eq!(
        kinds,
        vec![
            ("a.txt".to_string(), 'M'),
            ("brand new.txt".to_string(), 'A'),
            ("gone.txt".to_string(), 'D'),
            ("logo.bin".to_string(), 'M'),
            ("new name.txt".to_string(), 'R'),
        ]
    );
    let entry = |name: &str| {
        parsed
            .entries
            .iter()
            .find(|e| e.path == name)
            .unwrap()
            .clone()
    };
    assert_eq!((entry("a.txt").added, entry("a.txt").removed), (1, 0));
    assert!(entry("logo.bin").binary);
    assert_eq!(entry("new name.txt").original.as_deref(), Some("old.txt"));
    assert_eq!(entry("brand new.txt").added, 2);

    // This turn, from the commit it began at: the same files, nothing committed since.
    let turn = w
        .backend
        .diff(&request(&w, Scope::Turn, Some(&before), &[]))
        .unwrap();
    assert_eq!(turn.revert, Revert::None, "no revert from the turn's diff");
    assert_eq!(letters(&turn.patch), kinds);
    // The turn commits and edits once more: its diff keeps the commit, the tree has only the edit.
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-q", "-m", "turn"]);
    std::fs::write(repo.path().join("b.txt"), "b1\nb2\n").unwrap();
    let turn = w
        .backend
        .diff(&request(&w, Scope::Turn, Some(&before), &[]))
        .unwrap();
    assert_eq!(letters(&turn.patch).len(), 6, "{:?}", letters(&turn.patch));
    let tree = w
        .backend
        .diff(&request(&w, Scope::WorkingTree, None, &[]))
        .unwrap();
    assert_eq!(letters(&tree.patch), [("b.txt".to_string(), 'M')]);

    // A turn whose base is not known: the working tree, narrowed to what the turn's cards named;
    // with nothing named, no file and a note.
    let narrowed = w
        .backend
        .diff(&request(&w, Scope::Turn, None, &["b.txt"]))
        .unwrap();
    assert!(narrowed.narrowed && narrowed.revert == Revert::None);
    assert_eq!(letters(&narrowed.patch), [("b.txt".to_string(), 'M')]);
    let nothing = w
        .backend
        .diff(&request(&w, Scope::Turn, None, &[]))
        .unwrap();
    assert!(nothing.patch.is_empty() && nothing.note.is_some());
    // A base that is gone (history rewritten): the narrowed working tree, not an error.
    let gone = w
        .backend
        .diff(&request(
            &w,
            Scope::Turn,
            Some("deadbeefdeadbeef"),
            &["b.txt"],
        ))
        .unwrap();
    assert!(gone.narrowed);
}

/// CP8.4, finding 30: a turn in a folder that already had uncommitted changes. Its base is a
/// commit of the working tree as it was (not `HEAD`), so the turn's diff holds only what changed
/// since; making that commit changes nothing in the folder, the index or the stash list.
#[core::prelude::v1::test]
fn a_turn_in_a_folder_with_uncommitted_changes_counts_only_its_own() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    let w = core_world(repo.path(), "http://127.0.0.1:9/v1");
    std::fs::write(repo.path().join("a.txt"), "one\nbefore the turn\n").unwrap();
    git(repo.path(), &["add", "a.txt"]);
    std::fs::write(repo.path().join("a.txt"), "one\nbefore the turn\nand unstaged\n").unwrap();
    std::fs::write(repo.path().join("pre.txt"), "untracked before\n").unwrap();
    let status = git(repo.path(), &["status", "--porcelain"]);
    let head = git(repo.path(), &["rev-parse", "HEAD"]).trim().to_string();

    let index = std::fs::read(repo.path().join(".git").join("index")).unwrap();
    let base = w.backend.turn_base(&w.session).expect("a base");
    assert_ne!(base, head, "a snapshot of the uncommitted changes, not HEAD");
    assert_eq!(git(repo.path(), &["status", "--porcelain"]), status, "nothing moved");
    // The index is not rewritten (not even its stat cache: `git stash create` did, under
    // `index.lock`), and nothing is left in the temp folder.
    assert_eq!(std::fs::read(repo.path().join(".git").join("index")).unwrap(), index);
    assert!(!repo.path().join(".git").join("index.lock").exists());
    assert_eq!(git(repo.path(), &["stash", "list"]), "", "no stash entry");
    assert_eq!(git(repo.path(), &["rev-parse", "HEAD"]).trim(), head);

    // A turn that changed nothing: no file of its own (the untracked file was already there).
    let turn = w
        .backend
        .diff(&request(&w, Scope::Turn, Some(&base), &[]))
        .unwrap();
    let entries = parse_patch(&turn.patch).entries;
    assert!(
        super::data::merge_turn_files(&[], &entries).is_empty(),
        "{:?}",
        letters(&turn.patch)
    );
    // A turn that changes b.txt and a.txt again: those, with a.txt's new line only.
    std::fs::write(repo.path().join("b.txt"), "b1\nb2\n").unwrap();
    std::fs::write(
        repo.path().join("a.txt"),
        "one\nbefore the turn\nand unstaged\nby the turn\n",
    )
    .unwrap();
    let turn = w
        .backend
        .diff(&request(&w, Scope::Turn, Some(&base), &[]))
        .unwrap();
    let entries = parse_patch(&turn.patch).entries;
    let files: Vec<(String, u32, u32)> = super::data::merge_turn_files(&[], &entries)
        .into_iter()
        .map(|f| (f.path, f.additions, f.deletions))
        .collect();
    assert_eq!(
        files,
        [("a.txt".to_string(), 1, 0), ("b.txt".to_string(), 1, 0)]
    );
    // A clean folder: the base is HEAD itself.
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-q", "-m", "all"]);
    let head = git(repo.path(), &["rev-parse", "HEAD"]).trim().to_string();
    assert_eq!(w.backend.turn_base(&w.session), Some(head));
}

/// The turn's base where `git stash create` had none: a repository with no commit yet (its staged
/// files are the base) and one in the middle of a merge with a conflict (the conflicted file as it
/// is). The turn's diff then names only what the turn changed.
#[core::prelude::v1::test]
fn a_turn_base_is_taken_with_no_commit_yet_and_in_a_conflicted_merge() {
    use crate::panel::backend::base_of;
    let fresh = athena_testdir::tempdir().unwrap();
    git(fresh.path(), &["init", "-q", "-b", "main"]);
    std::fs::write(fresh.path().join("new.txt"), "staged
").unwrap();
    git(fresh.path(), &["add", "new.txt"]);
    let base = base_of(fresh.path()).expect("a tree of the staged file");
    std::fs::write(fresh.path().join("new.txt"), "staged
by the turn
").unwrap();
    let patch = athena_core::git_review::review_patch(fresh.path(), "lastTurn", Some(&base))
        .unwrap()
        .patch;
    assert!(patch.contains("+by the turn") && !patch.contains("+staged"), "{patch}");

    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    git(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("a.txt"), "other
").unwrap();
    git(repo.path(), &["commit", "-q", "-am", "other"]);
    git(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("a.txt"), "main
").unwrap();
    git(repo.path(), &["commit", "-q", "-am", "main"]);
    let (merged, _) = athena_core::git::git(repo.path(), &["merge", "-q", "other"]);
    assert!(!merged, "a conflict");
    let status = git(repo.path(), &["status", "--porcelain"]);
    let base = base_of(repo.path()).expect("a base in a conflicted merge");
    assert_eq!(git(repo.path(), &["status", "--porcelain"]), status, "still unmerged");
    std::fs::write(repo.path().join("b.txt"), "b1
by the turn
").unwrap();
    let patch = athena_core::git_review::review_patch(repo.path(), "lastTurn", Some(&base))
        .unwrap()
        .patch;
    assert!(patch.contains("b.txt") && !patch.contains("a.txt"), "{patch}");
}

#[core::prelude::v1::test]
fn a_folder_that_is_not_a_repository_or_is_gone_answers_with_a_note() {
    let plain = athena_testdir::tempdir().unwrap();
    std::fs::write(plain.path().join("a.txt"), "x").unwrap();
    let w = core_world(plain.path(), "http://127.0.0.1:9/v1");
    let data = w
        .backend
        .diff(&request(&w, Scope::WorkingTree, None, &[]))
        .unwrap();
    assert!(data.patch.is_empty());
    assert_eq!(
        data.note.as_deref(),
        Some("This folder is not a git repository.")
    );
    assert_eq!(w.backend.turn_base(&w.session), None);
    // Open in editor: a file that is not there is refused before anything starts.
    let error = w
        .backend
        .open_in_editor(&w.session, None, "missing.txt", Some(3))
        .unwrap_err();
    assert!(error.contains("does not exist"), "{error}");
    // Nothing outside the repository: no absolute path, no `..`.
    for outside in [r"..\a.txt", r"C:\Windows\notepad.exe", "/etc/x", "sub/../../a.txt"] {
        let error = w
            .backend
            .open_in_editor(&w.session, None, outside, None)
            .unwrap_err();
        assert!(error.contains("not a file of this repository"), "{outside}: {error}");
    }

    let gone = athena_testdir::tempdir().unwrap();
    let w = core_world(gone.path(), "http://127.0.0.1:9/v1");
    let path = gone.path().to_path_buf();
    drop(gone);
    assert!(!path.exists());
    let data = w
        .backend
        .diff(&request(&w, Scope::WorkingTree, None, &[]))
        .unwrap();
    assert!(
        data.note
            .as_deref()
            .is_some_and(|n| n.contains("no longer exists"))
    );
    assert_eq!(w.backend.turn_base(&w.session), None);
}

#[core::prelude::v1::test]
fn a_revert_restores_or_removes_the_file_on_disk() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    let w = core_world(repo.path(), "http://127.0.0.1:9/v1");
    // As the panel does it: with the blob the diff it showed names for the file.
    let revert = |path: &str| {
        let tree = request(&w, Scope::WorkingTree, None, &[]);
        let shown = parse_patch(&w.backend.diff(&tree).unwrap().patch);
        let seen = shown.blobs.get(path).cloned();
        assert!(seen.is_some(), "{path} has a blob in the diff");
        w.backend.revert_file(&tree, path, seen.as_deref())
    };

    std::fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    std::fs::write(repo.path().join("stray.txt"), "x\n").unwrap();
    std::fs::write(repo.path().join("sub").join("x.txt"), "edited\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "keep my edit\n").unwrap();
    // A staged change goes back to HEAD too.
    std::fs::write(repo.path().join("old.txt"), "staged\n").unwrap();
    git(repo.path(), &["add", "old.txt"]);

    revert("a.txt").unwrap();
    revert("old.txt").unwrap();
    assert_eq!(read(&repo.path().join("old.txt")), lines(20));
    assert_eq!(read(&repo.path().join("a.txt")), "one\n");
    revert("gone.txt").unwrap();
    assert_eq!(
        read(&repo.path().join("gone.txt")),
        "bye\n",
        "a deleted file comes back"
    );
    revert("stray.txt").unwrap();
    assert!(
        !repo.path().join("stray.txt").exists(),
        "an untracked file is deleted"
    );
    revert("sub/x.txt").unwrap();
    assert_eq!(read(&repo.path().join("sub").join("x.txt")), "x\n");
    // Only what was asked for: b.txt keeps its edit.
    assert_eq!(read(&repo.path().join("b.txt")), "keep my edit\n");
    assert_eq!(
        letters(
            &w.backend
                .diff(&request(&w, Scope::WorkingTree, None, &[]))
                .unwrap()
                .patch
        ),
        [("b.txt".to_string(), 'M')]
    );
    // A file with no change left (the list was out of date), or a name that is no file of the
    // repository, is not "reverted": the answer says nothing was done.
    let tree = request(&w, Scope::WorkingTree, None, &[]);
    for path in ["a.txt", "no such file.txt", "\"b.txt\""] {
        let error = w.backend.revert_file(&tree, path, None).unwrap_err();
        assert!(error.contains("nothing was done"), "{path}: {error}");
    }
    // A turn cannot.
    let error = w
        .backend
        .revert_file(&request(&w, Scope::Turn, Some("abc"), &[]), "b.txt", None)
        .unwrap_err();
    assert!(error.contains("cannot be reverted"), "{error}");
    assert_eq!(read(&repo.path().join("b.txt")), "keep my edit\n");
}

#[core::prelude::v1::test]
fn a_file_changed_after_the_diff_was_read_is_not_reverted() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    let w = core_world(repo.path(), "http://127.0.0.1:9/v1");
    let tree = request(&w, Scope::WorkingTree, None, &[]);
    std::fs::write(repo.path().join("a.txt"), "seen\n").unwrap();
    std::fs::write(repo.path().join("new file (1).txt"), "seen\n").unwrap();
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    let shown = parse_patch(&w.backend.diff(&tree).unwrap().patch);
    let seen = |path: &str| shown.blobs.get(path).cloned().unwrap();
    assert_eq!(seen("gone.txt"), "0000000");

    // The agent (or an editor) writes again before the user confirms: refused, file untouched.
    std::fs::write(repo.path().join("a.txt"), "written later\n").unwrap();
    std::fs::write(repo.path().join("new file (1).txt"), "written later\n").unwrap();
    std::fs::write(repo.path().join("gone.txt"), "recreated\n").unwrap();
    for path in ["a.txt", "new file (1).txt", "gone.txt"] {
        let error = w
            .backend
            .revert_file(&tree, path, Some(&seen(path)))
            .unwrap_err();
        assert!(error.contains("changed after the diff was read"), "{path}: {error}");
    }
    assert_eq!(read(&repo.path().join("a.txt")), "written later\n");
    assert_eq!(read(&repo.path().join("new file (1).txt")), "written later\n");
    assert_eq!(read(&repo.path().join("gone.txt")), "recreated\n");

    // Put back as shown: the same blobs, so the reverts go through (a name with spaces and
    // parentheses is one literal path to git).
    std::fs::write(repo.path().join("a.txt"), "seen\n").unwrap();
    std::fs::write(repo.path().join("new file (1).txt"), "seen\n").unwrap();
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    for path in ["a.txt", "new file (1).txt", "gone.txt"] {
        w.backend
            .revert_file(&tree, path, Some(&seen(path)))
            .unwrap();
    }
    assert_eq!(read(&repo.path().join("a.txt")), "one\n");
    assert!(!repo.path().join("new file (1).txt").exists());
    assert_eq!(read(&repo.path().join("gone.txt")), "bye\n");
}

#[core::prelude::v1::test]
fn a_thread_in_a_subfolder_names_files_from_the_repository_root() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    let sub = repo.path().join("sub");
    let w = core_world(&sub, "http://127.0.0.1:9/v1");
    std::fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
    std::fs::write(sub.join("x.txt"), "edited\n").unwrap();
    let data = w
        .backend
        .diff(&request(&w, Scope::WorkingTree, None, &[]))
        .unwrap();
    // `git diff` names files from the repository's root, whatever the thread's folder is.
    assert_eq!(
        letters(&data.patch),
        [("a.txt".to_string(), 'M'), ("sub/x.txt".to_string(), 'M')]
    );
    let blobs = parse_patch(&data.patch).blobs;
    w.backend
        .revert_file(
            &request(&w, Scope::WorkingTree, None, &[]),
            "a.txt",
            blobs.get("a.txt").map(String::as_str),
        )
        .unwrap();
    assert_eq!(read(&repo.path().join("a.txt")), "one\n");
    w.backend
        .revert_file(
            &request(&w, Scope::WorkingTree, None, &[]),
            "sub/x.txt",
            blobs.get("sub/x.txt").map(String::as_str),
        )
        .unwrap();
    assert_eq!(read(&sub.join("x.txt")), "x\n");

    // An untracked file is named from the top as well, so the revert deletes that file and
    // not a namesake at the top (which is tracked and keeps its edit).
    std::fs::write(sub.join("b.txt"), "loose in sub\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "top edit\n").unwrap();
    let data = w
        .backend
        .diff(&request(&w, Scope::WorkingTree, None, &[]))
        .unwrap();
    assert_eq!(
        letters(&data.patch),
        [("b.txt".to_string(), 'M'), ("sub/b.txt".to_string(), 'A')]
    );
    let blobs = parse_patch(&data.patch).blobs;
    w.backend
        .revert_file(
            &request(&w, Scope::WorkingTree, None, &[]),
            "sub/b.txt",
            blobs.get("sub/b.txt").map(String::as_str),
        )
        .unwrap();
    assert!(!sub.join("b.txt").exists());
    assert_eq!(read(&repo.path().join("b.txt")), "top edit\n");
}

// --- the whole path: an agent edits a repository --------------------------------------------------------

/// The mock model: request 0 patches `a.txt`, 1 writes `agent.txt`, 2 appends to `b.txt` from a
/// terminal command (no edit card for it), then it answers.
struct Agent {
    count: AtomicUsize,
}

impl Respond for Agent {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        let chunk = |delta: Value, finish: Option<&str>| {
            json!({"id": format!("r{n}"), "object": "chat.completion.chunk", "model": "mock",
                   "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
        };
        let call = |name: &str, args: Value| {
            chunk(
                json!({"role": "assistant", "tool_calls": [{"index": 0, "id": format!("call_{n}"),
                    "type": "function", "function": {"name": name, "arguments": args.to_string()}}]}),
                Some("tool_calls"),
            )
        };
        let first = match n {
            0 => call(
                "patch",
                json!({"path": "a.txt", "old_string": "one", "new_string": "two"}),
            ),
            1 => call(
                "write_file",
                json!({"path": "agent.txt", "content": "hello\nagent\n"}),
            ),
            2 => call("terminal", json!({"command": "echo more >> b.txt"})),
            _ => chunk(
                json!({"role": "assistant", "content": "Done."}),
                Some("stop"),
            ),
        };
        let usage = json!({"id": format!("r{n}"), "object": "chat.completion.chunk",
            "model": "mock", "choices": [],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110}});
        let body = format!("data: {first}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
        ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
    }
}

pub(super) fn wait(
    cx: &mut HeadlessAppContext,
    what: &str,
    mut done: impl FnMut(&mut HeadlessAppContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[core::prelude::v1::test]
fn an_agents_edits_show_in_the_turn_footer_and_in_the_diff_tab_from_git() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let server = runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(Agent {
                count: AtomicUsize::new(0),
            })
            .mount(&server)
            .await;
        server
    });
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    // Untracked clutter that was there before the turn: not the turn's.
    std::fs::write(repo.path().join("scratch.txt"), "old clutter\n").unwrap();
    let world = core_world(repo.path(), &format!("{}/v1", server.uri()));
    // The agent's commands and edits run without asking (nobody is there to answer).
    world
        .core
        .runtime()
        .set_approval_mode(&world.session, athena_tools::ApprovalMode::Yolo)
        .unwrap();

    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
    });
    let model = {
        let backend = world.backend.clone();
        cx.update(|cx| cx.new(|cx| AppModel::with_backend(backend, cx)))
    };
    let root = model.clone();
    let mut state = UiState::default();
    state.sidebar.open = false;
    state.right_panel.open = true;
    let handle = open_window(&mut cx, size(px(1100.), px(700.)), move |window, cx| {
        cx.new(|cx| Workspace::with_model(state, None, root, window, cx))
    });
    let window: gpui_kit::AnyWindowHandle = handle.into();
    let workspace: Entity<Workspace> = cx
        .update_window(window, |root, _, _| root.downcast().unwrap())
        .unwrap();
    let session = world.session.clone();
    {
        let (model, id) = (model.clone(), session.clone());
        wait(&mut cx, "the list", |cx| {
            cx.update(|cx| model.read(cx).snapshot().thread(&id).is_some())
        });
        cx.update(|cx| model.update(cx, |m, cx| m.open(&id, cx)));
        cx.run_until_parked();
    }
    assert_eq!(
        cx.update(|cx| model.read(cx).selected().clone()),
        Selection::Thread(session)
    );
    let thread = cx.update(|cx| model.read(cx).thread().cloned()).unwrap();
    // The panel read the working tree when the thread opened: the clutter is the only change.
    let panel = cx.update(|cx| workspace.read(cx).right_panel().read(cx).diff().clone());
    {
        let panel = panel.clone();
        wait(&mut cx, "the first read", |cx| {
            cx.update(|cx| !panel.read(cx).entries().is_empty())
        });
    }
    assert_eq!(
        cx.update(|cx| panel
            .read(cx)
            .entries()
            .iter()
            .map(|e| e.path.clone())
            .collect::<Vec<_>>()),
        ["scratch.txt"]
    );

    // The agent works.
    cx.update(|cx| thread.update(cx, |t, cx| t.submit("edit the files", cx)));
    {
        let thread = thread.clone();
        wait(&mut cx, "the turn's footer", |cx| {
            cx.update(|cx| {
                thread
                    .read(cx)
                    .rows()
                    .iter()
                    .any(|r| matches!(&r.kind, RowKind::Footer(f) if !f.files.is_empty()))
            })
        });
    }
    // The footer names the files git says the turn changed, which includes the one a terminal
    // command changed (no edit card) and leaves out the clutter that was already there.
    let footer_files = |cx: &mut HeadlessAppContext| -> Vec<(String, u32, u32)> {
        cx.update(|cx| {
            thread
                .read(cx)
                .rows()
                .iter()
                .find_map(|r| match &r.kind {
                    RowKind::Footer(f) => Some(
                        f.files
                            .iter()
                            .map(|c| (c.path.clone(), c.additions, c.deletions))
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default()
        })
    };
    {
        // The footer is first the cards' list; git's account replaces it a moment later.
        let mut seen = Vec::new();
        wait(&mut cx, "git's account of the turn", |cx| {
            seen = footer_files(cx);
            seen.iter().any(|f| f.0 == "b.txt")
        });
        let names: Vec<&str> = seen.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["a.txt", "agent.txt", "b.txt"], "{seen:?}");
        let counts = |name: &str| {
            seen.iter()
                .find(|f| f.0 == name)
                .map(|f| (f.1, f.2))
                .unwrap()
        };
        assert_eq!(counts("a.txt"), (1, 1), "git's counts for the patched file");
        assert_eq!(counts("agent.txt"), (2, 0));
        assert_eq!(
            counts("b.txt"),
            (1, 0),
            "changed by a command: only git knows"
        );
    }
    // The files are really on disk.
    assert_eq!(read(&repo.path().join("a.txt")), "two\n");
    assert_eq!(read(&repo.path().join("agent.txt")), "hello\nagent\n");
    assert!(read(&repo.path().join("b.txt")).ends_with("more\n"));

    // Open diff on one of them: the turn's changes, scrolled to it; the clutter is not among them.
    cx.update_window(window, |_, window, cx| {
        workspace.update(cx, |w, cx| w.focus(window, cx));
        window.dispatch_action(
            Box::new(crate::thread::OpenDiffTab {
                path: Some("agent.txt".into()),
            }),
            cx,
        );
    })
    .unwrap();
    {
        let panel = panel.clone();
        wait(&mut cx, "the turn's diff", |cx| {
            draw(cx, window);
            cx.update(|cx| {
                panel.read(cx).scope() == Scope::Turn && panel.read(cx).entries().len() == 3
            })
        });
    }
    let entries: Vec<(String, char)> = cx.update(|cx| {
        panel
            .read(cx)
            .entries()
            .iter()
            .map(|e| (e.path.clone(), e.status.letter()))
            .collect()
    });
    assert_eq!(
        entries,
        [
            ("a.txt".to_string(), 'M'),
            ("agent.txt".to_string(), 'A'),
            ("b.txt".to_string(), 'M')
        ]
    );
    // At the file asked for; the list of the three is behind it.
    {
        let panel = panel.clone();
        wait(&mut cx, "agent.txt's hunks", |cx| {
            cx.update(|cx| panel.read(cx).file_show() == Some(super::diff::FileShow::Open))
        });
    }
    cx.update(|cx| {
        assert_eq!(panel.read(cx).open_path(), Some("agent.txt"));
        panel.update(cx, |p, cx| p.back(cx));
    });
    let l = layout(&mut cx, window);
    assert!(l.get("diff-panel").is_ok() && l.get("diff-row:2").is_ok());
    // The working tree shows the same three and the clutter.
    cx.update(|cx| panel.update(cx, |p, cx| p.set_scope(Scope::WorkingTree, cx)));
    {
        let panel = panel.clone();
        wait(&mut cx, "the working tree", |cx| {
            cx.update(|cx| panel.read(cx).entries().len() == 4)
        });
    }
    // Reverting a.txt from the panel asks first; the file changes only after the confirmation.
    cx.update(|cx| panel.update(cx, |p, cx| p.ask_revert("a.txt", cx)));
    assert_eq!(
        read(&repo.path().join("a.txt")),
        "two\n",
        "asking reverts nothing"
    );
    // The confirmation waits for the file's hunks (it is for the blob they name).
    {
        let panel = panel.clone();
        wait(&mut cx, "a.txt's hunks", |cx| {
            cx.update(|cx| panel.read(cx).load_id().is_some())
        });
    }
    cx.update(|cx| panel.update(cx, |p, cx| p.confirm_revert(cx)));
    wait(&mut cx, "the revert", |_| {
        read(&repo.path().join("a.txt")) == "one\n"
    });
    {
        let panel = panel.clone();
        wait(&mut cx, "the list without a.txt", |cx| {
            cx.update(|cx| panel.read(cx).entries().iter().all(|e| e.path != "a.txt"))
        });
    }
    // Teardown in the order the other real-core tests use.
    drop(workspace);
    drop(thread);
    drop(model);
    drop(cx);
    drop(world);
    drop(server);
    drop(runtime);
}

// --- the Files tab over the real core ---------------------------------------------------------------

#[core::prelude::v1::test]
fn the_files_tab_lists_reads_and_refuses_through_the_real_core_for_a_threads_folder() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    std::fs::write(repo.path().join(".gitignore"), "ignored/\n").unwrap();
    std::fs::create_dir_all(repo.path().join("ignored")).unwrap();
    std::fs::write(repo.path().join("ignored").join("o.txt"), "x").unwrap();
    std::fs::write(repo.path().join(".env"), "SECRET=1\n").unwrap();
    // The thread works in `sub`: its folder is the tree's root, the repository's rules apply.
    let sub = repo.path().join("sub");
    std::fs::write(sub.join("noise.log"), "n").unwrap();
    std::fs::write(repo.path().join(".gitignore"), "ignored/\n*.log\n").unwrap();
    let w = core_world(&sub, "http://127.0.0.1:9/v1");
    let b = &w.backend;
    let at = Place::primary(&w.session);
    let listing = b.project_list(&at, "", false).unwrap();
    let names: Vec<(&str, bool)> = listing
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.ignored))
        .collect();
    assert_eq!(names, [("noise.log", true), ("x.txt", false)]);
    let read = b.project_read(&at, "x.txt").unwrap();
    assert_eq!((read.rel.as_str(), read.size), ("x.txt", 2));
    // An absolute path inside the folder is the same file.
    let abs = sub.join("x.txt").to_string_lossy().into_owned();
    assert_eq!(b.project_read(&at, &abs).unwrap().rel, "x.txt");
    // Outside the folder (the repository's other files), credentials, missing.
    assert!(matches!(
        b.project_read(&at, "../a.txt"),
        Err(super::fs::Refused::Outside(_))
    ));
    // A credentials file outside is refused for being outside (nothing outside is looked at);
    // one inside for what it is.
    let env = repo.path().join(".env").to_string_lossy().into_owned();
    assert!(matches!(
        b.project_read(&at, &env),
        Err(super::fs::Refused::Outside(_))
    ));
    std::fs::write(sub.join("id_ed25519"), "-----BEGIN").unwrap();
    assert_eq!(
        b.project_read(&at, "id_ed25519"),
        Err(super::fs::Refused::Sensitive)
    );
    std::fs::remove_file(sub.join("id_ed25519")).unwrap();
    assert!(matches!(
        b.project_read(&at, "nope.txt"),
        Err(super::fs::Refused::NotFound(_))
    ));
    let mut found = Vec::new();
    let summary = b
        .project_index(&at, &mut |batch| {
            found.extend(batch);
            true
        })
        .unwrap();
    assert_eq!((found, summary.files), (vec!["x.txt".to_string()], 1));
    // A session that does not exist, and an editor request for a refused path, start nothing.
    assert!(b.project_list(&Place::primary("nope"), "", false).is_err());
    assert!(b.project_open(&at, &env, None).is_err());
    assert!(b.project_open(&at, "../a.txt", None).is_err());
}

/// The Files tab's writes over the real core and a thread's folder (CP10.11): they go through
/// the backend to `athena_core::file_ops` with the thread's folder as the root. Delete is not run
/// here (it would fill the user's Recycle Bin: `file_ops`' ignored test does it once).
#[test]
fn the_files_tabs_writes_go_through_the_real_core_inside_the_threads_folder() {
    let repo = athena_testdir::tempdir().unwrap();
    let project = repo.path().join("project");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src").join("a.rs"), "a").unwrap();
    std::fs::write(repo.path().join("outside.txt"), "o").unwrap();
    let w = core_world(&project, "http://127.0.0.1:9/v1");
    let b = &w.backend;
    let at = Place::primary(&w.session);
    assert_eq!(b.project_new(&at, "src", "b.rs", false).unwrap(), "src/b.rs");
    assert_eq!(b.project_new(&at, "", "docs", true).unwrap(), "docs");
    assert!(project.join("src/b.rs").is_file() && project.join("docs").is_dir());
    assert_eq!(b.project_rename(&at, "src/b.rs", "c.rs").unwrap(), "src/c.rs");
    assert_eq!(
        b.project_paste(&at, &["src/a.rs".to_string()], "docs", false).unwrap(),
        ["docs/a.rs"]
    );
    assert_eq!(b.project_duplicate(&at, "src/a.rs").unwrap(), "src/a copy.rs");
    // Refused: a name taken, outside the folder (by `..` and by its absolute path), a session
    // that does not exist.
    assert!(b.project_new(&at, "src", "a.rs", false).unwrap_err().contains("already exists"));
    assert!(b.project_rename(&at, "../outside.txt", "x.txt").unwrap_err().contains("outside"));
    let abs = repo.path().join("outside.txt").to_string_lossy().into_owned();
    assert!(b.project_duplicate(&at, &abs).unwrap_err().contains("outside"));
    assert!(b.project_delete(&at, "../outside.txt").unwrap_err().contains("outside"));
    assert!(b.project_new(&Place::primary("nope"), "", "x", false).is_err());
    assert!(repo.path().join("outside.txt").is_file());
    // The absolute path follows the view's rules.
    let abs_outside = abs;
    let abs = b.project_abs(&at, "src/a.rs").unwrap();
    assert!(abs.ends_with("src\\a.rs") && !abs.starts_with(r"\\\\?\\"), "{abs}");
    assert!(b.project_abs(&at, "../outside.txt").is_err());
    // "Open in default app": the same rules, and the opener is the test's (nothing is started).
    let asked = std::cell::RefCell::new(Vec::new());
    let open = |path: &str| {
        super::backend::open_default_in(&project, path, |target| {
            asked.borrow_mut().push(target.to_string());
            Ok(())
        })
    };
    open("src/a.rs").unwrap();
    open("src").unwrap();
    open("").unwrap();
    for refused in ["../outside.txt", abs_outside.as_str(), "missing.txt", "src/a.rs:stream"] {
        assert!(open(refused).is_err(), "{refused}");
    }
    let asked = asked.into_inner();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked[0].ends_with("src\\a.rs") && !asked[0].starts_with(r"\\?\"), "{asked:?}");
    assert!(asked[1].ends_with("src\\") && asked[2].ends_with("project\\"), "{asked:?}");
}

#[test]
fn open_in_editor_uses_the_editor_the_settings_chose() {
    use crate::settings::editor::Editor;
    let dir = athena_testdir::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x\n").unwrap();
    let w = core_world(dir.path(), "http://127.0.0.1:9/v1");
    // A custom editor that is not there: the file exists, so the refusal can only come from the
    // chosen editor (and nothing is started).
    w.backend.set_editor(Editor::Custom(r"C:\no\such\editor.exe {file}".into()));
    let error = w.backend.open_in_editor(&w.session, None, "a.txt", Some(1)).unwrap_err();
    assert!(error.contains("does not exist") && error.contains("editor.exe"), "{error}");
    let error = w
        .backend
        .project_open(&Place::primary(&w.session), "a.txt", None)
        .unwrap_err();
    assert!(error.contains("editor.exe"), "{error}");
    // A bad command line is refused too.
    w.backend.set_editor(Editor::Custom("\"unclosed".into()));
    assert!(w.backend.open_in_editor(&w.session, None, "a.txt", None).unwrap_err().contains("quote"));
}

/// CP8.8: the two-step read over a real repository. The list counts every kind of file without
/// reading a hunk (renames, deletions, binary, untracked, a 1 GiB attachment copy that is never
/// read, bytes that are not UTF-8, CRLF lines), its counts are the details card's, and the hunks
/// of the files asked for come back in one patch, the big copy left out.
#[core::prelude::v1::test]
fn the_list_and_the_opened_files_read_every_kind_of_file() {
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    let top = repo.path();
    std::fs::write(top.join("crlf.txt"), "a\r\nb\r\nc\r\n").unwrap();
    std::fs::write(top.join("latin.txt"), [b'c', b'a', b'f', 0xE9, b'\n']).unwrap();
    git(top, &["add", "-A"]);
    git(top, &["commit", "-q", "-m", "more"]);
    git(top, &["mv", "old.txt", "new name.txt"]);
    std::fs::remove_file(top.join("gone.txt")).unwrap();
    std::fs::write(top.join("logo.bin"), [0u8, 9, 9, 9]).unwrap();
    std::fs::write(top.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(top.join("crlf.txt"), "a\r\nB\r\nc\r\nd\r\n").unwrap();
    std::fs::write(top.join("latin.txt"), [b'c', b'a', b'f', 0xE8, b'\n']).unwrap();
    std::fs::write(top.join("brand new.txt"), "x\ny\n").unwrap();
    let attachments = top.join(".athena").join("attachments");
    std::fs::create_dir_all(&attachments).unwrap();
    std::fs::write(attachments.join("note.txt"), "n1\nn2\nn3\n").unwrap();
    let big = std::fs::File::create(attachments.join("video.bin")).unwrap();
    big.set_len(1 << 30).unwrap();
    drop(big);
    let w = core_world(top, "http://127.0.0.1:9/v1");
    let tree = request(&w, Scope::WorkingTree, None, &[]);

    let list = w.backend.diff_list(&tree).unwrap();
    assert_eq!(list.revert, Revert::ToHead);
    let found = |name: &str| {
        list.entries
            .iter()
            .find(|e| e.path == name)
            .unwrap_or_else(|| panic!("{name} in {:?}", list.entries))
            .clone()
    };
    let kinds: Vec<(String, char)> = list
        .entries
        .iter()
        .map(|e| (e.path.clone(), e.status.letter()))
        .collect();
    for (name, letter) in [
        (".athena/attachments/note.txt", 'A'),
        (".athena/attachments/video.bin", 'A'),
        ("a.txt", 'M'),
        ("brand new.txt", 'A'),
        ("crlf.txt", 'M'),
        ("gone.txt", 'D'),
        ("latin.txt", 'M'),
        ("logo.bin", 'M'),
        ("new name.txt", 'R'),
    ] {
        assert!(
            kinds.contains(&(name.to_string(), letter)),
            "{name} {letter} in {kinds:?}"
        );
    }
    assert_eq!(found("new name.txt").original.as_deref(), Some("old.txt"));
    assert!(found("logo.bin").binary);
    assert_eq!((found("gone.txt").added, found("gone.txt").removed), (0, 1));
    assert_eq!((found("crlf.txt").added, found("crlf.txt").removed), (2, 1));
    assert_eq!(
        (found("latin.txt").added, found("latin.txt").removed),
        (1, 1)
    );
    let video = found(".athena/attachments/video.bin");
    assert!(video.untracked && video.size == Some(1 << 30), "{video:?}");
    assert_eq!(found(".athena/attachments/note.txt").added, 3);
    assert!(found("brand new.txt").untracked && !found("a.txt").untracked);
    assert!(list.sections.is_empty(), "the list reads no hunk");

    // The details card's "Changes" counts the same lines.
    let card = card_of(top);
    assert_eq!((card.added, card.removed), totals(&list));
    assert_eq!(card.changed, list.entries.len());
    assert_eq!(card.uncounted.too_large, 1, "the video");

    // The files opened: one patch, in the order asked; the big copy is left out.
    let asked: Vec<_> = list.entries.iter().cloned().collect();
    let patch = w.backend.diff_files(&tree, &list, &asked).unwrap();
    assert!(patch.len() < 64 * 1024, "{} bytes", patch.len());
    let parsed = parse_patch(&patch);
    assert!(parsed.unreadable.is_empty(), "{:?}", parsed.unreadable);
    let paths: Vec<&str> = parsed.entries.iter().map(|e| e.path.as_str()).collect();
    assert!(
        !paths.contains(&".athena/attachments/video.bin"),
        "{paths:?}"
    );
    for name in [
        "a.txt",
        "brand new.txt",
        "crlf.txt",
        "gone.txt",
        "latin.txt",
        "logo.bin",
        "new name.txt",
        ".athena/attachments/note.txt",
    ] {
        assert!(paths.contains(&name), "{name} in {paths:?}");
    }
    // Their counts agree with the list's.
    for e in &parsed.entries {
        let listed = found(&e.path);
        assert_eq!(
            (e.added, e.removed),
            (listed.added, listed.removed),
            "{}",
            e.path
        );
    }
    assert!(
        patch.contains("+caf\u{FFFD}"),
        "bytes that are not UTF-8 are shown replaced"
    );
    assert!(
        patch.contains("+B\r\n") || patch.contains("+B\n"),
        "CRLF lines"
    );

    // The branch scope: everything this branch changed since it left `main`, committed or not.
    git(top, &["checkout", "-q", "-b", "feature"]);
    git(top, &["add", "a.txt"]);
    git(top, &["commit", "-q", "-m", "on the branch"]);
    let branch = w
        .backend
        .diff_list(&request(&w, Scope::Branch, None, &[]))
        .unwrap();
    let names: Vec<&str> = branch.entries.iter().map(|e| e.path.as_str()).collect();
    assert!(
        names.contains(&"a.txt") && names.contains(&"crlf.txt"),
        "{names:?}"
    );
    assert_eq!(
        branch.revert,
        Revert::None,
        "no revert from the branch's diff"
    );
    // The tree now has a.txt committed: it is no longer in the working tree's list.
    let tree = w.backend.diff_list(&tree).unwrap();
    assert!(tree.entries.iter().all(|e| e.path != "a.txt"));
}

/// What the header and the details card say of `folder`.
fn card_of(folder: &Path) -> crate::thread::header_data::GitSummary {
    match crate::model::backend::git_state(&folder.display().to_string()) {
        crate::thread::header_data::GitState::Repo(summary) => summary,
        other => panic!("{other:?}"),
    }
}

/// The lines the panel's list adds up to.
fn totals(list: &super::data::DiffList) -> (u64, u64) {
    list.entries.iter().fold((0, 0), |(added, removed), e| {
        (added + e.added as u64, removed + e.removed as u64)
    })
}

/// Flaw 1 of Phase 12: the header and the card said +1,038 for a folder whose panel said +2.9k,
/// since the files of a new folder were not counted. In every kind of repository the three say one
/// thing: no commit yet, a new folder, ignored files, a binary file, a repository inside, a subfolder as the thread's folder, a file
/// too large to read, and a clean tree.
#[test]
fn the_header_the_card_and_the_panel_count_the_same_lines() {
    let dir = athena_testdir::tempdir().unwrap();
    let top = dir.path();
    std::fs::create_dir_all(top.join("new/deep")).unwrap();
    std::fs::create_dir_all(top.join("target")).unwrap();
    git(top, &["init", "-q", "-b", "main"]);
    git(top, &["config", "user.email", "test@example.com"]);
    git(top, &["config", "user.name", "Test"]);
    git(top, &["config", "core.autocrlf", "false"]);
    let lines = |n: usize| "a line\n".repeat(n);
    let write = |name: &str, n: usize| std::fs::write(top.join(name), lines(n)).unwrap();
    write("staged.rs", 5);
    write("new/a.rs", 20);
    write("new/deep/b.md", 300);
    write("target/built.o", 9_000);
    std::fs::write(top.join(".gitignore"), "target/\n").unwrap();
    let huge = std::fs::File::create(top.join("new/huge.log")).unwrap();
    huge.set_len(athena_core::git_review::UNTRACKED_READ_MAX + 1).unwrap();
    git(top, &["add", "staged.rs"]);
    // A binary file and a repository of its own inside: listed, without lines.
    std::fs::write(top.join("new/blob.bin"), b"a\0b\nc\n").unwrap();
    std::fs::create_dir_all(top.join("nested")).unwrap();
    git(&top.join("nested"), &["init", "-q", "-b", "main"]);
    write("nested/inner.rs", 50);

    let same = |added: u64, removed: u64, files: usize, too_large: usize| {
        for folder in [top.to_path_buf(), top.join("new")] {
            let card = card_of(&folder);
            let list = super::backend::working_tree(&folder).unwrap();
            assert_eq!((card.added, card.removed), (added, removed), "{}", folder.display());
            assert_eq!(totals(&list), (added, removed), "{}", folder.display());
            assert_eq!((card.changed, list.entries.len()), (files, files));
            assert_eq!(card.uncounted.too_large, too_large);
            let row = card.changes_row();
            assert_eq!((row.added, row.removed), (added, removed));
            let (_, up, down) = row.kinds.rows().into_iter().fold((0, 0, 0), |sum, (_, a, r)| {
                (0, sum.1 + a, sum.2 + r)
            });
            assert_eq!((up, down), (added, removed), "the table adds up to its total");
        }
    };
    // No commit yet: the staged file's lines count too.
    same(5 + 20 + 300 + 1, 0, 7, 1);
    git(top, &["add", "staged.rs", ".gitignore"]);
    git(top, &["commit", "-q", "-m", "first"]);
    write("staged.rs", 3);
    same(20 + 300, 2, 6, 1);
    std::fs::remove_file(top.join("new/huge.log")).unwrap();
    std::fs::remove_dir_all(top.join("nested")).unwrap();
    git(top, &["add", "-A"]);
    git(top, &["commit", "-q", "-m", "second"]);
    same(0, 0, 0, 0);
}

/// CP12.13: the file tree's marks are the working tree against `HEAD`, untracked files
/// included, by their path in the folder shown; nothing outside a repository.
#[core::prelude::v1::test]
fn the_trees_marks_are_the_uncommitted_files_of_the_folder_shown() {
    use super::data::Status;
    let repo = athena_testdir::tempdir().unwrap();
    make_repo(repo.path());
    std::fs::write(repo.path().join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(repo.path().join("sub").join("x.txt"), "y\n").unwrap();
    std::fs::write(repo.path().join("sub").join("new.txt"), "n\n").unwrap();
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    let w = core_world(repo.path(), "http://127.0.0.1:9/v1");
    let found = w.backend.tree_changes(&Place::primary(&w.session));
    let expected = [
        ("a.txt", Status::Modified),
        ("gone.txt", Status::Deleted),
        ("sub/x.txt", Status::Modified),
        ("sub/new.txt", Status::Added),
    ];
    assert_eq!(found.len(), expected.len(), "{found:?}");
    for (path, status) in expected {
        assert_eq!(found.get(path), Some(&status), "{path}: {found:?}");
    }
    // A thread in a subfolder sees its own part, by its own paths.
    let inside = core_world(&repo.path().join("sub"), "http://127.0.0.1:9/v1");
    let found = inside.backend.tree_changes(&Place::primary(&inside.session));
    let mut paths: Vec<_> = found.keys().cloned().collect();
    paths.sort();
    assert_eq!(paths, ["new.txt", "x.txt"]);
    let plain = athena_testdir::tempdir().unwrap();
    std::fs::write(plain.path().join("a.txt"), "x").unwrap();
    let outside = core_world(plain.path(), "http://127.0.0.1:9/v1");
    let found = outside.backend.tree_changes(&Place::primary(&outside.session));
    assert!(found.is_empty(), "{found:?}");
}
