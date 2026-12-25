//! What is known of one subagent (CP11.21): the log of what it did ([`SubagentLog`], the same the
//! core keeps), whether that log is known, and, while its timeline is on screen, the rows that is
//! drawn from. The thread's model has one for each (`delegations.rs`, since CP12.1) and feeds it
//! (`model/subagents.rs`); `subagent_view.rs` draws it in the right panel. What its line says
//! (title, model, state, counts) is its `tools::Subtask`.
//!
//! - **One log, two ways in.** A subagent whose start was seen is followed from nothing; for any
//!   other (the thread was opened meanwhile, or long after) the log is read, and what arrives
//!   during the reading waits and is applied to it. A batch is taken once and in its turn
//!   (`SubagentLog::apply`); a gap means reading again. After the end nothing changes, until the
//!   subagent goes on (CP12.3: `Change::Again`), and then its log and its rows do too.
//! - **One that is not on screen costs its log.** Rows (parsed markdown, tool cards) are made when
//!   its timeline opens and go when it closes. While it is open a batch touches the rows of the
//!   steps it names: text is appended to the row's own markdown, a tool's output to its card.
//! - **Bounded.** The newest [`SHOWN`] steps are rows; the rest of the log is one click away.
//!   While the reader has scrolled up, no row above them is taken away.
//!
//! t3code: `apps/web/src/components/chat/BackgroundWorkDetails.tsx` (a task: its title, its state
//! on the right, its live output under it).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use athena_core::delegation::{
    Applied, Change, Step, SubagentLog, SubagentState, SubagentSteps, ToolStep,
};
use gpui_kit::{
    AppContext as _, Context, Entity, ScrollHandle, SharedString, base::text::TextViewState,
};

use super::model::ThreadModel;
use super::tools::{self, Status, Subtask, ToolCard};
use super::work::ToolEntry;

/// How many of the newest steps are drawn until the user asks for the earlier ones.
pub const SHOWN: u64 = 30;

/// Whether the log here is the subagent's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Known {
    /// Not read yet (one nobody opened).
    #[default]
    No,
    Reading,
    Whole,
    /// None was kept (a thread from before the logs).
    Nothing,
}

/// What the model does after something was taken in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    Draw,
    /// Read the log (`Backend::subagent_log`), then [`ChildRun::arrived`].
    Read,
}

/// One row of a subagent's timeline.
pub struct ChildRow {
    /// The step's number in the log.
    pub number: u64,
    /// Stable for the row's life, and no other row's of the thread (element ids).
    pub key: u64,
    pub kind: ChildKind,
}

pub enum ChildKind {
    /// `len`: how much of the step's text the view has.
    Text {
        state: Entity<TextViewState>,
        len: usize,
    },
    /// Its text is parsed when it is opened.
    Thinking {
        state: Option<Entity<TextViewState>>,
        len: usize,
        ms: Option<u64>,
        open: bool,
    },
    Tool(Box<ToolEntry>),
    /// `starts`: it was written after the subagent had ended, and made it go on.
    Said { text: SharedString, starts: bool },
    Note(SharedString),
}

fn markdown(text: &str, cx: &mut Context<ThreadModel>) -> Entity<TextViewState> {
    cx.new(|cx| TextViewState::markdown(text, cx).selectable(true))
}

/// The card of a subagent's tool call.
fn card_of(tool: &ToolStep) -> ToolCard {
    let mut card = ToolCard::started(&tool.name, &tool.args);
    match &tool.result {
        Some(result) => card.finish(result, tool.is_error),
        None => {
            card.progress(&tool.tail);
        }
    }
    card
}

impl ChildRow {
    fn new(number: u64, key: u64, step: &Step, cx: &mut Context<ThreadModel>) -> Self {
        let kind = match step {
            Step::Text { text } => ChildKind::Text {
                state: markdown(text, cx),
                len: text.len(),
            },
            Step::Thinking { text, ms } => ChildKind::Thinking {
                state: None,
                len: text.len(),
                ms: *ms,
                open: false,
            },
            Step::Tool(tool) => {
                ChildKind::Tool(Box::new(ToolEntry::new(key, &tool.call, card_of(tool))))
            }
            Step::Said { text, starts } => ChildKind::Said {
                text: text.clone().into(),
                starts: *starts,
            },
            Step::Note { text } => ChildKind::Note(text.clone().into()),
        };
        Self { number, key, kind }
    }

    /// Takes in what the step has now; `false` when it is another step than the row's.
    fn follow(&mut self, step: &Step, cx: &mut Context<ThreadModel>) -> bool {
        match (&mut self.kind, step) {
            (ChildKind::Text { state, len }, Step::Text { text }) => {
                let Some(more) = text.get(*len..) else {
                    return false;
                };
                state.update(cx, |state, cx| state.push_str(more, cx));
                *len = text.len();
            }
            (
                ChildKind::Thinking { state, len, ms, .. },
                Step::Thinking { text, ms: took },
            ) => {
                let Some(more) = text.get(*len..) else {
                    return false;
                };
                if let Some(state) = state {
                    state.update(cx, |state, cx| state.push_str(more, cx));
                }
                *len = text.len();
                *ms = *took;
            }
            (ChildKind::Tool(entry), Step::Tool(tool)) if entry.call_id == tool.call => {
                if entry.card.status == Status::Running {
                    match &tool.result {
                        Some(result) => {
                            entry.card.finish(result, tool.is_error);
                            if entry.open {
                                entry.card.prepare_open();
                            }
                        }
                        None => {
                            entry.card.progress(&tool.tail);
                        }
                    }
                }
            }
            (ChildKind::Said { text: said, starts }, Step::Said { text, starts: started }) => {
                *said = text.clone().into();
                *starts = *started;
            }
            (ChildKind::Note(note), Step::Note { text }) => *note = text.clone().into(),
            _ => return false,
        }
        true
    }
}

/// A message on its way to a subagent.
pub struct Sent {
    pub text: SharedString,
    /// The subagent has ended: it goes on with it, and does not read it at a step.
    pub starts: bool,
    /// The core has it. One it has not answered for outlasts the subagent's end, as it may be what
    /// makes the subagent go on.
    taken: bool,
}

/// What is known of a subagent.
#[derive(Default)]
pub struct ChildRun {
    pub log: SubagentLog,
    known: Known,
    /// What came while the log is being read.
    waiting: Vec<Arc<SubagentSteps>>,
    /// The end that came while the log was not known.
    ended: Option<(SubagentState, String, i64)>,
    pub rows: Vec<ChildRow>,
    /// What it answered, parsed: the last row, when [`Self::last_word`] has one. An error is not
    /// markdown and is drawn as it is.
    answer: Option<(String, Entity<TextViewState>)>,
    /// The user unfolded its task.
    pub task_open: bool,
    /// The user asked for the steps before the newest [`SHOWN`].
    pub all: bool,
    /// The reader is not at the end: the timeline does not follow it. Shared with the area's
    /// wheel listener.
    pub away: Arc<AtomicBool>,
    pub scroll: ScrollHandle,
    /// Messages on their way to it: it reads them after its next tool results, or goes on with one.
    pub sent: Vec<Sent>,
    /// Stop was asked for.
    pub stopping: bool,
}

/// How its line says it ended.
pub fn state_of(task: &Subtask) -> SubagentState {
    match task.status {
        Status::Running => SubagentState::Running,
        Status::Done => SubagentState::Completed,
        Status::Failed if task.stopped => SubagentState::Interrupted,
        Status::Failed => SubagentState::Failed,
    }
}

fn status_word(state: SubagentState) -> &'static str {
    match state {
        SubagentState::Running => "running",
        SubagentState::Completed => "completed",
        SubagentState::Failed => "failed",
        SubagentState::Interrupted => "interrupted",
    }
}

impl ChildRun {
    pub fn known(&self) -> Known {
        self.known
    }

    /// The subagent starts, and everything it does will be told.
    pub fn begin(&mut self, call: &str, index: usize, task: &Subtask, now_ms: i64) {
        self.waiting.clear();
        self.known = Known::Whole;
        self.log = SubagentLog {
            call: call.to_string(),
            index,
            id: task.id.clone().unwrap_or_default(),
            goal: task.goal.clone(),
            title: task.title.clone(),
            model: task.model.clone(),
            effort: Some(task.effort.clone()).filter(|e| !e.is_empty()),
            background: task.background,
            started_ms: now_ms.max(0) as u64,
            // Every subagent of this version's is.
            kept: true,
            ..SubagentLog::default()
        };
    }

    /// The subagent goes on after its end, which is not its last any more. Its log says so itself.
    pub fn goes_on(&mut self) {
        self.ended = None;
        self.stopping = false;
    }

    /// Whether a message makes it go on after its end; `None` while that is not known.
    pub fn can_go_on(&self) -> Option<bool> {
        match self.known {
            Known::Whole => Some(self.log.kept),
            Known::Nothing => Some(false),
            Known::No | Known::Reading => None,
        }
    }

    /// The log is wanted: whether it has to be read.
    pub fn want(&mut self) -> bool {
        let unread = self.known == Known::No;
        if unread {
            self.known = Known::Reading;
        }
        unread
    }

    /// Its end was missed: what is known of it may not be all there is.
    pub fn read_again(&mut self) {
        if self.known == Known::Whole {
            self.known = Known::No;
        }
    }

    /// A batch of what the subagent did.
    pub fn take(&mut self, steps: &Arc<SubagentSteps>) -> Next {
        match self.known {
            Known::Whole => match self.log.apply(steps) {
                Applied::Yes => {
                    for (_, change) in &steps.changes {
                        if let Change::Open(Step::Said { text, .. }) = change {
                            self.sent.retain(|sent| !text.contains(sent.text.as_ref()));
                        }
                    }
                    Next::Draw
                }
                Applied::Old => Next::Nothing,
                Applied::Missed => {
                    self.known = Known::Reading;
                    self.waiting.push(steps.clone());
                    Next::Read
                }
            },
            Known::Reading => {
                self.waiting.push(steps.clone());
                Next::Nothing
            }
            Known::No => {
                self.known = Known::Reading;
                self.waiting.push(steps.clone());
                Next::Read
            }
            Known::Nothing => Next::Nothing,
        }
    }

    /// The log that was read. A subagent whose start was seen meanwhile is followed already.
    pub fn arrived(&mut self, log: Option<SubagentLog>) -> Next {
        if self.known != Known::Reading {
            return Next::Nothing;
        }
        let waiting = std::mem::take(&mut self.waiting);
        let Some(log) = log else {
            self.known = Known::Nothing;
            return Next::Draw;
        };
        self.log = log;
        self.known = Known::Whole;
        // It may have read a message since the last batch that came.
        for step in &self.log.steps {
            if let Step::Said { text, .. } = step {
                self.sent.retain(|sent| !sent.taken || !text.contains(sent.text.as_ref()));
            }
        }
        // What was drawn was another reading's.
        self.rows.clear();
        for (at, steps) in waiting.iter().enumerate() {
            if self.take(steps) == Next::Read {
                self.waiting = waiting[at..].to_vec();
                return Next::Read;
            }
        }
        if let Some((state, summary, at)) = self.ended.take() {
            self.finish(state, summary, at);
        }
        Next::Draw
    }

    fn finish(&mut self, state: SubagentState, summary: String, now_ms: i64) {
        self.log.finish(state, summary, now_ms.max(0) as u64);
    }

    /// The subagent ended, as its line says it did. Returns whether that is news.
    pub fn end(&mut self, task: &Subtask, now_ms: i64) -> bool {
        let state = state_of(task);
        let known = self.known == Known::Whole;
        if state == SubagentState::Running || (known && !self.log.is_running()) {
            return false;
        }
        if known {
            self.finish(state, task.summary.clone(), now_ms);
        } else {
            self.ended = Some((state, task.summary.clone(), now_ms));
        }
        self.stopping = false;
        self.sent.retain(|sent| !sent.taken);
        self.sent.iter_mut().for_each(|sent| sent.starts = true);
        true
    }

    /// A message is on its way to it, which `starts` it when it has ended.
    pub fn send(&mut self, text: &str, starts: bool) {
        let text = text.to_string().into();
        self.sent.push(Sent { text, starts, taken: false });
    }

    /// The core's word on the message `text`: whether it `stays`, until the subagent has read it.
    pub fn answered(&mut self, text: &str, stays: bool) {
        let its = |sent: &Sent| !sent.taken && sent.text.as_ref() == text;
        let Some(at) = self.sent.iter().position(its) else {
            return;
        };
        match stays {
            true => self.sent[at].taken = true,
            false => {
                self.sent.remove(at);
            }
        }
    }

    /// Whether the core's news of the subagent still changes anything: it runs, or is one of the
    /// background whose log, which says whether it does, is not read yet.
    pub fn listens(&self, task: &Subtask) -> bool {
        task.status == Status::Running || (task.background && self.known != Known::Whole)
    }

    /// Gives the line what only the log knows: a thread opened in the middle of the subagent's
    /// run, or whose turn was stopped before the call had a result (`resultless`), and whether a
    /// background one, or one of the turn that runs now (`live`), still runs.
    pub fn tell(&self, task: &mut Subtask, resultless: bool, live: bool) {
        if self.known != Known::Whole {
            return;
        }
        let log = &self.log;
        if task.goal.is_empty() {
            task.goal.clone_from(&log.goal);
        }
        if task.title.is_empty() {
            task.title.clone_from(&log.title);
        }
        if task.model.is_empty() {
            task.model.clone_from(&log.model);
        }
        if task.effort.is_empty() {
            task.effort = log.effort.clone().unwrap_or_default();
        }
        task.count = task.count.max(log.tools as usize);
        task.run = log.run();
        task.background |= log.background;
        if (task.background || (resultless && live)) && log.is_running() {
            task.status = Status::Running;
            task.stopped = false;
        }
        if task.status == Status::Running {
            task.id = Some(log.id.clone());
            task.started_ms = Some(log.started_ms as i64);
        }
        let open = task.status == Status::Running || task.background || resultless;
        if open && !log.is_running() {
            task.end(status_word(log.state));
            task.summary.clone_from(&log.summary);
            task.duration_s = log
                .ended_ms
                .map(|ended| ended.saturating_sub(log.started_ms) as f64 / 1000.);
        }
    }

    // --- rows ---------------------------------------------------------------------------------

    fn first_shown(&self) -> u64 {
        match self.all {
            true => self.log.first,
            false => self
                .log
                .first
                .max(self.log.next().saturating_sub(SHOWN)),
        }
    }

    /// Its timeline left the screen: its rows go, and it is at its end when it comes back.
    pub fn release(&mut self) {
        self.rows.clear();
        self.answer = None;
        self.all = false;
        self.away.store(false, Ordering::Relaxed);
    }

    /// Makes the rows of the subagent whose timeline is on screen. `key` hands out row keys.
    pub fn fit(&mut self, task: &Subtask, key: &mut u64, cx: &mut Context<ThreadModel>) {
        let from = self.first_shown();
        let have = self.rows.first().map_or(self.log.next(), |row| row.number);
        let earlier: Vec<ChildRow> = (from..have)
            .filter_map(|number| self.row(number, key, cx))
            .collect();
        self.rows.splice(0..0, earlier);
        let numbers: Vec<u64> = self.rows.iter().map(|row| row.number).collect();
        for number in numbers {
            self.sync(number, key, cx);
        }
        self.settle();
        let word = self
            .last_word(task)
            .filter(|_| state_of(task) != SubagentState::Failed);
        self.answer = match (word, self.answer.take()) {
            (Some(word), Some(answer)) if answer.0 == word => Some(answer),
            (Some(word), _) => Some((word.to_string(), markdown(word, cx))),
            (None, _) => None,
        };
    }

    /// The parsed answer (see the field).
    pub fn answer(&self) -> Option<&Entity<TextViewState>> {
        self.answer.as_ref().map(|(_, state)| state)
    }

    fn row(
        &self,
        number: u64,
        key: &mut u64,
        cx: &mut Context<ThreadModel>,
    ) -> Option<ChildRow> {
        let step = self.log.step(number)?;
        *key += 1;
        Some(ChildRow::new(number, *key, step, cx))
    }

    /// Brings the rows an applied batch names up to the log.
    pub fn follow(
        &mut self,
        steps: &SubagentSteps,
        key: &mut u64,
        cx: &mut Context<ThreadModel>,
    ) {
        let mut touched: Vec<u64> = Vec::new();
        for (number, change) in &steps.changes {
            // Of the whole log, and no step's.
            if matches!(change, Change::Again(_)) {
                continue;
            }
            if *change == Change::Drop {
                // Its number goes to the next step.
                self.rows.retain(|row| row.number != *number);
            }
            if touched.last() != Some(number) {
                touched.push(*number);
            }
        }
        for number in touched {
            self.sync(number, key, cx);
        }
        // Rows of steps the log let go of, and those over the bound unless they are being read.
        let from = match self.away.load(Ordering::Relaxed) {
            true => self.log.first,
            false => self.first_shown(),
        };
        self.rows.retain(|row| row.number >= from);
        self.settle();
    }

    fn sync(&mut self, number: u64, key: &mut u64, cx: &mut Context<ThreadModel>) {
        let at = self.rows.iter().rposition(|row| row.number == number);
        let Some(step) = self.log.step(number) else {
            if let Some(at) = at {
                self.rows.remove(at);
            }
            return;
        };
        match at {
            Some(at) if self.rows[at].follow(step, cx) => {}
            Some(at) => {
                if let Some(row) = self.row(number, key, cx) {
                    self.rows[at] = row;
                }
            }
            // A step before the first row is one that is not shown.
            None if self.rows.last().is_none_or(|row| row.number < number) => {
                let row = self.row(number, key, cx);
                self.rows.extend(row);
            }
            None => {}
        }
    }

    /// The tool calls an ended subagent never finished stop spinning with it, and stay so when it
    /// goes on: nothing answers those of its earlier runs.
    fn settle(&mut self) {
        let over = match self.log.is_running() {
            true => self.run_from(),
            false => self.log.next(),
        };
        for row in self.rows.iter_mut().take_while(|row| row.number < over) {
            if let ChildKind::Tool(entry) = &mut row.kind {
                entry.card.interrupt();
            }
        }
    }

    /// The first step of its newest run, as far as the log still has it: the message that run
    /// started with.
    fn run_from(&self) -> u64 {
        let starts = |step: &Step| matches!(step, Step::Said { starts: true, .. });
        let at = self.log.steps.iter().rposition(starts).unwrap_or(0);
        self.log.first + at as u64
    }

    /// Opens or closes the thinking row `key`; whether there is one.
    pub fn toggle_thought(&mut self, key: u64, cx: &mut Context<ThreadModel>) -> bool {
        let Some(row) = self.rows.iter_mut().find(|row| row.key == key) else {
            return false;
        };
        let ChildKind::Thinking { state, open, .. } = &mut row.kind else {
            return false;
        };
        *open = !*open;
        if state.is_none()
            && let Some(Step::Thinking { text, .. }) = self.log.step(row.number)
        {
            *state = Some(markdown(text, cx));
        }
        self.away.store(true, Ordering::Relaxed);
        true
    }

    /// Whether the thinking step `number` is still being thought.
    pub fn thinking(&self, number: u64) -> bool {
        self.log.is_running()
            && number + 1 == self.log.next()
            && matches!(self.log.step(number), Some(Step::Thinking { ms: None, .. }))
    }

    /// The text of the thinking step `number`.
    pub fn thought(&self, number: u64) -> Option<String> {
        match self.log.step(number)? {
            Step::Thinking { text, .. } => Some(text.clone()),
            _ => None,
        }
    }

    /// How many steps before the first row can still be shown, and how many were not kept.
    pub fn earlier(&self) -> (u64, u64) {
        let first = self.rows.first().map_or(self.log.next(), |row| row.number);
        (first.saturating_sub(self.log.first), self.log.first)
    }

    /// The last row: what the subagent answered, unless its last words are just that.
    pub fn last_word<'a>(&self, task: &'a Subtask) -> Option<&'a str> {
        if let Some(why) = task.why() {
            return Some(why);
        }
        let summary = task.summary.trim();
        if summary.is_empty() || task.status == Status::Running {
            return None;
        }
        // A very long one is shortened in its middle for the model that asked.
        let head: String = summary.chars().take(1_000).collect();
        // The last thing it wrote: one that was stopped may have run something after it.
        let said = self.log.steps.iter().rev().find_map(|step| match step {
            Step::Text { text } => Some(text.trim().starts_with(&head)),
            _ => None,
        });
        (said != Some(true)).then_some(summary)
    }

    /// Its first words, for the line of one that runs or has ended: what it answered, else the last
    /// thing it wrote.
    pub fn preview(&self, task: &Subtask) -> Option<String> {
        let said = || {
            self.log.steps.iter().rev().find_map(|step| match step {
                Step::Text { text } if !text.trim().is_empty() => Some(text.as_str()),
                _ => None,
            })
        };
        let text = match task.summary.trim() {
            "" => said()?,
            summary => summary,
        };
        text.lines().map(tools::unmarked).find(|line| !line.is_empty())
    }

    /// The whole of it as plain text ("Copy all"): its task, what the subagent wrote, was told and
    /// ran, and its answer. Not its thinking, which is folded and has a Copy of its own.
    pub fn plain_text(&self, task: &Subtask) -> String {
        let mut parts = vec![task.goal.trim().to_string(), task.context.clone()];
        if self.log.steps.is_empty() {
            let tools = task.tools.iter();
            parts.extend(tools.map(|t| format!("{}  {}", t.name, t.preview).trim().to_string()));
        }
        for step in &self.log.steps {
            parts.push(match step {
                Step::Text { text } | Step::Note { text } => text.trim().to_string(),
                Step::Said { text, .. } => format!("You: {}", text.trim()),
                Step::Tool(tool) => {
                    let card = card_of(tool);
                    let body = card.plain_text();
                    match body.is_empty() {
                        true => card.title,
                        false => body,
                    }
                }
                Step::Thinking { .. } => String::new(),
            });
        }
        parts.extend(self.last_word(task).map(str::to_string));
        parts.retain(|part| !part.trim().is_empty());
        parts.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use serde_json::json;

    use super::*;

    fn steps(seq: u64, changes: Vec<(u64, Change)>) -> Arc<SubagentSteps> {
        Arc::new(SubagentSteps {
            call: "c".into(),
            index: 0,
            id: "sa-0".into(),
            seq,
            changes,
        })
    }

    fn text(text: &str) -> Change {
        Change::Open(Step::Text { text: text.into() })
    }

    fn log(seq: u64, words: &str) -> SubagentLog {
        SubagentLog {
            call: "c".into(),
            id: "sa-0".into(),
            model: "m".into(),
            started_ms: 1_000,
            seq,
            steps: [Step::Text { text: words.into() }].into(),
            ..SubagentLog::default()
        }
    }

    fn words(run: &ChildRun) -> String {
        run.log
            .steps
            .iter()
            .map(|step| match step {
                Step::Text { text } => text.clone(),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    /// Opened in the middle: what comes while the log is read waits for it, what the log has
    /// already counts once.
    #[test]
    fn what_comes_during_the_reading_is_added_to_the_log_once() {
        let mut run = ChildRun::default();
        assert!(run.want());
        assert!(!run.want(), "one reading at a time");
        assert_eq!(run.take(&steps(2, vec![(0, Change::More("b".into()))])), Next::Nothing);
        assert_eq!(run.take(&steps(3, vec![(0, Change::More("c".into()))])), Next::Nothing);
        assert!(run.log.steps.is_empty());
        assert_eq!(run.arrived(Some(log(2, "ab"))), Next::Draw);
        assert_eq!((words(&run).as_str(), run.log.seq), ("abc", 3));
        // A second reading's answer is nobody's.
        assert_eq!(run.arrived(None), Next::Nothing);
        assert_eq!(run.known(), Known::Whole);
    }

    /// A batch that is missing, or the first sign of a subagent whose start was not seen.
    #[test]
    fn a_gap_reads_the_log_again() {
        let mut run = ChildRun::default();
        run.begin("c", 0, &Subtask::new("go"), 5);
        assert_eq!(run.take(&steps(1, vec![(0, text("a"))])), Next::Draw);
        assert_eq!(run.take(&steps(3, vec![(0, Change::More("c".into()))])), Next::Read);
        assert_eq!(run.take(&steps(5, vec![(0, Change::More("e".into()))])), Next::Nothing);
        // The reading has 3 and not 4: read again.
        assert_eq!(run.arrived(Some(log(3, "abc"))), Next::Read);
        assert_eq!(run.arrived(Some(log(4, "abcd"))), Next::Draw);
        assert_eq!(words(&run), "abcde");

        let mut late = ChildRun::default();
        assert_eq!(late.take(&steps(7, vec![(0, Change::More("x".into()))])), Next::Read);
        assert_eq!(late.arrived(None), Next::Draw);
        assert_eq!(late.known(), Known::Nothing);
        assert_eq!(late.take(&steps(8, Vec::new())), Next::Nothing, "it is not asked for again");
    }

    /// Its start arrives while the log is being read: it is followed from there.
    #[test]
    fn a_start_seen_during_the_reading_wins() {
        let mut run = ChildRun::default();
        assert!(run.want());
        run.begin("c", 0, &Subtask::new("go"), 5);
        assert_eq!(run.arrived(None), Next::Nothing);
        assert_eq!(run.take(&steps(1, vec![(0, text("a"))])), Next::Draw);
        assert_eq!(words(&run), "a");
    }

    #[test]
    fn the_log_tells_the_head_what_only_it_knows() {
        let mut run = ChildRun::default();
        run.want();
        let mut ended = log(4, "It is in parse.rs");
        ended.tools = 3;
        ended.finish(SubagentState::Completed, "It is in parse.rs".into(), 4_500);
        run.arrived(Some(ended));
        let mut task = Subtask::new("Find it");
        run.tell(&mut task, false, false);
        assert_eq!(
            (task.status, task.model.as_str(), task.count, task.duration_s),
            (Status::Done, "m", 3, Some(3.5))
        );
        assert_eq!(run.last_word(&task), None, "its last words are its answer");
        // The turn was stopped after this one had ended: its card said "stopped" till now.
        let mut stopped = Subtask::new("Find it");
        stopped.stop();
        run.tell(&mut stopped, true, false);
        assert_eq!((stopped.status, stopped.stopped), (Status::Done, false));
        // A result's own word stands.
        let mut failed = Subtask::new("Find it");
        failed.end("failed");
        run.tell(&mut failed, false, false);
        assert_eq!(failed.status, Status::Failed);
        // Stored without a result while its turn runs: its log says that it runs too.
        let mut run = ChildRun::default();
        run.want();
        run.arrived(Some(log(4, "Looking")));
        let mut unfinished = Subtask::new("Find it");
        unfinished.stop();
        run.tell(&mut unfinished, true, true);
        assert_eq!((unfinished.status, unfinished.stopped), (Status::Running, false));
    }

    #[test]
    fn a_line_starts_with_the_answer_without_its_marks() {
        let mut run = ChildRun::default();
        run.begin("c", 0, &Subtask::new("go"), 0);
        let mut task = Subtask::new("go");
        assert_eq!(run.preview(&task), None);
        run.take(&steps(1, vec![(0, text("\n## Looking *around*\nmore"))]));
        assert_eq!(run.preview(&task).as_deref(), Some("Looking around"));
        task.end("completed");
        task.summary = "- **Found** it in `parse.rs`.\n- And more".into();
        assert_eq!(run.preview(&task).as_deref(), Some("Found it in parse.rs."));
    }

    #[test]
    fn the_answer_is_the_last_row_unless_it_was_just_said() {
        let mut run = ChildRun::default();
        run.begin("c", 0, &Subtask::new("go"), 0);
        run.take(&steps(1, vec![(0, text("Found it.\n"))]));
        let mut task = Subtask::new("go");
        task.summary = "Found it.".into();
        assert_eq!(run.last_word(&task), None, "it still runs");
        task.end("completed");
        assert_eq!(run.last_word(&task), None);
        task.end("failed");
        task.summary = "The provider failed".into();
        assert_eq!(run.last_word(&task), Some("The provider failed"));
        task.summary.clear();
        assert_eq!(run.last_word(&task), Some("It ended without an answer."));
        task.end("completed");
        let long = "word ".repeat(2_000);
        run.take(&steps(2, vec![(0, Change::More(long.clone()))]));
        task.summary = format!("Found it.\n{}[...] end", &long[..6_000]);
        assert_eq!(run.last_word(&task), None, "shortened, it is still the same answer");
        // Stopped while it ran something: its last words are above that.
        run.take(&steps(3, vec![(1, Change::Open(Step::Tool(ToolStep::default())))]));
        task.end("interrupted");
        assert_eq!(run.last_word(&task), None);
    }

    #[test]
    fn what_is_copied_is_what_it_shows() {
        let mut run = ChildRun::default();
        run.begin("c", 0, &Subtask::new("go"), 0);
        run.take(&steps(
            1,
            vec![
                (0, Change::Open(Step::Thinking { text: "hm".into(), ms: Some(4) })),
                (
                    1,
                    Change::Open(Step::Tool(ToolStep {
                        call: "t".into(),
                        name: "terminal".into(),
                        args: json!({"command": "ls"}),
                        result: Some(json!({"output": "a.rs", "exit_code": 0}).to_string()),
                        ..ToolStep::default()
                    })),
                ),
                (2, Change::Open(Step::Said { text: "in src too".into(), starts: false })),
                (3, text("Found it.")),
            ],
        ));
        let mut task = Subtask::new("Look around\n");
        task.summary = "Found it.".into();
        task.end("completed");
        assert_eq!(
            run.plain_text(&task),
            "Look around\n\n$ ls\na.rs\n\nYou: in src too\n\nFound it."
        );
        // Without a log: what the result names.
        task.tools = vec![super::super::tools::SubTool {
            name: "read_file".into(),
            preview: "a.rs".into(),
            failed: false,
        }];
        assert_eq!(
            ChildRun::default().plain_text(&task),
            "Look around\n\nread_file  a.rs\n\nFound it."
        );
    }

    #[test]
    fn a_message_waits_until_the_subagent_has_read_it() {
        let mut run = ChildRun::default();
        run.begin("c", 0, &Subtask::new("go"), 0);
        run.send("look in src", false);
        run.send("and be quick", false);
        run.take(&steps(1, vec![(0, text("ok"))]));
        assert_eq!(run.sent.len(), 2);
        // Two messages reach it as one.
        let said = Step::Said { text: "look in src\n\nand be quick".into(), starts: false };
        run.take(&steps(2, vec![(1, Change::Open(said))]));
        assert!(run.sent.is_empty());
    }
}
