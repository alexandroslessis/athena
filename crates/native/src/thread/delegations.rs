//! The subagents of the open thread (CP12.1): each `delegate_task` call with its subagents, and of
//! each what its line says ([`Subtask`]) and what it did ([`ChildRun`]). The thread's model owns
//! one [`Subagents`]; the conversation's line (`subagent_row.rs`) and the right panel's Subagents
//! tab (`crate::panel::subagents`) draw the same one, so they cannot disagree.
//!
//! - **Where they come from.** A call that starts (`ToolStarted`), the calls of the loaded rows,
//!   and the list of all the thread's calls (`Backend::delegations`), also of pages that are not
//!   loaded. A call known already is not made again: what was seen of it live stays when its row is
//!   read back from the store ([`Subagents::take_in`]).
//! - **Which call is which.** By the id the provider gave it. Some providers use an id again, so
//!   the newest is the one meant, and a call of the running turn is not taken for a stored, older
//!   one. Within the app a subagent is named by [`ChildId`], which no other one ever has.
//! - **Only the open one is parsed.** Rows (markdown, tool cards) are made for the subagent whose
//!   timeline is on screen, and go when it leaves it; the others cost their log.
//!
//! The card of the call (`tools::ToolCard`) keeps a copy of its tasks, brought up to date with each
//! change: a call's result is read into them there.

use std::sync::atomic::{AtomicU64, Ordering};

use super::subagent::{ChildRun, Known};
use super::tools::{Status, Subtask};

/// A subagent of the thread: its call here, and its place among the call's tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChildId {
    pub call: u64,
    pub task: usize,
}

/// One subagent.
pub struct Child {
    pub task: Subtask,
    pub run: ChildRun,
}

/// A `delegate_task` call with its subagents.
pub struct Delegation {
    pub id: u64,
    /// The call's id, as the core names it.
    pub call: String,
    pub at_ms: i64,
    /// A stored call from before this is another one with the same id (0: this one is stored).
    since: i64,
    /// The key of its loaded entry in the conversation.
    pub entry: Option<u64>,
    /// It is stored without a result: its turn was stopped (or still runs).
    pub resultless: bool,
    pub children: Vec<Child>,
}

/// A call as the store or a row of the conversation has it.
pub struct Stored {
    pub call: String,
    pub at_ms: i64,
    pub entry: Option<u64>,
    pub tasks: Vec<Subtask>,
    pub resultless: bool,
}

/// What the subagents are at, for the tab's dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Running,
    /// One waits for the user.
    Waiting,
}

#[derive(Default)]
pub struct Subagents {
    /// Oldest first.
    calls: Vec<Delegation>,
    /// The one whose timeline is on screen.
    open: Option<ChildId>,
    /// Every call of the thread has been read.
    pub listed: bool,
}

/// Ids are the app's, not the thread's: a place remembered for a thread that was left and opened
/// again is not another subagent's.
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The store keeps the times of calls in whole seconds. Never 0, which is a stored call's.
fn whole_second(ms: i64) -> i64 {
    (ms - ms.rem_euclid(1000)).max(1)
}

impl Child {
    fn new(task: Subtask) -> Self {
        Self {
            task,
            run: ChildRun::default(),
        }
    }

    /// Takes in what the store says of a subagent that is known already.
    fn learn(&mut self, stored: Subtask, resultless: bool) {
        let running = self.task.status == Status::Running;
        // The store has how its first run ended, and it has gone on since.
        let later = self.task.run > 1;
        // Nothing was seen of it here, unless it is the running turn's.
        let unseen = self.run.known() == Known::No && !(running && resultless) && !later;
        // Its end was missed.
        let ended = running
            && !later
            && !self.task.background
            && !resultless
            && stored.status != Status::Running;
        if unseen || ended {
            self.task = stored;
            return;
        }
        let known = &mut self.task;
        for (known, stored) in [
            (&mut known.title, stored.title),
            (&mut known.goal, stored.goal),
            (&mut known.context, stored.context),
            (&mut known.model, stored.model),
            (&mut known.effort, stored.effort),
        ] {
            if known.is_empty() {
                *known = stored;
            }
        }
    }
}

impl Delegation {
    fn learn(&mut self, stored: Stored) {
        self.entry = stored.entry.or(self.entry);
        self.resultless = stored.resultless;
        for (index, task) in stored.tasks.into_iter().enumerate() {
            match self.children.get_mut(index) {
                Some(child) => child.learn(task, stored.resultless),
                None => self.children.push(Child::new(task)),
            }
        }
    }

    /// Whether the call or one of its subagents still runs.
    fn running(&self) -> bool {
        self.children.iter().any(|c| c.task.status == Status::Running)
    }

    /// Its card's word for its subagents (its result was read into them). One that has gone on since
    /// it ended is past that.
    pub fn set_tasks(&mut self, tasks: Vec<Subtask>) {
        for (index, task) in tasks.into_iter().enumerate() {
            match self.children.get_mut(index) {
                Some(child) if child.task.run > 1 => {}
                Some(child) => child.task = task,
                None => self.children.push(Child::new(task)),
            }
        }
    }

    pub fn tasks(&self) -> Vec<Subtask> {
        self.children.iter().map(|child| child.task.clone()).collect()
    }
}

impl Subagents {
    /// The thread has had no subagent, as far as is known.
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    pub fn calls(&self) -> &[Delegation] {
        &self.calls
    }

    pub fn call(&self, id: u64) -> Option<&Delegation> {
        self.calls.iter().rfind(|call| call.id == id)
    }

    pub fn call_mut(&mut self, id: u64) -> Option<&mut Delegation> {
        self.calls.iter_mut().rfind(|call| call.id == id)
    }

    pub fn get(&self, id: ChildId) -> Option<&Child> {
        self.call(id.call)?.children.get(id.task)
    }

    pub fn get_mut(&mut self, id: ChildId) -> Option<&mut Child> {
        self.call_mut(id.call)?.children.get_mut(id.task)
    }

    /// The call whose loaded entry is `entry`.
    pub fn of_entry(&self, entry: u64) -> Option<&Delegation> {
        self.calls.iter().rfind(|call| call.entry == Some(entry))
    }

    /// The subagents, newest call first; those of one call in its order.
    pub fn newest(&self) -> impl Iterator<Item = (ChildId, &Delegation, &Child)> {
        self.calls.iter().rev().flat_map(|call| {
            call.children.iter().enumerate().map(move |(task, child)| {
                (ChildId { call: call.id, task }, call, child)
            })
        })
    }

    pub fn len(&self) -> usize {
        self.calls.iter().map(|call| call.children.len()).sum()
    }

    /// Subagent `task` of the newest call `call`: the one that is `id`, when there is one.
    pub fn find(&self, call: &str, task: usize, id: Option<&str>) -> Option<ChildId> {
        let of_call = || self.calls.iter().rev().filter(|c| c.call == call);
        let its_own = id.and_then(|id| {
            of_call().find(|c| {
                let child = c.children.get(task);
                child.is_some_and(|child| child.task.id.as_deref() == Some(id))
            })
        });
        let found = its_own.or_else(|| of_call().find(|c| c.children.len() > task))?;
        Some(ChildId { call: found.id, task })
    }

    /// The call of `entry` was given another id.
    pub fn renamed(&mut self, entry: u64, call: &str) {
        if let Some(known) = self.calls.iter_mut().rfind(|c| c.entry == Some(entry)) {
            known.call = call.to_string();
        }
    }

    pub fn open(&self) -> Option<ChildId> {
        self.open
    }

    /// Makes `id` the one whose rows are kept, and lets go of those of the one before.
    pub fn set_open(&mut self, id: Option<ChildId>) {
        let before = std::mem::replace(&mut self.open, id);
        if before != id
            && let Some(before) = before.and_then(|id| self.get_mut(id))
        {
            before.run.release();
        }
    }

    /// A call that has just started, in the turn that began at `turn_ms`; `None` when that is not
    /// known (the thread was opened meanwhile). The store will have the time its message began,
    /// which is before now: only a call that is stored already is not this one.
    pub fn started(&mut self, stored: Stored, turn_ms: Option<i64>) {
        let before = || {
            let same = self.calls.iter().filter(|c| c.since == 0 && c.call == stored.call);
            same.map(|call| call.at_ms).max().unwrap_or_default().max(0) + 1
        };
        let since = turn_ms.map_or_else(before, whole_second);
        let at = self.place(stored.at_ms);
        self.calls.insert(at, Delegation::new(stored, since));
    }

    fn place(&self, at_ms: i64) -> usize {
        self.calls.partition_point(|call| call.at_ms <= at_ms)
    }

    /// Takes in the calls of the loaded rows, oldest first. `loaded`: whether an entry still is.
    pub fn take_in(&mut self, stored: Vec<Stored>, loaded: impl Fn(u64) -> bool) {
        for call in &mut self.calls {
            call.entry = call.entry.filter(|entry| loaded(*entry));
        }
        let stored: Vec<Stored> = stored
            .into_iter()
            .filter(|s| s.entry.is_none_or(|entry| self.of_entry(entry).is_none()))
            .collect();
        // The newest first: of two with one id, the newer row is the newer call.
        let mut new = Vec::new();
        for stored in stored.into_iter().rev() {
            let known = self.calls.iter_mut().rfind(|call| {
                call.entry.is_none() && call.call == stored.call && stored.at_ms >= call.since
            });
            match known {
                Some(call) => call.learn(stored),
                None => new.push(stored),
            }
        }
        for stored in new.into_iter().rev() {
            let at = self.place(stored.at_ms);
            self.calls.insert(at, Delegation::new(stored, 0));
        }
    }

    /// Takes in the list of all the thread's calls, oldest first. A call that is not in it is gone
    /// (its turn was cut), unless its row is loaded or it still runs, or it is one of the turn that
    /// has run since `live_ms`, whose calls may not be stored yet.
    pub fn list(&mut self, stored: Vec<Stored>, live_ms: Option<i64>) {
        self.listed = true;
        let mut had = std::mem::take(&mut self.calls);
        let mut calls = Vec::with_capacity(stored.len());
        for stored in stored.into_iter().rev() {
            let known = had
                .iter()
                .rposition(|call| call.call == stored.call && stored.at_ms >= call.since);
            calls.push(match known {
                Some(at) => {
                    let mut call = had.remove(at);
                    call.learn(stored);
                    call
                }
                None => Delegation::new(stored, 0),
            });
        }
        calls.reverse();
        self.calls = calls;
        for call in had {
            let live = live_ms.is_some_and(|turn| call.since >= whole_second(turn));
            if call.entry.is_some() || call.running() || live {
                let at = self.place(call.at_ms);
                self.calls.insert(at, call);
            }
        }
        if self.open.is_some_and(|open| self.get(open).is_none()) {
            self.open = None;
        }
    }

    /// Drops the call `id`: it started no subagent.
    pub fn remove(&mut self, id: u64) {
        self.calls.retain(|call| call.id != id);
        self.open = self.open.filter(|open| open.call != id);
    }

    /// What the subagents are at; `waits` says whether one waits for the user.
    pub fn activity(&self, waits: impl Fn(&str, usize) -> bool) -> Option<Activity> {
        let mut running = self
            .newest()
            .filter(|(_, _, child)| child.task.status == Status::Running)
            .peekable();
        running.peek()?;
        Some(match running.any(|(id, call, _)| waits(&call.call, id.task)) {
            true => Activity::Waiting,
            false => Activity::Running,
        })
    }
}

impl Delegation {
    fn new(stored: Stored, since: i64) -> Self {
        Self {
            id: next_id(),
            call: stored.call,
            at_ms: stored.at_ms,
            since,
            entry: stored.entry,
            resultless: stored.resultless,
            children: stored.tasks.into_iter().map(Child::new).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn stored(call: &str, at_ms: i64, goal: &str) -> Stored {
        let mut task = Subtask::new(goal);
        task.end("completed");
        Stored {
            call: call.into(),
            at_ms,
            entry: None,
            tasks: vec![task],
            resultless: false,
        }
    }

    fn row(call: &str, at_ms: i64, goal: &str, entry: u64) -> Stored {
        Stored {
            entry: Some(entry),
            ..stored(call, at_ms, goal)
        }
    }

    fn live(call: &str, at_ms: i64, goal: &str, entry: u64) -> Stored {
        Stored {
            tasks: vec![Subtask::new(goal)],
            ..row(call, at_ms, goal, entry)
        }
    }

    fn goals(subagents: &Subagents) -> Vec<&str> {
        subagents.newest().map(|(_, _, child)| child.task.goal.as_str()).collect()
    }

    #[test]
    fn the_list_has_every_call_once_and_the_newest_first() {
        let mut all = Subagents::default();
        // The newest page's rows, then the list, then an older page's rows.
        all.take_in(vec![row("b", 2_000, "two", 1), row("c", 3_000, "three", 2)], |_| true);
        all.list(
            vec![stored("a", 1_000, "one"), stored("b", 2_000, "two"), stored("c", 3_000, "three")],
            None,
        );
        all.take_in(vec![row("a", 1_000, "one", 3)], |_| true);
        assert_eq!(goals(&all), ["three", "two", "one"]);
        assert!(all.listed && all.calls().iter().all(|call| call.entry.is_some()));
        // The rows are read again: the same calls, under their new entries.
        let ids: Vec<u64> = all.calls().iter().map(|call| call.id).collect();
        all.take_in(vec![row("b", 2_000, "two", 11), row("c", 3_000, "three", 12)], |e| e > 10);
        assert_eq!(all.calls().iter().map(|call| call.id).collect::<Vec<_>>(), ids);
        assert_eq!(all.of_entry(12).unwrap().call, "c");
        // The last turn was cut.
        all.take_in(Vec::new(), |e| e != 12);
        all.list(vec![stored("a", 1_000, "one"), stored("b", 2_000, "two")], None);
        assert_eq!(goals(&all), ["two", "one"]);
    }

    /// Some providers name every call `call_0`.
    #[test]
    fn a_call_with_a_used_id_is_another_call() {
        let mut all = Subagents::default();
        all.take_in(vec![row("x", 1_000, "old", 1), row("x", 2_000, "older no more", 2)], |_| true);
        all.started(live("x", 9_500, "running", 3), Some(9_200));
        assert_eq!(goals(&all), ["running", "older no more", "old"]);
        let newest = all.find("x", 0, None).unwrap();
        assert_eq!(all.get(newest).unwrap().task.goal, "running");
        // The list was read before the running call was stored.
        all.list(vec![stored("x", 1_000, "old"), stored("x", 2_000, "older no more")], Some(9_200));
        assert_eq!(goals(&all), ["running", "older no more", "old"]);
        // A subagent's own id goes before the newest call.
        all.calls[0].children[0].task.id = Some("sa-1".into());
        let own = all.find("x", 0, Some("sa-1")).unwrap();
        assert_eq!(all.get(own).unwrap().task.goal, "old");
        assert_eq!(all.find("x", 1, None), None);
    }

    #[test]
    fn what_was_seen_live_stays_when_the_store_is_read() {
        let mut all = Subagents::default();
        all.started(live("a", 5_000, "go", 1), Some(4_100));
        let id = all.find("a", 0, None).unwrap();
        let child = all.get_mut(id).unwrap();
        let task = child.task.clone();
        child.run.begin("a", 0, &task, 5_000);
        // Stored without a result: it runs.
        let unfinished = |entry| {
            let mut task = Subtask::new("go");
            task.stop();
            Stored { tasks: vec![task], resultless: true, ..row("a", 5_000, "go", entry) }
        };
        all.list(vec![Stored { entry: None, ..unfinished(0) }], Some(4_100));
        assert_eq!(all.get(id).unwrap().task.status, Status::Running);
        assert_eq!(all.activity(|_, _| false), Some(Activity::Running));
        assert_eq!(all.activity(|call, task| (call, task) == ("a", 0)), Some(Activity::Waiting));
        // Its end was missed: the stored result says it.
        all.take_in(vec![row("a", 5_000, "go", 2)], |entry| entry == 2);
        assert_eq!(all.get(id).unwrap().task.status, Status::Done);
        assert_eq!(all.activity(|_, _| true), None);
        assert_eq!(all.len(), 1);
    }

    /// The thread was opened in the middle of the turn. The message with the call was begun, and is
    /// stored, some seconds before the call started.
    #[test]
    fn a_call_of_a_turn_not_seen_to_start_is_known_when_it_is_stored() {
        let mut all = Subagents::default();
        all.take_in(vec![row("x", 90_000, "old", 1)], |_| true);
        all.started(live("x", 103_400, "go", 2), None);
        all.started(live("y", 103_500, "and go", 3), None);
        let stored = vec![
            stored("x", 90_000, "old"),
            stored("x", 100_000, "go"),
            stored("y", 100_000, "and go"),
        ];
        all.list(stored, None);
        assert_eq!(goals(&all), ["and go", "go", "old"]);
    }

    #[test]
    fn a_call_that_started_no_subagent_is_none() {
        let mut all = Subagents::default();
        all.started(live("a", 5_000, "go", 1), Some(4_100));
        let id = all.find("a", 0, None).unwrap();
        all.set_open(Some(id));
        all.remove(id.call);
        assert!(all.is_empty() && all.open().is_none());
    }
}
