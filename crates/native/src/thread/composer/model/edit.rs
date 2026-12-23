//! The composer's model as the editor of a sent message ([`Target::Edit`], CP11.17). It starts with
//! what went with the message, read from the store: the thread may show only a thumbnail of an
//! image it has just sent. A send is `Backend::edit_prompt`: the core cuts the thread before the
//! message, puts the files back and starts the turn, or changes nothing and says what would stay
//! as it is. That is a question here ([`ComposerModel::question`]) until the user sends anyway
//! ([`ComposerModel::send_anyway`]) or takes it back.
//!
//! Nothing is let go of before it is safe: the text (the view's) and the attachments stay until
//! the thread drops the editor, which it does at the end of the new turn, and a turn that could
//! not store its prompt gives the editor back ([`ThreadEvent::EditGivenBack`]).
//!
//! A command that only answers (`/usage`), or that the app runs (`/new`), is refused: a message is
//! replaced by a message. The menu does not list them.
//!
//! t3code: none (it reverts a thread to a message, without an editor). The behaviour is Zed's
//! (its agent panel's editor of a sent message); no code of it is here.

use athena_core::EditEffects;
use gpui_kit::{AppContext as _, Context, Subscription};

use super::{AppCommand, ComposerEvent, ComposerModel, SendRequest, SentMessage, Target};
use crate::thread::composer::attach::Refusal;
use crate::thread::composer::data::Resent;
use crate::thread::composer::mention::{self, Typed};
use crate::thread::model::ThreadEvent;

/// What only the editor of a sent message has.
#[derive(Default)]
pub(super) struct Edit {
    /// What would stay as it is, asked about before anything is changed.
    question: Option<Box<EditEffects>>,
    /// What the user said yes to, for the send being made.
    pub(super) agreed: Option<Box<EditEffects>>,
    /// The message's attachments are being read (how many it says it has).
    reading: Option<usize>,
    /// A send asked for while an attachment was being read, the message's or one just added: it
    /// waits, or it would go without it.
    waiting: Option<Typed>,
    /// The attachments that came with the message: whether the user has changed them since.
    came: Vec<u64>,
    _thread: Option<Subscription>,
}

/// Whether the command `name` sends no message: the app's own, the reports, `/sandbox`.
pub(super) fn only_answers(name: &str) -> bool {
    AppCommand::named(name).is_some()
        || name == "sandbox"
        || mention::report_commands().iter().any(|c| c.name == name)
}

/// The names `files` as words: `a.txt, b.txt and 3 more`.
pub(crate) fn some_names(files: &[String]) -> String {
    const SHOWN: usize = 3;
    // One more than fits is named instead of counted.
    let shown = if files.len() <= SHOWN + 1 {
        files.len()
    } else {
        SHOWN
    };
    let names = files[..shown].join(", ");
    match files.len() - shown {
        0 => names,
        more => format!("{names} and {more} more"),
    }
}

impl ComposerModel {
    /// The message this composer edits, when it is a sent message's editor.
    pub fn sent_message(&self) -> Option<&SentMessage> {
        match &self.target {
            Target::Edit(sent) => Some(sent),
            _ => None,
        }
    }

    /// What would stay as it is if the message were sent again, while the user is asked about it.
    pub fn question(&self) -> Option<&EditEffects> {
        self.edit.question.as_deref()
    }

    /// Reads what went with the message, and follows the thread, which may give the editor back.
    pub(super) fn begin_sent(&mut self, cx: &mut Context<Self>) {
        let Target::Edit(sent) = self.target.clone() else {
            return;
        };
        self.edit._thread = self.thread.as_ref().map(|thread| {
            cx.subscribe(thread, |this, _, event: &ThreadEvent, cx| {
                if matches!(event, ThreadEvent::EditGivenBack) {
                    this.sending = false;
                    cx.notify();
                }
            })
        });
        let attached = sent.attached;
        self.edit.reading = Some(attached);
        self.preparing = attached;
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move { backend.sent_attachments(&sent) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.edit.reading = None;
                // Not the ones added meanwhile, which may still be on their way.
                this.preparing = this.preparing.saturating_sub(attached);
                match read {
                    Ok(read) => {
                        for prepared in read {
                            match prepared {
                                Ok(prepared) => {
                                    this.keep(prepared);
                                    this.edit.came.push(this.next_attachment);
                                }
                                Err(refusal) => this.not_attached(refusal, cx),
                            }
                        }
                        this.send_waiting(cx);
                    }
                    // Sent like this, it would go without them.
                    Err(why) => {
                        this.edit.waiting = None;
                        cx.emit(ComposerEvent::Problem {
                            title: "Could not open the message to edit it".into(),
                            why,
                        });
                        this.close_editor(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the text or the attachments are no longer the message's.
    pub fn edit_touched(&self, typed: &Typed) -> bool {
        self.sent_message()
            .is_some_and(|sent| sent.text != typed.text)
            || self.preparing > self.edit.reading.unwrap_or(0)
            || !self.attachments.iter().map(|a| &a.id).eq(&self.edit.came)
    }

    /// An attachment that could not be read. A send that waited for it does not go without it:
    /// the user decides, with the editor still open.
    pub(super) fn not_attached(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        self.edit.waiting = None;
        cx.emit(ComposerEvent::Problem {
            title: "Could not attach".into(),
            why: refusal.0,
        });
    }

    /// Makes the send that waited, once every attachment is there.
    pub(super) fn send_waiting(&mut self, cx: &mut Context<Self>) {
        if self.preparing == 0
            && let Some(typed) = self.edit.waiting.take()
        {
            self.send(typed, false, cx);
        }
    }

    /// Closes the editor; the message stays as it was sent. Not while a send is on its way.
    pub fn close_editor(&mut self, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        if let Some(thread) = self.thread.clone() {
            thread.update(cx, |thread, cx| thread.cancel_edit(cx));
        }
    }

    /// Whether a send of `typed` waits for the attachments being read (it is made when they are).
    /// Only in an editor: what goes without one of them has deleted the turns after it.
    pub(super) fn wait_for_sent(&mut self, typed: &Typed) -> bool {
        let reading = self.edit.reading.is_some() || self.preparing > 0;
        let waits = self.sent_message().is_some() && reading;
        if waits {
            self.edit.waiting = Some(typed.clone());
        }
        waits
    }

    /// "Send anyway": `typed` goes, and what was asked about stays as it is.
    pub fn send_anyway(&mut self, typed: Typed, cx: &mut Context<Self>) {
        if self.sending || self.preparing > 0 {
            return;
        }
        self.edit.agreed = self.edit.question.take();
        self.send_now(typed, false, cx);
        cx.notify();
    }

    /// The question is taken back: nothing is sent. Whether there was one.
    pub fn drop_question(&mut self, cx: &mut Context<Self>) -> bool {
        let asked = self.edit.question.take().is_some();
        if asked {
            cx.notify();
        }
        asked
    }

    /// Refuses a command that sends no message, in a sent message's editor.
    pub(super) fn refused_in_edit(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let refused = self.sent_message().is_some() && only_answers(name);
        if refused {
            cx.emit(ComposerEvent::Problem {
                title: format!("/{name} sends no message"),
                why: "Run it in the message box below the thread.".into(),
            });
        }
        refused
    }

    /// Sends the edited message. The thread shows it, and drops what comes after it, when its turn
    /// starts.
    pub(super) fn dispatch_edit(
        &mut self,
        sent: SentMessage,
        request: SendRequest,
        original: Typed,
        cx: &mut Context<Self>,
    ) {
        self.sending = true;
        self.edit.question = None;
        let agreed = self.edit.agreed.take();
        if let Some(thread) = &self.thread {
            let shown = request.shown();
            let images = Self::row_images(&request.attachments);
            let files = Self::row_files(&request.attachments);
            thread.update(cx, |thread, _| {
                thread.expect_edit(&request.admission_id, shown, images, files)
            });
        }
        self.follow_copy(&sent.session, &request, cx);
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let admission_id = request.admission_id.clone();
            let done = cx
                .background_spawn(async move {
                    let done = backend.edit_prompt(&sent, &request, agreed.as_deref());
                    // Here, not in the editor: it may be gone (another thread opened).
                    if let Some(copies) = backend.running_copies() {
                        copies.end(&sent.session, &request.copy);
                    }
                    done
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.copying = None;
                match done {
                    // Still "sending" until the thread drops the editor or gives it back: a
                    // second Enter must not send it twice.
                    Ok(Resent::Sent { put_back }) => {
                        if !put_back.is_empty() {
                            if let Some(thread) = &this.thread {
                                thread.update(cx, |thread, cx| thread.files_changed(cx));
                            }
                            cx.emit(ComposerEvent::Notice {
                                title: match put_back.len() {
                                    1 => "1 file was put back".to_string(),
                                    n => format!("{n} files were put back"),
                                },
                                why: format!(
                                    "As before the message you edited: {}.",
                                    some_names(&put_back)
                                ),
                            });
                        }
                    }
                    Ok(Resent::Ask(effects)) => {
                        this.sending = false;
                        this.drop_expected(&admission_id, cx);
                        this.edit.question = Some(effects);
                    }
                    Err(why) => {
                        this.sending = false;
                        this.drop_expected(&admission_id, cx);
                        cx.emit(ComposerEvent::Failed {
                            typed: original,
                            why,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows a question as if the backend had asked it (stories).
    pub fn seed_question(&mut self, effects: EditEffects, cx: &mut Context<Self>) {
        self.edit.question = Some(Box::new(effects));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_names_are_named_and_the_rest_counted() {
        let names = |n: usize| (0..n).map(|i| format!("f{i}")).collect::<Vec<_>>();
        assert_eq!(some_names(&names(1)), "f0");
        assert_eq!(some_names(&names(4)), "f0, f1, f2, f3");
        assert_eq!(some_names(&names(5)), "f0, f1, f2 and 2 more");
    }

    #[test]
    fn the_commands_that_send_no_message_are_known_by_name() {
        for name in ["new", "model", "settings", "compact", "usage", "sandbox"] {
            assert!(only_answers(name), "{name}");
        }
        for name in ["plan", "init", "review", "learn", "a-skill"] {
            assert!(!only_answers(name), "{name}");
        }
    }
}
