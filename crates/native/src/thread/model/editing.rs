//! Editing a sent message in the open thread (CP11.17): which message is open ([`Editing`]), what
//! its pencil says ([`ThreadModel::edit_offer`]), and what the rows do when it is sent.
//!
//! The rows stay as they are until the core has cut the thread and the new turn starts: then the
//! message and everything after it go, and the new message's row takes their place, with the
//! navigator, the skills, find and the header read again. A refused send leaves every row where it
//! is, with nothing to put back. When the turn ends without its prompt in the store, the core has
//! put the thread back (`TurnEnd::restored`): it is read again and the message is open once more.
//!
//! The editor itself (its text, its attachments) is the view's ([`crate::thread::ThreadView`]),
//! made for the [`Editing`] it finds here and kept until this lets go of it.
//!
//! t3code: none (`RevertUserMessageButton` reverts to a message, without an editor); the
//! behaviour is Zed's, no code of it is here.

use std::sync::Arc;

use gpui_kit::Context;

use super::{
    Attachment, ExpectedPrompt, FileChip, Row, RowKind, ThreadEvent, ThreadModel, ThreadPhase,
};
use crate::model::Backend;
use crate::thread::composer::data::SentMessage;
use crate::thread::composer::mention::Typed;
use crate::thread::failure::{Did, Failure};

/// What the pencil says when it can't be used.
pub const TURN_RUNS: &str = "Can't be edited while a turn runs";
pub const COMPACTED: &str = "Can't be edited: the thread was compacted after it";
pub const ANOTHER: &str = "Another message is being edited";

/// An edit that was written in and not sent when its thread was left.
#[derive(Clone, Debug, PartialEq)]
pub struct UnsentEdit {
    pub sent: SentMessage,
    pub typed: Typed,
}

/// The sent message being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    pub sent: SentMessage,
    /// What its editor starts with: its text and skill chips as they were sent, or what was
    /// written in an edit that is gone on with.
    pub typed: Typed,
    /// Counts the edits of this thread: a message opened again is a new edit.
    pub id: u64,
    /// The new turn runs: there is no row to edit in, and the edit is kept only in case it is
    /// given back.
    running: bool,
}

/// Whether `row` is the message `sent`. By its id: a row's number changes when the thread is read
/// again.
fn is_sent(row: &Row, sent: &SentMessage) -> bool {
    match &row.kind {
        RowKind::User {
            row, message_id, ..
        } => match (message_id, &sent.message_id) {
            (Some(shown), Some(sent)) => shown.as_ref() == sent.as_str(),
            _ => *row == Some(sent.row),
        },
        _ => false,
    }
}

impl ThreadModel {
    /// The message being edited, also while the turn that replaces it runs.
    pub fn editing(&self) -> Option<&Editing> {
        self.editing.as_ref()
    }

    /// The row of the message being edited, drawn as its editor.
    pub fn editing_ix(&self) -> Option<usize> {
        let sent = &self.editing.as_ref().filter(|e| !e.running)?.sent;
        self.rows.iter().position(|row| is_sent(row, sent))
    }

    /// Whether the user message `key` can be edited, or why not. `None`: it is no message of the
    /// store, so there is nothing to offer.
    pub fn edit_offer(&self, key: u64) -> Option<Result<(), &'static str>> {
        let ix = self.index_of(key)?;
        let RowKind::User { row, .. } = self.rows[ix].kind else {
            return None;
        };
        let running = self.live.is_some() || self.retrying;
        // A running turn's prompt gets its stored row with the turn's end.
        let row = match row {
            Some(row) => row,
            None if running => return Some(Err(TURN_RUNS)),
            None => return None,
        };
        let compacted = self.index.iter().any(|m| m.row == row && m.compacted)
            || self.rows[ix..]
                .iter()
                .any(|r| matches!(r.kind, RowKind::Compaction { .. }));
        Some(if running || self.phase != ThreadPhase::Ready {
            Err(TURN_RUNS)
        } else if compacted {
            Err(COMPACTED)
        } else if self.editing_ix().is_some() {
            Err(ANOTHER)
        } else {
            Ok(())
        })
    }

    /// Opens the user message `key` in place.
    pub fn begin_edit(&mut self, key: u64, cx: &mut Context<Self>) {
        if self.edit_offer(key) != Some(Ok(())) {
            return;
        }
        let Some(ix) = self.index_of(key) else {
            return;
        };
        let RowKind::User {
            text,
            skills,
            images,
            files,
            row: Some(row),
            message_id,
            ..
        } = &self.rows[ix].kind
        else {
            return;
        };
        // What was written in it before the thread was left, if anything.
        let unsent = self
            .unsent
            .take_if(|edit| is_sent(&self.rows[ix], &edit.sent));
        self.edits += 1;
        self.editing = Some(Editing {
            sent: SentMessage {
                session: self.session.clone(),
                row: *row,
                message_id: message_id.as_ref().map(ToString::to_string),
                text: text.to_string(),
                attached: images.len() + files.len(),
            },
            typed: unsent.map_or_else(|| Typed::new(text.to_string(), skills), |edit| edit.typed),
            id: self.edits,
            running: false,
        });
        self.retry_ask = None;
        self.toggled(ix, cx);
        cx.notify();
    }

    /// Goes on with an edit that was open when the thread was left: its message opens with what was
    /// written, as soon as it is read. While a turn runs it cannot: its pencil opens it later.
    pub fn go_on_editing(&mut self, edit: UnsentEdit, cx: &mut Context<Self>) {
        self.unsent = Some(edit);
        self.open_unsent(cx);
    }

    /// The edit that waits for its message.
    pub fn unsent_edit(&self) -> Option<&UnsentEdit> {
        self.unsent.as_ref()
    }

    pub(super) fn open_unsent(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = &self.unsent else {
            return;
        };
        let Some(ix) = self.rows.iter().position(|row| is_sent(row, &edit.sent)) else {
            return;
        };
        let key = self.rows[ix].key;
        if self.edit_offer(key) != Some(Ok(())) {
            return;
        }
        self.begin_edit(key, cx);
        // The keyboard goes into it: it is not to be typed in out of sight.
        self.scroller
            .update(cx, |list, cx| list.scroll_to_item(ix, cx));
    }

    /// Closes the editor: the message stays as it was sent. Not while its send is on its way: the
    /// core may have cut the thread by now.
    pub fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if self.expected.iter().any(|prompt| prompt.replaces) {
            return;
        }
        if let Some(ix) = self.editing_ix() {
            self.toggled(ix, cx);
            self.editing = None;
            cx.notify();
        }
    }

    /// The editor's height may have changed: its row is measured again.
    pub fn remeasure_edited(&self, cx: &mut Context<Self>) {
        if let Some(ix) = self.editing_ix() {
            self.remeasure(ix, cx);
        }
    }

    /// The edited message is being sent as admission `id`: when its turn starts, its row takes the
    /// place of the message and of everything after it.
    pub fn expect_edit(
        &mut self,
        id: &str,
        typed: Typed,
        images: Vec<Attachment>,
        files: Vec<FileChip>,
    ) {
        self.expected.push(ExpectedPrompt {
            replaces: true,
            files,
            id: id.to_string(),
            typed,
            images,
        });
    }

    /// The core has cut the thread for the turn that starts next. A retry or an edit of this model
    /// knows which rows go; else it was sent by a view of the thread that is gone (another thread
    /// was opened meanwhile), and the rows shown may be from before the cut: they are read again.
    pub(super) fn thread_cut(&mut self, cx: &mut Context<Self>) {
        if self.retrying || self.expected.iter().any(|prompt| prompt.replaces) {
            return;
        }
        // A message may be open in it by now, which the cut may have taken.
        self.editing = None;
        self.restart(cx);
        self.cut_elsewhere = true;
    }

    /// The core has cut the thread before the edited message: its row and the ones after it go.
    /// `false`: they are not among the rows shown, so every row is to be read again.
    pub(super) fn cut_edited(&mut self, cx: &mut Context<Self>) -> bool {
        let ix = self
            .editing_ix()
            .filter(|_| self.phase == ThreadPhase::Ready);
        let Some(editing) = &mut self.editing else {
            return false;
        };
        editing.running = true;
        let row = editing.sent.row;
        self.expanded_rows.retain(|opened| *opened < row);
        self.retry_ask = None;
        self.read_index(cx);
        self.read_skills(cx);
        self.read_todos(false, cx);
        self.refresh_find(cx);
        self.refresh_header(cx);
        let Some(ix) = ix else {
            return false;
        };
        let end = self.rows.len();
        self.rows.truncate(ix);
        self.scroller
            .update(cx, |list, cx| list.splice(ix..end, 0, cx));
        self.read_delegations(cx);
        true
    }

    /// The turn that replaced the edited message has ended: there is nothing left to give back.
    pub(super) fn edit_done(&mut self) {
        self.editing.take_if(|editing| editing.running);
    }

    /// The turn of a retry or of an edited message ended before its prompt was in the store, and
    /// the core put back what it had cut: the thread is read again, and an edited message is open
    /// again with what was written.
    pub(super) fn turn_given_back(
        &mut self,
        end: &athena_core::TurnEnd,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        if self.retry.is_some() {
            self.request_retried(&super::RetryEvent::Over, now_ms, cx);
        }
        self.restart(cx);
        // This end is the turn's: what the backend says of a running one is older.
        self.ended_seen = true;
        let kind = end.failure.as_ref().map(|(kind, _)| *kind);
        let why = end
            .failure
            .as_ref()
            .map(|(_, detail)| detail.clone())
            .or_else(|| end.error.clone())
            .filter(|why| !why.is_empty())
            .unwrap_or_else(|| "The turn did not start.".to_string());
        let mut says = "The thread is as it was before.".to_string();
        if let Some(left) = athena_core::files_left(&end.files_left) {
            says.push(' ');
            says.push_str(&left);
        }
        if let Some(editing) = &mut self.editing {
            editing.running = false;
            says.push_str(" Your edit is still open.");
            cx.emit(ThreadEvent::EditGivenBack);
        }
        // After the page being read, which goes in front of it.
        let mut failure = Failure::of(kind, &why, Did::default());
        failure.did = Some(says.into());
        // The turn it would re-run is gone: the one before has its own.
        failure.retry = false;
        let failed = RowKind::Failure {
            failure: Box::new(failure),
            open: false,
        };
        self.push(failed, None, cx);
        self.read_index(cx);
        self.refresh_find(cx);
        self.files_changed(cx);
        cx.emit(ThreadEvent::TurnEnded);
        cx.notify();
    }

    /// The files of the thread's folder were put back, one way or the other.
    pub fn files_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_header(cx);
        cx.emit(ThreadEvent::CheckoutChanged);
    }

    /// What the editor's model sends through.
    pub(crate) fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }
}
