//! What a subagent needs to go on after it has ended (CP12.3, `again.rs`): its conversation, whole,
//! in `<data>/subagents/<session>/<call>.<task>.chat.json`, beside its log (`subagent_log.rs`). The
//! log is what it did as the user sees it, shortened and bounded; this is what its model was sent,
//! message for message, with the system prompt, so that the next request repeats it and the
//! provider's cache still holds.
//!
//! - **Written** when the child starts, after each step of its loop, and when it ends
//!   ([`Keeper`]), by a blocking thread: temp and rename, one write behind the other, each with what
//!   there is when its turn comes. A crash leaves the last step.
//! - **It lives as the log does:** its name begins with the call's, so a cut, a branch and a delete
//!   take it along with the log (`subagent_log::{prune, copy, forget}`). A write never brings back a
//!   file or a folder that is gone.
//! - **No key and no address is in it**, only the provider's id: what that means, and whether it is
//!   still there, is asked when the child goes on.
//! - **What it read stays with it:** its taint is taken after the messages, so a kept page never
//!   comes without its mark.
//!
//! **One run at a time** ([`Hold`]). Whoever runs a child holds a lock that other processes see too
//! (`turnlock.rs`), from before its first request until its last file is written and its result is
//! stored. The files are read and changed only under it.
//!
//! A log of a child that went on has a mark beside it (`<call>.<task>.again.json`): a thread that is
//! opened shows the state of the newest run without reading every log for it ([`gone_on`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use athena_llm::conversation::message::Message;
use athena_tools::agent_files::AgentDef;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::session::OpenSession;
use crate::subagent_log::{self, Change, Step, SubagentLog, SubagentState, SubagentSteps};
use crate::turnlock::TurnLock;

/// Who the child is and what it runs on: the same for all its runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptChild {
    pub call: String,
    pub index: usize,
    pub subagent_id: String,
    pub task_count: usize,
    pub title: String,
    pub goal: String,
    /// The provider's id.
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    /// The agent it runs as, whole: its file may change, its text is in the prompt.
    pub agent: Option<Arc<AgentDef>>,
    /// As it was sent.
    pub system_prompt: String,
    /// Where it works; the prompt names it.
    pub folder: PathBuf,
}

/// The file. `M`: the messages, shared to write and owned to read.
#[derive(Serialize, Deserialize)]
struct Chat<C, M> {
    child: C,
    /// What it had read that is not the user's (`athena_tools::taint`).
    taint: Vec<String>,
    /// Where its shell was.
    cwd: Option<PathBuf>,
    messages: M,
}

/// The messages as a list, without copying them.
struct Shared(Vec<Arc<Message>>);

impl Serialize for Shared {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(Arc::as_ref))
    }
}

/// A child as its file has it.
pub(crate) struct Kept {
    pub child: KeptChild,
    pub taint: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub messages: Vec<Message>,
}

const CHAT: &str = "chat.json";
const AGAIN: &str = "again.json";

/// Reads what was kept of task `index` of a call; `None` when nothing was, or it does not read.
/// Blocking.
pub(crate) fn read(data_dir: &Path, session: &str, call: &str, index: usize) -> Option<Kept> {
    let path = subagent_log::beside(data_dir, session, call, index, CHAT);
    let bytes = std::fs::read(&path).ok()?;
    let chat: Chat<KeptChild, Vec<Message>> = match serde_json::from_slice(&bytes) {
        Ok(chat) => chat,
        Err(error) => {
            tracing::warn!("{} does not read: {error}", path.display());
            return None;
        }
    };
    (chat.child.call == call && chat.child.index == index).then_some(Kept {
        child: chat.child,
        taint: chat.taint,
        cwd: chat.cwd,
        messages: chat.messages,
    })
}

// ---- one run at a time -----------------------------------------------------------------------

/// A child's files are this run's. Shared by what writes them; free when the last of those is done.
pub(crate) type Hold = Arc<TurnLock>;

/// Takes the child's files, `None` while another run has them, here or in another process. Blocking.
pub(crate) fn hold(data_dir: &Path, session: &str, call: &str, index: usize) -> Option<Hold> {
    let path = subagent_log::beside(data_dir, session, call, index, "");
    let part = |path: Option<&Path>| {
        let name = path.and_then(Path::file_name).unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let name = format!("{}.{}", part(path.parent()), part(Some(&path)));
    TurnLock::acquire(data_dir, &name).ok().map(Arc::new)
}

// ---- the writer ------------------------------------------------------------------------------

/// Keeps a running child's conversation in its file.
pub(crate) struct Keeper {
    path: PathBuf,
    child: KeptChild,
    session: Arc<OpenSession>,
    /// Held while a write is made; whether the file was there once.
    written: Mutex<bool>,
    /// A write is on its way that has yet to look at the conversation.
    queued: AtomicBool,
    _hold: Option<Hold>,
}

impl Keeper {
    /// Of a child whose conversation is `session`'s. `anew`: this is its first run, whose first
    /// write makes the file. Written at once, in the background.
    pub(crate) fn start(
        data_dir: &Path,
        parent: &str,
        child: KeptChild,
        session: Arc<OpenSession>,
        anew: bool,
        hold: Option<Hold>,
    ) -> Arc<Self> {
        let keeper = Arc::new(Self {
            path: subagent_log::beside(data_dir, parent, &child.call, child.index, CHAT),
            child,
            session,
            written: Mutex::new(!anew),
            queued: AtomicBool::new(true),
            _hold: hold,
        });
        let first = keeper.clone();
        tokio::task::spawn_blocking(move || first.write(anew));
        keeper
    }

    /// The conversation moved on.
    pub(crate) fn keep(self: &Arc<Self>) {
        // One that waits for its turn takes this step in too.
        if !self.queued.swap(true, Ordering::SeqCst) {
            let keeper = self.clone();
            tokio::task::spawn_blocking(move || keeper.write(false));
        }
    }

    /// The child has ended: written once more, and waited for.
    pub(crate) async fn finish(self: Arc<Self>) {
        let _ = tokio::task::spawn_blocking(move || self.write(false)).await;
    }

    fn write(&self, make_folder: bool) {
        let mut written = self.written.lock();
        self.queued.store(false, Ordering::SeqCst);
        if make_folder
            && let Some(folder) = self.path.parent()
            && let Err(error) = std::fs::create_dir_all(folder)
        {
            tracing::warn!("creating {} failed: {error}", folder.display());
        }
        // Gone with its thread, or with its call (`subagent_log::LogFile`).
        if !self.path.parent().is_some_and(Path::is_dir) || (*written && !self.path.exists()) {
            return;
        }
        let messages = self.session.conversation.lock().messages().to_vec();
        let chat = Chat {
            child: &self.child,
            messages: Shared(messages),
            // After the messages: what one of them brought is in it.
            taint: self.session.tools.taint().sources,
            cwd: Some(self.session.tools.cwd()),
        };
        match subagent_log::save(&self.path, &chat, *written) {
            Ok(()) => *written = true,
            Err(error) => tracing::warn!("saving {} failed: {error}", self.path.display()),
        }
    }
}

// ---- its log goes on -------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct GoneOn {
    call: String,
    index: usize,
}

/// Opens the log of a child that had ended for its next run, which starts with the user's `said`:
/// the log as it is now, and the batch that made it so, for whoever follows it.
pub(crate) fn reopen(mut log: SubagentLog, said: &str) -> (SubagentLog, Arc<SubagentSteps>) {
    let mut changes = vec![(0, Change::Again(subagent_log::now_ms()))];
    let mut next = log.next();
    let mut step = |step: Step| {
        changes.push((next, Change::Open(step)));
        next += 1;
    };
    // How it had ended is said by its last row, which goes now.
    match log.state {
        SubagentState::Failed if !log.summary.trim().is_empty() => step(Step::Note {
            text: format!("Failed: {}", log.summary.trim()),
        }),
        SubagentState::Failed => step(Step::Note { text: "Failed".into() }),
        SubagentState::Interrupted => step(Step::Note { text: "Stopped".into() }),
        SubagentState::Running | SubagentState::Completed => {}
    }
    step(Step::Said {
        text: said.to_string(),
        starts: true,
    });
    let batch = Arc::new(SubagentSteps {
        call: log.call.clone(),
        index: log.index,
        id: log.id.clone(),
        seq: log.seq + 1,
        changes,
    });
    log.apply(&batch);
    (log, batch)
}

/// Saves a log that [`reopen`] opened. The run is counted on disk before anything is done in it, as
/// its result is told by that number. Blocking, under the child's [`Hold`].
pub(crate) fn save_reopened(
    data_dir: &Path,
    session: &str,
    log: &SubagentLog,
) -> std::io::Result<()> {
    let (call, index) = (log.call.as_str(), log.index);
    let mark = GoneOn {
        call: call.to_string(),
        index,
    };
    let beside = |name| subagent_log::beside(data_dir, session, call, index, name);
    subagent_log::save(&beside(AGAIN), &mark, false)?;
    subagent_log::save(&beside("json"), log, false)
}

/// The thread's subagents that have the mark of [`reopen`]. Blocking.
pub(crate) fn gone_on(data_dir: &Path, session: &str) -> Vec<(String, usize)> {
    subagent_log::paths(data_dir, session)
        .into_iter()
        .filter(|path| path.to_string_lossy().ends_with(&format!(".{AGAIN}")))
        .filter_map(|path| {
            let mark: GoneOn = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            Some((mark.call, mark.index))
        })
        .collect()
}
