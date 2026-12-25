//! What a thread's background work came to, until the agent has read it (CP11.25): one file per
//! job in `<data>/background/<thread>/`. A job is a subagent of `delegate_task(background=true)` or
//! a process of `terminal(background=true, notify=true)`. A JSON side file and no store column: the
//! store's schema changes only on purpose (rule 4).
//!
//! - **While a job runs** it has `<id>.running`, which holds what the agent is told should the job
//!   never end, and which the process that runs it keeps open. One that nobody holds open was left
//!   by an Athena that is gone: its job ended when Athena closed ([`JobEnd::Closed`]).
//! - **When it ends** its result is written to `<id>.json`, and the running file goes.
//! - **When the agent was told**, the file is removed ([`BackgroundResults::remove`]), by the turn that
//!   put it in the conversation and only once that is saved. In between, the note in the
//!   conversation names the job, and the runtime leaves out what is named there
//!   (`crates/runtime/src/background.rs`): a crash at any point neither loses a result nor gives it
//!   twice.
//!
//! One file per job, so that the app and the editor agent, two processes on one data folder, never
//! rewrite each other's. The files go with their thread ([`forget`]) and with the calls a cut removes
//! ([`prune`]); the result of a job whose files are gone is not written again.

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::process_records::folder_name;

const RUNNING: &str = "running";
const ENDED: &str = "json";
/// The longest [`FinishedJob::name`], in characters.
const NAME_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Subagent,
    Process,
}

/// How a background job ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobEnd {
    Completed,
    Failed,
    /// The user (or the agent) stopped it.
    Stopped,
    /// It ran when Athena, or its thread, was closed.
    Closed,
}

/// A background job that has ended, as the agent is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishedJob {
    /// `sa-…` or `proc_…`.
    pub id: String,
    pub kind: JobKind,
    /// The first line of the subagent's goal or of the command ([`job_name`]).
    pub name: String,
    /// The tool call that started it, whose card it is (`None`: a script started it).
    pub call_id: Option<String>,
    /// Its place among the call's subagents; 0 for a process.
    #[serde(default)]
    pub index: usize,
    /// Unix milliseconds.
    pub ended_ms: i64,
    pub end: JobEnd,
    /// What came of it: the subagent's summary, or the exit code and the last output.
    pub text: String,
    /// The user's message that a subagent went on with after it had ended (CP12.3): each such run is
    /// a job of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The id of a subagent's run as a job, from 1: the first has the subagent's own.
pub fn run_job_id(subagent_id: &str, run: u64) -> String {
    match run {
        0 | 1 => subagent_id.to_string(),
        run => format!("{subagent_id}-r{run}"),
    }
}

impl FinishedJob {
    /// The subagent's own id, and which of its runs this is ([`run_job_id`]).
    pub fn run(&self) -> (&str, u64) {
        self.id
            .rsplit_once("-r")
            .filter(|_| self.kind == JobKind::Subagent)
            .and_then(|(id, run)| Some((id, run.parse().ok()?)))
            .unwrap_or((&self.id, 1))
    }

    /// Whether an idle agent is woken for it: not when the user stopped it, and not for what an
    /// earlier run of Athena left (it goes with the user's next message).
    pub fn wakes(&self) -> bool {
        matches!(self.end, JobEnd::Completed | JobEnd::Failed)
    }
}

/// The first line of a goal or a command that says something, shortened.
pub fn job_name(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    match line.char_indices().nth(NAME_CHARS) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line.to_string(),
    }
}

fn folder(data_dir: &Path, session: &str) -> PathBuf {
    data_dir.join("background").join(folder_name(session))
}

/// Opens a running job's file for as long as the job runs. Others may read and remove it.
fn hold(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // FILE_SHARE_READ | FILE_SHARE_DELETE.
        options.share_mode(0x1 | 0x4);
    }
    options.open(path)
}

/// Whether nobody holds a running job's file open: the Athena that ran it is gone. (Windows, the
/// only system Athena runs on: elsewhere a file open in another process can't be told apart.)
fn is_orphan(path: &Path) -> bool {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.share_mode(0);
    }
    options.open(path).is_ok()
}

/// Temp and rename, so a reader never sees half a file. A scanner may hold the old one open for a
/// moment: a few tries.
fn save(path: &Path, job: &FinishedJob) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(job).map_err(std::io::Error::other)?;
    let temp = path.with_extension("tmp");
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

fn load(path: &Path) -> Option<FinishedJob> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn files(folder: &Path, extension: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == extension))
        .collect()
}

/// Whether the thread's folder has the file of a job. Blocking.
pub fn any(data_dir: &Path, session: &str) -> bool {
    let folder = folder(data_dir, session);
    [ENDED, RUNNING].iter().any(|kind| !files(&folder, kind).is_empty())
}

fn remove(path: &Path) {
    if let Err(error) = std::fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("removing {} failed: {error}", path.display());
    }
}

/// The results of one thread's background jobs.
pub struct BackgroundResults {
    folder: PathBuf,
    /// Something may be waiting: a look that finds nothing clears it, so that an agent's step
    /// reads the folder only when there may be a reason to. What another process leaves (the
    /// editor agent, for the app) does not set it: a turn's start does ([`Self::look_again`]).
    may_wait: AtomicBool,
    /// The thread was closed here ([`Self::close`]).
    closed: AtomicBool,
    /// Results that could not be written: kept for as long as the app runs.
    unsaved: Mutex<Vec<FinishedJob>>,
}

impl BackgroundResults {
    pub fn new(data_dir: &Path, session: &str) -> Arc<Self> {
        Arc::new(Self {
            folder: folder(data_dir, session),
            may_wait: AtomicBool::new(true),
            closed: AtomicBool::new(false),
            unsaved: Mutex::default(),
        })
    }

    fn path(&self, id: &str, extension: &str) -> PathBuf {
        self.folder.join(format!("{id}.{extension}"))
    }

    /// A job starts. `closed`: what the agent is told of it should it never end here. Blocking.
    pub fn begin(self: &Arc<Self>, closed: &FinishedJob) -> RunningJob {
        let path = self.path(&closed.id, RUNNING);
        let written = std::fs::create_dir_all(&self.folder)
            .and_then(|()| hold(&path))
            .and_then(|file| {
                serde_json::to_writer(&file, closed)?;
                Ok(file)
            });
        if let Err(error) = &written {
            tracing::warn!("writing {} failed: {error}", path.display());
        }
        RunningJob {
            results: self.clone(),
            file: written.ok(),
        }
    }

    /// Whether [`Self::waiting`] may find something. In memory.
    pub fn may_wait(&self) -> bool {
        self.may_wait.load(Ordering::SeqCst)
    }

    /// A turn starts: the thread may have been used by another process since the last look.
    pub fn look_again(&self) {
        self.may_wait.store(true, Ordering::SeqCst);
    }

    /// The results that wait for the agent, in the order the jobs ended. Blocking.
    pub fn waiting(&self) -> Vec<FinishedJob> {
        // Before the look: a job that ends during it sets it again.
        self.may_wait.store(false, Ordering::SeqCst);
        let mut jobs: Vec<FinishedJob> = files(&self.folder, ENDED)
            .iter()
            .filter_map(|path| load(path))
            .collect();
        for path in files(&self.folder, RUNNING) {
            let Some(job) = is_orphan(&path).then(|| load(&path)).flatten() else {
                continue;
            };
            // One that did end, whose Athena was closed before it could remove this file.
            if jobs.iter().any(|ended| ended.id == job.id) {
                remove(&path);
            } else {
                jobs.push(job);
            }
        }
        for job in self.unsaved.lock().iter() {
            if jobs.iter().all(|saved| saved.id != job.id) {
                jobs.push(job.clone());
            }
        }
        jobs.sort_by(|a, b| (a.ended_ms, &a.id).cmp(&(b.ended_ms, &b.id)));
        if !jobs.is_empty() {
            self.may_wait.store(true, Ordering::SeqCst);
        }
        jobs
    }

    /// Drops the results of `ids`: a note in the conversation holds them. Blocking.
    pub fn remove(&self, ids: &HashSet<String>) {
        self.unsaved.lock().retain(|job| !ids.contains(&job.id));
        for id in ids {
            remove(&self.path(id, ENDED));
            let running = self.path(id, RUNNING);
            if running.exists() && is_orphan(&running) {
                remove(&running);
            }
        }
    }

    /// Lets `jobs` wait again: the messages that told the agent of them were cut. Blocking.
    pub fn put_back(&self, jobs: &[FinishedJob]) {
        if jobs.is_empty() {
            return;
        }
        if let Err(error) = std::fs::create_dir_all(&self.folder) {
            tracing::warn!("creating {} failed: {error}", self.folder.display());
        }
        for job in jobs {
            self.keep(job);
        }
    }

    fn keep(&self, job: &FinishedJob) {
        let path = self.path(&job.id, ENDED);
        if let Err(error) = save(&path, job) {
            tracing::warn!("saving {} failed: {error}", path.display());
            let mut unsaved = self.unsaved.lock();
            unsaved.retain(|kept| kept.id != job.id);
            unsaved.push(job.clone());
        }
        self.may_wait.store(true, Ordering::SeqCst);
    }

    /// The thread is closed here, and its jobs are ended with it: from now on they leave their
    /// running files, so that the agent is told so when the thread is next used.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

/// A job that runs: dropped without [`Self::finish`], it ended when Athena closed.
pub struct RunningJob {
    results: Arc<BackgroundResults>,
    /// None when it could not be written.
    file: Option<File>,
}

impl Drop for RunningJob {
    fn drop(&mut self) {
        self.file = None;
        self.results.may_wait.store(true, Ordering::SeqCst);
    }
}

impl RunningJob {
    /// Lets the result wait for the agent; `false` when it does not: the thread was closed, or
    /// deleted, or the call that started the job was cut. Blocking.
    pub fn finish(mut self, job: &FinishedJob) -> bool {
        if self.results.closed.load(Ordering::SeqCst) {
            return false;
        }
        let running = self.results.path(&job.id, RUNNING);
        let Some(file) = self.file.take() else {
            self.results.put_back(std::slice::from_ref(job));
            return true;
        };
        if !running.exists() {
            return false;
        }
        self.results.keep(job);
        drop(file);
        remove(&running);
        true
    }
}

/// Removes a deleted thread's results. Blocking.
pub fn forget(data_dir: &Path, session: &str) {
    let folder = folder(data_dir, session);
    // A result on its way holds its file for a moment.
    for _ in 0..5 {
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    tracing::warn!("removing {} failed", folder.display());
}

/// Removes what belongs to calls not in `calls`, the ids of the calls the thread's conversation
/// still has: they were cut. Jobs that still run lose their files too, so their results are not
/// written. Blocking.
pub fn prune(data_dir: &Path, session: &str, calls: &HashSet<String>) {
    let folder = folder(data_dir, session);
    for path in [ENDED, RUNNING].iter().flat_map(|e| files(&folder, e)) {
        let cut = load(&path)
            .and_then(|job| job.call_id)
            .is_some_and(|call| !calls.contains(&call));
        if cut {
            remove(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, call: &str, end: JobEnd, ended_ms: i64) -> FinishedJob {
        FinishedJob {
            id: id.into(),
            kind: JobKind::Process,
            name: "npm test".into(),
            call_id: Some(call.into()),
            index: 0,
            ended_ms,
            end,
            text: "Exit code: 0".into(),
            message: None,
        }
    }

    fn ids(jobs: &[FinishedJob]) -> Vec<&str> {
        jobs.iter().map(|job| job.id.as_str()).collect()
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn a_result_waits_until_it_is_removed_also_for_the_next_run_of_the_app() {
        let dir = athena_testdir::tempdir().unwrap();
        let results = BackgroundResults::new(dir.path(), "s1");
        assert!(results.may_wait(), "an earlier run may have left something");
        assert!(results.waiting().is_empty());
        assert!(!results.may_wait());

        let late = results.begin(&job("proc_b", "c2", JobEnd::Closed, 0));
        let early = results.begin(&job("proc_a", "c1", JobEnd::Closed, 0));
        assert!(results.waiting().is_empty(), "both still run");
        assert!(late.finish(&job("proc_b", "c2", JobEnd::Failed, 20)));
        assert!(results.may_wait());
        assert!(early.finish(&job("proc_a", "c1", JobEnd::Completed, 10)));
        assert_eq!(ids(&results.waiting()), ["proc_a", "proc_b"], "as they ended");
        assert!(results.may_wait(), "they still wait");

        let next_run = BackgroundResults::new(dir.path(), "s1");
        assert_eq!(next_run.waiting(), results.waiting());
        assert!(BackgroundResults::new(dir.path(), "s2").waiting().is_empty());
        next_run.remove(&set(&["proc_a", "never was"]));
        assert_eq!(ids(&results.waiting()), ["proc_b"]);
        results.put_back(&[job("proc_a", "c1", JobEnd::Completed, 10)]);
        assert_eq!(ids(&next_run.waiting()), ["proc_a", "proc_b"]);
    }

    /// Only a job nobody runs any more is over: not one of another window, whose file is open.
    #[test]
    #[cfg(windows)]
    fn a_job_that_ran_when_athena_closed_is_told_as_that() {
        let dir = athena_testdir::tempdir().unwrap();
        let ran = BackgroundResults::new(dir.path(), "s1");
        let running = ran.begin(&job("proc_a", "c1", JobEnd::Closed, 5));
        let other = BackgroundResults::new(dir.path(), "s1");
        assert!(other.waiting().is_empty());
        // The app goes away with the job.
        drop(running);
        let left = other.waiting();
        assert_eq!(ids(&left), ["proc_a"]);
        assert_eq!(left[0].end, JobEnd::Closed);
        assert!(!left[0].wakes());
        other.remove(&set(&["proc_a"]));
        assert!(other.waiting().is_empty());

        // Closed with the app still there: the job's end is not its own.
        let running = ran.begin(&job("proc_b", "c1", JobEnd::Closed, 5));
        ran.close();
        assert!(!running.finish(&job("proc_b", "c1", JobEnd::Stopped, 6)));
        assert_eq!(other.waiting()[0].end, JobEnd::Closed);

        // Closed between its result and the end of its running file: told once, as it ended.
        other.put_back(&[job("proc_b", "c1", JobEnd::Completed, 7)]);
        assert_eq!(other.waiting().len(), 1);
        assert_eq!(other.waiting()[0].end, JobEnd::Completed);
    }

    #[test]
    fn a_deleted_thread_or_a_cut_call_gets_no_result() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = dir.path();
        let results = BackgroundResults::new(data, "s1");
        let running = results.begin(&job("proc_a", "c1", JobEnd::Closed, 0));
        forget(data, "s1");
        forget(data, "s1");
        assert!(!running.finish(&job("proc_a", "c1", JobEnd::Completed, 1)));
        assert!(!folder(data, "s1").exists());

        let cut = results.begin(&job("proc_b", "c1", JobEnd::Closed, 0));
        let kept = results.begin(&job("proc_c", "c2", JobEnd::Closed, 0));
        results.put_back(&[
            job("proc_d", "c1", JobEnd::Completed, 1),
            FinishedJob {
                call_id: None,
                ..job("proc_e", "", JobEnd::Completed, 2)
            },
        ]);
        prune(data, "s1", &set(&["c2"]));
        assert!(!cut.finish(&job("proc_b", "c1", JobEnd::Completed, 3)));
        assert!(kept.finish(&job("proc_c", "c2", JobEnd::Completed, 4)));
        assert_eq!(
            ids(&results.waiting()),
            ["proc_e", "proc_c"],
            "one that a script started belongs to no call"
        );
    }

    #[test]
    fn a_result_that_cannot_be_written_is_kept_while_the_app_runs() {
        let dir = athena_testdir::tempdir().unwrap();
        // A file where the folder should be.
        std::fs::write(dir.path().join("background"), "x").unwrap();
        let results = BackgroundResults::new(dir.path(), "s1");
        let running = results.begin(&job("proc_a", "c1", JobEnd::Closed, 0));
        assert!(running.finish(&job("proc_a", "c1", JobEnd::Completed, 1)));
        assert_eq!(ids(&results.waiting()), ["proc_a"]);
        results.remove(&set(&["proc_a"]));
        assert!(results.waiting().is_empty());
    }

    #[test]
    fn a_job_is_named_by_its_first_line() {
        assert_eq!(job_name("\n  cargo test \nmore"), "cargo test");
        assert_eq!(job_name(""), "");
        let long = job_name(&"é".repeat(300));
        assert_eq!(long.chars().count(), NAME_CHARS + 1);
        assert!(long.ends_with('…'));
    }
}
