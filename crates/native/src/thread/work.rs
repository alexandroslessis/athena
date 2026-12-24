//! The work log's data: consecutive tool calls fold into one [`WorkGroup`] row ("Worked for 1m 12s
//! 8 steps"), each call a [`ToolEntry`] holding its card and what is open; a turn ends in a
//! [`Footer`] (the files it changed, its usage, Retry and Branch). No drawing here: the cards are
//! `cards.rs`, the model puts them in rows.
//!
//! The rules, as t3code folds its work entries (`MessagesTimeline.logic.ts`: one `work-toggle` row
//! per run of tool entries, `work-live` while one runs, a lone tool call shown as itself):
//! - a run is the tool calls with nothing between them (a reply, a reasoning row or a notice ends
//!   it); one call is not folded, it is the card;
//! - while any call of a group runs, its label is "Working for 12s", counting from the first
//!   call's start; when all are done it is "Worked for 1m 12s", from the first start to the last
//!   end; a group read from the store has only the messages' times (second resolution): the span
//!   from its first call's message to its last, and the last command's own duration when it has
//!   one;
//! - the steps are the calls: "8 steps", "1 step". A `skill_view` that read a skill is not one of
//!   them: the group shows it as the "Skill loaded" line above its cards (CP11.12).
//!
//! t3code: `apps/web/src/components/chat/TimelineWorkGroupRows.tsx` (`WorkGroupToggleTimelineRow`,
//! `WorkingTimelineRow`), `MessagesTimeline.logic.ts` (`Worked for ${duration}`), `ChangedFilesTree.tsx`.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{ScrollHandle, UniformListScrollHandle};

use super::composer::data::format_tokens;
use super::data::duration_label;
use super::subagent::{ChildKind, ChildRun};
use super::tools::{ChangedFile, Detail, Node, Status, ToolCard, build_tree, dir_paths};

/// A tool call in a group.
pub struct ToolEntry {
    /// Stable for the entry's life (element ids).
    pub key: u64,
    pub call_id: String,
    pub card: ToolCard,
    /// The user opened the card (it stays open when the call ends).
    pub open: bool,
    /// The user closed a running command's card, which opens by itself on its live output
    /// (CP10.3): it stays closed while it runs. Read through [`Self::shown_open`].
    pub closed_live: bool,
    /// The live output follows its end. Cleared when the user wheels up inside it, set again
    /// when they come back to the bottom; shared with the list's wheel listener.
    pub pinned: Arc<AtomicBool>,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    /// The scroll position of the card's output list (it follows the tail while the call runs).
    pub scroll: UniformListScrollHandle,
    /// The scroll positions of the boxes that hold a call's text and its arguments when they are
    /// tall (each keeps the wheel while it has something to scroll, `design::scroll`).
    pub call_scroll: ScrollHandle,
    pub args_scroll: ScrollHandle,
    /// A `delegate_task` call: the card of each of its subagents (CP11.21), as many as its tasks.
    pub runs: Vec<ChildRun>,
}

impl ToolEntry {
    /// Whether the card is drawn open: the user opened it, or it is a running command showing its
    /// live output (until the user closes it). When the call ends the second reason goes.
    pub fn shown_open(&self) -> bool {
        self.open || (self.card.is_live() && !self.closed_live)
    }

    pub fn new(key: u64, call_id: &str, card: ToolCard) -> Self {
        let mut entry = Self {
            key,
            call_id: call_id.to_string(),
            card,
            open: false,
            closed_live: false,
            pinned: Arc::new(AtomicBool::new(true)),
            started_ms: None,
            ended_ms: None,
            scroll: UniformListScrollHandle::new(),
            call_scroll: ScrollHandle::new(),
            args_scroll: ScrollHandle::new(),
            runs: Vec::new(),
        };
        entry.fit_runs();
        entry
    }

    /// One [`ChildRun`] for each task of the card (its result can name more than its arguments).
    pub fn fit_runs(&mut self) {
        let tasks = match &self.card.detail {
            Detail::Delegate(tasks) => tasks.len(),
            _ => 0,
        };
        self.runs.resize_with(tasks, ChildRun::default);
    }

    /// The tool calls its subagents' open cards show.
    fn nested(&self) -> impl Iterator<Item = &ToolEntry> {
        let rows = self.runs.iter().flat_map(|run| &run.rows);
        rows.filter_map(|row| match &row.kind {
            ChildKind::Tool(entry) => Some(entry.as_ref()),
            _ => None,
        })
    }
}

/// A run of tool calls.
#[derive(Default)]
pub struct WorkGroup {
    pub entries: Vec<ToolEntry>,
    pub open: bool,
    /// The span of a group read from the store (see the module docs).
    pub stored_span_ms: Option<u64>,
    /// The scroll position of the opened group's list of calls.
    pub scroll: ScrollHandle,
    /// Time its running calls spent waiting for the user (an approval, a question): not counted.
    paused_ms: u64,
    /// The wait going on now, since when.
    paused_since: Option<i64>,
}

/// What a group's header says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// "Worked for 1m 12s", "Working for 12s", "Worked".
    pub label: String,
    /// "8 steps".
    pub steps: String,
    pub running: bool,
    /// The latest call failed (t3code marks a group by its latest tool call).
    pub failed: bool,
}

impl WorkGroup {
    pub fn is_single(&self) -> bool {
        self.entries.len() == 1
    }

    /// The call `key`, of the group itself or in the card of a subagent.
    pub fn entry(&self, key: u64) -> Option<&ToolEntry> {
        self.entries.iter().find_map(|entry| match entry.key == key {
            true => Some(entry),
            false => entry.nested().find(|nested| nested.key == key),
        })
    }

    /// [`Self::entry`], to change.
    pub fn entry_mut(&mut self, key: u64) -> Option<&mut ToolEntry> {
        self.entries.iter_mut().find_map(|entry| {
            if entry.key == key {
                return Some(entry);
            }
            let rows = entry.runs.iter_mut().flat_map(|run| &mut run.rows);
            rows.filter_map(|row| match &mut row.kind {
                ChildKind::Tool(nested) => Some(nested.as_mut()),
                _ => None,
            })
            .find(|nested| nested.key == key)
        })
    }

    /// The calls drawn as cards: not the `skill_view`s the "Skill loaded" line stands for.
    pub fn calls(&self) -> impl DoubleEndedIterator<Item = &ToolEntry> + Clone {
        self.entries
            .iter()
            .filter(|e| e.card.loaded_skill.is_none())
    }

    /// The skills the group's `skill_view`s read, each once, in the order read.
    pub fn loaded_skills(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for name in self
            .entries
            .iter()
            .filter_map(|e| e.card.loaded_skill.as_deref())
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    pub fn running(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.card.status == Status::Running)
    }

    /// Stops the group's clock while the agent waits for the user, and starts it again (finding
    /// 10). Only a running group stops.
    pub fn set_waiting(&mut self, waiting: bool, now_ms: i64) {
        match self.paused_since {
            None if waiting && self.running() => self.paused_since = Some(now_ms),
            Some(since) if !waiting => {
                self.paused_ms += now_ms.saturating_sub(since).max(0) as u64;
                self.paused_since = None;
            }
            _ => {}
        }
    }

    /// The header at time `now_ms`.
    pub fn summary(&self, now_ms: i64) -> Summary {
        let running = self.running();
        let started = self.entries.iter().filter_map(|e| e.started_ms).min();
        let ended = self.entries.iter().filter_map(|e| e.ended_ms).max();
        let counted = |from: i64, to: i64| {
            (to.saturating_sub(from).max(0) as u64).saturating_sub(self.paused_ms)
        };
        let span = match (running, started, ended) {
            (true, Some(start), _) => Some(counted(start, self.paused_since.unwrap_or(now_ms))),
            (false, Some(start), Some(end)) => Some(counted(start, end)),
            _ => self.stored_span_ms,
        };
        let label = match (running, span) {
            (true, Some(ms)) => format!("Working for {}", duration_label(ms)),
            (true, None) => "Working".to_string(),
            (false, Some(ms)) if ms > 0 => format!("Worked for {}", duration_label(ms)),
            (false, _) => "Worked".to_string(),
        };
        let n = self.calls().count();
        Summary {
            label,
            steps: format!("{n} {}", if n == 1 { "step" } else { "steps" }),
            running,
            failed: self
                .calls()
                .last()
                .is_some_and(|e| e.card.status == Status::Failed),
        }
    }

    /// The span of calls read from the store: the first call's message to the last one's, plus
    /// the last command's own duration.
    pub fn stored_span(first_ms: i64, last_ms: i64, last: &ToolCard) -> Option<u64> {
        let span = last_ms.saturating_sub(first_ms).max(0) as u64 + last.duration_ms.unwrap_or(0);
        (span > 0).then_some(span)
    }
}

/// What a turn used: the totals over **every model request of the turn** (CP8.2, finding 17).
///
/// Each request sends the whole conversation again, so `input` adds the same prompt once per
/// request: a turn of ten requests over a 25k conversation reads "250k sent in total". That is what
/// the turn cost in tokens, not how full the context is (the details card's meter is the last
/// request's prompt). The words say which it is (CP10.1): a one-request turn reads "12.3k in, 480
/// out" (its prompt is the meter's number, spelled as the meter spells it), several read "6.3M
/// sent in total over 37 requests, 76k out", and the turn's speed follows when its requests
/// were timed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: i64,
    pub output: i64,
    /// How many requests reported usage.
    pub calls: u32,
    /// The output tokens of the requests that came with a generation time, and that time: their
    /// ratio is the turn's tokens per second. Untimed requests count in neither.
    pub timed_output: i64,
    pub generation_ms: u64,
}

impl Usage {
    /// Adds one request's usage; `seconds` is its generation time when it is known.
    pub fn add(&mut self, input: Option<i64>, output: Option<i64>, seconds: Option<f64>) {
        let output = output.unwrap_or(0).max(0);
        self.input += input.unwrap_or(0).max(0);
        self.output += output;
        self.calls += 1;
        if let Some(seconds) = seconds.filter(|s| s.is_finite() && *s > 0.0)
            && output > 0
        {
            self.timed_output += output;
            self.generation_ms += (seconds * 1000.0).round() as u64;
        }
    }

    /// The turn's output tokens per second, when any request was timed.
    pub fn tokens_per_second(&self) -> Option<f64> {
        (self.generation_ms > 0 && self.timed_output > 0)
            .then(|| self.timed_output as f64 / (self.generation_ms as f64 / 1000.0))
    }

    /// "12.3k in, 480 out"; over several requests "243k sent in total over 10 requests, 7.8k out";
    /// then, with a timing, " · 100 tok/s". Tokens are spelled as the details card's meter spells
    /// them ([`format_tokens`]), so a one-request turn's "in" is the meter's number to the letter.
    pub fn label(&self) -> String {
        let spell = |n: i64| format_tokens(n.max(0) as usize);
        let base = if self.calls > 1 {
            format!(
                "{} sent in total over {} requests, {} out",
                spell(self.input),
                self.calls,
                spell(self.output)
            )
        } else {
            format!("{} in, {} out", spell(self.input), spell(self.output))
        };
        match self.tokens_per_second() {
            Some(speed) => format!("{base} \u{b7} {} tok/s", speed_label(speed)),
            None => base,
        }
    }

    /// What the label means, for its tooltip: which requests are counted (several requests each
    /// send the whole conversation, so their inputs add up past the context's size), in a few
    /// words (v0.5.1).
    pub fn tooltip(&self) -> String {
        match self.calls {
            0 | 1 => "This turn's one request".to_string(),
            n => format!("All {n} requests, added up"),
        }
    }
}

/// Tokens per second: a whole number from ten up, one decimal below.
fn speed_label(speed: f64) -> String {
    if speed >= 10.0 {
        format!("{}", speed.round() as u64)
    } else {
        format!("{speed:.1}")
    }
}

/// The end of a turn.
pub struct Footer {
    pub files: Arc<Vec<ChangedFile>>,
    pub tree: Arc<Vec<Node>>,
    /// Folders the user closed.
    pub closed: HashSet<String>,
    /// A live turn's usage and duration (the store keeps neither).
    pub usage: Option<Usage>,
    pub elapsed_ms: Option<u64>,
    /// The stored rows Retry (the typed prompt) and Branch (the last reply) name; `None` when
    /// the turn is not stored (a replay).
    pub user_row: Option<usize>,
    pub last_row: Option<usize>,
    /// The typed prompt's own id: what Retry checks `user_row` against (`athena_core::RetryShown`).
    pub user_message_id: Option<String>,
    /// Background work started the turn (CP11.25): there is no prompt to retry.
    pub woken: bool,
    /// A Retry or Branch is being done: the buttons wait.
    pub busy: bool,
}

impl Footer {
    pub fn new(
        files: Vec<ChangedFile>,
        usage: Option<Usage>,
        elapsed_ms: Option<u64>,
        user_row: Option<usize>,
        last_row: Option<usize>,
    ) -> Self {
        let tree = build_tree(&files);
        Self {
            files: Arc::new(files),
            tree: Arc::new(tree),
            closed: HashSet::new(),
            usage,
            elapsed_ms,
            user_row,
            last_row,
            user_message_id: None,
            woken: false,
            busy: false,
        }
    }

    /// Replaces the files (git's account of a turn instead of the edit cards'): the tree is
    /// rebuilt, the folders the user closed stay closed.
    pub fn replace_files(&mut self, files: Vec<ChangedFile>) {
        self.tree = Arc::new(build_tree(&files));
        self.files = Arc::new(files);
    }

    /// Whether every folder is closed.
    pub fn all_closed(&self) -> bool {
        let dirs = dir_paths(&self.tree);
        !dirs.is_empty() && dirs.iter().all(|d| self.closed.contains(d))
    }

    /// Opens every folder, or closes them all when all are open.
    pub fn toggle_all(&mut self) {
        if self.all_closed() {
            self.closed.clear();
        } else {
            self.closed = dir_paths(&self.tree).into_iter().collect();
        }
    }

    pub fn has_dirs(&self) -> bool {
        self.tree.iter().any(|n| matches!(n, Node::Dir { .. }))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(key: u64, done: bool, start: i64, end: Option<i64>) -> ToolEntry {
        let mut card = ToolCard::started("read_file", &json!({"path": "a"}));
        if done {
            card.finish(&json!({"content": "x", "total_lines": 1}).to_string(), false);
        }
        let mut e = ToolEntry::new(key, &format!("c{key}"), card);
        e.started_ms = Some(start);
        e.ended_ms = end;
        e
    }

    #[test]
    fn a_running_group_counts_from_its_first_start_and_an_ended_one_to_its_last_end() {
        let mut group = WorkGroup::default();
        group.entries.push(entry(1, true, 1_000, Some(3_000)));
        group.entries.push(entry(2, false, 3_500, None));
        let live = group.summary(13_000);
        assert_eq!(
            (live.label.as_str(), live.steps.as_str(), live.running),
            ("Working for 12s", "2 steps", true)
        );
        group.entries[1]
            .card
            .finish(&json!({"content": "y"}).to_string(), false);
        group.entries[1].ended_ms = Some(73_000);
        let ended = group.summary(999_999);
        assert_eq!(
            (ended.label.as_str(), ended.steps.as_str(), ended.running),
            ("Worked for 1m 12s", "2 steps", false)
        );
    }

    #[test]
    fn steps_are_singular_for_one_and_the_latest_failure_marks_the_group() {
        let mut group = WorkGroup::default();
        group.entries.push(entry(1, true, 0, Some(400)));
        assert_eq!(group.summary(0).steps, "1 step");
        assert!(group.is_single());
        let mut bad = entry(2, false, 500, None);
        bad.card
            .finish(&json!({"success": false, "error": "no"}).to_string(), true);
        bad.ended_ms = Some(600);
        group.entries.push(bad);
        assert!(group.summary(0).failed);
        assert!(!group.is_single());
        assert_eq!(group.summary(0).label, "Worked for 0.6s");
    }

    #[test]
    fn a_stored_group_uses_the_messages_times_and_says_worked_when_it_has_none() {
        let mut group = WorkGroup::default();
        let mut e = ToolEntry::new(
            1,
            "c1",
            ToolCard::from_stored("read_file", &json!({"path": "a"}), Some("{}"), false),
        );
        e.started_ms = None;
        group.entries.push(e);
        assert_eq!(group.summary(0).label, "Worked");
        group.stored_span_ms = WorkGroup::stored_span(10_000, 14_000, &group.entries[0].card);
        assert_eq!(group.summary(0).label, "Worked for 4.0s");
        let command = ToolCard::from_stored(
            "terminal",
            &json!({"command": "x"}),
            Some(&json!({"output": "", "exit_code": 0, "duration_ms": 2_000}).to_string()),
            false,
        );
        assert_eq!(WorkGroup::stored_span(5, 5, &command), Some(2_000));
        assert_eq!(WorkGroup::stored_span(5, 5, &group.entries[0].card), None);
    }

    #[test]
    fn a_footer_opens_and_closes_all_its_folders() {
        let files = vec![
            ChangedFile {
                path: "a/b.rs".into(),
                additions: 1,
                deletions: 0,
            },
            ChangedFile {
                path: "c.rs".into(),
                additions: 2,
                deletions: 1,
            },
        ];
        let mut footer = Footer::new(files, None, None, Some(1), Some(2));
        assert!(footer.has_dirs());
        assert!(!footer.all_closed());
        footer.toggle_all();
        assert!(footer.all_closed());
        footer.toggle_all();
        assert!(footer.closed.is_empty());
        let flat = Footer::new(
            vec![ChangedFile {
                path: "c.rs".into(),
                additions: 1,
                deletions: 0,
            }],
            None,
            None,
            None,
            None,
        );
        assert!(!flat.has_dirs());
        let mut one = Usage::default();
        one.add(Some(12_345), Some(480), None);
        assert_eq!(one.label(), "12.3k in, 480 out");
        // Finding 17: a turn of ten requests says so, and its tooltip says what is added up.
        let mut ten = Usage::default();
        for _ in 0..10 {
            ten.add(Some(24_300), Some(780), None);
        }
        assert_eq!(ten.label(), "243k sent in total over 10 requests, 7.8k out");
        assert!(ten.tooltip().contains("All 10 requests"), "{}", ten.tooltip());
        assert!(ten.tooltip().contains("added up"));
        assert!(one.tooltip().starts_with("This turn's one request"));
    }

    /// CP10.1: millions are written `6.3M`, the words say what is added up, and the speed is the
    /// turn's output over its timed generation, shown only when a request was timed.
    #[test]
    fn a_long_turn_says_what_it_adds_up_and_how_fast_it_wrote() {
        let mut long = Usage::default();
        for _ in 0..37 {
            long.add(Some(170_000), Some(2_054), None);
        }
        assert_eq!(long.label(), "6.3M sent in total over 37 requests, 76k out");
        assert_eq!(long.tokens_per_second(), None, "no timing, no speed");
        // 100 tokens in 4 s and 300 in 4 s: 400 tokens over 8 s. An untimed request and one with
        // no output count in neither.
        let mut timed = Usage::default();
        timed.add(Some(1_000), Some(100), Some(4.0));
        timed.add(Some(1_100), Some(300), Some(4.0));
        timed.add(Some(1_200), Some(500), None);
        timed.add(Some(1_300), Some(0), Some(2.0));
        assert_eq!(timed.tokens_per_second(), Some(50.0));
        assert_eq!(
            timed.label(),
            "4.6k sent in total over 4 requests, 900 out \u{b7} 50 tok/s"
        );
        // One request: its prompt is the meter's number; a slow one keeps a decimal.
        let mut one = Usage::default();
        one.add(Some(25_100), Some(31), Some(4.0));
        assert_eq!(one.label(), "25.1k in, 31 out \u{b7} 7.8 tok/s");
        // The review focus: on a one-request turn the footer and the meter say the same number.
        let meter = crate::thread::composer::data::context_label(25_100, 200_000);
        assert!(meter.starts_with("Context 25.1k /"), "{meter}");
        // A provider's nonsense (negative, not a number) is not a speed.
        let mut odd = Usage::default();
        odd.add(Some(-5), Some(10), Some(f64::NAN));
        odd.add(None, None, Some(-1.0));
        assert_eq!((odd.input, odd.tokens_per_second()), (0, None));
    }
}
