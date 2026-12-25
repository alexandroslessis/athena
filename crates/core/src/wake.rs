//! Waking an idle agent when its background work ends (CP11.25): a subagent of
//! `delegate_task(background=true)` or a process started with `notify` has a result, no turn runs
//! in its thread, and a turn starts that tells the agent.
//!
//! What it is told, that it is told once, and how often in a row this may happen is the runtime's
//! (`athena_runtime::background`); a turn that runs takes the result in by itself. Here is when to
//! ask. A thread is looked at twice: when a job ends, a moment later, so that several that end
//! together make one turn; and when a turn has ended with nothing queued behind it, as a job that
//! ended with the turn found no step left to be told at. Each look starts at most one turn, and only
//! when
//!
//! - Settings say so ([`SETTING`]);
//! - no turn runs and no queued prompt is on its way to one;
//! - the user has not stopped the thread's last turn: it is theirs to go on. After a turn that
//!   failed its error and its Retry stay in front, so only a job that ended later is a reason;
//! - the thread is open and not archived;
//! - no prompt is being started in it (`starts.rs`), nor a retry or an edited message sent: then it
//!   looks again a little later;
//! - the runtime still finds a reason once it holds the session (`Runtime::wake`): a turn that came
//!   in between may have told the agent.
//!
//! A call of several subagents is one job here (CP12.5): the runtime gives no reason before the last
//! of them has ended ([`athena_runtime::background::Waiting::is_held`]). So a look follows the end of
//! each, however it ended, also of one that was stopped: the others' results may have waited for it.
//!
//! **What the thread says meanwhile** ([`Rest`], [`CoreEvent::BackgroundRest`]): that it goes on
//! while subagents run or a turn is about to start, and what waits for the user's next message. A
//! turn's end says it before `Idle`, and a look that starts no turn says it again. So a front end
//! knows of every thread that is not finished yet how that ends: with a turn, or with a `Rest` that
//! goes on no more.
//!
//! In every other case the result waits for the next turn, whoever starts it. Nothing is woken when
//! the app starts: what an earlier run left goes with the user's next message.
//!
//! Only a front end that shows a turn nobody typed asks for this ([`Core::wake_with`]); the editor
//! agent does not.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use athena_runtime::background::NotWoken;
use athena_tools::background_results::FinishedJob;
use tokio::sync::mpsc;

use crate::Core;
use crate::events::CoreEvent;
use crate::turns::TurnHooks;

/// Settings ▸ General ▸ "Wake the agent when background work finishes".
pub const SETTING: &str = "background.wake_agent";

/// The `CoreEvent::Status` kind of the line that says a result waits for the user.
pub const STATUS_KIND: &str = "background";

/// What the thread says when background work has started as many turns in a row as it may.
pub const WAITS_TEXT: &str = "Background work ended. It has already started several turns in a row \
     without a message from you, so the agent gets this result with your next one.";

/// How long after a job's end its thread is looked at: what ends with it goes along.
const GATHER: Duration = Duration::from_millis(500);

/// How a thread's background work stands while no turn runs in it ([`Core::background_rest`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rest {
    /// Subagents of it run, or are leaving their results.
    pub running: bool,
    /// What has ended is about to start a turn.
    pub turn_due: bool,
    /// The results that the agent gets with the user's next message and not before.
    pub waiting: usize,
    /// It gets those of the subagents that run no sooner: no turn starts by itself here now.
    pub asleep: bool,
}

impl Rest {
    /// The thread is not finished: what follows is a turn, or a `Rest` that says it is.
    pub fn goes_on(self) -> bool {
        self.running || self.turn_due
    }
}

/// What came of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// A turn runs: the thread is looked at again when it ends.
    Turn,
    /// It could not be seen now; another look follows.
    Later,
    /// No turn starts.
    Stays,
}

/// Makes the hooks of the turns nobody typed.
pub type WakeHooks = Arc<dyn Fn(Arc<Core>) -> Arc<dyn TurnHooks> + Send + Sync>;

/// The threads to look at.
pub(crate) struct Wakes {
    /// Somebody looks ([`Core::wake_with`]).
    on: AtomicBool,
    threads: mpsc::UnboundedSender<String>,
    queue: Mutex<Option<mpsc::UnboundedReceiver<String>>>,
    /// The threads that have said [`WAITS_TEXT`]: once, until a turn may start this way again
    /// (which takes a message from the user), not at every further job's end.
    said_waits: Mutex<HashSet<String>>,
    /// The threads whose last turn failed, and when it ended (Unix milliseconds).
    failed: Mutex<HashMap<String, i64>>,
    /// How many looks each thread is still to get.
    due: Mutex<HashMap<String, usize>>,
    /// What each thread said last ([`Rest`]), where that is anything; `None` once a turn has started
    /// since. Held while the next one is made out and said, so they go out in their order.
    said_rest: Mutex<HashMap<String, Option<Rest>>>,
}

impl Default for Wakes {
    fn default() -> Self {
        let (threads, queue) = mpsc::unbounded_channel();
        Self {
            on: AtomicBool::new(false),
            threads,
            queue: Mutex::new(Some(queue)),
            said_waits: Mutex::default(),
            failed: Mutex::default(),
            due: Mutex::default(),
            said_rest: Mutex::default(),
        }
    }
}

impl Wakes {
    /// Looks at the thread in a moment.
    pub(crate) fn soon(&self, session_id: &str) {
        if self.on.load(Ordering::SeqCst) {
            *self.due().entry(session_id.to_string()).or_default() += 1;
            let _ = self.threads.send(session_id.to_string());
        }
    }

    fn due(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.due.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `count` of the looks [`Self::soon`] asked for are done.
    fn looked(&self, session_id: &str, count: usize) {
        let mut due = self.due();
        if let Some(left) = due.get_mut(session_id) {
            *left = left.saturating_sub(count);
            if *left == 0 {
                due.remove(session_id);
            }
        }
    }

    fn said_rest(&self) -> MutexGuard<'_, HashMap<String, Option<Rest>>> {
        self.said_rest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A turn starts (the thread is live already): what the thread said is over with it.
    pub(crate) fn turn_starts(&self, session_id: &str) {
        if let Some(said) = self.said_rest().get_mut(session_id) {
            *said = None;
        }
    }

    /// A turn ended, while the thread is still live (no look starts one before this is known).
    pub(crate) fn turn_ended(&self, session_id: &str, failed: bool) {
        let mut threads = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        if failed {
            let now = chrono::Utc::now().timestamp_millis();
            threads.insert(session_id.to_string(), now);
        } else {
            threads.remove(session_id);
        }
    }

    /// Whether one of `jobs` is news: it ended by itself, after the thread's last turn if that
    /// failed.
    fn is_news(&self, session_id: &str, jobs: &[FinishedJob]) -> bool {
        let threads = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = threads.get(session_id).copied();
        jobs.iter()
            .any(|job| job.wakes() && failed.is_none_or(|failed| job.ended_ms > failed))
    }

    fn said_waits(&self) -> MutexGuard<'_, HashSet<String>> {
        self.said_waits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Core {
    /// Wakes idle agents from now on, with turns of the front end's `hooks`. Once.
    pub fn wake_with(self: &Arc<Self>, hooks: WakeHooks) {
        let taken = self
            .wakes
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let Some(mut threads) = taken else {
            return;
        };
        self.wakes.on.store(true, Ordering::SeqCst);
        // The core owns the other end: this task ends with it.
        let core = Arc::downgrade(self);
        self.handle.spawn(async move {
            while let Some(first) = threads.recv().await {
                let mut due = BTreeMap::from([(first, 1)]);
                tokio::time::sleep(GATHER).await;
                while let Ok(more) = threads.try_recv() {
                    *due.entry(more).or_default() += 1;
                }
                for (session, looks) in due {
                    let Some(core) = core.upgrade() else {
                        return;
                    };
                    let hooks = hooks.clone();
                    let woken = tokio::task::spawn_blocking(move || {
                        let hooks = hooks(core.clone());
                        let look = core.wake(&session, hooks);
                        core.wakes.looked(&session, looks);
                        if look == Look::Stays {
                            core.say_rest_between_turns(&session);
                        }
                    });
                    let _ = woken.await;
                }
            }
        });
    }

    /// Whether background work starts no turn in the thread as things are.
    fn stays_asleep(&self, session_id: &str) -> bool {
        // Not open: nothing of it runs.
        let Some(handle) = self.runtime.existing_session_handle(session_id) else {
            return true;
        };
        handle.page().paused
            || self.archive.is_archived(session_id)
            || self.config.value(SETTING) == false
    }

    /// How the thread's background work stands, for as long as no turn runs in it. Blocking.
    pub fn background_rest(&self, session_id: &str) -> Rest {
        let running = !self.runtime.subagents().background_calls(session_id).is_empty();
        if !running && !self.runtime.may_have_background_results(session_id) {
            return Rest::default();
        }
        let waiting = match self.runtime.background_waiting(session_id) {
            Ok(waiting) => waiting,
            Err(error) => {
                tracing::warn!("{session_id}: its background work was not read: {error:#}");
                return Rest { running, ..Rest::default() };
            }
        };
        let asleep = waiting.too_often || self.stays_asleep(session_id);
        let turn_due = !asleep
            && self.wakes.due().contains_key(session_id)
            && waiting.reasons().is_ok_and(|jobs| self.wakes.is_news(session_id, &jobs));
        let waits = |job: &&FinishedJob| job.wakes() && (asleep || !waiting.is_held(job));
        Rest {
            running,
            turn_due,
            waiting: if turn_due { 0 } else { waiting.jobs.iter().filter(waits).count() },
            asleep: running && asleep,
        }
    }

    /// Tells the front ends how the thread's background work stands, when no turn runs in it and it
    /// is not what they were told last. Blocking.
    pub(crate) fn say_rest(&self, session_id: &str) {
        if !self.wakes.on.load(Ordering::SeqCst) {
            return;
        }
        let mut said = self.wakes.said_rest();
        // Its end says it.
        if self.is_live(session_id) {
            return;
        }
        let rest = self.background_rest(session_id);
        let known = match said.get(session_id) {
            Some(last) => *last,
            None => Some(Rest::default()),
        };
        if known == Some(rest) {
            return;
        }
        match rest == Rest::default() {
            true => said.remove(session_id),
            false => said.insert(session_id.to_string(), Some(rest)),
        };
        self.publish(CoreEvent::BackgroundRest {
            session_id: session_id.to_string(),
            rest,
        });
    }

    /// [`Self::say_rest`] for anyone but the end of a turn. A turn that is being started has taken
    /// the results before the thread is live: said then, the thread would look finished, and be
    /// announced, a moment before that turn. The next look says it, should the start be refused.
    pub(crate) fn say_rest_between_turns(&self, session_id: &str) {
        match self.starts.try_begin(session_id) {
            Some(_starting) => self.say_rest(session_id),
            None => self.wakes.soon(session_id),
        }
    }

    /// [`SETTING`] was changed: the threads with background work say what that means for it.
    /// Blocking.
    pub fn waking_changed(&self) {
        let threads: Vec<String> = self.wakes.said_rest().keys().cloned().collect();
        for session_id in threads {
            self.say_rest_between_turns(&session_id);
        }
    }

    /// Starts the turn that tells an idle agent of its background work, when there is a reason to
    /// (the module). Blocking.
    fn wake(self: &Arc<Self>, session_id: &str, hooks: Arc<dyn TurnHooks>) -> Look {
        let later = || {
            self.wakes.soon(session_id);
            Look::Later
        };
        // A prompt is being started, or a retry or an edited message is about to send: its turn
        // tells the agent, or it is refused and the thread is idle again.
        let Some(_starting) = self.starts.try_begin(session_id) else {
            return later();
        };
        if self.is_live(session_id) {
            return Look::Turn;
        }
        if self.stays_asleep(session_id) {
            return Look::Stays;
        }
        if self.cuts.is_held(session_id) || self.runtime.is_running(session_id) {
            return later();
        }
        match self.runtime.would_wake(session_id) {
            Ok(Ok(jobs)) => {
                self.wakes.said_waits().remove(session_id);
                if !self.wakes.is_news(session_id, &jobs) {
                    return Look::Stays;
                }
            }
            Ok(Err(NotWoken::Nothing)) => return Look::Stays,
            Ok(Err(NotWoken::TooOften)) => {
                if self.wakes.said_waits().insert(session_id.to_string()) {
                    self.publish(CoreEvent::Status {
                        session_id: session_id.to_string(),
                        kind: STATUS_KIND.to_string(),
                        text: WAITS_TEXT.to_string(),
                    });
                }
                return Look::Stays;
            }
            Err(error) => {
                tracing::warn!("{session_id}: its background work was not read: {error:#}");
                return Look::Stays;
            }
        }
        // A prompt may have come first, or another window's turn: that one tells the agent.
        match self.start_woken(session_id, hooks) {
            Ok(()) => Look::Turn,
            Err(error) => {
                tracing::info!("{session_id} was not woken: {}", error.message());
                Look::Stays
            }
        }
    }
}

#[cfg(test)]
mod tests;
