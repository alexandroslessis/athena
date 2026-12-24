//! What a cut takes from a thread, set aside on disk until it is certain that it is to go.
//!
//! A retry and an edited message (`turns.rs`, `edit_prompt.rs`) delete the messages from a prompt
//! on, and a moment later its turn stores the new prompt. That moment can be seconds long (the
//! pictures, web pages and files of the prompt are prepared first), and the app may be closed or
//! crash in it. So before the first change, the whole conversation is written to
//! `<data>/cuts/<session>.json`, with the place in the thread's edit log from which files were put
//! back. The file goes when the new prompt is stored or the cut was undone. One that is still
//! there when a core starts was left by a process that is gone: [`Core::finish_cuts`] puts the
//! conversation and the files back, unless the thread has gone on since.
//!
//! The process that cuts keeps the file open with no sharing (as the runtime's `turnlock.rs`), so
//! another one that starts meanwhile leaves it alone. A thread whose cut is not settled is *held*
//! ([`Cuts::is_held`]): no other prompt may start in it, as undoing the cut would then have to
//! choose between two conversations.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use athena_llm::conversation::Conversation;
use athena_llm::conversation::message::Message;
use athena_runtime::compress;
use athena_tools::checkpoints::edits::LogPlace;
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::turns::SubmitError;

/// The file's content. `M`: the messages, borrowed to write and owned to read.
#[derive(Serialize, Deserialize)]
struct SetAside<M> {
    session: String,
    /// How many of the messages the cut keeps.
    keep: usize,
    /// Where the thread's edit log ended.
    log: LogPlace,
    messages: M,
}

/// The threads whose cut is not settled, and the folder of what was set aside for them.
pub(crate) struct Cuts {
    folder: PathBuf,
    held: Mutex<HashSet<String>>,
}

/// A thread's hold. Dropped, it lets go of the thread and leaves the file for the next start;
/// [`Self::done`] removes it.
pub(crate) struct Held {
    cuts: Arc<Cuts>,
    session: String,
    path: PathBuf,
    file: Option<File>,
}

impl Cuts {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            folder: data_dir.join("cuts"),
            held: Mutex::default(),
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a cut of the thread is being made, or its new prompt is not known to be stored.
    pub(crate) fn is_held(&self, session: &str) -> bool {
        self.held().contains(session)
    }

    /// Sets `messages` aside before the thread is cut to the first `keep`. Refused when they
    /// cannot be written (nothing has been changed yet, and nothing should be), or when the thread
    /// is being cut already. Blocking.
    pub(crate) fn hold(
        self: &Arc<Self>,
        session: &str,
        keep: usize,
        log: LogPlace,
        messages: &[Message],
    ) -> Result<Held, SubmitError> {
        if !self.held().insert(session.to_string()) {
            return Err(SubmitError::Busy);
        }
        let name: String = session
            .chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => c,
                _ => '_',
            })
            .collect();
        // From here on a return lets go of the thread.
        let mut held = Held {
            cuts: self.clone(),
            session: session.to_string(),
            path: self.folder.join(format!("{name}.json")),
            file: None,
        };
        let set_aside = SetAside {
            session: session.to_string(),
            keep,
            log,
            messages,
        };
        let written = std::fs::create_dir_all(&self.folder)
            .and_then(|()| open_alone(&held.path, true))
            .and_then(|file| {
                let mut out = BufWriter::new(&file);
                serde_json::to_writer(&mut out, &set_aside)?;
                out.flush()?;
                drop(out);
                file.sync_data()?;
                Ok(file)
            });
        match written {
            Ok(file) => {
                held.file = Some(file);
                Ok(held)
            }
            Err(error) if in_use(&error) => Err(SubmitError::Failed(
                "Nothing was changed: another Athena window is changing this thread.".to_string(),
            )),
            Err(error) => {
                let _ = std::fs::remove_file(&held.path);
                Err(SubmitError::Failed(format!(
                    "Nothing was changed: the thread's messages could not be set aside first \
                     ({error})."
                )))
            }
        }
    }
}

impl Held {
    /// The cut is settled: what was set aside is not needed again.
    pub(crate) fn done(mut self) {
        self.file = None;
        if let Err(error) = std::fs::remove_file(&self.path) {
            tracing::warn!("{} was not removed: {error}", self.path.display());
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.file = None;
        self.cuts.held().remove(&self.session);
    }
}

/// Opens a file that nobody else may open meanwhile; `new`: emptied, or made.
fn open_alone(path: &Path, new: bool) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    if new {
        options.write(true).create(true).truncate(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.share_mode(0);
    }
    options.open(path)
}

/// ERROR_SHARING_VIOLATION: another process has the file open.
fn in_use(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(32)
}

/// Whether two conversations hold the same messages, by their ids.
pub(crate) fn same_messages(one: &[Message], other: &[Message]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(a, b)| a.id == b.id)
}

impl Core {
    /// Puts back what cuts took whose new prompt was never stored, because the app closed first.
    /// Called before anything is served ([`Core::start`]). Blocking.
    pub(crate) fn finish_cuts(&self) {
        let Ok(entries) = std::fs::read_dir(&self.cuts.folder) else {
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            // One that cannot be opened is another process's, which is at it now.
            let Ok(file) = open_alone(&path, false) else {
                continue;
            };
            let settled = match serde_json::from_reader(BufReader::new(&file)) {
                Ok(set_aside) => self.finish_cut(set_aside),
                // Not written to its end, so nothing had been cut.
                Err(error) => {
                    tracing::warn!("{} is not whole: {error}", path.display());
                    true
                }
            };
            drop(file);
            if settled {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    /// `false`: it could not be done now, the file is to stay.
    fn finish_cut(&self, cut: SetAside<Vec<Message>>) -> bool {
        let id = &cut.session;
        let store = self.runtime.store();
        let now = match store
            .session(id)
            .and_then(|found| found.is_some().then(|| store.load_messages(id)).transpose())
        {
            Ok(Some(now)) => now,
            // The thread was deleted.
            Ok(None) => return true,
            Err(error) => {
                tracing::warn!("{id}: what a cut took could not be put back: {error:#}");
                return false;
            }
        };
        if !same_messages(&now, &cut.messages) {
            let mut kept = Conversation::new_unvalidated(cut.messages.clone());
            compress::cut(&mut kept, cut.keep);
            if !same_messages(&now, &kept.to_vec()) {
                // The new prompt is there, or the thread went on some other way.
                self.runtime.prune_subagent_logs(id, &now);
                return true;
            }
            if let Err(error) = store.replace_messages(id, &cut.messages) {
                tracing::warn!("{id}: what a cut took could not be put back: {error:#}");
                return false;
            }
            tracing::info!(
                "{id}: the app closed before an edited or retried prompt was stored; its thread is whole again"
            );
        }
        let home = dirs::home_dir().unwrap_or_default();
        for path in self.runtime.checkpoints().back_to(id, &home, cut.log) {
            tracing::warn!("{id}: {} was left as it is", path.display());
        }
        true
    }
}
