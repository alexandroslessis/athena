//! What each file held before the agent wrote it, kept per thread, so that a message sent again in
//! other words (CP11.17) finds the files as they were when it was first sent.
//!
//! A checkpoint is a whole project, once per turn, and says nothing about which thread wrote what.
//! This log does: one line before every `write_file` and `patch` (its thread, the message that
//! holds the call, the file, what the file held) and one after it (what the write left). The
//! contents are blobs in the checkpoint store, under the checkpoints' own rules: nothing the
//! project ignores, nothing over the size limit, nothing while checkpoints are off. The line is
//! written in those cases too, without a content, so that a file the agent changed is never
//! missing from the list: it is one that cannot be put back.
//!
//! The log is `checkpoints/edits/<session>.jsonl`, only ever appended to. Messages come and go (a
//! retry leaves the files as they are, a cut may be undone), so a line is not removed with its
//! message. A file that is put back is a line too, so the log is always the whole chain of what
//! Athena did to a file. Each cut of the thread is a line as well, with how many messages it kept:
//! what was written since a message was sent is what comes after the last cut at or before its
//! place ([`Checkpoints::writes_from`]). Ids would not tell: some servers give every reply the
//! same one, and a call's id is used again after a cut.
//!
//! Putting files back is all or nothing, and never touches a file that something else changed, nor
//! one whose folder has since become a link to another place: [`Checkpoints::plan_put_back`] says
//! what would happen to each file, [`Checkpoints::put_back`] does it (checking each file again
//! right before it writes, and taking back what it did when one fails), and
//! [`Checkpoints::undo_put_back`] writes the agent's work back when the prompt could not be sent.
//! After a crash in between, [`Checkpoints::back_to`] does that from the log.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{Checkpoints, canonical, exceeds_size_cap, isolated_git, key, run_raw};

/// The message a write belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditOrigin {
    /// The thread (for a subagent's write, the thread that started it).
    pub session: String,
    /// The thread's message that holds the call.
    pub message: String,
    /// The `delegate_task` call a subagent's write was made in; `None` for the thread's own.
    pub within: Option<String>,
}

/// What is at a file's path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    Nothing,
    /// A file; the SHA-256 of its content.
    File(String),
}

/// What a file held before a write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "was", rename_all = "snake_case")]
pub enum Before {
    /// There was no file.
    Absent,
    /// Its content, as a blob of the checkpoint store; `hash` is the content's SHA-256.
    Kept { blob: String, hash: String },
    /// A content that was not kept. `hash` is missing when the file could not be read.
    NotKept { why: NotKept, hash: Option<String> },
}

/// Why a content was not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotKept {
    /// Checkpoints were off.
    Off,
    /// The project ignores the file, or checkpoints leave its kind out.
    Ignored,
    TooLarge,
    /// It could not be read or stored.
    Failed,
}

/// One write of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoggedWrite {
    /// When it began, in milliseconds since the epoch.
    pub at: i64,
    /// The message that holds the call; empty for a file Athena put back itself.
    pub message: String,
    pub call: String,
    pub within: Option<String>,
    pub path: PathBuf,
    pub before: Before,
    /// What the write left; `None` when it did not finish.
    pub after: Option<Found>,
}

/// A line of the log.
#[derive(Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Line {
    Began {
        id: String,
        at: i64,
        message: String,
        call: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        within: Option<String>,
        path: PathBuf,
        before: Before,
    },
    Wrote {
        id: String,
        path: PathBuf,
        left: Found,
    },
    /// The thread was cut; `kept`: how many messages are left.
    Cut { kept: usize },
    /// The last cut that still stood was undone.
    CutUndone,
}

/// The log, read.
#[derive(Default)]
struct Log {
    writes: Vec<LoggedWrite>,
    /// Each cut that stands: how many writes came before it, and how many messages it kept.
    cuts: Vec<(usize, usize)>,
}

/// A place in a thread's log ([`Checkpoints::log_place`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogPlace {
    writes: usize,
    cuts: usize,
}

/// A write whose line is in the log and whose end is not.
#[derive(Clone, Debug)]
pub(crate) struct Begun {
    session: String,
    id: String,
}

/// Why a file stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stays {
    /// Its content before the agent's first write was not kept.
    NotKept(NotKept),
    /// It is not what the agent left: something else wrote it since (or between two writes).
    ChangedSince,
}

/// What putting a file back means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// It is as it was before the first of the writes: nothing to do.
    AsBefore,
    /// It gets the content it had; `None`: it did not exist, so it goes.
    PutBack {
        content: Option<Vec<u8>>,
        /// What the agent left, which must still be there.
        left: Found,
    },
    Stays(Stays),
}

/// A file the writes touched, with what putting it back means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePlan {
    pub path: PathBuf,
    pub step: Step,
}

/// Files that were put back, with what they held just before.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PutBack {
    session: String,
    home: PathBuf,
    files: Vec<Done>,
}

/// Files that were not put back, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotPutBack {
    /// The file that could not be, with the reason.
    pub why: String,
    /// The files that had been put back by then and did not get the agent's work again; without
    /// any, nothing was changed.
    pub left: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
struct Done {
    path: PathBuf,
    /// The agent's content, which was replaced; `None`: there was no file.
    replaced: Option<Vec<u8>>,
    /// What is there now.
    now: Found,
}

impl PutBack {
    /// The files put back.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().map(|done| done.path.as_path())
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

impl Checkpoints {
    fn edits_path(&self, session: &str) -> Option<PathBuf> {
        let plain = !session.is_empty()
            && session
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        plain.then(|| self.base.join("edits").join(format!("{session}.jsonl")))
    }

    fn append(&self, session: &str, line: &Line) -> std::io::Result<()> {
        let Some(path) = self.edits_path(session) else {
            return Err(std::io::Error::other("not a session's id"));
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut text = serde_json::to_string(line)?;
        text.push('\n');
        // One write per line: two subagents of a thread may log at once.
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        file.write_all(text.as_bytes())
    }

    /// Notes that `call` is about to write `path`, with what the file holds now. `None` when it
    /// could not be noted (the write goes on: the file is then one that is not put back).
    /// Blocking.
    pub(crate) fn log_begin(
        &self,
        origin: &EditOrigin,
        call: &str,
        path: &Path,
        home: &Path,
    ) -> Option<Begun> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let at = chrono::Utc::now().timestamp_millis();
        let id = format!("{at:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed));
        let path = settled(path);
        let line = Line::Began {
            id: id.clone(),
            at,
            message: origin.message.clone(),
            call: call.to_string(),
            within: origin.within.clone(),
            before: self.content_before(&path, home),
            path,
        };
        match self.append(&origin.session, &line) {
            Ok(()) => Some(Begun {
                session: origin.session.clone(),
                id,
            }),
            Err(error) => {
                tracing::warn!("a write in {} was not logged: {error}", origin.session);
                None
            }
        }
    }

    /// Notes what the write left. Blocking.
    pub(crate) fn log_wrote(&self, begun: &Begun, path: &Path) {
        let path = settled(path);
        let Ok(left) = state_of(&path) else {
            return;
        };
        let line = Line::Wrote {
            id: begun.id.clone(),
            path,
            left,
        };
        if let Err(error) = self.append(&begun.session, &line) {
            tracing::warn!("a write in {} was not logged: {error}", begun.session);
        }
    }

    fn content_before(&self, path: &Path, home: &Path) -> Before {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Before::Absent,
            Err(_) => {
                return Before::NotKept {
                    why: NotKept::Failed,
                    hash: None,
                };
            }
        };
        let hash = hash_of(&bytes);
        match self.keep(path, home) {
            Ok(blob) => Before::Kept { blob, hash },
            Err(why) => Before::NotKept {
                why,
                hash: Some(hash),
            },
        }
    }

    /// Stores a file's content as a blob, under the rules a checkpoint has for it.
    fn keep(&self, path: &Path, home: &Path) -> Result<String, NotKept> {
        if !self.enabled() {
            return Err(NotKept::Off);
        }
        if exceeds_size_cap(path) {
            return Err(NotKept::TooLarge);
        }
        let workdir = self.working_dir_for(path, home);
        let file = path.to_string_lossy();
        let _guard = self.lock.lock();
        self.init_store().map_err(|_| NotKept::Failed)?;
        let index = self.index_path(&workdir);
        // With the project's own index, as a checkpoint is taken: the same files are left out.
        let (ignored, _, error) = self.git(
            &["check-ignore", "-q", "--", &file],
            &workdir,
            index.is_file().then_some(index.as_path()),
        );
        if ignored {
            return Err(NotKept::Ignored);
        }
        // Not "no" but a failure: nothing is stored on a guess (the file may hold secrets).
        if !error.is_empty() {
            return Err(NotKept::Failed);
        }
        let (stored, blob, _) = self.git(
            &["hash-object", "-w", "--no-filters", "--", &file],
            &workdir,
            None,
        );
        if stored && !blob.is_empty() {
            Ok(blob)
        } else {
            Err(NotKept::Failed)
        }
    }

    /// A stored content, when it is there and is the one the log names.
    fn kept(&self, blob: &str, hash: &str) -> Option<Vec<u8>> {
        let valid = (40..=64).contains(&blob.len()) && blob.chars().all(|c| c.is_ascii_hexdigit());
        if !valid {
            return None;
        }
        let mut command = isolated_git();
        command
            .args(["cat-file", "blob", blob])
            .current_dir(&self.base)
            .env("GIT_DIR", self.store());
        let (ok, bytes, _) = run_raw(command);
        (ok && hash_of(&bytes) == hash).then_some(bytes)
    }

    /// Notes that the thread was cut to its first `kept` messages. Blocking.
    pub fn log_cut(&self, session: &str, kept: usize) {
        self.append_to_log(session, &Line::Cut { kept });
    }

    /// Notes that the last cut was undone: its messages are back. Blocking.
    pub fn log_cut_undone(&self, session: &str) {
        self.append_to_log(session, &Line::CutUndone);
    }

    /// A line about the writes in a log; a thread with no writes has none.
    fn append_to_log(&self, session: &str, line: &Line) {
        if !self.edits_path(session).is_some_and(|path| path.is_file()) {
            return;
        }
        if let Err(error) = self.append(session, line) {
            tracing::warn!("a cut of {session} was not logged: {error}");
        }
    }

    /// The writes logged for a thread, in the order they began. Blocking.
    pub fn logged_writes(&self, session: &str) -> Vec<LoggedWrite> {
        self.read_log(session).writes
    }

    /// The writes logged since the message now at `index` (0-based) was sent: its turn's, those
    /// of the turns after it, and those of turns that were cut off after it meanwhile. A turn
    /// before it that ended in the same moment may have some among them. Blocking.
    pub fn writes_from(&self, session: &str, index: usize) -> Vec<LoggedWrite> {
        let mut log = self.read_log(session);
        // The message was sent after every cut at or before its place: it replaced what was there.
        let start = log
            .cuts
            .iter()
            .filter(|(_, kept)| *kept <= index)
            .map(|(writes, _)| *writes)
            .max()
            .unwrap_or(0);
        log.writes.split_off(start)
    }

    /// Where the thread's log ends now. Blocking.
    pub fn log_place(&self, session: &str) -> LogPlace {
        let log = self.read_log(session);
        LogPlace {
            writes: log.writes.len(),
            cuts: log.cuts.len(),
        }
    }

    /// Takes back what Athena itself did after `place`, when the app closed before a message that
    /// was sent again was stored: the cut no longer stands, and the files that were put back get
    /// the agent's work again. Each by itself: returns the ones that did not (something else
    /// changed them since, or the agent's content was not kept). Doing it twice changes nothing.
    /// Blocking.
    pub fn back_to(&self, session: &str, home: &Path, place: LogPlace) -> Vec<PathBuf> {
        let mut log = self.read_log(session);
        for _ in place.cuts..log.cuts.len() {
            self.log_cut_undone(session);
        }
        let writes = log.writes.split_off(place.writes.min(log.writes.len()));
        let own = writes.iter().filter(|write| write.message.is_empty());
        let mut left = Vec::new();
        for file in self.plan_put_back(own) {
            let done = match file.step {
                Step::AsBefore => true,
                Step::Stays(_) => false,
                Step::PutBack { .. } => self
                    .put_back(session, home, std::slice::from_ref(&file))
                    .is_ok(),
            };
            if !done {
                left.push(file.path);
            }
        }
        left
    }

    fn read_log(&self, session: &str) -> Log {
        let Some(text) = self
            .edits_path(session)
            .and_then(|path| std::fs::read(path).ok())
        else {
            return Log::default();
        };
        let Log {
            mut writes,
            mut cuts,
        } = Log::default();
        let mut at: HashMap<String, usize> = HashMap::new();
        // A line cut short by a crash is skipped: its file is then one the log does not know.
        for line in text
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice::<Line>(line).ok())
        {
            match line {
                Line::Began {
                    id,
                    at: began,
                    message,
                    call,
                    within,
                    path,
                    before,
                } => {
                    at.insert(id, writes.len());
                    writes.push(LoggedWrite {
                        at: began,
                        message,
                        call,
                        within,
                        path,
                        before,
                        after: None,
                    });
                }
                Line::Wrote { id, path, left } => {
                    if let Some(write) = at.get(&id).and_then(|at| writes.get_mut(*at)) {
                        // The file's folder may not have existed before: this is its real path.
                        write.path = path;
                        write.after = Some(left);
                    }
                }
                Line::Cut { kept } => cuts.push((writes.len(), kept)),
                Line::CutUndone => {
                    cuts.pop();
                }
            }
        }
        Log { writes, cuts }
    }

    /// Drops a deleted thread's log. The contents stay in the store, as a checkpoint's do.
    pub fn forget_writes(&self, session: &str) {
        if let Some(path) = self.edits_path(session) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// What undoing `writes` (some of a thread's, in the log's order) means for each file they
    /// touched. Reads the files and the store; changes nothing. Blocking.
    pub fn plan_put_back<'a>(
        &self,
        writes: impl IntoIterator<Item = &'a LoggedWrite>,
    ) -> Vec<FilePlan> {
        let mut files: Vec<(String, Vec<&LoggedWrite>)> = Vec::new();
        for write in writes {
            let key = key(&write.path);
            match files.iter_mut().find(|(k, _)| *k == key) {
                Some((_, of_file)) => of_file.push(write),
                None => files.push((key, vec![write])),
            }
        }
        files
            .into_iter()
            .map(|(_, writes)| FilePlan {
                path: writes[0].path.clone(),
                step: self.step_for(&writes),
            })
            .collect()
    }

    fn step_for(&self, writes: &[&LoggedWrite]) -> Step {
        let first = &writes[0].before;
        // Read through a link, it would be another file.
        if leads_elsewhere(&writes[0].path) {
            return Step::Stays(Stays::ChangedSince);
        }
        let Ok(now) = state_of(&writes[0].path) else {
            return Step::Stays(Stays::ChangedSince);
        };
        if first.found().as_ref() == Some(&now) {
            return Step::AsBefore;
        }
        // Checkpoints that are off put nothing back, also what was kept while they were on.
        if !self.enabled() {
            return Step::Stays(Stays::NotKept(NotKept::Off));
        }
        // Each write must have found what the one before it left, and the last one's result must
        // be there: else something other than the agent wrote the file in between.
        let mut left = first.found();
        for write in writes {
            let before = write.before.found();
            if before.is_none() || before != left {
                return Step::Stays(match &write.before {
                    Before::NotKept { why, hash: None } => Stays::NotKept(*why),
                    _ => Stays::ChangedSince,
                });
            }
            if write.after.is_some() {
                left = write.after.clone();
            }
        }
        if left.as_ref() != Some(&now) {
            return Step::Stays(Stays::ChangedSince);
        }
        let content = match first {
            Before::Absent => None,
            Before::Kept { blob, hash } => match self.kept(blob, hash) {
                Some(bytes) => Some(bytes),
                None => return Step::Stays(Stays::NotKept(NotKept::Failed)),
            },
            Before::NotKept { why, .. } => return Step::Stays(Stays::NotKept(*why)),
        };
        Step::PutBack { content, left: now }
    }

    /// Puts the plan's files back; files that stay, or are as they were, are left alone. All or
    /// nothing: each file is read again first and must still hold what the plan saw, and when one
    /// fails the ones already done get the agent's content back. Blocking.
    pub fn put_back(
        &self,
        session: &str,
        home: &Path,
        plan: &[FilePlan],
    ) -> Result<PutBack, NotPutBack> {
        let mut done = PutBack {
            session: session.to_string(),
            home: home.to_path_buf(),
            files: Vec::new(),
        };
        for file in plan {
            let Step::PutBack { content, left } = &file.step else {
                continue;
            };
            match self.write_logged(&done, &file.path, content.as_deref(), left) {
                Ok(one) => done.files.push(one),
                Err(why) => {
                    return Err(NotPutBack {
                        why: format!("{}: {why}", crate::display_path(&file.path)),
                        left: self.undo_put_back(&done),
                    });
                }
            }
        }
        Ok(done)
    }

    /// Writes the agent's work back, where the file is still as [`Self::put_back`] left it.
    /// Returns the files that could not be: something else wrote them meanwhile, or the disk
    /// refused. Blocking.
    pub fn undo_put_back(&self, put_back: &PutBack) -> Vec<PathBuf> {
        let mut lost = Vec::new();
        for done in put_back.files.iter().rev() {
            let written =
                self.write_logged(put_back, &done.path, done.replaced.as_deref(), &done.now);
            if let Err(why) = written {
                tracing::warn!("{} was not written back: {why}", done.path.display());
                lost.push(done.path.clone());
            }
        }
        lost
    }

    /// Gives a file `content` (`None`: removes it) if `expected` is what it holds, with its lines
    /// in the log. What it held is stored first, as before a write of the agent's.
    fn write_logged(
        &self,
        of: &PutBack,
        path: &Path,
        content: Option<&[u8]>,
        expected: &Found,
    ) -> Result<Done, String> {
        let origin = EditOrigin {
            session: of.session.clone(),
            message: String::new(),
            within: None,
        };
        if leads_elsewhere(path) {
            return Err("its folder is a link to another place now".to_string());
        }
        let begun = self.log_begin(&origin, "", path, &of.home);
        let replaced = match std::fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("could not be read ({error})")),
        };
        if found_in(replaced.as_deref()) != *expected {
            return Err("changed just now".to_string());
        }
        match content {
            Some(content) => {
                replace(path, content).map_err(|e| format!("could not be written ({e})"))?;
            }
            None if replaced.is_some() => {
                std::fs::remove_file(path).map_err(|e| format!("could not be removed ({e})"))?;
            }
            None => {}
        }
        if let Some(begun) = begun {
            self.log_wrote(&begun, path);
        }
        Ok(Done {
            path: path.to_path_buf(),
            replaced,
            now: found_in(content),
        })
    }
}

impl Before {
    /// What was there; `None` when that is not known.
    fn found(&self) -> Option<Found> {
        match self {
            Before::Absent => Some(Found::Nothing),
            Before::Kept { hash, .. } => Some(Found::File(hash.clone())),
            Before::NotKept { hash, .. } => hash.clone().map(Found::File),
        }
    }
}

fn found_in(content: Option<&[u8]>) -> Found {
    content.map_or(Found::Nothing, |bytes| Found::File(hash_of(bytes)))
}

/// Writes `content` beside the file and renames it into place, so a full disk or a crash leaves
/// either the old content or the new one, never a part.
fn replace(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let folder = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(folder)?;
    let mut passing = path.file_name().unwrap_or_default().to_os_string();
    passing.push(format!(".athena-{}", uuid::Uuid::new_v4().simple()));
    let passing = folder.join(passing);
    let written = std::fs::File::create_new(&passing).and_then(|mut file| {
        file.write_all(content)?;
        file.sync_all()
    });
    let renamed = written.and_then(|()| std::fs::rename(&passing, path));
    if renamed.is_err() {
        let _ = std::fs::remove_file(&passing);
    }
    renamed
}

/// What is at `path`. An error for anything that is neither a file nor nothing (a folder, a file
/// that cannot be read).
fn state_of(path: &Path) -> std::io::Result<Found> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(found_in(Some(&bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Found::Nothing),
        Err(error) => Err(error),
    }
}

fn hash_of(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// The file's real path (links and `..` resolved); what does not exist yet is named from the
/// nearest folder that does.
fn settled(path: &Path) -> PathBuf {
    for folder in path.ancestors() {
        if let Some(real) = canonical(folder) {
            return match path.strip_prefix(folder) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    path.to_path_buf()
}

/// Whether a path of the log (a real one, when it was written) goes through a link by now: a
/// folder on it was replaced by a link or a junction, and the file there is not the one the agent
/// wrote.
fn leads_elsewhere(path: &Path) -> bool {
    key(&settled(path)) != key(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        checkpoints: Checkpoints,
        calls: std::cell::Cell<usize>,
        project: athena_testdir::TestDir,
        // Last: the store is in it.
        _data: athena_testdir::TestDir,
    }

    const THREAD: &str = "ses_test";

    fn home() -> &'static Path {
        Path::new(r"C:\nonexistent-home")
    }

    fn rig() -> Rig {
        let data = athena_testdir::tempdir().unwrap();
        let project = athena_testdir::tempdir().unwrap();
        std::fs::write(project.path().join("Cargo.toml"), "[package]").unwrap();
        Rig {
            checkpoints: Checkpoints::new(data.path().join("checkpoints"), true),
            calls: Default::default(),
            project,
            _data: data,
        }
    }

    impl Rig {
        fn path(&self, name: &str) -> PathBuf {
            self.project.path().join(name)
        }

        fn text(&self, name: &str) -> Option<String> {
            std::fs::read_to_string(self.path(name)).ok()
        }

        /// The agent writes `name` in `message`, as the tools do it.
        fn agent_writes(&self, message: &str, name: &str, text: impl AsRef<[u8]>) {
            let begun = self.begins(message, name);
            std::fs::create_dir_all(self.path(name).parent().unwrap()).unwrap();
            std::fs::write(self.path(name), text).unwrap();
            self.checkpoints.log_wrote(&begun, &self.path(name));
        }

        fn begins(&self, message: &str, name: &str) -> Begun {
            self.calls.set(self.calls.get() + 1);
            let origin = EditOrigin {
                session: THREAD.into(),
                message: message.into(),
                within: None,
            };
            self.checkpoints
                .log_begin(
                    &origin,
                    &format!("call_{}", self.calls.get()),
                    &self.path(name),
                    home(),
                )
                .unwrap()
        }

        fn put_back(&self, plan: &[FilePlan]) -> Result<PutBack, NotPutBack> {
            self.checkpoints.put_back(THREAD, home(), plan)
        }

        fn plan(&self, messages: &[&str]) -> Vec<FilePlan> {
            let writes = self.checkpoints.logged_writes(THREAD);
            self.checkpoints.plan_put_back(
                writes
                    .iter()
                    .filter(|w| messages.contains(&w.message.as_str())),
            )
        }

        /// The one file's step.
        fn step(&self, messages: &[&str]) -> Step {
            let mut plan = self.plan(messages);
            assert_eq!(plan.len(), 1, "{plan:?}");
            plan.remove(0).step
        }
    }

    #[test]
    fn a_file_gets_the_content_it_had_byte_for_byte_and_a_new_one_goes() {
        let rig = rig();
        // Line ends, a trailing blank, bytes that are no text: git must not touch any of it.
        let was: &[u8] = b"one\r\ntwo\n\n \xff\0end \n\n";
        std::fs::write(rig.path("a.bin"), was).unwrap();
        rig.agent_writes("m1", "a.bin", "first");
        rig.agent_writes("m1", "a.bin", "second");
        rig.agent_writes("m2", "new/b.txt", "made");
        rig.agent_writes("m2", "new/b.txt", "made again");
        let plan = rig.plan(&["m1", "m2"]);
        let done = rig.put_back(&plan).unwrap();
        assert_eq!(done.paths().count(), 2);
        assert_eq!(std::fs::read(rig.path("a.bin")).unwrap(), was);
        assert_eq!(rig.text("new/b.txt"), None);
        // Again: nothing is left to do.
        assert!(
            rig.plan(&["m1", "m2"])
                .iter()
                .all(|f| f.step == Step::AsBefore)
        );
        // And taken back: the agent's work is there, and the plan is what it was.
        assert_eq!(rig.checkpoints.undo_put_back(&done), Vec::<PathBuf>::new());
        assert_eq!(rig.text("a.bin").as_deref(), Some("second"));
        assert_eq!(rig.text("new/b.txt").as_deref(), Some("made again"));
        assert_eq!(rig.plan(&["m1", "m2"]), plan);
        // Nothing of the writing is left beside the files.
        assert_eq!(std::fs::read_dir(rig.project.path()).unwrap().count(), 3);
    }

    #[test]
    fn only_the_later_messages_writes_are_put_back() {
        let rig = rig();
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        rig.agent_writes("m1", "a.txt", "first turn");
        // By hand between the turns: what the second message found, so it is what comes back.
        std::fs::write(rig.path("a.txt"), "by hand").unwrap();
        rig.agent_writes("m2", "a.txt", "second turn");
        rig.put_back(&rig.plan(&["m2"])).unwrap();
        assert_eq!(rig.text("a.txt").as_deref(), Some("by hand"));
        // From the first message on, the change by hand is in the way.
        assert_eq!(rig.step(&["m1", "m2"]), Step::Stays(Stays::ChangedSince));
    }

    /// A message was sent again and its work put back; the turn after it wrote the same file. From
    /// an earlier message on, the chain holds only with the put-back in it.
    #[test]
    fn putting_back_is_part_of_the_chain() {
        let rig = rig();
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        rig.agent_writes("m1", "a.txt", "one");
        rig.agent_writes("m2", "a.txt", "two");
        rig.agent_writes("m2", "b.txt", "made");
        rig.put_back(&rig.plan(&["m2"])).unwrap();
        rig.agent_writes("m3", "a.txt", "three");
        rig.agent_writes("m3", "b.txt", "made again");
        let all = rig.plan(&["m1", "m2", "", "m3"]);
        rig.put_back(&all).unwrap();
        assert_eq!(rig.text("a.txt").as_deref(), Some("start"));
        assert_eq!(rig.text("b.txt"), None);
        let writes = rig.checkpoints.logged_writes(THREAD);
        assert!(writes.is_sorted_by_key(|w| w.at));
        assert!(writes.iter().all(|w| w.after.is_some()));
    }

    #[test]
    fn what_was_written_since_a_message_starts_after_the_last_cut_before_it() {
        let rig = rig();
        let log = &rig.checkpoints;
        // No log is made for a thread that wrote nothing.
        log.log_cut(THREAD, 0);
        assert!(!log.edits_path(THREAD).unwrap().exists());
        let since = |index: usize| -> Vec<String> {
            let writes = log.writes_from(THREAD, index);
            writes.into_iter().map(|w| w.message).collect()
        };
        rig.agent_writes("at 1", "a.txt", "1");
        rig.agent_writes("at 5", "a.txt", "2");
        assert_eq!(since(5), ["at 1", "at 5"]);
        // The message at 5 is replaced.
        log.log_cut(THREAD, 5);
        rig.agent_writes("at 5 again", "a.txt", "3");
        assert_eq!(since(5), ["at 5 again"]);
        assert_eq!(since(7), ["at 5 again"]);
        assert_eq!(since(1), ["at 1", "at 5", "at 5 again"]);
        // A cut that was undone replaced nothing.
        log.log_cut(THREAD, 1);
        assert_eq!(since(1), Vec::<String>::new());
        log.log_cut_undone(THREAD);
        assert_eq!(since(1), ["at 1", "at 5", "at 5 again"]);
        assert_eq!(since(5), ["at 5 again"]);
    }

    #[test]
    fn a_file_changed_since_stays() {
        let rig = rig();
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        rig.agent_writes("m1", "a.txt", "agent");
        std::fs::write(rig.path("a.txt"), "agent, and a line by hand").unwrap();
        assert_eq!(rig.step(&["m1"]), Step::Stays(Stays::ChangedSince));
        // Deleted by hand counts too: putting it back would undo that.
        std::fs::remove_file(rig.path("a.txt")).unwrap();
        assert_eq!(rig.step(&["m1"]), Step::Stays(Stays::ChangedSince));
        // Put back by hand: there is nothing to do.
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        assert_eq!(rig.step(&["m1"]), Step::AsBefore);
        // A new file deleted by hand is as it was before, too.
        rig.agent_writes("m2", "b.txt", "made");
        std::fs::remove_file(rig.path("b.txt")).unwrap();
        assert_eq!(rig.step(&["m2"]), Step::AsBefore);
    }

    #[test]
    fn a_write_that_did_not_finish_counts_as_what_it_left() {
        let rig = rig();
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        // Refused by the tool, or stopped before it wrote.
        rig.begins("m1", "a.txt");
        assert_eq!(rig.step(&["m1"]), Step::AsBefore);
        // A later write goes on from there.
        rig.agent_writes("m1", "a.txt", "agent");
        assert!(matches!(rig.step(&["m1"]), Step::PutBack { .. }));
        // It wrote, and the app was gone before the log said so: not known to be the agent's.
        rig.begins("m2", "b.txt");
        std::fs::write(rig.path("b.txt"), "half").unwrap();
        assert_eq!(rig.step(&["m2"]), Step::Stays(Stays::ChangedSince));
    }

    /// A folder that is a junction by now leads out of the project: nothing is read, written or
    /// removed there, also when the plan was made before.
    #[test]
    fn a_folder_that_became_a_link_is_never_followed() {
        let rig = rig();
        std::fs::create_dir(rig.path("sub")).unwrap();
        std::fs::write(rig.path("sub/a.txt"), "start").unwrap();
        rig.agent_writes("m1", "sub/a.txt", "agent");
        rig.agent_writes("m2", "sub/deep/b.txt", "made");
        let plan = rig.plan(&["m1", "m2"]);
        let to_do = |file: &FilePlan| matches!(file.step, Step::PutBack { .. });
        assert!(plan.iter().all(to_do), "{plan:?}");
        // The same files at the other end of the link.
        let elsewhere = athena_testdir::tempdir().unwrap();
        let there = |name: &str| elsewhere.path().join(name);
        std::fs::create_dir(there("deep")).unwrap();
        std::fs::write(there("a.txt"), "agent").unwrap();
        std::fs::write(there("deep/b.txt"), "made").unwrap();
        std::fs::rename(rig.path("sub"), rig.path("moved")).unwrap();
        let link = rig.path("sub");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &elsewhere.path().to_path_buf()])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let stay = |plan: Vec<FilePlan>| {
            plan.iter()
                .all(|f| f.step == Step::Stays(Stays::ChangedSince))
        };
        assert!(stay(rig.plan(&["m1", "m2"])));
        let refused = rig.put_back(&plan).unwrap_err();
        assert!(refused.why.contains("link"), "{refused:?}");
        assert!(refused.left.is_empty(), "{refused:?}");
        assert_eq!(std::fs::read_to_string(there("a.txt")).unwrap(), "agent");
        assert!(there("deep/b.txt").exists());
        // Nor is a folder made there for a file that is gone.
        std::fs::remove_dir_all(there("deep")).unwrap();
        assert!(stay(rig.plan(&["m2"])));
        assert!(rig.put_back(&plan[1..]).is_err());
        assert!(!there("deep").exists());
        // The link alone, before the folders are removed with what is in them.
        std::fs::remove_dir(link).unwrap();
    }

    /// The app closed after files were put back and before the message was stored: the log alone
    /// brings the agent's work back.
    #[test]
    fn what_was_put_back_after_a_place_in_the_log_is_taken_back() {
        let rig = rig();
        let log = &rig.checkpoints;
        for name in ["a.txt", "b.txt"] {
            std::fs::write(rig.path(name), "start").unwrap();
        }
        rig.agent_writes("m1", "a.txt", "agent a");
        log.log_cut(THREAD, 1);
        rig.agent_writes("m2", "a.txt", "agent a again");
        rig.agent_writes("m2", "b.txt", "agent b");
        rig.agent_writes("m2", "c.txt", "agent c");
        let place = log.log_place(THREAD);
        assert_eq!(log.back_to(THREAD, home(), place), Vec::<PathBuf>::new());
        rig.put_back(&rig.plan(&["m2"])).unwrap();
        log.log_cut(THREAD, 1);
        assert_eq!(rig.text("a.txt").as_deref(), Some("agent a"));
        assert_eq!(rig.text("c.txt"), None);
        // By hand meanwhile: it stays, and is named.
        std::fs::write(rig.path("b.txt"), "by hand").unwrap();
        for _ in 0..2 {
            let left = log.back_to(THREAD, home(), place);
            assert_eq!(left.len(), 1, "{left:?}");
            assert!(left[0].ends_with("b.txt"), "{left:?}");
            assert_eq!(rig.text("a.txt").as_deref(), Some("agent a again"));
            assert_eq!(rig.text("b.txt").as_deref(), Some("by hand"));
            assert_eq!(rig.text("c.txt").as_deref(), Some("agent c"));
            // The cut before the place stands, the one after it does not.
            assert_eq!(log.log_place(THREAD).cuts, 1);
        }
        assert!(matches!(
            rig.plan(&["m2", ""])[0].step,
            Step::PutBack { .. }
        ));
    }

    #[test]
    fn what_checkpoints_leave_out_is_named_and_never_stored() {
        let rig = rig();
        std::fs::write(rig.path(".gitignore"), "private.txt\n").unwrap();
        for name in [".env", "private.txt"] {
            std::fs::write(rig.path(name), "SECRET=one").unwrap();
            rig.agent_writes(name, name, "SECRET=two");
            assert_eq!(
                rig.step(&[name]),
                Step::Stays(Stays::NotKept(NotKept::Ignored)),
                "{name}"
            );
        }
        std::fs::write(rig.path("big.txt"), vec![b'x'; 10 * 1024 * 1024 + 1]).unwrap();
        rig.agent_writes("big", "big.txt", "small");
        assert_eq!(
            rig.step(&["big"]),
            Step::Stays(Stays::NotKept(NotKept::TooLarge))
        );
        let (_, objects, _) = rig
            .checkpoints
            .git(&["count-objects"], &rig.checkpoints.base, None);
        assert!(objects.starts_with("0 objects"), "{objects}");
    }

    #[test]
    fn with_checkpoints_off_nothing_is_kept_and_nothing_put_back() {
        let rig = rig();
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        rig.agent_writes("m1", "a.txt", "kept");
        rig.checkpoints.set_enabled(false);
        std::fs::write(rig.path("b.txt"), "start").unwrap();
        rig.agent_writes("m2", "b.txt", "not kept");
        let off = Step::Stays(Stays::NotKept(NotKept::Off));
        assert_eq!(rig.step(&["m1"]), off);
        assert_eq!(rig.step(&["m2"]), off);
        // On again: what was kept can go back, what was not cannot.
        rig.checkpoints.set_enabled(true);
        assert!(matches!(rig.step(&["m1"]), Step::PutBack { .. }));
        assert_eq!(rig.step(&["m2"]), off);
    }

    #[test]
    fn one_file_that_fails_leaves_every_file_as_it_was() {
        let rig = rig();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(rig.path(name), "start").unwrap();
            rig.agent_writes("m1", name, "agent");
        }
        let plan = rig.plan(&["m1"]);
        // Changed between the plan and the write.
        std::fs::write(rig.path("b.txt"), "by hand").unwrap();
        let error = rig.put_back(&plan).unwrap_err();
        assert!(error.why.contains("b.txt: changed just now"), "{error:?}");
        assert!(error.left.is_empty(), "{error:?}");
        assert_eq!(rig.text("a.txt").as_deref(), Some("agent"));
        assert_eq!(rig.text("b.txt").as_deref(), Some("by hand"));
        // A file nobody may write: the same.
        std::fs::write(rig.path("b.txt"), "agent").unwrap();
        let read_only = |on: bool| {
            let mut permissions = std::fs::metadata(rig.path("b.txt")).unwrap().permissions();
            permissions.set_readonly(on);
            std::fs::set_permissions(rig.path("b.txt"), permissions).unwrap();
        };
        read_only(true);
        let failed = rig.put_back(&plan);
        read_only(false);
        if let Err(error) = failed {
            assert!(error.why.contains("b.txt"), "{error:?}");
            assert_eq!(rig.text("a.txt").as_deref(), Some("agent"));
            assert_eq!(rig.text("b.txt").as_deref(), Some("agent"));
        }
        assert_eq!(std::fs::read_dir(rig.project.path()).unwrap().count(), 3);
    }

    #[test]
    fn undoing_leaves_a_file_that_was_written_meanwhile() {
        let rig = rig();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(rig.path(name), "start").unwrap();
            rig.agent_writes("m1", name, "agent");
        }
        let done = rig.put_back(&rig.plan(&["m1"])).unwrap();
        std::fs::write(rig.path("a.txt"), "by hand").unwrap();
        let left = rig.checkpoints.undo_put_back(&done);
        assert_eq!(left.len(), 1);
        assert!(left[0].ends_with("a.txt"));
        assert_eq!(rig.text("a.txt").as_deref(), Some("by hand"));
        assert_eq!(rig.text("b.txt").as_deref(), Some("agent"));
    }

    #[test]
    fn a_broken_line_and_a_lost_content_are_not_guessed_at() {
        let rig = rig();
        std::fs::write(rig.path("a.txt"), "start").unwrap();
        rig.agent_writes("m1", "a.txt", "agent");
        let log = rig.checkpoints.edits_path(THREAD).unwrap();
        let mut text = std::fs::read_to_string(&log).unwrap();
        text.push_str("{\"event\":\"began\",\"id\":\"x");
        std::fs::write(&log, text).unwrap();
        assert_eq!(rig.checkpoints.logged_writes(THREAD).len(), 1);
        std::fs::remove_dir_all(rig.checkpoints.store().join("objects")).unwrap();
        std::fs::create_dir_all(rig.checkpoints.store().join("objects")).unwrap();
        assert_eq!(
            rig.step(&["m1"]),
            Step::Stays(Stays::NotKept(NotKept::Failed))
        );
        assert_eq!(rig.text("a.txt").as_deref(), Some("agent"));
        // The log goes with its thread, and only a thread's id names one.
        rig.checkpoints.forget_writes(THREAD);
        assert!(!log.exists());
        assert!(rig.checkpoints.edits_path("../ses_other").is_none());
        assert!(rig.checkpoints.logged_writes("ses_none").is_empty());
    }
}
