//! The watch on the repository's `HEAD` behind the branch the header chip and the thread details
//! card show: when `HEAD` is written or replaced (a checkout in a terminal or another program), the
//! thread's model reads its header again. The operating system tells us; nothing polls. The model
//! also reads again when a turn ends and when the window comes forward. (Until CP11.1 the watch
//! belonged to the branch line under the composer, which is gone; CP11.3's branch selector needs it.)
//!
//! t3code: none.

use std::path::Path;

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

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

    use athena_core::git::{Head, checkout, git};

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
        assert_eq!(found.head, Head::Branch("one".into()));
        let (send, told) = mpsc::channel();
        let watcher = watch(&found.git_dir, move || {
            let _ = send.send(());
        });
        assert!(watcher.is_some());
        git(repo, &["checkout", "-q", "-b", "two"]);
        told.recv_timeout(Duration::from_secs(20))
            .expect("HEAD changed");
        assert_eq!(checkout(repo).unwrap().head, Head::Branch("two".into()));
        git(repo, &["checkout", "-q", "--detach"]);
        told.recv_timeout(Duration::from_secs(20))
            .expect("HEAD changed");
        assert!(matches!(checkout(repo).unwrap().head, Head::Detached(_)));
        drop(watcher);
    }

    #[core::prelude::v1::test]
    fn a_folder_that_is_not_there_is_not_watched() {
        let dir = athena_testdir::tempdir().unwrap();
        assert!(watch(&dir.path().join("none"), || {}).is_none());
    }
}
