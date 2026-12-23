//! Trying a failed request of the agent's loop again (athena, CP11.14).
//!
//! The provider layer sends a request once and reports; the [`crate::inference::InferenceRunner`]
//! decides here, so there is one limit and not two that multiply. (A side job's request, which has
//! no loop, is retried by `athena_llm::retry::ProviderRetry` inside `Provider::complete`.)
//!
//! What it does was read off Zed's agent (its `thread.rs`; the behaviour, no code):
//! - Only failures of the moment ([`athena_llm::retry::should_retry`]).
//! - The first wait is five seconds and each later one twice the last, up to 40
//!   ([`athena_llm::retry::turn_wait`]); a `Retry-After` is taken as the server gives it.
//! - The tries are counted per failing request: a whole reply starts the count again (and so does
//!   another provider of the fallback chain).
//! - A provider that another one of the chain can take over from gets one quick try
//!   ([`TRIES_BEFORE_FALLBACK`]): the user set a fallback so as not to wait. The last one that can
//!   serve the request gets all of them.
//! - Of a stream that broke midway the text stays, the model is asked to go on from it
//!   ([`CONTINUE_NUDGE`]) once the wait is over, and a tool call that had arrived whole is run
//!   first, once, its result sent with the next try. Unlike Zed, thinking that nothing followed is
//!   dropped and thought again: a half thought cannot be continued on every provider.
//!
//! The waiting itself is a step of the host's loop ([`crate::inference::InferenceRunner::wait_to_retry`]),
//! after the tools and before anything that adds to the conversation; Stop drops it there.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;

/// What asks the model to go on after its reply was cut off (hidden from the chat).
pub const CONTINUE_NUDGE: &str = "[System: Your previous response was cut off by a connection error. Continue exactly where you left off. Do not restart or repeat prior text.]";

/// Tries again of a provider that failed while another one of the fallback chain can take over:
/// enough for a hiccup.
pub const TRIES_BEFORE_FALLBACK: usize = 1;

/// A server that asks for a longer wait than this is left for the next one of the chain at once.
pub const LONGEST_WAIT_BEFORE_FALLBACK: Duration = Duration::from_secs(10);

/// How often a failed request is tried again, and the user's Retry now.
#[derive(Clone, Default)]
pub struct Retries {
    /// `0`: never.
    pub limit: usize,
    pub now: Arc<RetryNow>,
}

/// Ends a wait early.
#[derive(Default)]
pub struct RetryNow {
    notify: Notify,
    waiting: AtomicBool,
}

impl RetryNow {
    /// Tries again now; `false` when nothing waits (the click came as the wait ended).
    pub fn wake(&self) -> bool {
        let waiting = self.waiting.swap(false, Ordering::SeqCst);
        if waiting {
            self.notify.notify_waiters();
        }
        waiting
    }

    /// Waits `wait`, or until [`Self::wake`]. `started` runs once a wake would be heard.
    pub(crate) async fn wait(&self, wait: Duration, started: impl FnOnce()) {
        /// Also when Stop drops the wait.
        struct Ended<'a>(&'a AtomicBool);
        impl Drop for Ended<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let woken = self.notify.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        self.waiting.store(true, Ordering::SeqCst);
        let _ended = Ended(&self.waiting);
        started();
        tokio::select! {
            _ = woken => {}
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// What the user sees of a failed request that is tried again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetryEvent {
    /// The request failed and is tried again in `wait`. `attempt` counts from 1, up to `of`.
    Waiting {
        /// The error in one line.
        error: String,
        attempt: usize,
        of: usize,
        wait: Duration,
        /// The failed try had only been thinking: that thinking is no part of the conversation,
        /// and the next try thinks again.
        dropped_thinking: bool,
    },
    /// The wait is over (or was cut short): try `attempt` is on its way.
    Trying { attempt: usize, of: usize },
    /// A try is being answered, or there will be none.
    Over,
}

/// Where the runner is with a failing request, across the passes of one run.
#[derive(Default)]
pub(crate) struct RetryRun {
    /// Tries used up since the last whole reply.
    pub used: usize,
    /// A failure whose wait has not begun.
    pub pending: Option<Failure>,
    /// The reply so far was cut off in its text and is to be continued.
    pub resume: bool,
    /// The one-shot output cap the failed request had.
    pub max_tokens: Option<i32>,
    /// The user sees a [`RetryEvent::Waiting`] or [`RetryEvent::Trying`].
    pub shown: bool,
}

pub(crate) struct Failure {
    pub error: String,
    pub wait: Duration,
    /// How many tries this failure can have.
    pub of: usize,
    pub dropped_thinking: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_wait_ends_by_itself_or_when_woken_and_a_wake_with_no_wait_is_lost() {
        let now = RetryNow::default();
        assert!(!now.wake());
        let start = tokio::time::Instant::now();
        // The wake before it is not remembered.
        now.wait(Duration::from_secs(5), || {}).await;
        assert_eq!(start.elapsed(), Duration::from_secs(5));
        now.wait(Duration::from_secs(5), || assert!(now.wake()))
            .await;
        assert_eq!(start.elapsed(), Duration::from_secs(5));
        assert!(!now.wake());

        // A dropped wait (Stop) leaves nothing to wake.
        tokio::select! {
            biased;
            _ = now.wait(Duration::from_secs(5), || {}) => {}
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        assert!(!now.wake());
    }
}
