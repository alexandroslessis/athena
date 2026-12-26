//! The turns the user stopped, for a thread read again later: `stopped-turns.json` in the data
//! folder, `{session: [message id]}`.
//!
//! The store keeps no trace of a stop between two words of a reply (one in a tool call leaves
//! `INTERRUPTED_CALL`), and its schema does not change for one; so after a restart such a turn's
//! Retry was hidden like a finished turn's (CP12.8). A turn is named by the id of its last typed
//! prompt, not by its row: a cut, an undo or a compaction moves rows, while an id that is gone
//! names nothing. A retry stores a new prompt, so the mark does not follow it. Ids that are no
//! longer in the thread go when its next turn ends.
//!
//! Read from disk each time (a page of history is), so another process's marks are seen.
//! Everything here blocks.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use athena_llm::conversation::message::Message;

use crate::project_data::write_atomic;
use crate::transcript::is_typed;

const FILE: &str = "stopped-turns.json";

type Marks = BTreeMap<String, Vec<String>>;

/// The marks of every thread.
pub(crate) struct StoppedTurns {
    path: PathBuf,
    /// Held from reading to writing.
    writing: Mutex<()>,
}

impl StoppedTurns {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(FILE),
            writing: Mutex::default(),
        }
    }

    /// The file's marks; none when there is no file or it cannot be read.
    fn read(&self) -> Marks {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Changes `session`'s marks, and writes them when that changed something.
    fn change(&self, session: &str, change: impl FnOnce(&mut Vec<String>)) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut marks = self.read();
        let before = marks.get(session).cloned().unwrap_or_default();
        let mut after = before.clone();
        change(&mut after);
        if after == before {
            return;
        }
        match after.is_empty() {
            true => marks.remove(session),
            false => marks.insert(session.to_string(), after),
        };
        let written = serde_json::to_vec_pretty(&marks)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| write_atomic(&self.path, &bytes));
        if let Err(error) = written {
            tracing::warn!("{session}: that a turn was stopped is not kept: {error:#}");
        }
    }

    /// The prompts of `session` whose turns were stopped, by message id.
    pub(crate) fn of(&self, session: &str) -> HashSet<String> {
        self.read().remove(session).unwrap_or_default().into_iter().collect()
    }

    /// A turn of `session` ended, by the user's Stop or not. `stored`: the thread now, the turn's
    /// messages from `start` on.
    pub(crate) fn ended(&self, session: &str, stored: &[Message], start: usize, stopped: bool) {
        let turn = stored.get(start..).unwrap_or_default();
        let prompt = turn.iter().rev().find(|m| is_typed(m)).and_then(|m| m.id.clone());
        let there: HashSet<&str> = stored.iter().filter_map(|m| m.id.as_deref()).collect();
        self.change(session, |marks| {
            marks.retain(|id| there.contains(id.as_str()) && Some(id) != prompt.as_ref());
            marks.extend(prompt.filter(|_| stopped));
        });
    }

    /// A branch of `parent` starts with its messages `kept`: the marks of those are its too.
    pub(crate) fn copy(&self, parent: &str, child: &str, kept: &[Message]) {
        let marked = self.of(parent);
        let ids = kept.iter().filter_map(|m| m.id.clone()).filter(|id| marked.contains(id));
        self.change(child, |marks| marks.extend(ids));
    }

    /// The thread was deleted.
    pub(crate) fn forget(&self, session: &str) {
        self.change(session, Vec::clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, user: bool) -> Message {
        let message = if user { Message::user() } else { Message::assistant() };
        message.with_text(id).with_id(id)
    }

    #[test]
    fn a_mark_goes_with_its_prompt_and_follows_a_branch() {
        let dir = athena_testdir::tempdir().unwrap();
        let turns = StoppedTurns::new(dir.path());
        let mut stored = vec![message("p1", true), message("r1", false), message("p2", true)];
        turns.ended("s", &stored, 0, false);
        assert!(!dir.path().join(FILE).exists(), "nothing to keep, nothing written");
        turns.ended("s", &stored, 2, true);
        // Another start reads it from the file.
        let again = StoppedTurns::new(dir.path());
        assert_eq!(again.of("s"), HashSet::from(["p2".to_string()]));
        again.copy("s", "whole", &stored);
        again.copy("s", "early", &stored[..2]);
        assert_eq!(again.of("whole"), again.of("s"));
        assert!(again.of("early").is_empty());
        // Stopped before its prompt was stored: the turn before is not the stopped one.
        turns.ended("s", &stored, 3, true);
        assert_eq!(turns.of("s").len(), 1);
        // A retry cut the prompt and stored it anew.
        stored[2] = message("p3", true);
        turns.ended("s", &stored, 2, false);
        assert!(turns.of("s").is_empty());
        again.forget("whole");
        assert!(again.of("whole").is_empty());
        // A damaged file marks nothing, and does not stop the next mark.
        std::fs::write(dir.path().join(FILE), "{ nope").unwrap();
        assert!(turns.of("s").is_empty());
        turns.ended("s", &stored, 2, true);
        assert_eq!(turns.of("s"), HashSet::from(["p3".to_string()]));
    }
}
