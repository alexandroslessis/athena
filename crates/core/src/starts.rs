//! One start of a turn at a time in a thread (CP11.25).
//!
//! Between the check that no turn runs and the moment one does, a start asks the provider about
//! its model and reads files, which can take seconds. A turn nobody typed (`wake.rs`) that began
//! in that time would take the thread from the user: their prompt would be refused instead of
//! queued, and a retry, which has cut the conversation by then, could not be undone under a
//! running turn. So a prompt and a wake each hold the thread's [`Starting`] from their check until
//! their turn runs or is refused. A prompt waits for its turn to start; a wake does not, it looks
//! again later.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// The threads in which a turn is being started.
#[derive(Default)]
pub(crate) struct Starts {
    threads: Mutex<HashSet<String>>,
    over: Condvar,
}

/// A thread's turn is being started, until this is dropped.
pub(crate) struct Starting {
    starts: Arc<Starts>,
    session: String,
}

impl Starts {
    fn threads(&self) -> MutexGuard<'_, HashSet<String>> {
        self.threads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` while another start is under way.
    pub(crate) fn try_begin(self: &Arc<Self>, session: &str) -> Option<Starting> {
        let free = self.threads().insert(session.to_string());
        free.then(|| self.starting(session))
    }

    /// Waits for the start that is under way. Blocking; the one waited for is bounded by its own
    /// time limits (`settings::ensure_model_facts`).
    pub(crate) fn begin(self: &Arc<Self>, session: &str) -> Starting {
        let mut threads = self.threads();
        while !threads.insert(session.to_string()) {
            threads = self
                .over
                .wait(threads)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.starting(session)
    }

    fn starting(self: &Arc<Self>, session: &str) -> Starting {
        Starting {
            starts: self.clone(),
            session: session.to_string(),
        }
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        self.starts.threads().remove(&self.session);
        self.starts.over.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn one_start_at_a_time_in_a_thread() {
        let starts: Arc<Starts> = Arc::default();
        let first = starts.begin("a");
        assert!(starts.try_begin("a").is_none());
        assert!(starts.try_begin("b").is_some(), "another thread's");

        let (said, heard) = mpsc::channel();
        let waiting = std::thread::spawn({
            let starts = starts.clone();
            move || {
                let second = starts.begin("a");
                said.send(()).unwrap();
                drop(second);
            }
        });
        assert!(heard.recv_timeout(Duration::from_millis(100)).is_err());
        drop(first);
        heard.recv_timeout(Duration::from_secs(10)).unwrap();
        waiting.join().unwrap();
        assert!(starts.try_begin("a").is_some());
    }
}
