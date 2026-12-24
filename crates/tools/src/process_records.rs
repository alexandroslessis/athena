//! What is kept of each background process of a thread the app watches (CP11.24):
//! `<data>/processes/<thread>/<process id>.json`, its last [`ProcessSnapshot`], written when it
//! starts, at most once a second while it prints and when it ends. A card of a process of an
//! earlier run of the app reads it back: one that still says it runs ended when Athena closed
//! ([`ProcessState::Closed`]).
//!
//! A JSON side file and no store column: the store's schema changes only on purpose (rule 4).
//! The files go with their thread ([`forget`]) and with the calls a cut removes ([`prune`]); a
//! branch gets the ones of the calls it keeps ([`copy`]). Only a start makes the folder, and a
//! record that was removed is not written again (the process of a deleted thread can end later).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process::{ProcessSnapshot, ProcessState};

/// The name of a thread's folder of side files.
pub(crate) fn folder_name(session: &str) -> String {
    let plain = !session.is_empty()
        && session.len() <= 80
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    if plain {
        return session.to_string();
    }
    let cleaned: String = session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    // FNV-1a: the name has to be the same in the next run of the app.
    let hash = session
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{cleaned}-{hash:016x}")
}

fn folder(data_dir: &Path, session: &str) -> PathBuf {
    data_dir.join("processes").join(folder_name(session))
}

/// Temp and rename, so a reader never sees half a file. A scanner may hold the old one open for
/// a moment: a few tries.
fn save(path: &Path, snapshot: &ProcessSnapshot) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(snapshot).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    let mut tries = 0;
    loop {
        match std::fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(_) if tries < 4 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                return Err(error);
            }
        }
    }
}

/// One process's record, written by the one task that watches the process.
pub(crate) struct RecordFile {
    path: PathBuf,
    written: bool,
}

impl RecordFile {
    pub(crate) fn new(data_dir: &Path, session: &str, process_id: &str) -> Self {
        Self {
            path: folder(data_dir, session).join(format!("{process_id}.json")),
            written: false,
        }
    }

    /// Writes `snapshot` off the async workers. The first write makes the folder; a later one
    /// whose folder or file is gone (the thread was deleted, the call cut) writes nothing.
    pub(crate) async fn write(&mut self, snapshot: ProcessSnapshot) {
        let (path, written) = (self.path.clone(), self.written);
        self.written = tokio::task::spawn_blocking(move || {
            if !written
                && let Some(folder) = path.parent()
                && let Err(error) = std::fs::create_dir_all(folder)
            {
                tracing::warn!("creating {} failed: {error}", folder.display());
            }
            if written && !path.exists() {
                return written;
            }
            match save(&path, &snapshot) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!("saving {} failed: {error}", path.display());
                    written
                }
            }
        })
        .await
        .unwrap_or(written);
    }
}

/// The record files of a thread.
fn files(data_dir: &Path, session: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder(data_dir, session)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect()
}

fn load(path: &Path) -> Option<ProcessSnapshot> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// What is kept of the thread's processes, oldest first. One that still says it runs was cut off
/// with the app: it reads as [`ProcessState::Closed`] (whoever has the running ones takes theirs
/// instead). Blocking.
pub fn read(data_dir: &Path, session: &str) -> Vec<ProcessSnapshot> {
    let mut records: Vec<ProcessSnapshot> = files(data_dir, session)
        .iter()
        .filter_map(|path| load(path))
        .map(|mut record| {
            if record.state == ProcessState::Running {
                record.state = ProcessState::Closed;
            }
            record
        })
        .collect();
    records.sort_by(|a, b| (a.started_ms, &a.id).cmp(&(b.started_ms, &b.id)));
    records
}

/// Removes a deleted thread's records. Blocking.
pub fn forget(data_dir: &Path, session: &str) {
    let folder = folder(data_dir, session);
    // A write on its way holds its file for a moment.
    for _ in 0..5 {
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    tracing::warn!("removing {} failed", folder.display());
}

/// Removes the records of calls not in `calls`, the ids of the calls the thread's conversation
/// still has: they were cut. One that cannot be read now (it is just being written) stays.
/// Blocking.
pub fn prune(data_dir: &Path, session: &str, calls: &HashSet<String>) {
    for path in files(data_dir, session) {
        let cut = load(&path)
            .is_some_and(|record| record.call_id.is_none_or(|call| !calls.contains(&call)));
        if cut && let Err(error) = std::fs::remove_file(&path) {
            tracing::warn!("removing {} failed: {error}", path.display());
        }
    }
}

/// Gives a branch the records of the calls it took over (`calls`), except those of the processes
/// in `running`: they go on in the thread they came from. Blocking.
pub fn copy(
    data_dir: &Path,
    from: &str,
    to: &str,
    calls: &HashSet<String>,
    running: &HashSet<String>,
) {
    let taken: Vec<PathBuf> = files(data_dir, from)
        .into_iter()
        .filter(|path| {
            load(path).is_some_and(|record| {
                !running.contains(&record.id)
                    && record.call_id.is_some_and(|call| calls.contains(&call))
            })
        })
        .collect();
    if taken.is_empty() {
        return;
    }
    let folder = folder(data_dir, to);
    let copied = std::fs::create_dir_all(&folder).and_then(|()| {
        taken.iter().try_for_each(|path| {
            let name = path.file_name().unwrap_or_default();
            std::fs::copy(path, folder.join(name)).map(|_| ())
        })
    });
    if let Err(error) = copied {
        tracing::warn!("copying the processes' records of {from} failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, call: &str, state: ProcessState, started_ms: i64) -> ProcessSnapshot {
        ProcessSnapshot {
            id: id.into(),
            call_id: Some(call.into()),
            command: "npm run dev".into(),
            cwd: "C:/p".into(),
            started_ms,
            ended_ms: None,
            state,
            tail: "ready".into(),
            lines: 1,
            seq: 3,
        }
    }

    async fn write(data: &Path, session: &str, snapshot: &ProcessSnapshot) -> RecordFile {
        let mut file = RecordFile::new(data, session, &snapshot.id);
        file.write(snapshot.clone()).await;
        file
    }

    fn calls(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    fn ids(records: &[ProcessSnapshot]) -> Vec<&str> {
        records.iter().map(|r| r.id.as_str()).collect()
    }

    #[tokio::test]
    async fn a_record_that_still_runs_reads_as_closed_with_athena() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = dir.path();
        write(
            data,
            "s1",
            &record("proc_b", "c2", ProcessState::Running, 2),
        )
        .await;
        write(
            data,
            "s1",
            &record("proc_a", "c1", ProcessState::Exited { code: Some(1) }, 1),
        )
        .await;
        let read_back = read(data, "s1");
        assert_eq!(ids(&read_back), ["proc_a", "proc_b"], "oldest first");
        assert_eq!(read_back[0].state, ProcessState::Exited { code: Some(1) });
        assert_eq!(read_back[1].state, ProcessState::Closed);
        assert_eq!(read_back[1].tail, "ready", "its last output stays");
        assert!(read(data, "s2").is_empty());
        // No half-written file stays, and a file that does not read is no record.
        std::fs::write(folder(data, "s1").join("proc_c.json"), "{\"id\":").unwrap();
        std::fs::write(folder(data, "s1").join("proc_d.json.tmp"), "x").unwrap();
        assert_eq!(read(data, "s1").len(), 2);
    }

    #[tokio::test]
    async fn a_removed_record_is_not_written_again() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = dir.path();
        let first = record("proc_a", "c1", ProcessState::Running, 1);
        let mut file = write(data, "s1", &first).await;
        forget(data, "s1");
        forget(data, "s1");
        file.write(record("proc_a", "c1", ProcessState::Stopped, 1))
            .await;
        assert!(!folder(data, "s1").exists());

        let mut file = write(data, "s2", &first).await;
        prune(data, "s2", &calls(&[]));
        file.write(record("proc_a", "c1", ProcessState::Stopped, 1))
            .await;
        assert!(read(data, "s2").is_empty());
    }

    #[tokio::test]
    async fn a_cut_removes_its_calls_records_and_a_branch_takes_the_ended_ones_it_keeps() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = dir.path();
        for (id, call, state) in [
            ("proc_a", "c1", ProcessState::Exited { code: Some(0) }),
            ("proc_b", "c2", ProcessState::Running),
            ("proc_c", "c3", ProcessState::Stopped),
        ] {
            write(data, "s1", &record(id, call, state, 1)).await;
        }
        copy(data, "s1", "s2", &calls(&["c1", "c2"]), &calls(&["proc_b"]));
        assert_eq!(ids(&read(data, "s2")), ["proc_a"]);
        // One left over from an earlier run (nothing runs it) is taken along.
        copy(data, "s1", "s3", &calls(&["c2"]), &calls(&[]));
        assert_eq!(ids(&read(data, "s3")), ["proc_b"]);
        copy(data, "s1", "s4", &calls(&["c9"]), &calls(&[]));
        assert!(!folder(data, "s4").exists());

        prune(data, "s1", &calls(&["c2", "c3"]));
        assert_eq!(ids(&read(data, "s1")), ["proc_b", "proc_c"]);
        prune(data, "s1", &calls(&[]));
        assert!(read(data, "s1").is_empty());
        prune(data, "never was", &calls(&[]));
    }

    #[test]
    fn an_odd_thread_id_is_still_a_folder_of_its_own() {
        let odd = "call:1/..\\x";
        let name = folder_name(odd);
        assert!(
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)),
            "{name}"
        );
        assert_ne!(folder_name("A/b"), folder_name("a/b"));
        assert_eq!(folder_name("ses_1-a"), "ses_1-a");
        assert_eq!(folder_name(odd), name);
    }
}
