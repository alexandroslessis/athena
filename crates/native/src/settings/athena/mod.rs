//! The Athena pages of the settings screen (CP7.2): Memory (the core files by their budget, each
//! repository's project entries, the archive; edit, delete, notes), Skills (search, on/off, one
//! skill with its files and curator record, pin, archive, restore, new, edit), Staging (every
//! write waiting for the user, its whole diff, apply and discard) and Review results (what the
//! reviews of this run reported, the learned skills, the skills history).
//!
//! It plugs into CP7.1's framework: [`pages`] makes each page as [`super::spec::GroupSpec`]s from
//! [`Athena`], what was read through [`super::api::SettingsApi`]; this module holds that state,
//! reads it on the background executor when a page is shown (again after every change, also a
//! refused one, and when a review or a curator run ends), and turns presses into
//! [`super::api::Op`]s. Nothing here calls the core.
//!
//! What a change reaches, as the pages say it: memory and the skills list are in the system prompt
//! a thread got when it started and are never rewritten mid-thread (ground rule 6); a skill that
//! is off or archived cannot be loaded from the next call.
//!
//! t3code has no such screens; they use its settings layout (`apps/web/src/components/settings/
//! settingsLayout.tsx`) and this app's cards' diff and markdown.

pub mod backend;
pub mod data;
pub mod diff;
pub mod fixture;
pub mod pages;
#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use crate::thread::diff::Diff;

use gpui_kit::{App, AppContext as _, Context, PathPromptOptions, Window};

use super::api::Op;
use super::spec::{Press, RowState};
use super::{Confirm, Section, SettingsEvent, SettingsView, Then};
use data::{
    AgentsPage, EntryRef, Learned, Overview, Read as Seen, SkillDetail, SkillsData, Staged,
};

/// The row of the skill folders group that says how a change of the list went.
const FOLDERS_ROW: &str = "skillfolders.about";
/// The row of the agent folders group that says how a change of the list went.
const AGENT_FOLDERS_ROW: &str = "agentfolders.about";

/// What the editor starts a new skill with.
pub const NEW_SKILL: &str = "---\nname: my-skill\ndescription: Use when ... (say when the agent should load it).\n---\n\n# My skill\n\nSteps.\n";

/// What is being written in the open editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Editing {
    Memory(EntryRef),
    /// A skill's SKILL.md, as it was when the editor opened.
    Skill { name: String, initial: String },
    NewSkill,
}

/// A text read on demand (a file, a note), control and hiding characters escaped when read:
/// `None` while it is being read.
pub type Text = Option<Result<String, String>>;

/// What the four pages hold.
#[derive(Debug, Default)]
pub struct Athena {
    pub memory: Option<Result<Overview, String>>,
    pub skills: Option<Result<SkillsData, String>>,
    pub agents: Option<Result<AgentsPage, String>>,
    pub staged: Option<Result<Vec<Staged>, String>>,
    pub learned: Option<Result<Learned, String>>,
    /// The skill shown instead of the list.
    pub open_skill: Option<String>,
    pub detail: Option<Result<SkillDetail, String>>,
    /// The open files of the open skill, by relative path.
    pub files: BTreeMap<String, Text>,
    /// How many entries a memory group shows, by group, once "Show more" was pressed.
    pub shown: BTreeMap<String, usize>,
    /// The open notes, by the entry's row id.
    pub notes: BTreeMap<String, Text>,
    /// The staged writes whose diff is shown, by row id.
    pub open_staged: BTreeSet<String>,
    /// The skills whose waiting changes are drawn together, by row id: those with two or more, and
    /// one that had until some were decided (its row says how that went).
    pub grouped: BTreeSet<String>,
    /// The first item was opened once (a list with one item shows it).
    opened_first: bool,
    /// The skills list's filter: `all`, `on`, `off` or `own`.
    pub filter: String,
    pub editing: Option<Editing>,
    /// The newest read asked of each page: an older answer is dropped.
    asks: HashMap<Section, u64>,
    detail_ask: u64,
    /// The app model's count of reviews and curator runs the pages were last read at.
    pub(super) revision: u64,
    /// The open staged items' diffs as drawn lines, by row id, with the text they were made from:
    /// the page is rebuilt on every redraw (a scroll, the caret's blink), a long diff is not
    /// parsed again each time.
    diffs: RefCell<HashMap<String, (String, Arc<Diff>)>>,
}

impl Athena {
    /// Works out [`Self::grouped`] for the list just read.
    fn regroup(&mut self) {
        let mut waiting: BTreeMap<String, usize> = BTreeMap::new();
        if let Some(Ok(items)) = &self.staged {
            for group in items.iter().filter_map(pages::staged_group) {
                *waiting.entry(group).or_default() += 1;
            }
        }
        self.grouped.retain(|id| waiting.contains_key(id));
        self.grouped
            .extend(waiting.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| id));
    }

    /// The waiting changes of the group `row`, in order.
    fn group_items(&self, row: &str) -> Vec<Staged> {
        match &self.staged {
            Some(Ok(items)) => items
                .iter()
                .filter(|s| pages::staged_group(s).as_deref() == Some(row))
                .cloned()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The drawn lines of staged item `row`'s diff `text` (parsed once per text).
    pub fn diff_of(&self, row: &str, text: &str) -> Arc<Diff> {
        let mut diffs = self.diffs.borrow_mut();
        if let Some((shown, diff)) = diffs.get(row)
            && shown == text
        {
            return diff.clone();
        }
        let diff = Arc::new(diff::parse(text));
        diffs.insert(row.to_string(), (text.to_string(), diff.clone()));
        diff
    }
}

enum Read {
    Memory(Result<Overview, String>),
    Skills(Result<SkillsData, String>),
    Agents(Result<AgentsPage, String>),
    Staged(Result<Vec<Staged>, String>),
    Learned(Result<Learned, String>),
}

impl SettingsView {
    /// What the Athena pages hold (tests).
    pub fn athena(&self) -> &Athena {
        &self.athena
    }

    /// Reads an Athena page's data again, off the UI thread.
    pub fn load_reference(&mut self, section: Section, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if !section.is_reference() {
            return;
        }
        let ask = self.athena.asks.entry(section).or_default();
        *ask += 1;
        let ask = *ask;
        if section == Section::Skills
            && let Some(name) = self.athena.open_skill.clone()
        {
            self.load_skill(name, cx);
        }
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    match section {
                        Section::Memory => Read::Memory(api.memory()),
                        Section::Skills => Read::Skills(api.skills()),
                        Section::Agents => Read::Agents(api.agents()),
                        Section::Staging => Read::Staged(api.staged()),
                        _ => Read::Learned(api.learned()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.athena.asks.get(&section) != Some(&ask) {
                    return;
                }
                match read {
                    Read::Memory(read) => this.athena.memory = Some(read),
                    Read::Skills(read) => this.athena.skills = Some(read),
                    Read::Agents(read) => this.athena.agents = Some(read),
                    Read::Staged(read) => this.got_staged(read),
                    Read::Learned(read) => this.athena.learned = Some(read),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn got_staged(&mut self, read: Result<Vec<Staged>, String>) {
        if let Ok(items) = &read
            && !self.athena.opened_first
            && items.len() == 1
        {
            self.athena.opened_first = true;
            self.athena.open_staged.insert(pages::staged_id(&items[0]));
        }
        let ids: BTreeSet<String> = match &read {
            Ok(items) => items.iter().map(pages::staged_id).collect(),
            Err(_) => BTreeSet::new(),
        };
        self.athena.diffs.get_mut().retain(|id, _| ids.contains(id));
        // A change a model just adapted took another's place: its diff is there to be read.
        if let (Ok(items), Some(Ok(before))) = (&read, &self.athena.staged) {
            let known: BTreeSet<String> = before.iter().map(pages::staged_id).collect();
            let new = items
                .iter()
                .filter(|s| s.waiting.item.adapted)
                .map(pages::staged_id)
                .filter(|id| !known.contains(id));
            self.athena.open_staged.extend(new);
        }
        self.athena.staged = Some(read);
        self.athena.regroup();
    }

    /// Gives the pages what the core would have said, without reading (stories and snapshots).
    pub fn show_reference(&mut self, f: impl FnOnce(&mut Athena), cx: &mut Context<Self>) {
        // A read still on its way must not replace what is given here.
        for ask in self.athena.asks.values_mut() {
            *ask += 1;
        }
        self.athena.detail_ask += 1;
        f(&mut self.athena);
        self.athena.regroup();
        cx.notify();
    }

    fn load_skill(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.athena.detail_ask += 1;
        let ask = self.athena.detail_ask;
        let open: Vec<String> = self.athena.files.keys().cloned().collect();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let detail = api.skill(&name);
                    let files: Vec<(String, Result<String, String>)> = open
                        .into_iter()
                        .map(|f| {
                            let read = api.skill_file(&name, &f);
                            (f, read)
                        })
                        .collect();
                    (detail, files)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if ask != this.athena.detail_ask {
                    return;
                }
                this.athena.detail = Some(read.0);
                for (file, text) in read.1 {
                    if let Some(open) = this.athena.files.get_mut(&file) {
                        *open = Some(text.map(|t| athena_tools::staging::display_text(&t)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows one skill.
    pub fn open_skill(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.athena.open_skill.as_deref() != Some(name) {
            self.athena.detail = None;
            self.athena.files.clear();
        }
        self.section = Section::Skills;
        self.athena.open_skill = Some(name.to_string());
        self.scroll_to = Some(0);
        self.load_reference(Section::Skills, cx);
        cx.notify();
    }

    fn close_skill(&mut self, cx: &mut Context<Self>) {
        self.athena.open_skill = None;
        self.athena.detail = None;
        self.athena.files.clear();
        self.scroll_to = Some(0);
        cx.notify();
    }

    /// Opens a page on one thing: a link from a tool card or a toast. `target` is `user` or
    /// `memory` on the Memory page and a skill's name on the Skills page; empty shows the page.
    pub fn open_target(&mut self, section: Section, target: &str, cx: &mut Context<Self>) {
        if section == Section::Skills && !target.is_empty() && self.athena.editing.is_none() {
            self.show(section, cx);
            self.open_skill(target, cx);
            return;
        }
        self.show(section, cx);
        if section == Section::Memory && !target.is_empty() {
            let store = if target == "user" { "user" } else { "memory" };
            self.target = Some(format!("mem:budget:{store}"));
            self.scroll_to = Some(usize::MAX);
            cx.notify();
        }
    }

    /// Whether the open editor holds text that would be lost.
    pub fn editor_dirty(&self, cx: &App) -> bool {
        let differs = |id: &str, initial: &str| {
            self.fields
                .get(id)
                .is_some_and(|f| f.state.value(cx) != initial)
        };
        match &self.athena.editing {
            None => false,
            Some(Editing::Memory(at)) => differs("edit.text", &at.text),
            Some(Editing::Skill { initial, .. }) => differs("edit.content", initial),
            Some(Editing::NewSkill) => {
                differs("edit.name", "")
                    || differs("edit.category", "")
                    || differs("edit.content", NEW_SKILL)
            }
        }
    }

    /// Closes the editor, forgetting what it holds.
    pub(super) fn close_editor(&mut self) {
        self.athena.editing = None;
        self.fields.retain(|id, _| !id.starts_with("edit."));
        self.rows.retain(|id, _| !id.starts_with("edit."));
    }

    fn start_editing(&mut self, row: &str, editing: Editing, cx: &mut Context<Self>) {
        if self.editor_dirty(cx) {
            return self.failed(row, "Save or cancel the open editor first.", cx);
        }
        self.close_editor();
        self.rows.remove(row);
        self.athena.editing = Some(editing);
        cx.notify();
    }

    fn save_editor(&mut self, cx: &mut Context<Self>) {
        let row = "edit.actions";
        let (op, title) = match &self.athena.editing {
            Some(Editing::Memory(at)) => (
                Op::MemoryRewrite {
                    at: at.clone(),
                    text: self.text_of("edit.text", cx),
                },
                "Memory",
            ),
            Some(Editing::Skill { name, initial }) => (
                Op::SkillEdit {
                    name: name.clone(),
                    seen: initial.clone(),
                    content: self.text_of("edit.content", cx),
                },
                "Skill",
            ),
            Some(Editing::NewSkill) => (
                Op::SkillCreate {
                    name: self.text_of("edit.name", cx),
                    category: self.text_of("edit.category", cx),
                    content: self.text_of("edit.content", cx),
                },
                "Skill",
            ),
            None => return,
        };
        self.write(row, op, Then::CloseEditor(title), cx);
    }

    fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(confirm);
        cx.notify();
    }

    /// What the user did on one of the Athena pages.
    pub(super) fn press_reference(
        &mut self,
        row: &str,
        press: Press,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let button = match &press {
            Press::Button(button) => button.clone(),
            _ => String::new(),
        };
        match row {
            "skill.back" => {
                if self.editor_dirty(cx) {
                    return self.failed(row, "Save or cancel the open editor first.", cx);
                }
                self.close_editor();
                return self.close_skill(cx);
            }
            "skills.filter" => {
                if let Press::Pick(filter) = press {
                    self.athena.filter = filter;
                    cx.notify();
                }
                return;
            }
            "group:skills-find" => return self.start_editing(row, Editing::NewSkill, cx),
            "group:skill-folders" => return self.pick_skill_folder(cx),
            "agents.use" => {
                if let Press::Toggle(on) = press {
                    self.write(row, Op::UseAgentFolders(on), Then::Nothing, cx);
                }
                return;
            }
            "group:agent-folders" => return self.pick_agent_folder(cx),
            "edit.actions" => {
                if button == "save" {
                    return self.save_editor(cx);
                }
                self.close_editor();
                return cx.notify();
            }
            "learn.memory" => return self.show(Section::Memory, cx),
            _ => {}
        }
        if let Some(group) = row.strip_prefix("more:") {
            *self
                .athena
                .shown
                .entry(group.to_string())
                .or_insert(pages::PAGE_ENTRIES) += pages::PAGE_ENTRIES;
            cx.notify();
        } else if row.starts_with("mem:e:") {
            self.press_entry(row, &button, cx);
        } else if let Some(at) = row.strip_prefix("skill-folder:") {
            self.press_folder(row, at, press, cx);
        } else if let Some(at) = row.strip_prefix("agent-folder:") {
            self.press_agent_folder(row, at, press, cx);
        } else if let Some(name) = row.strip_prefix("skill:") {
            self.press_skill(row, name, press, cx);
        } else if let Some(name) = row.strip_prefix("archived:") {
            self.write(
                row,
                Op::SkillRestore(name.to_string()),
                Then::Notice("Skill restored"),
                cx,
            );
        } else if let Some(file) = row.strip_prefix("file:") {
            self.toggle_file(file, cx);
        } else if row.starts_with("staged:") {
            self.press_staged(row, &button, cx);
        } else if row.starts_with("staged-skill:") {
            self.press_staged_group(row, &button, cx);
        } else if let Some(name) = row.strip_prefix("learned:") {
            if self.editor_dirty(cx) {
                return self.failed(row, "Save or cancel the open editor first.", cx);
            }
            self.close_editor();
            self.open_skill(name, cx);
        } else if let Some(session) = row.strip_prefix("review:") {
            match button.as_str() {
                "staging" => self.show(Section::Staging, cx),
                _ => {
                    // Opening the thread closes the screen: unsaved editor text is not dropped.
                    if self.editor_dirty(cx) {
                        return self.failed(row, "Save or cancel the open editor first.", cx);
                    }
                    // The row id is `review:<n>:<session>`.
                    let session = session.split_once(':').map_or("", |(_, s)| s);
                    cx.emit(SettingsEvent::OpenThread(session.to_string()));
                }
            }
        }
    }

    fn press_entry(&mut self, row: &str, button: &str, cx: &mut Context<Self>) {
        let found = match &self.athena.memory {
            Some(Ok(memory)) => pages::entry_of(memory, row),
            _ => None,
        };
        let Some(at) = found else { return };
        match button {
            "edit" => self.start_editing(row, Editing::Memory(at), cx),
            "delete" => {
                let shown: String = at.text.chars().take(160).collect();
                let more = if shown.len() < at.text.len() { "..." } else { "" };
                self.ask(
                    Confirm {
                        title: "Delete this memory?".into(),
                        detail: format!(
                            "\"{}{more}\" is erased, with its older versions. Threads started from now on do not see it. This cannot be undone.",
                            athena_tools::staging::display_line(&shown)
                        ),
                        accept: "Delete".into(),
                        danger: true,
                        row: row.to_string(),
                        op: Some(Op::MemoryDelete(at)),
                    },
                    cx,
                );
            }
            "note" => {
                if self.athena.notes.remove(row).is_some() {
                    return cx.notify();
                }
                let Some(api) = self.api.clone() else { return };
                self.athena.notes.insert(row.to_string(), None);
                cx.notify();
                let row = row.to_string();
                cx.spawn(async move |this, cx| {
                    let read = cx
                        .background_spawn(async move {
                            api.memory_note(&at)
                                .map(|note| athena_tools::staging::display_text(&note))
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(open) = this.athena.notes.get_mut(&row) {
                            *open = Some(read);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => {}
        }
    }

    /// The switch of a well-known skill folder, or "Remove" of an added one (`at`: its place in
    /// the list, as the row id has it).
    fn press_folder(&mut self, row: &str, at: &str, press: Press, cx: &mut Context<Self>) {
        let found = match &self.athena.skills {
            Some(Ok(data)) => at.parse::<usize>().ok().and_then(|i| data.folders.get(i)),
            _ => None,
        };
        let Some(path) = found.map(|f| f.path.clone()) else {
            return;
        };
        let op = match press {
            Press::Toggle(on) => Op::SkillFolderEnabled { path, on },
            Press::Button(button) if button == "remove" => Op::SkillFolderRemove(path),
            _ => return,
        };
        // The row may be gone or renumbered afterwards: the group's first row says how it went.
        self.write(FOLDERS_ROW, op, Then::Nothing, cx);
        self.rows.remove(row);
    }

    /// The switch of a home or project agent folder, or "Remove" of an added one.
    fn press_agent_folder(&mut self, row: &str, at: &str, press: Press, cx: &mut Context<Self>) {
        let found = match &self.athena.agents {
            Some(Ok(data)) => at.parse::<usize>().ok().and_then(|i| data.folders.get(i)),
            _ => None,
        };
        let Some((path, project)) = found.map(|f| (f.path.clone(), f.project)) else {
            return;
        };
        let op = match press {
            Press::Toggle(on) => Op::AgentFolderEnabled { path, project, on },
            Press::Button(button) if button == "remove" => Op::AgentFolderRemove(path),
            _ => return,
        };
        self.write(AGENT_FOLDERS_ROW, op, Then::Nothing, cx);
        self.rows.remove(row);
    }

    /// "Add folder" of the agents: the system's folder picker.
    fn pick_agent_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add agent folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.add_agent_folder(folder, cx));
            }
        })
        .detach();
    }

    /// Adds `folder` to the agent folders.
    pub fn add_agent_folder(&mut self, folder: std::path::PathBuf, cx: &mut Context<Self>) {
        self.write(AGENT_FOLDERS_ROW, Op::AgentFolderAdd(folder), Then::Nothing, cx);
    }

    /// "Add folder": the system's folder picker.
    fn pick_skill_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add skill folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.add_skill_folder(folder, cx));
            }
        })
        .detach();
    }

    /// Adds `folder` to the skill folders.
    pub fn add_skill_folder(&mut self, folder: std::path::PathBuf, cx: &mut Context<Self>) {
        self.write(FOLDERS_ROW, Op::SkillFolderAdd(folder), Then::Nothing, cx);
    }

    fn press_skill(&mut self, row: &str, name: &str, press: Press, cx: &mut Context<Self>) {
        let name = name.to_string();
        let button = match press {
            Press::Toggle(enabled) => {
                return self.write(
                    row,
                    Op::SkillEnabled { name, enabled },
                    Then::Nothing,
                    cx,
                );
            }
            Press::Button(button) => button,
            _ => return,
        };
        match button.as_str() {
            "view" => {
                if self.editor_dirty(cx) {
                    return self.failed(row, "Save or cancel the open editor first.", cx);
                }
                self.close_editor();
                self.open_skill(&name, cx);
            }
            "edit" => {
                let content = match &self.athena.detail {
                    Some(Ok(d)) if d.info.name == name => d.content.clone(),
                    _ => return,
                };
                self.start_editing(
                    row,
                    Editing::Skill {
                        name,
                        initial: content,
                    },
                    cx,
                );
            }
            "pin" | "unpin" => self.write(
                row,
                Op::SkillPinned {
                    name,
                    pinned: button == "pin",
                },
                Then::Nothing,
                cx,
            ),
            "archive" => self.ask(
                Confirm {
                    title: format!("Archive the skill {name}?"),
                    detail: "Its folder moves to the skills archive, from which it can be restored. The agent cannot load it from now on.".into(),
                    accept: "Archive".into(),
                    // Restore brings it back.
                    danger: false,
                    row: row.to_string(),
                    op: Some(Op::SkillArchive(name)),
                },
                cx,
            ),
            _ => {}
        }
    }

    /// Shows or hides a file of the open skill (`at`: its place in the list, as the row id has
    /// it).
    fn toggle_file(&mut self, at: &str, cx: &mut Context<Self>) {
        let relative = match &self.athena.detail {
            Some(Ok(d)) => at.parse::<usize>().ok().and_then(|i| d.files.get(i)).cloned(),
            _ => None,
        };
        let (Some(relative), Some(name)) = (relative, self.athena.open_skill.clone()) else {
            return;
        };
        if self.athena.files.remove(&relative).is_none() {
            self.athena.files.insert(relative, None);
            self.load_skill(name, cx);
        }
        cx.notify();
    }

    fn press_staged(&mut self, row: &str, button: &str, cx: &mut Context<Self>) {
        let found = match &self.athena.staged {
            Some(Ok(items)) => items.iter().find(|s| pages::staged_id(s) == row).cloned(),
            _ => None,
        };
        let Some(found) = found else { return };
        let group = pages::staged_group(&found);
        if self.is_busy(row) || group.is_some_and(|group| self.is_busy(&group)) {
            return;
        }
        let (queue, id) = (found.waiting.queue, found.waiting.item.id.clone());
        match button {
            "review" => {
                self.athena.open_staged.insert(row.to_string());
                cx.notify();
            }
            "hide" => {
                self.athena.open_staged.remove(row);
                cx.notify();
            }
            // Only offered under the diff: what is applied is what is shown (the core refuses
            // an apply whose diff has changed since).
            "apply" if self.athena.open_staged.contains(row) => self.write(
                row,
                Op::StagedApply {
                    queue,
                    id,
                    seen_diff: found.waiting.item.diff,
                },
                Then::Notice("Change applied"),
                cx,
            ),
            "adapt" if found.waiting.item.can_adapt => {
                self.write(
                    row,
                    Op::StagedAdapt { queue, id },
                    Then::Notice("Adapt finished"),
                    cx,
                );
                self.rows
                    .insert(row.to_string(), RowState::Working("Adapting it to the current text…"));
            }
            "discard" => self.ask(
                Confirm {
                    title: "Discard this change?".into(),
                    detail: format!(
                        "\"{}\" is dropped without being written. This cannot be undone.",
                        found.waiting.item.summary
                    ),
                    accept: "Discard".into(),
                    danger: true,
                    row: row.to_string(),
                    op: Some(Op::StagedDiscard { queue, id }),
                },
                cx,
            ),
            _ => {}
        }
    }

    /// Whether a change of this row is being made.
    fn is_busy(&self, row: &str) -> bool {
        matches!(
            self.rows.get(row),
            Some(RowState::Saving | RowState::Working(_))
        )
    }

    /// The buttons over the waiting changes of one skill.
    fn press_staged_group(&mut self, row: &str, button: &str, cx: &mut Context<Self>) {
        let items = self.athena.group_items(row);
        let ids: Vec<String> = items.iter().map(pages::staged_id).collect();
        let Some(first) = items.first() else { return };
        if self.is_busy(row) || ids.iter().any(|id| self.is_busy(id)) {
            return;
        }
        match button {
            "review" => {
                self.athena.open_staged.extend(ids);
                cx.notify();
            }
            "hide" => {
                self.athena.open_staged.retain(|id| !ids.contains(id));
                cx.notify();
            }
            // Only offered while every diff is open: these are the diffs that are applied.
            "apply" if ids.iter().all(|id| self.athena.open_staged.contains(id)) => {
                let read = items
                    .iter()
                    .map(|s| Seen {
                        queue: s.waiting.queue,
                        id: s.waiting.item.id.clone(),
                        diff: s.waiting.item.diff.clone(),
                    })
                    .collect();
                self.write(row, Op::StagedApplyAll(read), Then::Notice("Changes applied"), cx);
            }
            "discard" => self.ask(
                Confirm {
                    title: match items.len() {
                        1 => "Discard this change?".into(),
                        n => format!("Discard all {n} changes?"),
                    },
                    detail: format!(
                        "What waits for the skill \"{}\" is dropped without being written. This cannot be undone.",
                        first.waiting.item.skill
                    ),
                    accept: "Discard all".into(),
                    danger: true,
                    row: row.to_string(),
                    op: Some(Op::StagedDiscardAll(
                        items
                            .iter()
                            .map(|s| (s.waiting.queue, s.waiting.item.id.clone()))
                            .collect(),
                    )),
                },
                cx,
            ),
            _ => {}
        }
    }
}
