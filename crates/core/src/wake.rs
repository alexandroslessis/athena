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
//! In every other case the result waits for the next turn, whoever starts it. Nothing is woken when
//! the app starts: what an earlier run left goes with the user's next message.
//!
//! Only a front end that shows a turn nobody typed asks for this ([`Core::wake_with`]); the editor
//! agent does not.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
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
        }
    }
}

impl Wakes {
    /// Looks at the thread in a moment.
    pub(crate) fn soon(&self, session_id: &str) {
        if self.on.load(Ordering::SeqCst) {
            let _ = self.threads.send(session_id.to_string());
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

    fn said_waits(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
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
                let mut due = BTreeSet::from([first]);
                tokio::time::sleep(GATHER).await;
                while let Ok(more) = threads.try_recv() {
                    due.insert(more);
                }
                for session in due {
                    let Some(core) = core.upgrade() else {
                        return;
                    };
                    let hooks = hooks.clone();
                    let woken = tokio::task::spawn_blocking(move || {
                        let hooks = hooks(core.clone());
                        core.wake(&session, hooks);
                    });
                    let _ = woken.await;
                }
            }
        });
    }

    /// Whether a turn of the thread is not to be started by its background work now.
    fn stays_asleep(&self, session_id: &str) -> bool {
        // Not open: nothing of it runs.
        let Some(handle) = self.runtime.existing_session_handle(session_id) else {
            return true;
        };
        let page = handle.page();
        page.live
            || page.paused
            || self.runtime.is_running(session_id)
            || self.archive.is_archived(session_id)
            || self.config.value(SETTING) == false
    }

    /// Starts the turn that tells an idle agent of its background work, when there is a reason to
    /// (the module). Blocking.
    fn wake(self: &Arc<Self>, session_id: &str, hooks: Arc<dyn TurnHooks>) {
        // A prompt is being started, or a retry or an edited message is about to send: its turn
        // tells the agent, or it is refused and the thread is idle again.
        let Some(_starting) = self.starts.try_begin(session_id) else {
            return self.wakes.soon(session_id);
        };
        if self.stays_asleep(session_id) {
            return;
        }
        if self.cuts.is_held(session_id) {
            return self.wakes.soon(session_id);
        }
        match self.runtime.would_wake(session_id) {
            Ok(Ok(jobs)) => {
                self.wakes.said_waits().remove(session_id);
                if !self.wakes.is_news(session_id, &jobs) {
                    return;
                }
            }
            Ok(Err(NotWoken::Nothing)) => return,
            Ok(Err(NotWoken::TooOften)) => {
                if !self.wakes.said_waits().insert(session_id.to_string()) {
                    return;
                }
                self.publish(CoreEvent::Status {
                    session_id: session_id.to_string(),
                    kind: STATUS_KIND.to_string(),
                    text: WAITS_TEXT.to_string(),
                });
                return;
            }
            Err(error) => {
                tracing::warn!("{session_id}: its background work was not read: {error:#}");
                return;
            }
        }
        // A prompt may have come first, or another window's turn: that one tells the agent.
        if let Err(error) = self.start_woken(session_id, hooks) {
            tracing::info!("{session_id} was not woken: {}", error.message());
        }
    }
}

#[cfg(test)]
mod tests;
