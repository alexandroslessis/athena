//! A running turn's failed request that is tried again (CP11.14): what the window's row shows of
//! it and its Retry now. The runtime decides about the tries and waits (`athena_agent::retry`);
//! here each session's current wait is kept beside the event, so that a thread opened during one
//! shows it too.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use athena_agent::retry::RetryEvent;

use crate::Core;

/// The waits and tries that have not ended, by session, and when each began.
#[derive(Default)]
pub(crate) struct Retries(Mutex<HashMap<String, (RetryEvent, Instant)>>);

impl Retries {
    /// Takes in a turn's event. The turn's end counts as [`RetryEvent::Over`].
    pub(crate) fn note(&self, session: &str, event: &RetryEvent) {
        let Ok(mut open) = self.0.lock() else {
            return;
        };
        match event {
            RetryEvent::Over => {
                open.remove(session);
            }
            event => {
                open.insert(session.to_string(), (event.clone(), Instant::now()));
            }
        }
    }

    /// The session's wait with the time that is left of it, or the try on its way.
    fn now(&self, session: &str) -> Option<RetryEvent> {
        let (event, began) = self.0.lock().ok()?.get(session)?.clone();
        Some(match event {
            RetryEvent::Waiting {
                error,
                attempt,
                of,
                wait,
                ..
            } => RetryEvent::Waiting {
                error,
                attempt,
                of,
                wait: wait.saturating_sub(began.elapsed()),
                // The thread was read without it.
                dropped_thinking: false,
            },
            event => event,
        })
    }
}

/// A wait in words, for a front end without a row of its own for it (the editor agent): the
/// error, then when the next try is.
pub fn wait_line(error: &str, attempt: usize, of: usize, wait: Duration) -> String {
    let error = error.trim_end_matches(['.', ' ']);
    format!(
        "{error}. Trying again in {} (attempt {attempt} of {of}).",
        wait_label(wait.as_secs_f64().ceil() as u64)
    )
}

/// "1 second", "40 seconds", "1 min 30 s".
pub fn wait_label(seconds: u64) -> String {
    match seconds {
        1 => "1 second".to_string(),
        0..60 => format!("{seconds} seconds"),
        _ if seconds.is_multiple_of(60) => format!("{} min", seconds / 60),
        _ => format!("{} min {} s", seconds / 60, seconds % 60),
    }
}

impl Core {
    /// The failed request the session's turn is trying again, if there is one: for a thread
    /// opened meanwhile (afterwards [`crate::CoreEvent::Retry`] tells).
    pub fn retrying(&self, session: &str) -> Option<RetryEvent> {
        self.retries.now(session)
    }

    /// Retry now: the wait of the session's turn ends and the request is tried again. `false`
    /// when it waits for nothing (any more).
    pub fn retry_now(&self, session: &str) -> bool {
        self.runtime.retry_now(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_reads_as_one_line() {
        assert_eq!(
            wait_line(
                "Server error (503 Service Unavailable): busy.",
                2,
                4,
                Duration::from_millis(10_400)
            ),
            "Server error (503 Service Unavailable): busy. Trying again in 11 seconds (attempt 2 of 4)."
        );
        for (seconds, label) in [
            (0, "0 seconds"),
            (1, "1 second"),
            (59, "59 seconds"),
            (60, "1 min"),
            (90, "1 min 30 s"),
        ] {
            assert_eq!(wait_label(seconds), label);
        }
    }

    #[test]
    fn a_thread_opened_during_a_wait_gets_what_is_left_of_it() {
        let retries = Retries::default();
        assert_eq!(retries.now("s"), None);
        retries.note(
            "s",
            &RetryEvent::Waiting {
                error: "busy".into(),
                attempt: 1,
                of: 4,
                wait: Duration::from_secs(60),
                dropped_thinking: true,
            },
        );
        std::thread::sleep(Duration::from_millis(5));
        let Some(RetryEvent::Waiting {
            wait,
            dropped_thinking,
            ..
        }) = retries.now("s")
        else {
            panic!("no wait");
        };
        assert!(wait < Duration::from_secs(60) && wait > Duration::from_secs(50));
        assert!(!dropped_thinking);
        assert_eq!(retries.now("other"), None);
        let trying = RetryEvent::Trying { attempt: 1, of: 4 };
        retries.note("s", &trying);
        assert_eq!(retries.now("s"), Some(trying));
        retries.note("s", &RetryEvent::Over);
        assert_eq!(retries.now("s"), None);
    }
}
