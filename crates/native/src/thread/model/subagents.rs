//! The subagents of the thread (CP11.21; a state of the thread's own since CP12.1,
//! [`crate::thread::delegations`]): the core's events find theirs by the call they name, one opened
//! later reads its log, and Stop and a message go to the core.
//!
//! One that waits for the user says so. What it asks ([`ThreadModel::child_requests`]) is drawn above
//! the thread's composer and, since CP12.2, above its own in the right panel
//! (`composer/model/child.rs`), which also sends it the user's messages.
//!
//! **The cost.** A subagent's steps come in batches, about ten a second each. A batch adds to its
//! log; only for the subagent whose timeline is on screen are rows brought up to date, and only
//! that timeline is told ([`ThreadEvent::SubagentSteps`]): neither the conversation nor the panel's
//! list is drawn for a step. What a line says (a start, a tool, a retry, the end, a question) is a
//! change of the thread, and [`ThreadEvent::Subagents`] for the panel. Reading a log is a background
//! task.
//!
//! What comes in the wrong order or after the end changes nothing: a task that is not running takes
//! no event, a log takes a batch once and in its turn.
//!
//! **In the background** (`background: true`, CP11.25) subagents run on after their call and their
//! turn, so their events find one with no turn running, also one read back from the store, whose
//! log says whether it still runs. The line under the conversation lists them
//! ([`ThreadModel::background_children`]): from the core when the thread opens, then by their events.
//!
//! **After its end** a subagent goes on when the user writes to it (CP12.3), always in the
//! background. Its events and its log count its runs ([`Subtask::run`]): news of a later run than the
//! known one opens it again, those of an earlier one change nothing. What the store has of it is how
//! its first run ended, so the core says which have gone on (`Backend::subagents_gone_on`), and their
//! logs what became of them.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use athena_core::Asker;
use athena_core::delegation::{BackgroundChild, Messaged, Step, SubagentSteps};
use athena_core::wake::Rest;
use gpui_kit::{AppContext as _, Context};
use serde_json::Value;

use super::{RowKind, ThreadEvent, ThreadModel, ThreadPhase};
use crate::thread::composer::ask::Request;
use crate::thread::data::HistoryItem;
use crate::thread::delegations::{Activity, Child, ChildId, Stored, Subagents};
use crate::thread::retry::RequestRetry;
use crate::thread::subagent::{ChildKind, ChildRun, Known, Next};
use crate::thread::tools::{Detail, Status, SubTool, Subtask, ToolCard};
use crate::thread::work::ToolEntry;

/// The row a call in a subagent's timeline is in, for what a card asks of the thread by its row
/// (open it, copy it): it is in none of the conversation's.
pub const SUBAGENT_ROW: u64 = u64::MAX;

/// Whether `entry` is a delegation none of whose subagents is known yet.
pub(super) fn has_none_yet(entry: &ToolEntry) -> bool {
    matches!(&entry.card.detail, Detail::Delegate(tasks)
        if tasks.iter().all(|t| t.id.is_none() && t.status == Status::Running))
}

/// The call of `entry` with the subagents its card names; none for any other call.
fn stored_of(entry: &ToolEntry) -> Option<Stored> {
    let Detail::Delegate(tasks) = &entry.card.detail else {
        return None;
    };
    (!tasks.is_empty()).then(|| Stored {
        call: entry.call_id.clone(),
        at_ms: entry.started_ms.unwrap_or_default(),
        entry: Some(entry.key),
        tasks: tasks.clone(),
        resultless: entry.card.without_result(),
    })
}

/// A call of the backend's list.
fn listed_of(item: &HistoryItem) -> Option<Stored> {
    let HistoryItem::Tool {
        id,
        name,
        args,
        result,
        is_error,
        at_ms,
    } = item
    else {
        return None;
    };
    let mut entry =
        ToolEntry::new(0, id, ToolCard::from_stored(name, args, result.as_deref(), *is_error));
    entry.started_ms = Some(*at_ms);
    stored_of(&entry).map(|stored| Stored { entry: None, ..stored })
}

/// The edit an approval is about.
pub struct PendingEdit {
    pub card: ToolCard,
    /// The card does not hold all of the change (a subagent's log shortens what is long).
    pub cut: bool,
}

impl ThreadModel {
    /// The endpoint's readable name of a subagent's model, else its id.
    pub fn model_title(&self, model: &str, cx: &gpui_kit::App) -> String {
        crate::model::models::ModelList::title_of(&self.backend, model, cx)
    }

    /// The thread's subagents.
    pub fn subagents(&self) -> &Subagents {
        &self.subagents
    }

    /// What they are at, for the tab's dot.
    pub fn subagents_activity(&self) -> Option<Activity> {
        self.subagents.activity(|call, task| self.asks_of(call, task))
    }

    /// Changes subagent `id`; what `f` says, `None` when there is no such subagent.
    fn with_run<R>(
        &mut self,
        id: ChildId,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Subtask, &mut ChildRun, &mut u64, &mut Context<Self>) -> R,
    ) -> Option<R> {
        let mut key = self.next_key;
        let Child { task, run } = self.subagents.get_mut(id)?;
        let out = f(task, run, &mut key, cx);
        self.next_key = key;
        Some(out)
    }

    /// What the line of a subagent of `call` says changed: its card has it too, and the
    /// conversation and the panel are drawn again.
    fn line_changed(&mut self, call: u64, cx: &mut Context<Self>) {
        if let Some(call) = self.subagents.call(call)
            && let Some(entry) = call.entry
        {
            let tasks = call.tasks();
            if let Some(entry) = self.loaded_entry(entry) {
                entry.card.detail = Detail::Delegate(tasks);
            }
        }
        cx.emit(ThreadEvent::Subagents);
        cx.notify();
    }

    /// The loaded call `key` of the conversation, to change.
    fn loaded_entry(&mut self, key: u64) -> Option<&mut ToolEntry> {
        self.rows.iter_mut().rev().find_map(|row| match &mut row.kind {
            RowKind::Work(group) => group.entries.iter_mut().rfind(|entry| entry.key == key),
            _ => None,
        })
    }

    // --- which there are ----------------------------------------------------------------------

    /// The rows were just built: their subagents are the thread's.
    pub(super) fn take_in_runs(&mut self, cx: &mut Context<Self>) {
        let stored = self.loaded_calls();
        let loaded: HashSet<u64> = stored.iter().filter_map(|call| call.entry).collect();
        self.subagents.take_in(stored, |entry| loaded.contains(&entry));
        // The cards say what is known of theirs, not only what the store has.
        let known: Vec<(u64, Vec<Subtask>)> = self
            .subagents
            .calls()
            .iter()
            .filter_map(|call| Some((call.entry?, call.tasks())))
            .collect();
        for (entry, tasks) in known {
            if let Some(entry) = self.loaded_entry(entry) {
                entry.card.detail = Detail::Delegate(tasks);
            }
        }
        self.after_reading(cx);
    }

    /// The delegations of the loaded rows, oldest first.
    fn loaded_calls(&self) -> Vec<Stored> {
        let groups = self.rows.iter().filter_map(|row| match &row.kind {
            RowKind::Work(group) => Some(&group.entries),
            _ => None,
        });
        groups.flatten().filter_map(stored_of).collect()
    }

    /// Reads all the thread's calls, also those of pages that are not loaded.
    pub(super) fn read_delegations(&mut self, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        self.delegations_generation += 1;
        let generation = self.delegations_generation;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let calls = backend.delegations(&session)?;
                    let calls: Vec<_> = calls.iter().filter_map(listed_of).collect();
                    let gone_on = match calls.is_empty() {
                        true => Vec::new(),
                        false => backend.subagents_gone_on(&session),
                    };
                    Ok::<_, String>((calls, gone_on))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.delegations_generation != generation {
                    return;
                }
                match found {
                    Ok((calls, gone_on)) => {
                        let loaded: HashSet<u64> =
                            this.loaded_calls().iter().filter_map(|call| call.entry).collect();
                        this.subagents.take_in(Vec::new(), |entry| loaded.contains(&entry));
                        // Of a turn that was not seen to start the time is not known.
                        let live_ms = this.live.as_ref().map(|live| live.started_ms);
                        let live_ms = live_ms.filter(|ms| *ms > 0);
                        this.subagents.list(calls, live_ms);
                        this.gone_on(&gone_on, cx);
                    }
                    // The loaded rows' are still there.
                    Err(why) => {
                        tracing::warn!("reading the subagents of {} failed: {why}", this.session);
                        this.subagents.listed = true;
                    }
                }
                this.after_reading(cx);
            });
        })
        .detach();
    }

    /// These went on after their first end, which is all the store has of them: their logs say the
    /// rest.
    fn gone_on(&mut self, children: &[(String, usize)], cx: &mut Context<Self>) {
        for (call, index) in children {
            let Some(id) = self.subagents.find(call, *index, None) else {
                continue;
            };
            self.with_run(id, cx, |task, run, _, _| {
                if task.run == 1 && task.status != Status::Running {
                    // Which run it is its log knows.
                    (task.run, task.background) = (2, true);
                    run.read_again();
                }
            });
            self.line_changed(id.call, cx);
        }
    }

    /// The store was read: what became of those it does not say it of is in their logs, and the one
    /// on screen is drawn from what is known now.
    fn after_reading(&mut self, cx: &mut Context<Self>) {
        let now_ms = self.now_ms();
        let idle = self.live.is_none() && self.phase == ThreadPhase::Ready;
        let ids: Vec<ChildId> = self.subagents.newest().map(|(id, ..)| id).collect();
        for id in ids {
            self.with_run(id, cx, |task, run, _, _| {
                // Its turn is over, and with it a subagent that is not in the background; the end
                // of both was missed. Its log says how far it came.
                if idle && task.status == Status::Running && !task.background {
                    task.stop();
                    run.end(task, now_ms);
                    run.read_again();
                }
                // Its end was missed.
                if run.known() == Known::Whole && run.log.is_running() {
                    run.end(task, now_ms);
                }
            });
        }
        self.read_runs(cx);
        self.fit_open(cx);
        cx.emit(ThreadEvent::Subagents);
        cx.notify();
    }

    /// A `delegate_task` call started: its subagents are the thread's newest.
    pub(super) fn delegated(&mut self, entry: u64, cx: &mut Context<Self>) {
        // A turn that was not seen to start has no time.
        let turn_ms = self.live.as_ref().map(|live| live.started_ms).filter(|ms| *ms > 0);
        if let Some(stored) = self.loaded_entry(entry).and_then(|entry| stored_of(entry)) {
            self.subagents.started(stored, turn_ms);
            cx.emit(ThreadEvent::Subagents);
        }
    }

    /// The call of the entry `entry` ended, or its turn did: its card says what of its subagents.
    pub(super) fn end_runs(&mut self, entry: u64, now_ms: i64, cx: &mut Context<Self>) {
        let Some(call) = self.subagents.of_entry(entry).map(|call| call.id) else {
            return;
        };
        let now = self.loaded_entry(entry).and_then(|entry| stored_of(entry));
        let Some(now) = now else {
            // It started none.
            self.subagents.remove(call);
            cx.emit(ThreadEvent::Subagents);
            return;
        };
        let count = now.tasks.len();
        if let Some(call) = self.subagents.call_mut(call) {
            call.set_tasks(now.tasks);
            call.resultless = now.resultless;
        }
        for task in 0..count {
            self.with_run(ChildId { call, task }, cx, |task, run, _, _| {
                run.end(task, now_ms);
            });
        }
        self.fit_open(cx);
        // The card has them from the result, which says nothing of one that has gone on since.
        self.line_changed(call, cx);
    }

    // --- the one on screen --------------------------------------------------------------------

    /// The right panel shows the timeline of `id`, or of none.
    pub fn open_subagent(&mut self, id: Option<ChildId>, cx: &mut Context<Self>) {
        let id = id.filter(|id| self.subagents.get(*id).is_some());
        if self.subagents.open() == id {
            return;
        }
        self.subagents.set_open(id);
        self.fit_open(cx);
        if let Some(id) = id
            && self.with_run(id, cx, |_, run, _, _| run.want()) == Some(true)
        {
            self.read_run(id, cx);
        }
        cx.emit(ThreadEvent::Subagents);
    }

    /// Makes the rows of the one on screen what its log says.
    fn fit_open(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.subagents.open() {
            self.with_run(open, cx, |task, run, key, cx| run.fit(task, key, cx));
        }
    }

    // --- the core's events --------------------------------------------------------------------

    /// A subagent started, used a tool, waits to try a request again or ended (`subagent.*`; its
    /// thinking and progress text are in its steps).
    pub(super) fn subagent(
        &mut self,
        kind: &str,
        payload: &Value,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        // A `/bg` run names no call: it is in no list.
        let Some(call) = payload.get("tool_call_id").and_then(Value::as_str) else {
            return;
        };
        let index = payload.get("task_index").and_then(Value::as_u64);
        let task = index.unwrap_or_default() as usize;
        let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
        let count = payload.get("tool_count").and_then(Value::as_u64);
        let background = payload.get("background") == Some(&Value::Bool(true));
        let nth = payload.get("run").and_then(Value::as_u64).unwrap_or(1);
        if background {
            let title = athena_tools::title_or_goal(text("title"), text("goal"));
            self.child_moved(kind, call, task, text("subagent_id"), nth, title, now_ms, cx);
        }
        let mut id = self.subagents.find(call, task, Some(text("subagent_id")));
        if id.is_none() && kind == "subagent.start" {
            self.renamed_call(call, has_none_yet);
            id = self.subagents.find(call, task, None);
        }
        let Some(id) = id else {
            return;
        };
        let open = self.subagents.open() == Some(id);
        let mut missed = false;
        let changed = self.with_run(id, cx, |task, run, key, cx| {
            // One of a call whose turn was stopped before the call had its result: here it runs.
            let starts = kind == "subagent.start" && background && task.id.is_none();
            if nth < task.run {
                return false;
            }
            let goes_on = nth > task.run;
            if goes_on {
                task.goes_on(nth, now_ms);
                task.id = Some(text("subagent_id").to_string());
                run.goes_on();
                // Its start was missed, and with it what it did since.
                missed = kind != "subagent.start";
                if missed {
                    run.read_again();
                }
            }
            if !run.listens(task) && !starts {
                return false;
            }
            match kind {
                // What it did before stays. One read back from the store may have been counted to
                // this run before its start came.
                "subagent.start" if nth > 1 => {
                    if task.status != Status::Running {
                        task.goes_on(nth, now_ms);
                    }
                    if open {
                        run.fit(task, key, cx);
                    }
                }
                "subagent.start" => {
                    task.background = background;
                    (task.status, task.stopped) = (Status::Running, false);
                    task.id = Some(text("subagent_id").to_string());
                    task.model = text("model").to_string();
                    task.effort = text("effort").to_string();
                    task.started_ms = Some(now_ms);
                    if task.goal.is_empty() {
                        task.goal = text("goal").to_string();
                    }
                    if task.title.is_empty() {
                        task.title = text("title").to_string();
                    }
                    run.begin(call, index.unwrap_or_default() as usize, task, now_ms);
                    if open {
                        run.fit(task, key, cx);
                    }
                }
                "subagent.tool" => {
                    task.tools.push(SubTool {
                        name: text("tool_name").to_string(),
                        preview: text("tool_preview").to_string(),
                        failed: false,
                    });
                    task.count = count.map_or(task.tools.len(), |count| count as usize);
                }
                "subagent.retry" => {
                    let Some(event) = RequestRetry::event_of(payload) else {
                        return false;
                    };
                    task.retry = RequestRetry::after(task.retry.take(), &event, now_ms);
                }
                "subagent.complete" => {
                    task.end(text("status"));
                    task.summary = text("summary").to_string();
                    task.duration_s = payload.get("duration_seconds").and_then(Value::as_f64);
                    if let Some(count) = count {
                        task.count = count as usize;
                    }
                    run.end(task, now_ms);
                    if open {
                        run.fit(task, key, cx);
                    }
                }
                _ => return false,
            }
            true
        });
        if changed == Some(true) {
            self.line_changed(id.call, cx);
        }
        if missed {
            self.read_runs(cx);
        }
    }

    /// The card of a call that was shown under another id. Some providers name every call
    /// `call_0`: the turn makes an id that was used before unique (`call_0_2`,
    /// `ops::ValidateToolCalls`) after the call went out, and its subagents or its background
    /// process (`processes.rs`), its result and its logs name the new one. The newest call under
    /// the old id that `fits` (a delegation without a subagent yet, a command without its process)
    /// takes it.
    pub(super) fn renamed_call(
        &mut self,
        call: &str,
        fits: impl Fn(&ToolEntry) -> bool,
    ) -> Option<u64> {
        let (old, n) = call.rsplit_once('_')?;
        n.parse::<u32>().ok()?;
        let row = *self.live.as_ref()?.tools.get(old)?;
        let ix = self.index_of(row)?;
        let RowKind::Work(group) = &mut self.rows[ix].kind else {
            return None;
        };
        let entry = group
            .entries
            .iter_mut()
            .rfind(|entry| entry.call_id == old && fits(entry))?;
        entry.call_id = call.to_string();
        let key = entry.key;
        self.subagents.renamed(key, call);
        self.live.as_mut()?.tools.insert(call.to_string(), row);
        Some(key)
    }

    /// What a subagent did since the last batch.
    pub(super) fn subagent_steps(&mut self, steps: &Arc<SubagentSteps>, cx: &mut Context<Self>) {
        let Some(id) = self.subagents.find(&steps.call, steps.index, Some(&steps.id)) else {
            return;
        };
        let open = self.subagents.open() == Some(id);
        let next = self.with_run(id, cx, |task, run, key, cx| {
            if !run.listens(task) {
                return Next::Nothing;
            }
            let next = run.take(steps);
            if next == Next::Draw && open {
                run.follow(steps, key, cx);
            }
            next
        });
        match next {
            Some(Next::Draw) if open => cx.emit(ThreadEvent::SubagentSteps),
            Some(Next::Read) => self.read_run(id, cx),
            _ => {}
        }
        // The composer's drawer may wait for the edit it asks about.
        if next == Some(Next::Draw) && self.asks_of(&steps.call, steps.index) {
            cx.notify();
        }
    }

    // --- in the background (CP11.25) ----------------------------------------------------------

    /// The thread's subagents that run in the background, oldest first.
    pub fn background_children(&self) -> &[BackgroundChild] {
        &self.children
    }

    /// How the background work stands; it says nothing while a turn runs.
    pub fn rest(&self) -> Rest {
        self.rest
    }

    /// Reads which of the thread's subagents run in the background, and how that work stands.
    pub(super) fn read_children(&mut self, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    (backend.background_subagents(&session), backend.background_rest(&session))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (children, rest) = found;
                for child in children {
                    this.keep_child(child);
                }
                if !this.rest_heard && !this.is_live() {
                    this.rest = rest;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn keep_child(&mut self, child: BackgroundChild) {
        let ended = self.children_ended.get(&child.subagent_id);
        let had = |c: &BackgroundChild| c.subagent_id == child.subagent_id && c.run >= child.run;
        if ended.is_some_and(|run| *run >= child.run) || self.children.iter().any(had) {
            return;
        }
        // Of an earlier run, whose end was missed.
        self.children.retain(|c| c.subagent_id != child.subagent_id);
        let place = |c: &BackgroundChild| (c.started_ms, c.index);
        let at = self.children.partition_point(|c| place(c) <= place(&child));
        self.children.insert(at, child);
    }

    /// A background subagent started or ended.
    #[allow(clippy::too_many_arguments)]
    fn child_moved(
        &mut self,
        kind: &str,
        call: &str,
        index: usize,
        id: &str,
        run: u64,
        title: &str,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        match kind {
            "subagent.start" => {
                // A Stop was for the run before.
                self.stopping.remove(id);
                self.keep_child(BackgroundChild {
                    subagent_id: id.to_string(),
                    call: call.to_string(),
                    index,
                    title: title.to_string(),
                    started_ms: now_ms,
                    run,
                })
            }
            "subagent.complete" => {
                let ended = self.children_ended.entry(id.to_string()).or_default();
                *ended = run.max(*ended);
                self.children.retain(|child| child.subagent_id != id || child.run > run);
                self.stopping.remove(id);
            }
            _ => return,
        }
        cx.notify();
    }

    /// The Stop of the line under the conversation.
    pub fn stop_child(&mut self, id: &str, cx: &mut Context<Self>) {
        let child = self.children.iter().find(|child| child.subagent_id == id);
        let Some((call, index)) = child.map(|child| (child.call.clone(), child.index)) else {
            return;
        };
        let known = self.subagents.find(&call, index, Some(id)).filter(|known| {
            let child = self.subagents.get(*known);
            child.is_some_and(|child| {
                child.task.id.as_deref() == Some(id) && child.task.status == Status::Running
            })
        });
        match known {
            Some(known) => self.stop_subagent(known, cx),
            None => self.send_stop(id.to_string(), None, cx),
        }
    }

    // --- what a subagent asks the user (CP11.22) ----------------------------------------------

    /// Whether subagent `task` of the call `call` waits for the user.
    pub fn asks_of(&self, call: &str, task: usize) -> bool {
        self.waiting.iter().any(|request| {
            let asker = request.asker.as_ref();
            asker.is_some_and(|a| a.call.as_deref() == Some(call) && a.index == task)
        })
    }

    /// What the thread's subagents ask the user, oldest first.
    pub fn subagent_requests(&self) -> impl Iterator<Item = &Request> {
        self.waiting.iter().filter(|request| request.asker.is_some())
    }

    /// Whether the subagent `id` waits for the user.
    pub fn child_asks(&self, id: ChildId) -> bool {
        // An ended one waits for nothing, and another call may have had its id.
        let running = |child: &Child| child.task.status == Status::Running;
        self.subagents.get(id).is_some_and(running)
            && self.subagents.call(id.call).is_some_and(|call| self.asks_of(&call.call, id.task))
    }

    /// The requests of the subagent `id`, and of no other, oldest first: they name it by the core's
    /// own id, which no two subagents share.
    pub fn child_requests(&self, id: ChildId) -> Vec<Request> {
        let Some(subagent) = self.running_child(id) else {
            return Vec::new();
        };
        let its = |r: &&Request| r.asker.as_ref().is_some_and(|asker| asker.id == subagent);
        self.waiting.iter().filter(its).cloned().collect()
    }

    /// The core's id of the subagent `id` while it runs.
    pub fn running_child(&self, id: ChildId) -> Option<&str> {
        let task = &self.subagents.get(id)?.task;
        task.id.as_deref().filter(|_| task.status == Status::Running)
    }

    /// Whether the subagent `id` can be written to: it runs, or goes on with a message after its end
    /// (CP12.3). `None` while its log, which says whether it can, is not read.
    pub fn takes_messages(&self, id: ChildId) -> Option<bool> {
        let Child { task, run } = self.subagents.get(id)?;
        match task.status {
            // Not yet when the core has not started it.
            Status::Running => Some(task.id.is_some()),
            _ => run.can_go_on(),
        }
    }

    /// The core's id of the subagent `id`, also of one that has ended: from its log then.
    pub fn child_name(&self, id: ChildId) -> Option<&str> {
        let child = self.subagents.get(id)?;
        let kept = Some(child.run.log.id.as_str()).filter(|id| !id.is_empty());
        child.task.id.as_deref().or(kept)
    }

    /// The edit (`write_file`, `patch` of `path`) that the subagent `asker` waits to make, as its
    /// own log has it. None when it makes two such edits at once: the request does not say which of
    /// them it is, and the user must not be shown the other one's change.
    pub fn pending_child_edit(&self, asker: &Asker, tool: &str, path: &str) -> Option<PendingEdit> {
        let id = self.subagents.find(asker.call.as_deref()?, asker.index, Some(&asker.id))?;
        let run = &self.subagents.get(id)?.run;
        let mut edits = run.log.steps.iter().filter_map(|step| match step {
            Step::Tool(step)
                if step.result.is_none()
                    && step.name == tool
                    && step.args.get("path").and_then(Value::as_str) == Some(path) =>
            {
                Some(step)
            }
            _ => None,
        });
        let step = edits.next()?;
        edits.next().is_none().then(|| PendingEdit {
            card: ToolCard::started(&step.name, &step.args),
            cut: step.cut,
        })
    }

    // --- reading a log ------------------------------------------------------------------------

    /// Reads the logs that are needed without a click: of the subagents that run (the thread was
    /// opened meanwhile), of a call its stopped turn left without a result, of those sent to the
    /// background, whose call's result does not say what became of them, and of the one on screen.
    fn read_runs(&mut self, cx: &mut Context<Self>) {
        let shown = self.subagents.open();
        let unread: Vec<ChildId> = self
            .subagents
            .newest()
            .filter(|(id, call, child)| {
                let open = call.resultless || child.task.status == Status::Running;
                let wanted = open || child.task.background || shown == Some(*id);
                wanted && child.run.known() == Known::No
            })
            .map(|(id, ..)| id)
            .collect();
        for id in unread {
            self.with_run(id, cx, |_, run, _, _| run.want());
            self.read_run(id, cx);
        }
    }

    /// Reads the log of a subagent in the background (it waits for it already).
    fn read_run(&mut self, id: ChildId, cx: &mut Context<Self>) {
        let Some(call) = self.subagents.call(id.call).map(|call| call.call.clone()) else {
            return;
        };
        let (backend, session, task) = (self.backend.clone(), self.session.clone(), id.task);
        cx.spawn(async move |this, cx| {
            let log = cx
                .background_spawn(async move { backend.subagent_log(&session, &call, task) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let resultless = this.subagents.call(id.call).is_some_and(|call| call.resultless);
                let live = this.live.is_some();
                let open = this.subagents.open() == Some(id);
                let next = this.with_run(id, cx, |task, run, key, cx| {
                    let next = run.arrived(log);
                    if next == Next::Draw {
                        run.tell(task, resultless, live);
                        if open {
                            run.fit(task, key, cx);
                        }
                    }
                    next
                });
                match next {
                    Some(Next::Draw) => this.line_changed(id.call, cx),
                    Some(Next::Read) => this.read_run(id, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    // --- its timeline -------------------------------------------------------------------------

    /// The user changed what the panel shows of a subagent.
    fn pane_changed(&self, cx: &mut Context<Self>) {
        cx.emit(ThreadEvent::Subagents);
    }

    /// Folds or unfolds the subagent's task.
    pub fn toggle_task(&mut self, id: ChildId, cx: &mut Context<Self>) {
        self.with_run(id, cx, |_, run, _, _| {
            run.task_open = !run.task_open;
            // The reader is at the top of the timeline, where it is.
            run.away.store(true, Ordering::Relaxed);
        });
        self.pane_changed(cx);
    }

    /// Shows the steps before the newest ones.
    pub fn show_earlier(&mut self, id: ChildId, cx: &mut Context<Self>) {
        self.with_run(id, cx, |task, run, key, cx| {
            run.all = true;
            // The reader goes on from the top of what was shown.
            run.away.store(true, Ordering::Relaxed);
            run.fit(task, key, cx);
        });
        self.pane_changed(cx);
    }

    /// Opens or closes the thinking row `thought` of a subagent's timeline.
    pub fn toggle_thought(&mut self, id: ChildId, thought: u64, cx: &mut Context<Self>) {
        self.with_run(id, cx, |_, run, _, cx| run.toggle_thought(thought, cx));
        self.pane_changed(cx);
    }

    /// All of it as text ("Copy all").
    pub fn subtask_text(&self, id: ChildId) -> Option<String> {
        let child = self.subagents.get(id)?;
        Some(child.run.plain_text(&child.task))
    }

    /// A selection started in a subagent's timeline: nothing moves away under the pointer.
    pub fn hold_timeline(&mut self, id: ChildId, cx: &mut Context<Self>) {
        self.with_run(id, cx, |_, run, _, _| run.away.store(true, Ordering::Relaxed));
    }

    /// The call `entry` in the timeline on screen.
    pub(super) fn nested(&self, entry: u64) -> Option<&ToolEntry> {
        let child = self.subagents.get(self.subagents.open()?)?;
        child.run.rows.iter().find_map(|row| match &row.kind {
            ChildKind::Tool(nested) if nested.key == entry => Some(nested.as_ref()),
            _ => None,
        })
    }

    /// The scroll of the timeline on screen.
    pub(in crate::thread) fn nested_scroll(&self) -> Option<gpui_kit::ScrollHandle> {
        Some(self.subagents.get(self.subagents.open()?)?.run.scroll.clone())
    }

    /// Changes the call `entry` of the timeline on screen, which stays where the reader has it;
    /// whether there is one.
    pub(super) fn with_nested(
        &mut self,
        entry: u64,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut ToolEntry),
    ) -> bool {
        let Some(open) = self.subagents.open() else {
            return false;
        };
        let found = self.with_run(open, cx, |_, run, _, _| {
            let nested = run.rows.iter_mut().find_map(|row| match &mut row.kind {
                ChildKind::Tool(nested) if nested.key == entry => Some(nested),
                _ => None,
            })?;
            f(nested);
            run.away.store(true, Ordering::Relaxed);
            Some(())
        });
        let found = found.flatten().is_some();
        if found {
            self.pane_changed(cx);
        }
        found
    }

    // --- stop and message ---------------------------------------------------------------------

    /// Stops the subagent; its parent's turn goes on. Its end arrives as an event.
    pub fn stop_subagent(&mut self, id: ChildId, cx: &mut Context<Self>) {
        let subagent = self.with_run(id, cx, |task, run, _, _| {
            let running = task.status == Status::Running && !run.stopping;
            let subagent = task.id.clone().filter(|_| running)?;
            run.stopping = true;
            Some(subagent)
        });
        if let Some(Some(subagent)) = subagent {
            self.send_stop(subagent, Some(id), cx);
        }
    }

    /// Asks the core to stop the subagent `id`, which is `child` here.
    fn send_stop(&mut self, id: String, child: Option<ChildId>, cx: &mut Context<Self>) {
        if !self.stopping.insert(id.clone()) {
            return;
        }
        self.pane_changed(cx);
        cx.notify();
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let running = {
                let id = id.clone();
                cx.background_spawn(async move { backend.stop_subagent(&session, &id) })
                    .await
            };
            if !running {
                // It ended by itself first; should that end be lost, Stop can be asked for again.
                let _ = this.update(cx, |this, cx| {
                    this.stopping.remove(&id);
                    if let Some(child) = child {
                        this.with_run(child, cx, |_, run, _, _| run.stopping = false);
                    }
                    this.pane_changed(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The user's message to the subagent is on its way: it shows at the end of the timeline until
    /// the subagent's log has it.
    pub fn message_sent(&mut self, id: ChildId, text: &str, cx: &mut Context<Self>) {
        self.with_run(id, cx, |task, run, _, _| {
            run.send(text, task.status != Status::Running);
            // The writer sees it go, wherever the timeline was scrolled to.
            run.away.store(false, Ordering::Relaxed);
        });
        self.pane_changed(cx);
    }

    /// The core's answer to the message `text` of [`Self::message_sent`].
    pub fn message_answered(
        &mut self,
        id: ChildId,
        text: &str,
        answer: &Messaged,
        cx: &mut Context<Self>,
    ) {
        self.with_run(id, cx, |task, run, _, _| {
            let stays = match answer {
                // One that has ended since has read it, or never will.
                Messaged::Steered(_) => task.status == Status::Running,
                Messaged::Started => true,
                Messaged::Refused(_) => false,
            };
            run.answered(text, stays);
        });
        self.pane_changed(cx);
    }
}
