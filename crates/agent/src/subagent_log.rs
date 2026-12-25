//! What a subagent did, step by step (CP11.21): the log the thread's card shows live and the side
//! file keeps. A child's own events are not forwarded one by one (three streaming children would
//! flood the parent's stream): the runtime collects them into [`SubagentSteps`], a batch of
//! changes every tenth of a second, and everyone who follows the child (the runtime's own copy,
//! the interface's) folds the same batches with [`SubagentLog::apply`], so they all hold the same
//! log.
//!
//! Batches are numbered. One that was already taken in, or comes after the child's end, changes
//! nothing; a gap says so ([`Applied::Missed`]), and the reader asks for the whole log again. That
//! is how a thread opened in the middle of a delegation joins it: read the log, then apply what
//! comes with a higher number.
//!
//! **One that had ended may go on** (CP12.3): the user wrote to it. [`Change::Again`] opens the log
//! again and counts the run, so the timeline continues under what is there, the state, the time and
//! the summary are the newest run's, and a batch of an earlier run is still an old one.
//!
//! The log is bounded: it keeps the newest steps ([`MAX_STEPS`], [`MAX_BYTES`]) and says how many
//! it dropped from the front; the runtime shortens what a tool took and gave before it gets here.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How many steps a log keeps.
pub const MAX_STEPS: usize = 200;
/// How much text the steps of a log hold together. The newest step always stays.
pub const MAX_BYTES: usize = 256 * 1024;

/// Where a subagent is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentState {
    #[default]
    Running,
    Completed,
    Failed,
    /// Stopped, by itself or with its parent's turn.
    Interrupted,
}

impl SubagentState {
    /// The state a result's `status` (`completed`, `interrupted`, `failed`...) names.
    pub fn from_status(status: &str) -> Self {
        match status {
            "running" => Self::Running,
            "completed" => Self::Completed,
            "interrupted" => Self::Interrupted,
            _ => Self::Failed,
        }
    }
}

/// A tool call of a subagent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolStep {
    pub call: String,
    pub name: String,
    pub args: Value,
    /// The arguments were too long to keep: parts of them are left out (said where they were).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// The newest output while it runs; empty once the result is there.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    pub is_error: bool,
    /// How long it took.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
}

/// One row of a subagent's timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    Text {
        text: String,
    },
    /// `ms`: how long it thought, once it stopped.
    Thinking {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ms: Option<u64>,
    },
    Tool(ToolStep),
    /// A message of the user's, as it reached the subagent.
    Said {
        text: String,
        /// The subagent had ended and went on with it: it steers nothing.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        starts: bool,
    },
    /// A line about the run itself (its context was compacted).
    Note {
        text: String,
    },
}

impl Step {
    fn bytes(&self) -> usize {
        match self {
            Step::Text { text }
            | Step::Thinking { text, .. }
            | Step::Said { text, .. }
            | Step::Note { text } => text.len(),
            Step::Tool(tool) => {
                json_bytes(&tool.args) + tool.tail.len() + tool.result.as_ref().map_or(0, String::len)
            }
        }
    }
}

/// About how much text a JSON value holds.
fn json_bytes(value: &Value) -> usize {
    match value {
        Value::String(s) => s.len(),
        Value::Array(items) => items.iter().map(|v| 2 + json_bytes(v)).sum(),
        Value::Object(map) => map.iter().map(|(k, v)| k.len() + 4 + json_bytes(v)).sum(),
        _ => 4,
    }
}

/// What happened to one step.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The step begins (the number is the next one).
    Open(Step),
    /// More of a text or thinking step.
    More(String),
    /// A thinking step ended after so many milliseconds.
    Thought(u64),
    /// A running tool's newest output, whole.
    Progress(String),
    /// A tool's result.
    Result {
        text: String,
        is_error: bool,
        ms: u64,
    },
    /// A note says something else now.
    Note(String),
    /// The newest step goes, and the next one gets its number (a failed request thinks again from
    /// the start).
    Drop,
    /// The subagent had ended and goes on in the background, since then (Unix milliseconds). The
    /// first change of its batch; its number names no step.
    Again(u64),
}

/// A batch of changes to one subagent's log.
#[derive(Clone, Debug, PartialEq)]
pub struct SubagentSteps {
    /// The parent's `delegate_task` call.
    pub call: String,
    /// Which of the call's tasks.
    pub index: usize,
    /// The subagent's id.
    pub id: String,
    /// The batch's number, from 1.
    pub seq: u64,
    /// Step number (counted from the child's start) and what happened to it.
    pub changes: Vec<(u64, Change)>,
}

/// What [`SubagentLog::apply`] did with a batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Yes,
    /// Known already, or the subagent has ended.
    Old,
    /// Batches before it are missing: the log has to be read again.
    Missed,
}

/// A subagent's timeline, bounded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubagentLog {
    pub call: String,
    pub index: usize,
    pub id: String,
    pub goal: String,
    /// What the call named it (CP12.1); empty when it gave no name, or in a log from before.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub model: String,
    /// The effort it was given, by the picker's name (`high`); none: the provider's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// It goes on after the call and the turn that started it (CP11.25).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    pub started_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    pub state: SubagentState,
    /// Its summary, or what went wrong.
    pub summary: String,
    /// How many tool calls it made.
    pub tools: u64,
    /// The last batch taken in.
    pub seq: u64,
    /// How many steps were dropped from the front (the first kept one's number).
    pub first: u64,
    pub steps: VecDeque<Step>,
    /// How often it went on after it had ended. [`Self::started_ms`], [`Self::ended_ms`], the state
    /// and the summary are its newest run's.
    #[serde(skip_serializing_if = "is_zero")]
    pub again: u64,
    /// Its conversation is kept too, so it can go on (not in a log from before CP12.3).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl SubagentSteps {
    /// Whether the batch opens a log that had ended.
    fn goes_on(&self) -> bool {
        matches!(self.changes.first(), Some((_, Change::Again(_))))
    }
}

impl SubagentLog {
    /// Which run its state is of, from 1.
    pub fn run(&self) -> u64 {
        self.again + 1
    }

    pub fn is_running(&self) -> bool {
        self.state == SubagentState::Running
    }

    /// The number the next step gets.
    pub fn next(&self) -> u64 {
        self.first + self.steps.len() as u64
    }

    /// Step `number`, unless it was dropped or never was.
    pub fn step(&self, number: u64) -> Option<&Step> {
        self.steps.get(number.checked_sub(self.first)? as usize)
    }

    /// Takes a batch in.
    pub fn apply(&mut self, batch: &SubagentSteps) -> Applied {
        if batch.seq <= self.seq || !(self.is_running() || batch.goes_on()) {
            return Applied::Old;
        }
        if batch.seq != self.seq + 1 {
            return Applied::Missed;
        }
        self.seq = batch.seq;
        for (number, change) in &batch.changes {
            self.change(*number, change);
        }
        self.trim();
        Applied::Yes
    }

    /// The subagent ended; nothing changes its log after this but [`Change::Again`]. A second end
    /// is ignored, so a child whose own end arrived is not "stopped" by its parent's.
    pub fn finish(&mut self, state: SubagentState, summary: String, now_ms: u64) -> bool {
        if !self.is_running() || state == SubagentState::Running {
            return false;
        }
        self.state = state;
        self.summary = summary;
        self.ended_ms = Some(now_ms.max(self.started_ms));
        true
    }

    fn change(&mut self, number: u64, change: &Change) {
        if let Change::Open(step) = change {
            if number == self.next() {
                self.tools += u64::from(matches!(step, Step::Tool(_)));
                self.steps.push_back(step.clone());
            }
            return;
        }
        if let Change::Again(started_ms) = change {
            self.state = SubagentState::Running;
            self.started_ms = *started_ms;
            self.ended_ms = None;
            self.summary.clear();
            // Whatever it was before, nothing waits for it now.
            self.background = true;
            self.again += 1;
            return;
        }
        if *change == Change::Drop {
            if number + 1 == self.next() {
                self.steps.pop_back();
            }
            return;
        }
        let Some(ix) = number.checked_sub(self.first) else {
            return;
        };
        let Some(step) = self.steps.get_mut(ix as usize) else {
            return;
        };
        match (step, change) {
            (Step::Text { text } | Step::Thinking { text, .. }, Change::More(more)) => {
                text.push_str(more)
            }
            (Step::Thinking { ms, .. }, Change::Thought(took)) => *ms = Some(*took),
            (Step::Tool(tool), Change::Progress(tail)) if tool.result.is_none() => {
                tool.tail.clone_from(tail)
            }
            (Step::Tool(tool), Change::Result { text, is_error, ms }) => {
                tool.result = Some(text.clone());
                tool.is_error = *is_error;
                tool.ms = Some(*ms);
                tool.tail.clear();
            }
            (Step::Note { text }, Change::Note(now)) => text.clone_from(now),
            _ => {}
        }
    }

    /// Drops the oldest steps over the bounds.
    fn trim(&mut self) {
        let mut bytes: usize = self.steps.iter().map(Step::bytes).sum();
        while self.steps.len() > 1 && (self.steps.len() > MAX_STEPS || bytes > MAX_BYTES) {
            if let Some(step) = self.steps.pop_front() {
                bytes -= step.bytes();
                self.first += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn log() -> SubagentLog {
        SubagentLog {
            call: "c1".into(),
            id: "sa-0".into(),
            started_ms: 1_000,
            ..SubagentLog::default()
        }
    }

    fn batch(seq: u64, changes: Vec<(u64, Change)>) -> SubagentSteps {
        SubagentSteps {
            call: "c1".into(),
            index: 0,
            id: "sa-0".into(),
            seq,
            changes,
        }
    }

    fn text(text: &str) -> Step {
        Step::Text { text: text.into() }
    }

    fn tool(call: &str) -> Step {
        Step::Tool(ToolStep {
            call: call.into(),
            name: "terminal".into(),
            args: json!({"command": "ls"}),
            ..ToolStep::default()
        })
    }

    #[test]
    fn batches_build_the_timeline() {
        let mut log = log();
        let first = batch(
            1,
            vec![
                (
                    0,
                    Change::Open(Step::Thinking {
                        text: "Hm".into(),
                        ms: None,
                    }),
                ),
                (0, Change::More(", yes".into())),
                (0, Change::Thought(700)),
                (1, Change::Open(tool("t1"))),
                (1, Change::Progress("a".into())),
            ],
        );
        assert_eq!(log.apply(&first), Applied::Yes);
        assert_eq!(log.tools, 1);
        assert_eq!(
            log.step(0),
            Some(&Step::Thinking {
                text: "Hm, yes".into(),
                ms: Some(700)
            })
        );
        assert!(matches!(log.step(1), Some(Step::Tool(t)) if t.tail == "a" && t.result.is_none()));
        let second = batch(
            2,
            vec![
                (
                    1,
                    Change::Result {
                        text: "a\nb".into(),
                        is_error: false,
                        ms: 40,
                    },
                ),
                // Output that was on its way when the result came.
                (1, Change::Progress("late".into())),
                (2, Change::Open(text("Done"))),
                (2, Change::More(".".into())),
            ],
        );
        assert_eq!(log.apply(&second), Applied::Yes);
        assert!(matches!(
            log.step(1),
            Some(Step::Tool(t)) if t.tail.is_empty() && t.result.as_deref() == Some("a\nb") && t.ms == Some(40)
        ));
        assert_eq!(log.step(2), Some(&text("Done.")));
        assert_eq!(log.step(3), None);
    }

    /// Twice the same, out of order, after the end: nothing changes; a gap asks for a reading.
    #[test]
    fn a_batch_counts_once_and_only_in_its_turn() {
        let mut log = log();
        let one = batch(1, vec![(0, Change::Open(text("a")))]);
        let two = batch(2, vec![(0, Change::More("b".into()))]);
        let three = batch(3, vec![(0, Change::More("c".into()))]);
        assert_eq!(log.apply(&two), Applied::Missed);
        assert!(log.steps.is_empty());
        assert_eq!(log.apply(&one), Applied::Yes);
        assert_eq!(log.apply(&three), Applied::Missed);
        assert_eq!(log.apply(&two), Applied::Yes);
        assert_eq!(log.apply(&two), Applied::Old);
        assert_eq!(log.apply(&one), Applied::Old);
        assert_eq!(log.step(0), Some(&text("ab")));

        assert!(log.finish(SubagentState::Completed, "ab".into(), 2_000));
        assert_eq!(log.apply(&three), Applied::Old);
        assert!(!log.finish(SubagentState::Interrupted, "stopped".into(), 3_000));
        assert_eq!((log.state, log.ended_ms), (SubagentState::Completed, Some(2_000)));
        assert_eq!(log.step(0), Some(&text("ab")));
    }

    /// CP12.3: its next run opens the log again, under what is there.
    #[test]
    fn a_log_goes_on_when_its_subagent_does_and_counts_the_run() {
        let mut log = log();
        let said = Step::Said { text: "and b?".into(), starts: true };
        log.apply(&batch(1, vec![(0, Change::Open(tool("t1"))), (1, Change::Open(text("a")))]));
        let next = batch(2, vec![(0, Change::Again(5_000)), (2, Change::Open(said.clone()))]);
        assert!(log.finish(SubagentState::Failed, "no".into(), 2_000));
        assert_eq!(log.run(), 1);
        assert_eq!(log.apply(&next), Applied::Yes);
        assert_eq!((log.run(), log.is_running(), log.background), (2, true, true));
        assert_eq!((log.started_ms, log.ended_ms, log.summary.as_str()), (5_000, None, ""));
        assert_eq!((log.tools, log.step(1), log.step(2)), (1, Some(&text("a")), Some(&said)));
        // Counted once, and what is left of the first run is old.
        assert_eq!(log.apply(&next), Applied::Old);
        assert_eq!(log.apply(&batch(1, vec![(1, Change::More("x".into()))])), Applied::Old);
        assert!(log.finish(SubagentState::Completed, "b too".into(), 6_000));
        // The start of a third run was missed: a reader asks for the whole log.
        assert_eq!(log.apply(&batch(4, vec![(0, Change::Again(9_000))])), Applied::Missed);
        assert_eq!((log.run(), log.is_running()), (2, false));
    }

    /// Changes to a step that is not of their kind, was dropped or never was, are let go.
    #[test]
    fn a_change_that_fits_no_step_is_let_go() {
        let mut log = log();
        log.apply(&batch(
            1,
            vec![
                (0, Change::Open(text("a"))),
                (0, Change::Progress("x".into())),
                (0, Change::Thought(1)),
                (7, Change::More("x".into())),
                (7, Change::Open(text("ahead"))),
                (0, Change::Open(text("again"))),
            ],
        ));
        assert_eq!(log.steps, [text("a")]);
        // Only the newest step can go; the next one has its number then.
        log.apply(&batch(
            2,
            vec![
                (1, Change::Open(text("b"))),
                (0, Change::Drop),
                (1, Change::Drop),
                (1, Change::Open(text("c"))),
            ],
        ));
        assert_eq!(log.steps, [text("a"), text("c")]);
    }

    #[test]
    fn the_oldest_steps_go_first_and_the_newest_stays() {
        let mut log = log();
        let many = (0..MAX_STEPS as u64 + 5)
            .map(|n| (n, Change::Open(tool(&format!("t{n}")))))
            .collect();
        log.apply(&batch(1, many));
        assert_eq!((log.first, log.steps.len()), (5, MAX_STEPS));
        assert_eq!(log.tools, MAX_STEPS as u64 + 5, "the count is of all of them");
        let next = log.next();
        // A change to a dropped step, then more text than the log may hold.
        log.apply(&batch(
            2,
            vec![
                (0, Change::Progress("x".into())),
                (next, Change::Open(text(&"é".repeat(MAX_BYTES)))),
            ],
        ));
        assert_eq!((log.first, log.steps.len()), (next, 1));
        assert!(matches!(log.step(next), Some(Step::Text { .. })));
        assert_eq!(log.next(), next + 1);
    }

    #[test]
    fn a_log_reads_back_as_it_was_and_an_older_one_reads_too() {
        let mut log = log();
        log.apply(&batch(
            1,
            vec![
                (0, Change::Open(tool("t1"))),
                (
                    1,
                    Change::Open(Step::Said {
                        text: "look in docs".into(),
                        starts: false,
                    }),
                ),
                (
                    2,
                    Change::Open(Step::Note {
                        text: "compacting".into(),
                    }),
                ),
                (2, Change::Note("compacted".into())),
            ],
        ));
        log.finish(SubagentState::Failed, "no".into(), 5);
        assert_eq!(log.ended_ms, Some(1_000), "never before its start");
        let back: SubagentLog =
            serde_json::from_str(&serde_json::to_string(&log).unwrap()).unwrap();
        assert_eq!(back, log);
        let old: SubagentLog = serde_json::from_str(r#"{"call": "c1", "new_field": 1}"#).unwrap();
        assert_eq!((old.call.as_str(), old.is_running()), ("c1", true));
        assert_eq!((old.run(), old.kept), (1, false), "it cannot go on");
    }
}
