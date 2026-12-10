//! The branch under the composer (CP8.7): what is checked out in the thread's folder (or the
//! project's, on the new-thread screen), shown and nothing more. The reading is
//! `athena_core::git::checkout` through the [`crate::model::Backend`], off the UI thread
//! (ground rule 5). It is read again when the repository's `HEAD` file changes (a watch on the
//! git folder: the operating system tells us, nothing polls), when the thread goes idle after a turn and when the
//! window is activated (a folder that became a repository has no git folder to watch yet).
//!
//! t3code: `apps/web/src/components/BranchToolbar.tsx`, the footer under the composer
//! (`composer-footer_branch-dark.jpg`: the branch at the right). Its branch picker is left out.

use std::path::Path;

use athena_core::git::Head;
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

/// What the line says.
pub fn label(head: &Head) -> String {
    match head {
        Head::Branch(name) => name.clone(),
        Head::Detached(commit) => format!("detached at {commit}"),
    }
}

/// Calls `changed` (on the watcher's own thread) whenever `git_dir`'s `HEAD` is written or
/// replaced: git writes `HEAD.lock` and renames it over. Only the git folder itself is watched,
/// not what is under it, and nothing runs while nothing changes. The watch ends when the result
/// is dropped. `None` when the folder can't be watched.
pub fn watch(git_dir: &Path, changed: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if !event.kind.is_access()
            && event
                .paths
                .iter()
                .any(|path| path.file_name().is_some_and(|name| name == "HEAD"))
        {
            changed();
        }
    })
    .ok()?;
    watcher.watch(git_dir, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use athena_core::git::{checkout, git};

    use super::*;

    #[core::prelude::v1::test]
    fn another_branch_checked_out_is_told_and_a_commit_is_not_needed() {
        let dir = athena_testdir::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "one"]);
        for (key, value) in [("user.email", "t@example.invalid"), ("user.name", "t")] {
            git(repo, &["config", key, value]);
        }
        git(repo, &["commit", "-q", "--allow-empty", "-m", "c"]);
        let found = checkout(repo).unwrap();
        assert_eq!(label(&found.head), "one");
        let (send, told) = mpsc::channel();
        let watcher = watch(&found.git_dir, move || {
            let _ = send.send(());
        });
        assert!(watcher.is_some());
        git(repo, &["checkout", "-q", "-b", "two"]);
        told.recv_timeout(Duration::from_secs(20))
            .expect("HEAD changed");
        assert_eq!(label(&checkout(repo).unwrap().head), "two");
        git(repo, &["checkout", "-q", "--detach"]);
        told.recv_timeout(Duration::from_secs(20))
            .expect("HEAD changed");
        assert!(label(&checkout(repo).unwrap().head).starts_with("detached at "));
        drop(watcher);
    }

    #[core::prelude::v1::test]
    fn a_folder_that_is_not_there_is_not_watched() {
        let dir = athena_testdir::tempdir().unwrap();
        assert!(watch(&dir.path().join("none"), || {}).is_none());
    }
}
