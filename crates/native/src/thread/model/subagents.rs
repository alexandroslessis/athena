//! The subagents of a `delegate_task` call, each a card in its thread (CP11.21): the core's events
//! find their card by the call they name, a card opened later reads its subagent's log, and Stop
//! and a message go to the core. What a card holds is [`ChildRun`].
//!
//! A card whose subagent waits for the user says so and leads to the composer's drawer, where the
//! question is ([`ThreadEvent::ShowAsk`], CP11.22).
//!
//! The cost: a subagent's steps come in batches, about ten a second. A closed card adds one to its
//! log and draws nothing; an open one brings the rows the batch names up to date and has only its
//! own timeline row measured again. Reading a log is a background task; its answer looks for the
//! card by the entry's key, as the thread may have been read again meanwhile.
//!
//! What comes in the wrong order or after the end changes nothing: a task that is not running takes
//! no event, a log takes a batch once and in its turn.
//!
//! **In the background** (`background: true`, CP11.25) subagents run on after their call and their
//! turn, so their events find a card with no turn running, also one read back from the store
//! ([`ThreadModel::card_of`]), whose log says whether they still run. The strip above the composer
//! lists them ([`ThreadModel::background_children`]) whether or not their cards are loaded: from
//! the core when the thread opens, then by their events.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use athena_core::Asker;
use athena_core::delegation::{BackgroundChild, Step, SubagentSteps};
use gpui_kit::{
    AppContext as _, Context, Window,
    component::input::{InputEvent, InputState},
};
use serde_json::Value;

use super::{RowKind, ThreadEvent, ThreadModel};
use crate::thread::retry::RequestRetry;
use crate::thread::subagent::{ChildRun, MessageField, Next};
use crate::thread::tools::{Detail, Status, SubTool, Subtask, ToolCard};
use crate::thread::work::ToolEntry;

/// Tells the cards of a `delegate_task` call which of its subagents have ended, and lets go of the
/// rows of those that close with it.
pub(super) fn end_runs(
    entry: &mut ToolEntry,
    now_ms: i64,
    key: &mut u64,
    cx: &mut Context<ThreadModel>,
) {
    entry.fit_runs();
    let Detail::Delegate(tasks) = &entry.card.detail else {
        return;
    };
    for (task, run) in tasks.iter().zip(&mut entry.runs) {
        if run.end(task, now_ms, cx) || run.shown(task) {
            run.fit(task, key, cx);
        }
    }
}

/// Whether `entry` is a delegation none of whose subagents is known yet.
pub(super) fn has_none_yet(entry: &ToolEntry) -> bool {
    matches!(&entry.card.detail, Detail::Delegate(tasks)
        if tasks.iter().all(|t| t.id.is_none() && t.status == Status::Running))
}

/// The edit an approval is about.
pub struct PendingEdit {
    pub card: ToolCard,
    /// The card does not hold all of the change (a subagent's log shortens what is long).
    pub cut: bool,
}

impl ThreadModel {
    /// Changes task `task` of the call `entry` and its card; the index of their row, and what `f`
    /// says. `None` when the call is gone or is no delegation.
    fn with_run<R>(
        &mut self,
        entry: u64,
        task: usize,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Subtask, &mut ChildRun, &mut u64, &mut Context<Self>) -> R,
    ) -> Option<(usize, R)> {
        let mut key = self.next_key;
        let (ix, entry) = self.rows.iter_mut().enumerate().rev().find_map(|(ix, row)| {
            let RowKind::Work(group) = &mut row.kind else {
                return None;
            };
            Some((ix, group.entry_mut(entry)?))
        })?;
        let Detail::Delegate(tasks) = &mut entry.card.detail else {
            return None;
        };
        let out = f(tasks.get_mut(task)?, entry.runs.get_mut(task)?, &mut key, cx);
        self.next_key = key;
        Some((ix, out))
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
        // A `/bg` run names no call: it has no card.
        let Some(call) = payload.get("tool_call_id").and_then(Value::as_str) else {
            return;
        };
        let index = payload.get("task_index").and_then(Value::as_u64);
        let task = index.unwrap_or_default() as usize;
        let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
        let count = payload.get("tool_count").and_then(Value::as_u64);
        let background = payload.get("background") == Some(&Value::Bool(true));
        if background {
            self.child_moved(kind, call, task, text("subagent_id"), text("goal"), now_ms, cx);
        }
        let mut entry = self.card_of(call, task, text("subagent_id"));
        if entry.is_none() && kind == "subagent.start" {
            entry = self.renamed_call(call, has_none_yet);
        }
        let Some(entry) = entry else {
            return;
        };
        let changed = self.with_run(entry, task, cx, |task, run, key, cx| {
            // One of a call whose turn was stopped before the call had its result: here it runs.
            let starts = kind == "subagent.start" && background && task.id.is_none();
            if !run.listens(task) && !starts {
                return false;
            }
            match kind {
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
                    run.begin(call, index.unwrap_or_default() as usize, task, now_ms);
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
                    run.end(task, now_ms, cx);
                    run.fit(task, key, cx);
                }
                _ => return false,
            }
            true
        });
        if let Some((ix, true)) = changed {
            self.remeasure(ix, cx);
            cx.notify();
        }
    }

    /// The entry of the call whose task `index` is the subagent `id`: that subagent's own card,
    /// else the running turn's call of that id, else a stored one (a background subagent of an
    /// earlier turn, whose card may not know it yet).
    fn card_of(&self, call: &str, index: usize, id: &str) -> Option<u64> {
        let its_own = |entry: &ToolEntry| {
            entry.call_id == call
                && matches!(&entry.card.detail, Detail::Delegate(tasks)
                    if tasks.get(index).is_some_and(|task| task.id.as_deref() == Some(id)))
        };
        self.find_entry(its_own)
            .or_else(|| self.entry_of(call))
            .or_else(|| self.find_entry(|entry| entry.call_id == call && !entry.runs.is_empty()))
            .map(|(_, entry)| entry)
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
        self.live.as_mut()?.tools.insert(call.to_string(), row);
        Some(key)
    }

    /// What a subagent did since the last batch.
    pub(super) fn subagent_steps(&mut self, steps: &Arc<SubagentSteps>, cx: &mut Context<Self>) {
        let Some(entry) = self.card_of(&steps.call, steps.index, &steps.id) else {
            return;
        };
        let next = self.with_run(entry, steps.index, cx, |task, run, key, cx| {
            if !run.listens(task) {
                return Next::Nothing;
            }
            let next = run.take(steps);
            if next != Next::Draw || !run.shown(task) {
                return match next {
                    Next::Read => Next::Read,
                    _ => Next::Nothing,
                };
            }
            run.follow(steps, key, cx);
            Next::Draw
        });
        match next {
            Some((ix, Next::Draw)) => {
                self.remeasure(ix, cx);
                cx.notify();
            }
            Some((_, Next::Read)) => self.read_run(entry, steps.index, cx),
            // A closed card draws nothing, but the drawer may wait for the edit it asks about.
            Some(_) if self.asks_of(&steps.call, steps.index).is_some() => cx.notify(),
            _ => {}
        }
    }

    // --- in the background (CP11.25) ----------------------------------------------------------

    /// The thread's subagents that run in the background, oldest first.
    pub fn background_children(&self) -> &[BackgroundChild] {
        &self.children
    }

    /// Reads which of the thread's subagents run in the background.
    pub(super) fn read_children(&mut self, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { backend.background_subagents(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                for child in found {
                    this.keep_child(child);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn keep_child(&mut self, child: BackgroundChild) {
        let had = |c: &BackgroundChild| c.subagent_id == child.subagent_id;
        if self.children_ended.contains(&child.subagent_id) || self.children.iter().any(had) {
            return;
        }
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
        goal: &str,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        match kind {
            "subagent.start" => self.keep_child(BackgroundChild {
                subagent_id: id.to_string(),
                call: call.to_string(),
                index,
                goal: goal.to_string(),
                started_ms: now_ms,
            }),
            "subagent.complete" => {
                self.children_ended.insert(id.to_string());
                self.children.retain(|child| child.subagent_id != id);
                self.stopping.remove(id);
            }
            _ => return,
        }
        cx.notify();
    }

    /// The strip's Stop: its card's, when that is loaded.
    pub fn stop_child(&mut self, id: &str, cx: &mut Context<Self>) {
        let child = self.children.iter().find(|child| child.subagent_id == id);
        let Some((call, index)) = child.map(|child| (child.call.clone(), child.index)) else {
            return;
        };
        match self.card_of(&call, index, id) {
            Some(entry) => self.stop_subagent(entry, index, cx),
            None => self.send_stop(id.to_string(), None, cx),
        }
    }

    /// Opens the card of a call's subagent, as a click on its line does.
    pub(super) fn open_run(&mut self, entry: u64, task: usize, cx: &mut Context<Self>) {
        let read = self.with_run(entry, task, cx, |task, run, key, cx| {
            run.open = true;
            run.fit(task, key, cx);
            run.want()
        });
        if let Some((_, true)) = read {
            self.read_run(entry, task, cx);
        }
    }

    // --- what a subagent asks the user (CP11.22) ----------------------------------------------

    /// The request that subagent `task` of the call `call` waits on (its oldest).
    pub fn asks_of(&self, call: &str, task: usize) -> Option<&str> {
        self.waiting.iter().find_map(|(prompt, asker)| {
            let asker = asker.as_ref()?;
            (asker.call.as_deref() == Some(call) && asker.index == task).then_some(prompt.as_str())
        })
    }

    /// The timeline rows with a card that waits for the user, by the card.
    pub(super) fn asking_rows(&self) -> Vec<(u64, usize)> {
        let mut rows = Vec::new();
        for asker in self.waiting.iter().filter_map(|(_, asker)| asker.as_ref()) {
            let row = asker.call.as_deref().and_then(|call| self.delegation_of(call));
            if let Some((row, _)) = row
                && !rows.contains(&(row, asker.index))
            {
                rows.push((row, asker.index));
            }
        }
        rows
    }

    /// The row and the entry of the call `call`, running or not.
    fn delegation_of(&self, call: &str) -> Option<(u64, &ToolEntry)> {
        self.rows.iter().rev().find_map(|row| match &row.kind {
            RowKind::Work(group) => {
                let entry = group.entries.iter().rfind(|e| e.call_id == call)?;
                Some((row.key, entry))
            }
            _ => None,
        })
    }

    /// Measures again the rows whose cards gained or lost their "Waiting for you" line.
    pub(super) fn asking_moved(&self, before: Vec<(u64, usize)>, cx: &mut Context<Self>) {
        let after = self.asking_rows();
        let changed = before
            .iter()
            .filter(|row| !after.contains(row))
            .chain(after.iter().filter(|row| !before.contains(row)));
        for (row, _) in changed {
            if let Some(ix) = self.index_of(*row) {
                self.remeasure(ix, cx);
            }
        }
    }

    /// The card's "Waiting for you" was clicked: the drawer goes to its request.
    pub fn show_ask(&mut self, entry: u64, task: usize, cx: &mut Context<Self>) {
        let call = self.rows.iter().rev().find_map(|row| match &row.kind {
            RowKind::Work(group) => Some(&group.entry(entry)?.call_id),
            _ => None,
        });
        let prompt = call.and_then(|call| self.asks_of(call, task));
        if let Some(prompt) = prompt.map(str::to_string) {
            cx.emit(ThreadEvent::ShowAsk(prompt));
        }
    }

    /// The edit (`write_file`, `patch` of `path`) that the subagent `asker` waits to make, as its
    /// own log has it. None when it makes two such edits at once: the request does not say which of
    /// them it is, and the user must not be shown the other one's change.
    pub fn pending_child_edit(&self, asker: &Asker, tool: &str, path: &str) -> Option<PendingEdit> {
        let (_, entry) = self.delegation_of(asker.call.as_deref()?)?;
        let run = entry.runs.get(asker.index)?;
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

    /// Reads the logs that the screen needs without a click: of the subagents that run (the thread
    /// was opened meanwhile), of a call its stopped turn left without a result, and of those sent
    /// to the background, whose call's result does not say what became of them.
    pub(super) fn read_runs(&mut self, cx: &mut Context<Self>) {
        let mut unread = Vec::new();
        for row in &mut self.rows {
            let RowKind::Work(group) = &mut row.kind else {
                continue;
            };
            for entry in &mut group.entries {
                let open = entry.card.status == Status::Running || entry.card.without_result();
                let Detail::Delegate(tasks) = &entry.card.detail else {
                    continue;
                };
                for (task, run) in entry.runs.iter_mut().enumerate() {
                    if (open || tasks[task].background) && run.want() {
                        unread.push((entry.key, task));
                    }
                }
            }
        }
        for (entry, task) in unread {
            self.read_run(entry, task, cx);
        }
    }

    /// Reads the log of the call's subagent in the background (its card waits for it already).
    pub(super) fn read_run(&mut self, entry: u64, task: usize, cx: &mut Context<Self>) {
        let call = self.rows.iter().rev().find_map(|row| match &row.kind {
            RowKind::Work(group) => Some(group.entry(entry)?.call_id.clone()),
            _ => None,
        });
        let Some(call) = call else {
            return;
        };
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let log = cx
                .background_spawn(async move { backend.subagent_log(&session, &call, task) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let resultless = this.rows.iter().rev().find_map(|row| match &row.kind {
                    RowKind::Work(group) => Some(group.entry(entry)?.card.without_result()),
                    _ => None,
                });
                let next = this.with_run(entry, task, cx, |task, run, key, cx| {
                    let next = run.arrived(log);
                    if next == Next::Draw {
                        run.tell(task, resultless == Some(true));
                        run.fit(task, key, cx);
                    }
                    next
                });
                match next {
                    Some((ix, Next::Draw)) => {
                        this.remeasure(ix, cx);
                        cx.notify();
                    }
                    Some((_, Next::Read)) => this.read_run(entry, task, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    // --- the card -----------------------------------------------------------------------------

    /// Opens or closes a subagent's card. `key`: its timeline row's.
    pub fn toggle_subtask(&mut self, key: u64, entry: u64, task: usize, cx: &mut Context<Self>) {
        let read = self.with_run(entry, task, cx, |task, run, key, cx| {
            if run.shown(task) {
                run.open = false;
                run.closed_live = true;
            } else {
                run.open = true;
            }
            run.fit(task, key, cx);
            run.open && run.want()
        });
        if let Some((_, true)) = read {
            self.read_run(entry, task, cx);
        }
        self.card_changed(key, cx);
    }

    /// The user changed what the row `key` shows: it stays where it is, and is measured again.
    fn card_changed(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some(ix) = self.index_of(key) {
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Shows the steps before the newest ones.
    pub fn show_earlier(&mut self, key: u64, entry: u64, task: usize, cx: &mut Context<Self>) {
        self.with_run(entry, task, cx, |task, run, key, cx| {
            run.all = true;
            // The reader goes on from the top of what was shown.
            run.away.store(true, Ordering::Relaxed);
            run.fit(task, key, cx);
        });
        self.card_changed(key, cx);
    }

    /// Opens or closes the thinking row `thought` of a subagent's card.
    pub fn toggle_thought(
        &mut self,
        key: u64,
        entry: u64,
        task: usize,
        thought: u64,
        cx: &mut Context<Self>,
    ) {
        self.with_run(entry, task, cx, |_, run, _, cx| run.toggle_thought(thought, cx));
        self.card_changed(key, cx);
    }

    /// The card's text ("Copy all").
    pub fn subtask_text(&self, key: u64, entry: u64, task: usize) -> Option<String> {
        let RowKind::Work(group) = &self.rows[self.index_of(key)?].kind else {
            return None;
        };
        let entry = group.entry(entry)?;
        let Detail::Delegate(tasks) = &entry.card.detail else {
            return None;
        };
        Some(entry.runs.get(task)?.plain_text(tasks.get(task)?))
    }

    /// A selection started in a subagent's card: nothing moves away under the pointer.
    pub fn card_selected(&mut self, entry: u64, task: usize, cx: &mut Context<Self>) {
        self.selection_started(entry, cx);
        self.with_run(entry, task, cx, |_, run, _, _| run.away.store(true, Ordering::Relaxed));
    }

    /// A reader opened or selected something inside a subagent's card: the card's timeline stays
    /// where they have it.
    pub(super) fn hold_card_of(&self, nested: u64) {
        for row in self.rows.iter().rev() {
            let RowKind::Work(group) = &row.kind else {
                continue;
            };
            for run in group.entries.iter().flat_map(|entry| &entry.runs) {
                if run.rows.iter().any(|row| row.key == nested) {
                    run.away.store(true, Ordering::Relaxed);
                    return;
                }
            }
        }
    }

    // --- stop and message ---------------------------------------------------------------------

    /// Stops the subagent; its parent's turn goes on. Its end arrives as an event.
    pub fn stop_subagent(&mut self, entry: u64, task: usize, cx: &mut Context<Self>) {
        let id = self.with_run(entry, task, cx, |task, run, _, _| {
            let id = task.id.clone().filter(|_| !run.stopping)?;
            run.stopping = true;
            Some(id)
        });
        if let Some((_, Some(id))) = id {
            self.send_stop(id, Some((entry, task)), cx);
        }
    }

    /// Asks the core to stop the subagent `id`, whose loaded card is `card`.
    fn send_stop(&mut self, id: String, card: Option<(u64, usize)>, cx: &mut Context<Self>) {
        if !self.stopping.insert(id.clone()) {
            return;
        }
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
                    if let Some((entry, task)) = card {
                        this.with_run(entry, task, cx, |_, run, _, _| run.stopping = false);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Opens the field that gives the subagent a message, with the keyboard in it.
    pub fn open_message(
        &mut self,
        key: u64,
        entry: u64,
        task: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder("It reads this after its next tool results")
        });
        let subscription =
            cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.send_message(key, entry, task, window, cx);
                }
            });
        self.with_run(entry, task, cx, |_, run, _, cx| {
            let field = run.message.get_or_insert(MessageField {
                input,
                _subscription: subscription,
            });
            field.input.update(cx, |input, cx| input.focus(window, cx));
        });
        self.card_changed(key, cx);
    }

    /// Puts `text` in the field ([`crate::dev_send`]).
    pub fn write_message(
        &mut self,
        entry: u64,
        task: usize,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.with_run(entry, task, cx, |_, run, _, cx| {
            if let Some(field) = &run.message {
                field.input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
        });
    }

    /// A message on its way, for the gallery.
    pub fn show_sent(&mut self, entry: u64, task: usize, text: &str, cx: &mut Context<Self>) {
        self.with_run(entry, task, cx, |_, run, _, _| run.sent.push(text.to_string().into()));
    }

    /// Closes the field; what was written in it goes.
    pub fn close_message(&mut self, key: u64, entry: u64, task: usize, cx: &mut Context<Self>) {
        self.with_run(entry, task, cx, |_, run, _, _| {
            run.message = None;
            run.not_taken = false;
        });
        self.card_changed(key, cx);
    }

    /// Sends the field's text to the subagent. Taken, it shows as waiting until the subagent reads
    /// it; not taken, the text stays in the field.
    pub fn send_message(
        &mut self,
        key: u64,
        entry: u64,
        task: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = self.with_run(entry, task, cx, |task, run, _, cx| {
            let field = run.message.as_ref()?;
            let text = field.input.read(cx).value().trim().to_string();
            if text.is_empty() || task.status != Status::Running {
                return None;
            }
            let id = task.id.clone()?;
            field.input.update(cx, |input, cx| {
                input.set_value("", window, cx);
                // The Send button had it.
                input.focus(window, cx);
            });
            run.sent.push(text.clone().into());
            run.not_taken = false;
            Some((id, text))
        });
        let Some((_, Some((id, text)))) = message else {
            return;
        };
        self.card_changed(key, cx);
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn_in(window, async move |this, cx| {
            let sent = text.clone();
            let taken = cx
                .background_spawn(async move { backend.message_subagent(&session, &id, &sent) })
                .await;
            if taken {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let back = this.with_run(entry, task, cx, |_, run, _, cx| {
                    run.sent.retain(|sent| sent.as_ref() != text);
                    let Some(field) = &run.message else {
                        return false;
                    };
                    run.not_taken = true;
                    field.input.update(cx, |input, cx| {
                        if input.value().is_empty() {
                            input.set_value(&text, window, cx);
                        }
                    });
                    true
                });
                match back {
                    Some((ix, true)) => this.remeasure(ix, cx),
                    // Its card closed with the subagent's end.
                    _ => {
                        this.push(
                            RowKind::Notice {
                                error: true,
                                text: format!(
                                    "The subagent had ended and did not get your message: {text}"
                                )
                                .into(),
                                compaction: false,
                            },
                            None,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
