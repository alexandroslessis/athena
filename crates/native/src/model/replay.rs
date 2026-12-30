//! The fixture's replayed turn (`--fixture --dev`, CP12.14): a sent prompt plays the recorded turn
//! the way the core would run one, so that such a run can be judged by eye. Before this the
//! fixture only sent the recording's events: the sent message was never shown (the events named a
//! prompt nobody had sent) and there was no Stop button (the fixture said nothing runs).
//!
//! While a turn plays, the thread is running (its controls, its sidebar row), the events carry the
//! sent prompt's admission id, what was said is kept in the thread's history (so a thread left and
//! opened again still has it), Stop ends it, "Send now" stops it for a queued prompt, and the
//! queue's next prompt starts when a turn completes. No t3code source: this is a developer tool.
//!
//! A turn plays on a thread of its own, one event each [`Pace::Every`], or one at a time by hand
//! ([`Pace::ByHand`], for tests, which must not wait for a clock).

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use athena_core::CoreEvent;
use tokio::sync::mpsc;

use super::fixture;
use crate::sidebar::data::Snapshot;
use crate::thread::composer::data::Controls;
use crate::thread::data::{Attachment, FileChip, HistoryItem};
use crate::thread::recording::{Recorded, Recording};

/// How a replayed turn's events come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// One each time this much time has passed.
    Every(Duration),
    /// Only when asked ([`Player::step`]).
    ByHand,
}

/// The prompt a turn starts from, as the thread's history keeps it.
#[derive(Clone, Debug, Default)]
pub struct Prompt {
    /// The front end's id for it, which the turn's start names.
    pub admission_id: String,
    pub text: String,
    pub skills: Vec<String>,
    pub images: Vec<Attachment>,
    pub files: Vec<FileChip>,
    /// The history holds it already (a retry, an edited message).
    pub stored: bool,
}

/// A turn under way.
struct Turn {
    /// Which turn this is: a player of an earlier one stops.
    run: u64,
    left: VecDeque<CoreEvent>,
    /// What it said and did so far, as the store would hold it.
    said: Vec<HistoryItem>,
    /// The stored row of its prompt.
    user_row: usize,
}

/// What a replayed turn reads and changes: the fixture's own data, shared with its player thread.
#[derive(Clone, Default)]
pub struct Player {
    pub state: Arc<Mutex<Snapshot>>,
    pub controls: Arc<Mutex<HashMap<String, Controls>>>,
    pub histories: Arc<Mutex<HashMap<String, Arc<Vec<HistoryItem>>>>>,
    pub sender: Arc<Mutex<Option<mpsc::UnboundedSender<CoreEvent>>>>,
    recording: Arc<Mutex<Option<(Recording, Pace)>>>,
    turns: Arc<Mutex<HashMap<String, Turn>>>,
    runs: Arc<AtomicU64>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Player {
    /// Makes a sent prompt play `recording`'s turn at `pace`.
    pub fn set_recording(&self, recording: Recording, pace: Pace) {
        *lock(&self.recording) = Some((recording, pace));
    }

    /// Whether a sent prompt plays a turn.
    pub fn replays(&self) -> bool {
        lock(&self.recording).is_some()
    }

    /// Whether `session`'s turn plays.
    pub fn plays(&self, session: &str) -> bool {
        lock(&self.turns).contains_key(session)
    }

    fn emit(&self, event: CoreEvent) -> bool {
        lock(&self.sender)
            .as_ref()
            .is_some_and(|sender| sender.send(event).is_ok())
    }

    /// The thread's history: what a test set, else the fixture's.
    fn history(&self, session: &str) -> Vec<HistoryItem> {
        match lock(&self.histories).get(session) {
            Some(items) => items.to_vec(),
            None => fixture::history(session),
        }
    }

    fn keep(&self, session: &str, more: Vec<HistoryItem>) {
        let mut items = self.history(session);
        items.extend(more);
        lock(&self.histories).insert(session.to_string(), Arc::new(items));
    }

    fn set_working(&self, session: &str, working: bool, title: Option<&str>) {
        let mut state = lock(&self.state);
        if let Some(thread) = state.threads.iter_mut().find(|t| t.id == session) {
            thread.working = working;
            if thread.title.is_empty()
                && let Some(title) = title.and_then(|text| text.lines().next())
            {
                thread.title = title.to_string();
            }
        }
    }

    /// Starts a turn for `prompt` in `session`. Nothing without a recording or a listener.
    pub fn start(&self, session: &str, prompt: Prompt) {
        let Some((recording, pace)) = lock(&self.recording).clone() else {
            return;
        };
        if lock(&self.sender).is_none() {
            return;
        }
        let mut left: VecDeque<CoreEvent> = recording.events_for(session).into();
        // Whether the turn's end leaves the thread idle is the player's to say (the queue).
        left.retain(|event| !matches!(event, CoreEvent::Idle { .. }));
        for event in &mut left {
            if let CoreEvent::TurnStarted { admission_id, .. } = event {
                *admission_id = prompt.admission_id.clone();
            }
        }
        if !prompt.stored {
            self.keep(
                session,
                vec![HistoryItem::User {
                    text: prompt.text.clone(),
                    images: prompt.images,
                    files: prompt.files,
                    at_ms: fixture::NOW_MS,
                    row: None,
                    skills: prompt.skills,
                }],
            );
        }
        // Rows count the history's items from 1 (`fixture::with_rows`).
        let user_row = self
            .history(session)
            .iter()
            .rposition(|item| matches!(item, HistoryItem::User { .. }))
            .map_or(1, |at| at + 1);
        self.set_working(session, true, Some(&prompt.text));
        let run = self.runs.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.turns).insert(
            session.to_string(),
            Turn {
                run,
                left,
                said: Vec::new(),
                user_row,
            },
        );
        if let Pace::Every(wait) = pace {
            let (player, session) = (self.clone(), session.to_string());
            // A plain thread, as a provider's stream would arrive: the model drains the channel
            // on its own task.
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(wait);
                    if !player.step_of(&session, run) {
                        break;
                    }
                }
            });
        }
    }

    /// Plays the next event of `session`'s turn; false when there is none left.
    pub fn step(&self, session: &str) -> bool {
        let run = lock(&self.turns).get(session).map(|turn| turn.run);
        run.is_some_and(|run| self.step_of(session, run))
    }

    fn step_of(&self, session: &str, run: u64) -> bool {
        let (event, ended) = {
            let mut turns = lock(&self.turns);
            let Some(turn) = turns.get_mut(session).filter(|turn| turn.run == run) else {
                return false;
            };
            let Some(event) = turn.left.pop_front() else {
                return false;
            };
            record(&mut turn.said, &event);
            if matches!(event, CoreEvent::TurnEnded { .. }) {
                (event, turns.remove(session))
            } else {
                (event, None)
            }
        };
        match ended {
            None => self.emit(event),
            Some(turn) => {
                self.close(session, turn, false);
                self.emit(event);
                self.after(session);
                false
            }
        }
    }

    /// Keeps what an ended turn said.
    fn close(&self, session: &str, turn: Turn, broken: bool) {
        let mut said = turn.said;
        let last_row = self.history(session).len() + said.len();
        said.push(HistoryItem::TurnFooter {
            files: Vec::new(),
            user_row: Some(turn.user_row),
            last_row: (!broken).then_some(last_row),
            broken,
        });
        self.keep(session, said);
        self.set_working(session, false, None);
    }

    /// After a turn that completed: the queue's first prompt, else the thread is idle.
    fn after(&self, session: &str) {
        let next = lock(&self.controls).get_mut(session).and_then(|c| {
            (!c.queue.is_empty()).then(|| c.queue.remove(0))
        });
        match next {
            Some(queued) => {
                self.emit(CoreEvent::QueueChanged {
                    session_id: session.to_string(),
                });
                self.start(
                    session,
                    Prompt {
                        admission_id: queued.id,
                        text: queued.text,
                        skills: queued.skills,
                        ..Prompt::default()
                    },
                );
            }
            None => {
                self.emit(CoreEvent::Idle {
                    session_id: session.to_string(),
                });
            }
        }
    }

    /// Stops `session`'s turn, as the core does: it ends as interrupted with what it had, and
    /// the queue waits.
    pub fn stop(&self, session: &str) -> bool {
        if !self.interrupt(session) {
            return false;
        }
        self.emit(CoreEvent::Idle {
            session_id: session.to_string(),
        });
        true
    }

    /// [`Self::stop`] without the thread going idle: another turn follows.
    pub fn interrupt(&self, session: &str) -> bool {
        let Some(turn) = lock(&self.turns).remove(session) else {
            return false;
        };
        self.close(session, turn, true);
        let stopped = Recording {
            prompt: String::new(),
            events: vec![Recorded::TurnEnded {
                outcome: "interrupted".into(),
                error: None,
                text: String::new(),
                user_row: None,
                last_row: None,
                failure: None,
            }],
        };
        for event in stopped.events_for(session) {
            self.emit(event);
        }
        true
    }
}

/// Adds what `event` says to the turn's stored items.
fn record(said: &mut Vec<HistoryItem>, event: &CoreEvent) {
    match event {
        CoreEvent::ReasoningDelta { text, .. } => match said.last_mut() {
            Some(HistoryItem::Reasoning { text: all, .. }) => all.push_str(text),
            _ => said.push(HistoryItem::Reasoning {
                text: text.clone(),
                duration_ms: None,
            }),
        },
        CoreEvent::TextDelta { text, .. } => match said.last_mut() {
            Some(HistoryItem::Assistant { text: all, .. }) => all.push_str(text),
            _ => said.push(HistoryItem::Assistant {
                text: text.clone(),
                at_ms: fixture::NOW_MS,
            }),
        },
        CoreEvent::ToolStarted {
            tool_id,
            name,
            args,
            ..
        } => said.push(HistoryItem::Tool {
            id: tool_id.clone(),
            name: name.clone(),
            args: args.clone(),
            result: None,
            is_error: false,
            at_ms: fixture::NOW_MS,
        }),
        CoreEvent::ToolCompleted {
            tool_id,
            text,
            is_error: failed,
            ..
        } => {
            let call = said.iter_mut().rev().find_map(|item| match item {
                HistoryItem::Tool {
                    id,
                    result,
                    is_error,
                    ..
                } if id == tool_id => Some((result, is_error)),
                _ => None,
            });
            if let Some((result, is_error)) = call {
                (*result, *is_error) = (Some(text.clone()), *failed);
            }
        }
        _ => {}
    }
}
