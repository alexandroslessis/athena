//! The Hermes pages of the settings screen (CP7.2): Memory (the core files by their budget, each
//! repository's project entries, the archive; edit, delete, notes), Skills (search, on/off, one
//! skill with its files and curator record, pin, archive, restore, new, edit), Staging (every
//! write waiting for the user, its whole diff, apply and discard) and Review results (what the
//! reviews of this run reported, the learned skills, the skills history).
//!
//! It plugs into CP7.1's framework: [`pages`] makes each page as [`super::spec::GroupSpec`]s from
//! [`Hermes`], what was read through [`super::api::SettingsApi`]; this module holds that state,
//! reads it on the background executor when a page is shown (again after every change, also a
//! refused one, and when a review or a curator run ends), and turns presses into
//! [`super::api::Op`]s. Nothing here calls the core.
//!
//! What a change reaches, as the pages say it: memory and the skills list are in the system prompt
//! a thread got when it started and are never rewritten mid-thread (ground rule 8); a skill that
//! is off or archived cannot be loaded from the next call.
//!
//! t3code has no such screens; they use its settings layout (`apps/web/src/components/settings/
//! settingsLayout.tsx`) and this app's cards' diff and markdown. Hermes: the page's
//! `app/skills/*` and `app/learning/*` (what is shown), `hermes_cli/web_routers/skills.py`.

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

use gpui_kit::{App, AppContext as _, Context, Window};

use super::api::Op;
use super::spec::Press;
use super::{Confirm, Section, SettingsEvent, SettingsView, Then};
use data::{EntryRef, Learned, Overview, SkillDetail, SkillsData, Staged};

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
pub struct Hermes {
    pub memory: Option<Result<Overview, String>>,
    pub skills: Option<Result<SkillsData, String>>,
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

impl Hermes {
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
    Staged(Result<Vec<Staged>, String>),
    Learned(Result<Learned, String>),
}

impl SettingsView {
    /// What the Hermes pages hold (tests).
    pub fn hermes(&self) -> &Hermes {
        &self.hermes
    }

    /// Reads a Hermes page's data again, off the UI thread.
    pub fn load_hermes(&mut self, section: Section, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if !section.is_hermes() {
            return;
        }
        let ask = self.hermes.asks.entry(section).or_default();
        *ask += 1;
        let ask = *ask;
        if section == Section::Skills
            && let Some(name) = self.hermes.open_skill.clone()
        {
            self.load_skill(name, cx);
        }
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    match section {
                        Section::Memory => Read::Memory(api.memory()),
                        Section::Skills => Read::Skills(api.skills()),
                        Section::Staging => Read::Staged(api.staged()),
                        _ => Read::Learned(api.learned()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hermes.asks.get(&section) != Some(&ask) {
                    return;
                }
                match read {
                    Read::Memory(read) => this.hermes.memory = Some(read),
                    Read::Skills(read) => this.hermes.skills = Some(read),
                    Read::Staged(read) => this.got_staged(read),
                    Read::Learned(read) => this.hermes.learned = Some(read),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn got_staged(&mut self, read: Result<Vec<Staged>, String>) {
        if let Ok(items) = &read
            && !self.hermes.opened_first
            && items.len() == 1
        {
            self.hermes.opened_first = true;
            self.hermes.open_staged.insert(pages::staged_id(&items[0]));
        }
        let ids: BTreeSet<String> = match &read {
            Ok(items) => items.iter().map(pages::staged_id).collect(),
            Err(_) => BTreeSet::new(),
        };
        self.hermes.diffs.get_mut().retain(|id, _| ids.contains(id));
        self.hermes.staged = Some(read);
    }

    /// Gives the pages what the core would have said, without reading (stories and snapshots).
    pub fn show_hermes(&mut self, f: impl FnOnce(&mut Hermes), cx: &mut Context<Self>) {
        // A read still on its way must not replace what is given here.
        for ask in self.hermes.asks.values_mut() {
            *ask += 1;
        }
        self.hermes.detail_ask += 1;
        f(&mut self.hermes);
        cx.notify();
    }

    fn load_skill(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.hermes.detail_ask += 1;
        let ask = self.hermes.detail_ask;
        let open: Vec<String> = self.hermes.files.keys().cloned().collect();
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
                if ask != this.hermes.detail_ask {
                    return;
                }
                this.hermes.detail = Some(read.0);
                for (file, text) in read.1 {
                    if let Some(open) = this.hermes.files.get_mut(&file) {
                        *open = Some(text.map(|t| hermes_tools::staging::display_text(&t)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows one skill.
    pub fn open_skill(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.hermes.open_skill.as_deref() != Some(name) {
            self.hermes.detail = None;
            self.hermes.files.clear();
        }
        self.section = Section::Skills;
        self.hermes.open_skill = Some(name.to_string());
        self.scroll_to = Some(0);
        self.load_hermes(Section::Skills, cx);
        cx.notify();
    }

    fn close_skill(&mut self, cx: &mut Context<Self>) {
        self.hermes.open_skill = None;
        self.hermes.detail = None;
        self.hermes.files.clear();
        self.scroll_to = Some(0);
        cx.notify();
    }

    /// Opens a page on one thing: a link from a tool card or a toast. `target` is `user` or
    /// `memory` on the Memory page and a skill's name on the Skills page; empty shows the page.
    pub fn open_target(&mut self, section: Section, target: &str, cx: &mut Context<Self>) {
        if section == Section::Skills && !target.is_empty() && self.hermes.editing.is_none() {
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
        match &self.hermes.editing {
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
        self.hermes.editing = None;
        self.fields.retain(|id, _| !id.starts_with("edit."));
        self.rows.retain(|id, _| !id.starts_with("edit."));
    }

    fn start_editing(&mut self, row: &str, editing: Editing, cx: &mut Context<Self>) {
        if self.editor_dirty(cx) {
            return self.failed(row, "Save or cancel the open editor first.", cx);
        }
        self.close_editor();
        self.rows.remove(row);
        self.hermes.editing = Some(editing);
        cx.notify();
    }

    fn save_editor(&mut self, cx: &mut Context<Self>) {
        let row = "edit.actions";
        let (op, title) = match &self.hermes.editing {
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

    /// What the user did on one of the Hermes pages.
    pub(super) fn press_hermes(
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
                    self.hermes.filter = filter;
                    cx.notify();
                }
                return;
            }
            "group:skills-find" => return self.start_editing(row, Editing::NewSkill, cx),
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
                .hermes
                .shown
                .entry(group.to_string())
                .or_insert(pages::PAGE_ENTRIES) += pages::PAGE_ENTRIES;
            cx.notify();
        } else if row.starts_with("mem:e:") {
            self.press_entry(row, &button, cx);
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
        let found = match &self.hermes.memory {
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
                            hermes_tools::staging::display_line(&shown)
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
                if self.hermes.notes.remove(row).is_some() {
                    return cx.notify();
                }
                let Some(api) = self.api.clone() else { return };
                self.hermes.notes.insert(row.to_string(), None);
                cx.notify();
                let row = row.to_string();
                cx.spawn(async move |this, cx| {
                    let read = cx
                        .background_spawn(async move {
                            api.memory_note(&at)
                                .map(|note| hermes_tools::staging::display_text(&note))
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(open) = this.hermes.notes.get_mut(&row) {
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
                let content = match &self.hermes.detail {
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
                    danger: true,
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
        let relative = match &self.hermes.detail {
            Some(Ok(d)) => at.parse::<usize>().ok().and_then(|i| d.files.get(i)).cloned(),
            _ => None,
        };
        let (Some(relative), Some(name)) = (relative, self.hermes.open_skill.clone()) else {
            return;
        };
        if self.hermes.files.remove(&relative).is_none() {
            self.hermes.files.insert(relative, None);
            self.load_skill(name, cx);
        }
        cx.notify();
    }

    fn press_staged(&mut self, row: &str, button: &str, cx: &mut Context<Self>) {
        let found = match &self.hermes.staged {
            Some(Ok(items)) => items.iter().find(|s| pages::staged_id(s) == row).cloned(),
            _ => None,
        };
        let Some(found) = found else { return };
        let (queue, id) = (found.waiting.queue, found.waiting.item.id.clone());
        match button {
            "review" => {
                self.hermes.open_staged.insert(row.to_string());
                cx.notify();
            }
            "hide" => {
                self.hermes.open_staged.remove(row);
                cx.notify();
            }
            // Only offered under the diff: what is applied is what is shown (the core refuses
            // an apply whose diff has changed since).
            "apply" if self.hermes.open_staged.contains(row) => self.write(
                row,
                Op::StagedApply {
                    queue,
                    id,
                    seen_diff: found.waiting.item.diff.clone(),
                },
                Then::Notice("Change applied"),
                cx,
            ),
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
}
