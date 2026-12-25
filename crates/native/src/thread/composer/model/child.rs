//! The composer's model for a subagent that runs ([`Target::Subagent`], CP12.2), in the right
//! panel. It writes to that subagent and to no other: the thread's own agent, its queue, its picks
//! and its attachments are not here.
//!
//! **Its requests** are those of the subagent, from the thread's model
//! ([`ThreadModel::child_requests`]), the same ones the thread's composer has, by the same prompt
//! ids. Whoever answers first is heard by the core, and its `Settled` closes the request in both
//! places. One answered or declined here goes at once and does not come back before that
//! ([`Child::closed`]).
//!
//! **A message** goes to the subagent at its next step (`Backend::message_subagent`). While requests
//! of its own wait, it also declines them, so that the subagent does what the message says instead:
//! only those that were on screen long enough to be seen
//! ([`KEY_GUARD`](crate::thread::composer::panel::KEY_GUARD)), as a message on its way when one
//! appears is no answer to it. One the core did not take declines nothing, and its text stays. The
//! model lives until the core has said whether it took the message, also when its view is gone by
//! then: `panel/subagents.rs` keeps the text until it hears that.
//!
//! t3code: `apps/web/src/components/chat/ChildThreadApprovals.tsx`,
//! `packages/client-runtime/src/sideThread.ts` (a message to a thread that waits for approvals
//! declines those that are shown).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use gpui_kit::{AppContext as _, Context, Subscription};

use super::{Asks, ComposerEvent, ComposerModel, Target};
use crate::thread::composer::panel::KEY_GUARD;
use crate::thread::delegations::ChildId;

/// Which subagent a composer writes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subagent {
    pub session: String,
    pub id: ChildId,
}

/// What only a subagent's composer has.
#[derive(Default)]
pub(super) struct Child {
    /// When each open request came on screen here.
    shown: HashMap<String, Instant>,
    /// Requests answered or declined here that the thread still has: the core's word that they are
    /// settled is on its way.
    closed: HashSet<String>,
    /// When the core took the last message: Stop then comes where Send was, under the second click
    /// of a double click.
    taken_at: Option<Instant>,
    _thread: Option<Subscription>,
}

impl ComposerModel {
    /// The subagent this composer writes to, when it is one's.
    pub fn subagent(&self) -> Option<&Subagent> {
        match &self.target {
            Target::Subagent(subagent) => Some(subagent),
            _ => None,
        }
    }

    /// Follows the thread, which has the subagent's requests.
    pub(super) fn begin_child(&mut self, cx: &mut Context<Self>) {
        if self.subagent().is_none() {
            return;
        }
        let observed = self.thread.clone();
        self.child._thread =
            observed.map(|thread| cx.observe(&thread, |this, _, cx| this.sync_requests(cx)));
        self.sync_requests(cx);
    }

    fn sync_requests(&mut self, cx: &mut Context<Self>) {
        let (Some(subagent), Some(thread)) = (self.subagent(), &self.thread) else {
            return;
        };
        let mut open = thread.read(cx).child_requests(subagent.id);
        self.child.closed.retain(|id| open.iter().any(|r| r.prompt_id == *id));
        open.retain(|r| !self.child.closed.contains(&r.prompt_id));
        if self.asks.all() == open {
            return;
        }
        let now = cx.background_executor().now();
        let is_open = |id: &String| open.iter().any(|r| r.prompt_id == *id);
        self.child.shown.retain(|id, _| is_open(id));
        self.responding.retain(is_open);
        for request in &open {
            self.child.shown.entry(request.prompt_id.clone()).or_insert(now);
        }
        self.asks = Asks::default();
        for request in open {
            self.asks.push(request);
        }
        cx.notify();
    }

    /// A request was answered or declined here: it goes, and stays away.
    pub(super) fn close_request(&mut self, prompt_id: &str) {
        self.asks.remove(prompt_id);
        if self.subagent().is_some() {
            self.child.closed.insert(prompt_id.to_string());
        }
    }

    /// The requests a message sent now declines.
    fn declined(&self, cx: &Context<Self>) -> Vec<String> {
        let now = cx.background_executor().now();
        let seen = |id: &str| {
            let shown = self.child.shown.get(id);
            shown.is_some_and(|at| now.saturating_duration_since(*at) >= KEY_GUARD)
        };
        let open = self.asks.all().iter().map(|r| r.prompt_id.as_str());
        open.filter(|id| seen(id) && !self.responding.contains(*id)).map(str::to_string).collect()
    }

    /// Sends `written` to the subagent. The input is cleared when the core has taken it.
    pub(super) fn send_to_child(&mut self, written: String, cx: &mut Context<Self>) {
        let (Some(subagent), Some(thread)) = (self.subagent().cloned(), self.thread.clone()) else {
            return;
        };
        let text = written.trim().to_string();
        // One that is being stopped reads nothing any more: the text stays in the input.
        let stopping = |child: &crate::thread::delegations::Child| child.run.stopping;
        if thread.read(cx).subagents().get(subagent.id).is_some_and(stopping) {
            return;
        }
        let Some(to) = thread.read(cx).running_child(subagent.id).map(str::to_string) else {
            return;
        };
        if text.is_empty() || self.sending {
            return;
        }
        self.sending = true;
        let declined = self.declined(cx);
        self.responding.extend(declined.iter().cloned());
        thread.update(cx, |t, cx| t.message_sent(subagent.id, &text, cx));
        cx.notify();
        let (this, backend) = (cx.entity(), self.backend.clone());
        cx.spawn(async move |_, cx| {
            let taken = {
                let (session, text, declined) =
                    (subagent.session.clone(), text.clone(), declined.clone());
                cx.background_spawn(async move {
                    backend.message_subagent(&session, &to, &text, &declined)
                })
                .await
            };
            if !taken {
                thread.update(cx, |t, cx| t.message_refused(subagent.id, &text, cx));
            }
            this.update(cx, |this, cx| {
                this.sending = false;
                this.child.taken_at = taken.then(|| cx.background_executor().now());
                for id in &declined {
                    this.responding.remove(id);
                    if taken {
                        this.close_request(id);
                    }
                }
                cx.emit(match taken {
                    true => ComposerEvent::Sent { text: written },
                    false => ComposerEvent::Failed {
                        typed: written.into(),
                        why: "The subagent has ended.".into(),
                    },
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the subagent; the thread's own agent goes on. Not right after a message was sent
    /// ([`Child::taken_at`]).
    pub(super) fn stop_child(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let just_sent = |at: Instant| now.saturating_duration_since(at) < KEY_GUARD;
        if self.child.taken_at.is_some_and(just_sent) {
            return;
        }
        if let (Some(subagent), Some(thread)) = (self.subagent(), &self.thread) {
            let id = subagent.id;
            thread.clone().update(cx, |t, cx| t.stop_subagent(id, cx));
        }
    }
}
