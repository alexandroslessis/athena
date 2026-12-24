//! The thread's background commands (CP11.24): what the core says of each, told to the card of the
//! `terminal(background=true)` call that started it and listed in the strip above the composer
//! (`composer/background.rs`). The strip's jump to a card, and that of the row that says the agent
//! was told of a job's end (CP11.25), are here too, for the thread's background subagents as well.
//!
//! They are read in the background when the thread's rows are (`Backend::background_processes`:
//! the running ones, the ended ones and what is kept of earlier runs), and each
//! `CoreEvent::ProcessChanged` brings one up to date, at most twice a second a process. A card is
//! found by the process id its call's result names, else (the result has not come yet) by the
//! call's own id and command: some providers use an id again. News for a card older than what it
//! has is ignored.
//!
//! A card whose process runs is open on its output, as a running command's is, until the user
//! closes it. The group's "Working for" counts its calls alone, not what they left running.

use std::collections::HashSet;
use std::sync::Arc;

use athena_core::delegation::{ProcessSnapshot, ProcessState};
use athena_tools::background_results::{FinishedJob, JobKind};
use gpui_kit::{AppContext as _, Context};

use super::{JUMP_PAGES_MAX, Load, RowKind, ThreadModel};
use crate::thread::cards;
use crate::thread::work::ToolEntry;

/// The background job a jump goes to the card of.
#[derive(Clone, Debug, PartialEq)]
pub enum JobCard {
    /// A process, by its id.
    Process(String),
    /// A subagent: its call, and its place there.
    Subagent { call: String, index: usize },
}

impl JobCard {
    /// The card of a job the agent was told of; none stands for a command a script started.
    pub fn of(job: &FinishedJob) -> Option<Self> {
        let call = job.call_id.clone()?;
        Some(match job.kind {
            JobKind::Process => JobCard::Process(job.id.clone()),
            JobKind::Subagent => JobCard::Subagent {
                call,
                index: job.index,
            },
        })
    }
}

/// The card a jump waits for, and how many older pages it read.
pub(super) struct Seek {
    pub card: JobCard,
    pub pages: u32,
}

/// A card to bring into view in its group's list. GPUI scrolls a list to one of its children by
/// where the list stood in the last frame, and drops the wish when it was not drawn yet: it waits
/// for `frames` of them.
pub(super) struct Placing {
    row: u64,
    entry: u64,
    frames: u8,
}

/// Whether `entry`'s result has not come yet and its call is the one that started `process`.
fn awaits(entry: &ToolEntry, process: &ProcessSnapshot) -> bool {
    process.call_id.as_deref() == Some(entry.call_id.as_str())
        && entry.card.awaits_process(&process.command)
}

fn newer(had: &ProcessSnapshot, now: &ProcessSnapshot) -> bool {
    now.seq > had.seq || (had.state == ProcessState::Closed && now.state == ProcessState::Running)
}

impl ThreadModel {
    /// The thread's background commands, oldest first.
    pub fn processes(&self) -> &[Arc<ProcessSnapshot>] {
        &self.processes
    }

    /// Those that still run.
    pub fn running_processes(&self) -> impl Iterator<Item = &Arc<ProcessSnapshot>> {
        self.processes
            .iter()
            .filter(|p| p.state == ProcessState::Running)
    }

    /// Whether the process was told to stop and has not ended yet.
    pub fn is_stopping(&self, id: &str) -> bool {
        self.stopping.contains(id)
    }

    /// Reads the thread's background commands in the background.
    pub(super) fn read_processes(&mut self, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { backend.background_processes(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                for process in found {
                    this.keep_process(Arc::new(process));
                }
                this.bind_processes(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts `process` in the list, unless the list has newer news of it; whether it did.
    fn keep_process(&mut self, process: Arc<ProcessSnapshot>) -> bool {
        if process.state != ProcessState::Running {
            self.stopping.remove(&process.id);
        }
        match self.processes.iter_mut().find(|had| had.id == process.id) {
            Some(had) if newer(had, &process) => *had = process,
            Some(_) => return false,
            None => {
                let at = self.processes.partition_point(|had| {
                    (had.started_ms, &had.id) <= (process.started_ms, &process.id)
                });
                self.processes.insert(at, process);
            }
        }
        true
    }

    /// The core's news of one of the thread's background commands.
    pub(super) fn process_changed(
        &mut self,
        process: &Arc<ProcessSnapshot>,
        cx: &mut Context<Self>,
    ) {
        if !self.keep_process(process.clone()) {
            return;
        }
        let found = self.card_of_process(process).or_else(|| {
            // Its call was given another id after it went out.
            let call = process.call_id.as_deref()?;
            self.renamed_call(call, |entry| entry.card.awaits_process(&process.command))?;
            self.card_of_process(process)
        });
        if let Some((ix, key)) = found
            && let RowKind::Work(group) = &mut self.rows[ix].kind
        {
            let open = group.open;
            let measure = group.entry_mut(key).is_some_and(|entry| {
                let was_open = entry.shown_open();
                entry.card.set_process(process.clone())
                    && (was_open || entry.shown_open() || !open)
            });
            if measure {
                self.remeasure(ix, cx);
            }
        }
        cx.notify();
    }

    /// Tells every card of a background command where it is (the rows were just built).
    pub(super) fn bind_processes(&mut self, cx: &mut Context<Self>) {
        if self.processes.is_empty() {
            return;
        }
        let named: HashSet<String> = self
            .rows
            .iter()
            .filter_map(|row| match &row.kind {
                RowKind::Work(group) => Some(&group.entries),
                _ => None,
            })
            .flatten()
            .filter_map(|entry| entry.card.process_id.clone())
            .collect();
        let mut measure = Vec::new();
        for (ix, row) in self.rows.iter_mut().enumerate() {
            let RowKind::Work(group) = &mut row.kind else {
                continue;
            };
            for entry in &mut group.entries {
                if !entry.card.is_background() {
                    continue;
                }
                let found = self
                    .processes
                    .iter()
                    .rev()
                    .find(|p| match &entry.card.process_id {
                        Some(id) => *id == p.id,
                        None => !named.contains(&p.id) && awaits(entry, p),
                    });
                if let Some(process) = found
                    && entry.card.set_process(process.clone())
                {
                    measure.push(ix);
                }
            }
        }
        measure.dedup();
        for ix in measure {
            self.remeasure(ix, cx);
        }
    }

    /// Stop, on a card or in the strip.
    pub fn stop_process(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.running_processes().any(|p| p.id == id) || !self.stopping.insert(id.to_string()) {
            return;
        }
        let (backend, session, id) = (self.backend.clone(), self.session.clone(), id.to_string());
        cx.spawn(async move |this, cx| {
            let ended = {
                let id = id.clone();
                cx.background_spawn(async move { backend.kill_process(&session, &id) })
                    .await
            };
            // Stopped: the core's event says so. It still runs, or is not the thread's any more:
            // Stop can be pressed again, over what there is.
            if !ended {
                let _ = this.update(cx, |this, cx| {
                    this.stopping.remove(&id);
                    this.read_processes(cx);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// The row's index and the entry key of the loaded card of `process`: the one whose result
    /// named it, else the newest that waits for one of its call and command.
    fn card_of_process(&self, process: &ProcessSnapshot) -> Option<(usize, u64)> {
        self.find_entry(|entry| entry.card.process_id.as_deref() == Some(process.id.as_str()))
            .or_else(|| self.find_entry(|entry| awaits(entry, process)))
    }

    /// The newest loaded call that `is` holds for: its row's index and its key.
    pub(super) fn find_entry(&self, is: impl Fn(&ToolEntry) -> bool) -> Option<(usize, u64)> {
        self.rows.iter().enumerate().rev().find_map(|(ix, row)| {
            let RowKind::Work(group) = &row.kind else {
                return None;
            };
            let entry = group.entries.iter().rfind(|entry| is(entry))?;
            Some((ix, entry.key))
        })
    }

    /// The loaded card of a background job: its row's index, its entry's key and, for a subagent,
    /// its place among the call's.
    fn card_of_job(&self, card: &JobCard) -> Option<(usize, u64, Option<usize>)> {
        match card {
            JobCard::Process(id) => {
                let known = self.processes.iter().find(|p| p.id == *id);
                let (ix, entry) = known.and_then(|p| self.card_of_process(p)).or_else(|| {
                    // Nothing is kept of it any more: its call's result still names it.
                    self.find_entry(|entry| entry.card.process_id.as_deref() == Some(id.as_str()))
                })?;
                Some((ix, entry, None))
            }
            JobCard::Subagent { call, index } => {
                let (ix, entry) =
                    self.find_entry(|entry| entry.call_id == *call && entry.runs.len() > *index)?;
                Some((ix, entry, Some(*index)))
            }
        }
    }

    /// Opens the card of a background job and brings it into view, loading older pages until it is
    /// in. Nothing happens for a job that has none.
    pub fn show_job(&mut self, card: JobCard, cx: &mut Context<Self>) {
        self.seek = Some(Seek { card, pages: 0 });
        // It replaces a jump to a message.
        self.jump = None;
        self.find.pending = false;
        self.seek_job(cx);
    }

    /// One step of [`Self::show_job`].
    pub(super) fn seek_job(&mut self, cx: &mut Context<Self>) {
        let Some(seek) = &self.seek else {
            return;
        };
        let pages = seek.pages;
        if let Some((ix, entry, task)) = self.card_of_job(&seek.card) {
            self.seek = None;
            if let Some(task) = task {
                self.open_run(entry, task, cx);
            }
            self.open_card(ix, entry, cx);
            return;
        }
        if self.loading_older {
            // The page being read continues the search when it lands.
            return;
        }
        let of_script = match &seek.card {
            JobCard::Process(id) => {
                let known = self.processes.iter().find(|p| p.id == *id);
                known.is_some_and(|process| process.call_id.is_none())
            }
            JobCard::Subagent { .. } => false,
        };
        if of_script || !self.has_older() {
            self.seek = None;
            return;
        }
        if let Some(seek) = &mut self.seek {
            seek.pages += 1;
        }
        // Each page twice the last, as a jump to a message reads them.
        let limit = self.page_size << pages.min(JUMP_PAGES_MAX);
        self.loading_older = true;
        self.load_page_of(Some(self.start), Load::Older, limit, cx);
    }

    /// Opens the group and the card, and brings the row into view, and the card into view in the
    /// group's own list, which scrolls by itself.
    fn open_card(&mut self, ix: usize, entry: u64, cx: &mut Context<Self>) {
        let row = self.rows[ix].key;
        if let RowKind::Work(group) = &mut self.rows[ix].kind {
            group.open |= !group.is_single();
            if let Some(e) = group.entry_mut(entry) {
                e.open = true;
                e.card.prepare_open();
            }
            if group.calls().nth(1).is_some() {
                self.placing = Some(Placing {
                    row,
                    entry,
                    frames: 2,
                });
            }
        }
        self.toggled(ix, cx);
        self.scroll_to_row(row, cx);
    }

    /// Called as a frame of the timeline is drawn, for [`Self::open_card`]: brings the card into
    /// view in the group's list once the list stands where it will be. Whether it wants another
    /// frame.
    pub fn place_card(&mut self) -> bool {
        let Some(placing) = &mut self.placing else {
            return false;
        };
        if placing.frames > 0 {
            placing.frames -= 1;
            return true;
        }
        let (row, entry) = (placing.row, placing.entry);
        self.placing = None;
        if let Some(ix) = self.index_of(row)
            && let RowKind::Work(group) = &self.rows[ix].kind
            && let Some(child) = cards::list_child(group, entry)
        {
            group.scroll.scroll_to_item(child);
        }
        false
    }
}
