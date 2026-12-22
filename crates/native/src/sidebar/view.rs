//! The sidebar view's state and what it does (the drawing is in `render.rs`): the keyboard cursor,
//! the folders the user closed, the filter box, the inline rename, the "are you sure" question,
//! and every action a row, a header, a menu or a key can start. Each action that changes data
//! goes through the [`AppModel`] (`apply(Op)`): nothing here calls the core, and nothing blocks.
//!
//! Remove project (CP11.8) is for the user's projects and the automatic ones alike: its threads
//! are archived, so the question says how many, and a project with a running thread (or, as the
//! core knows better, background work) asks to stop it first. Renaming an automatic project, or
//! changing its icon, makes it the user's; what was remembered for it (colour, closed) follows.
//!
//! t3code: `apps/web/src/components/Sidebar.tsx` (the folder, thread and filter handlers, the
//! context menus' items), `sidebar/SidebarThreadRow.tsx` (`ThreadRenameInput`: Enter commits,
//! Escape cancels, blur commits; double click and F2 start it).

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable,
    PathPromptOptions, ScrollHandle, Subscription, Task, Window, component::input::InputEvent,
    component::input::InputState,
};

use super::data::{NO_PROJECT, Op, Options, Prefs, ProjectKind, RowKey, Tree, layout, step};
use super::project_dialog::{DialogEvent, DialogTarget, ProjectDialog};
use crate::model::{AppModel, Selection};
use athena_core::projects::{ProjectRemoval, path_key};

/// An automatic project on its way to being the user's (CP11.8).
struct Adopting {
    /// Its id (its folder).
    old: String,
    /// The primary folder's [`path_key`]: how the new project is known.
    folder: String,
    /// The user's projects there were before, so none of them is taken for the new one.
    had: std::collections::HashSet<String>,
}

/// A project being removed: what goes back if the core refuses (CP11.8).
struct Removing {
    id: String,
    color: Option<String>,
    closed: bool,
    /// What was open, when it was the project's.
    open: Selection,
    /// Its threads in the list: a group of the same folder that a new thread makes later is not
    /// this project coming back.
    threads: std::collections::HashSet<String>,
}

/// What the sidebar asks of the frame around it.
#[derive(Clone, Debug, PartialEq)]
pub enum SidebarEvent {
    /// The collapse button.
    ToggleSidebar,
    /// The search row (Ctrl+K).
    OpenPalette,
    /// The remembered part changed (a folder closed, a colour picked): write it down.
    PrefsChanged(Prefs),
    /// The project dialog opened or closed (the workspace draws it over the window).
    DialogChanged,
    /// A double click on a thread's row while threads show as tabs (CP11.5): its tab is kept, as
    /// a double click in Zed's project panel keeps the preview tab.
    KeepThread(String),
    /// An automatic project became the user's: what is kept for its new-thread screen under the
    /// old id (the draft) moves to the new one.
    ProjectAdopted { old: String, new: String },
}

/// What is being renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameTarget {
    Thread(String),
    Project(String),
}

pub(super) struct Rename {
    pub target: RenameTarget,
    pub input: Entity<InputState>,
    pub _subscription: Subscription,
}

/// What a confirmation is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    DeleteThread(String),
    RemoveProject(String),
    /// The project can't be removed yet: the card says why, and its one button closes it.
    StopFirst(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub kind: ConfirmKind,
    pub title: String,
    pub detail: String,
    /// The accept button's label.
    pub accept: &'static str,
}

pub(super) struct Filter {
    pub input: Entity<InputState>,
    pub _subscription: Subscription,
}

/// The sidebar.
pub struct Sidebar {
    pub(super) model: Entity<AppModel>,
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    pub(super) prefs: Prefs,
    /// Folders the user asked "Show more" for.
    pub(super) expanded: HashSet<String>,
    /// The row the keyboard is on.
    pub(super) cursor: Option<RowKey>,
    /// Where each row is among the list's children (set by `render`), for scrolling to it.
    pub(super) row_ix: std::collections::HashMap<RowKey, usize>,
    pub(super) filter: Option<Filter>,
    pub(super) rename: Option<Rename>,
    pub(super) confirm: Option<Confirm>,
    /// Whether Enter may answer the question: not until a key is let go when it was asked from
    /// the keyboard (a held Enter repeats; `ask`).
    pub(super) confirm_armed: bool,
    /// The question card's keyboard.
    pub(super) modal: crate::design::a11y::Modal,
    /// The fill of a button under the pointer (set by `render` from the theme).
    pub(super) button_hover: crate::design::Color,
    /// `New project` / `Edit project` (drawn over the window by the workspace).
    pub(super) dialog: Option<Entity<ProjectDialog>>,
    /// Threads show as tabs (Settings ▸ General, CP11.5): a double click on a row keeps its tab
    /// instead of renaming it (`F2` and the row's menu still rename).
    pub(super) tabs: bool,
    /// Automatic projects being made the user's: what is remembered for each moves to the new
    /// project's id once the list has it.
    adopting: Vec<Adopting>,
    /// The project removed last, until it is known to be gone.
    removing: Option<Removing>,
    _dialog: Option<Subscription>,
    _model: Subscription,
    _clock: Task<()>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Focusable for Sidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Sidebar {
    /// The sidebar over `model`, with the remembered folders and colours.
    pub fn new(model: Entity<AppModel>, prefs: Prefs, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&model, |this: &mut Self, _, cx| {
            this.follow_adoptions(cx);
            this.follow_removal(cx);
            cx.notify();
        });
        // Relative times move on: a redraw every half minute (it costs one frame).
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(30))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            model,
            // A Tab stop: the list, with the arrow keys.
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            prefs,
            expanded: HashSet::new(),
            cursor: None,
            row_ix: Default::default(),
            filter: None,
            rename: None,
            confirm: None,
            confirm_armed: true,
            modal: crate::design::a11y::Modal::new(cx),
            button_hover: crate::design::Color::rgba(0),
            dialog: None,
            tabs: false,
            adopting: Vec::new(),
            removing: None,
            _dialog: None,
            _model: observed,
            _clock: clock,
        }
    }

    // --- reading ------------------------------------------------------------------------------

    /// What the filter box says (empty when it is closed).
    pub fn filter_text(&self, cx: &App) -> String {
        self.filter
            .as_ref()
            .map(|f| f.input.read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// The list for the model's data, the filter and the closed folders.
    pub fn tree(&self, cx: &App) -> Tree {
        let model = self.model.read(cx);
        let filter = self.filter_text(cx);
        layout(
            model.snapshot(),
            &Options {
                filter: &filter,
                collapsed: Some(&self.prefs.collapsed),
                expanded: Some(&self.expanded),
                marks: model.marks(),
            },
        )
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    pub fn cursor(&self) -> Option<&RowKey> {
        self.cursor.as_ref()
    }

    pub fn filter_open(&self) -> bool {
        self.filter.is_some()
    }

    pub fn confirming(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }

    pub fn renaming(&self) -> Option<&RenameTarget> {
        self.rename.as_ref().map(|r| &r.target)
    }

    /// Whether a text field of the sidebar has the keyboard.
    fn typing(&self, window: &Window, cx: &App) -> bool {
        let focused =
            |input: &Entity<InputState>| input.read(cx).focus_handle(cx).is_focused(window);
        self.rename.as_ref().is_some_and(|r| focused(&r.input))
            || self.filter.as_ref().is_some_and(|f| focused(&f.input))
    }

    /// The model, for the frame.
    pub fn model(&self) -> &Entity<AppModel> {
        &self.model
    }

    // --- focus and the keyboard cursor --------------------------------------------------------

    /// Puts the keyboard in the sidebar.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub(super) fn set_cursor(&mut self, key: Option<RowKey>, cx: &mut Context<Self>) {
        if self.cursor != key {
            self.cursor = key;
            cx.notify();
        }
    }

    /// Moves the cursor to the next or the previous row (the first row when there is none).
    pub fn move_cursor(&mut self, down: bool, cx: &mut Context<Self>) {
        let tree = self.tree(cx);
        let keys = tree.keys();
        let next = step(&keys, self.cursor.as_ref(), down);
        self.reveal(next.as_ref());
        self.set_cursor(next, cx);
    }

    /// The cursor goes to the first (`false`) or the last (`true`) row.
    pub fn jump_cursor(&mut self, last: bool, cx: &mut Context<Self>) {
        let keys = self.tree(cx).keys();
        let to = if last { keys.last() } else { keys.first() }.cloned();
        self.reveal(to.as_ref());
        self.set_cursor(to, cx);
    }

    /// Scrolls the list so the row shows (`render.rs` records each row's place in the list).
    fn reveal(&self, key: Option<&RowKey>) {
        if let Some(ix) = key.and_then(|k| self.row_ix.get(k)) {
            self.scroll.scroll_to_item(*ix);
        }
    }

    /// Enter on the row under the cursor: opens the thread, opens or closes the folder, shows
    /// more.
    pub fn activate_cursor(&mut self, cx: &mut Context<Self>) {
        match self.cursor.clone() {
            Some(RowKey::Thread(id)) => self.open_thread(&id, cx),
            Some(RowKey::Folder(project)) => self.toggle_folder(&project, cx),
            Some(RowKey::More(project)) => self.show_more(&project, cx),
            None => {}
        }
    }

    // --- opening -----------------------------------------------------------------------------

    /// Whether threads show as tabs (what a double click on a row does).
    pub fn set_tabs(&mut self, on: bool) {
        self.tabs = on;
    }

    pub fn open_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.open(id, cx));
        self.set_cursor(Some(RowKey::Thread(id.to_string())), cx);
    }

    /// A new thread in `project` (the main area shows it; nothing is stored until it is sent).
    pub fn new_thread(&mut self, project: &str, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.new_thread(project, cx));
    }

    /// A new thread where the user is: the open thread's project, else the newest project's.
    pub fn new_thread_here(&mut self, cx: &mut Context<Self>) {
        let project = {
            let model = self.model.read(cx);
            model.current_project().map(str::to_string).or_else(|| {
                model
                    .snapshot()
                    .latest_thread()
                    .map(|t| t.project.clone())
                    .or_else(|| model.snapshot().projects.first().map(|p| p.id.clone()))
            })
        };
        self.new_thread(project.as_deref().unwrap_or(NO_PROJECT), cx);
    }

    // --- folders -----------------------------------------------------------------------------

    fn prefs_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(SidebarEvent::PrefsChanged(self.prefs.clone()));
        cx.notify();
    }

    pub fn toggle_folder(&mut self, project: &str, cx: &mut Context<Self>) {
        let closed = self.prefs.collapsed.contains(project);
        self.set_folder_closed(project, !closed, cx);
    }

    pub fn set_folder_closed(&mut self, project: &str, closed: bool, cx: &mut Context<Self>) {
        let changed = if closed {
            self.prefs.collapsed.insert(project.to_string())
        } else {
            self.prefs.collapsed.remove(project)
        };
        if changed {
            self.prefs_changed(cx);
        }
    }

    pub fn show_more(&mut self, project: &str, cx: &mut Context<Self>) {
        self.expanded.insert(project.to_string());
        cx.notify();
    }

    /// The colour of a project's tile: the one the user picked, else one from its name.
    pub fn set_project_color(
        &mut self,
        project: &str,
        color: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        match color {
            Some(name) => self
                .prefs
                .colors
                .insert(project.to_string(), name.to_string()),
            None => self.prefs.colors.remove(project),
        };
        self.prefs_changed(cx);
    }

    // --- the filter --------------------------------------------------------------------------

    /// Opens the filter box and puts the keyboard in it (Ctrl+F, the filter button).
    pub fn open_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.is_none() {
            self.filter = Some(Self::make_filter(window, cx));
        }
        if let Some(filter) = &self.filter {
            filter.input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn make_filter(window: &mut Window, cx: &mut Context<Self>) -> Filter {
        let input = cx.new(|cx| InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Filter threads"));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    // The rows change under the cursor.
                    this.cursor = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.activate_first_match(window, cx),
                _ => {}
            },
        );
        Filter {
            input,
            _subscription: subscription,
        }
    }

    /// A sidebar that starts with the filter box open on `text` (the gallery's stories build
    /// their state this way: a story is rebuilt on every frame, so it must notify no one).
    pub fn with_filter(mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = Self::make_filter(window, cx);
        filter.input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
        self.filter = Some(filter);
        self
    }

    /// A sidebar that starts with a project's name being edited (stories).
    pub fn with_project_rename_of(
        mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let current = self
            .model
            .read(cx)
            .snapshot()
            .project(id)
            .map(|p| p.name.clone());
        if let Some(current) = current {
            self.rename = Some(Self::make_rename(
                RenameTarget::Project(id.to_string()),
                current,
                window,
                cx,
            ));
        }
        self
    }

    /// A sidebar that starts with a thread's title being edited.
    pub fn with_rename_of(mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = self
            .model
            .read(cx)
            .snapshot()
            .thread(id)
            .map(|t| t.title.clone());
        if let Some(current) = current {
            self.rename = Some(Self::make_rename(
                RenameTarget::Thread(id.to_string()),
                current,
                window,
                cx,
            ));
        }
        self
    }

    /// The sidebar with the question Remove project asks (stories).
    pub fn with_remove_question(mut self, id: &str, cx: &mut Context<Self>) -> Self {
        let snapshot = self.model.read(cx).snapshot();
        let threads = snapshot.threads.iter().filter(|t| t.project == id).count();
        let question = snapshot
            .project(id)
            .map(|p| Self::remove_question(id, &p.name, threads));
        self.confirm = question;
        self
    }

    /// The sidebar with the card that says what has to stop first (stories).
    pub fn with_stop_first(mut self, id: &str, why: &str, cx: &mut Context<Self>) -> Self {
        let name = self
            .model
            .read(cx)
            .snapshot()
            .project(id)
            .map(|p| p.name.clone());
        self.confirm = name.map(|name| Self::stop_first(id, &name, why.to_string()));
        self
    }

    /// A sidebar that starts with the "delete this thread?" question open.
    pub fn with_delete_question(mut self, id: &str, cx: &mut Context<Self>) -> Self {
        let title = self
            .model
            .read(cx)
            .snapshot()
            .thread(id)
            .map(|t| t.display_title().to_string());
        if let Some(title) = title {
            self.confirm = Some(Self::delete_question(id, &title, false));
        }
        self
    }

    /// Enter in the filter box opens the first thread that matches.
    fn activate_first_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.tree(cx).keys().into_iter().find_map(|k| match k {
            RowKey::Thread(id) => Some(id),
            _ => None,
        });
        if let Some(id) = first {
            self.open_thread(&id, cx);
            self.focus(window, cx);
        }
    }

    /// Closes the filter box and everything shows again.
    pub fn close_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.take().is_some() {
            self.cursor = None;
            self.focus(window, cx);
            cx.notify();
        }
    }

    /// The filter button: opens the box, or closes it.
    pub fn toggle_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.is_some() {
            self.close_filter(window, cx);
        } else {
            self.open_filter(window, cx);
        }
    }

    /// Sets the filter's text (tests and "search in project").
    pub fn set_filter(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_filter(window, cx);
        if let Some(filter) = &self.filter {
            filter
                .input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
        cx.notify();
    }

    // --- renaming ----------------------------------------------------------------------------

    fn start_rename(
        &mut self,
        target: RenameTarget,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rename = Self::make_rename(target, current, window, cx);
        rename.input.update(cx, |input, cx| {
            input.focus(window, cx);
            // Zed's rename: the whole name selected, so typing replaces it.
            input.select_all(window, cx);
        });
        self.rename = Some(rename);
        cx.notify();
    }

    fn make_rename(
        target: RenameTarget,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rename {
        let input = cx.new(|cx| InputState::new(window, cx).context_menu(false));
        input.update(cx, |input, cx| {
            input.set_value(current, window, cx);
            input.select_all(window, cx);
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_rename(window, cx),
                // Zed's project panel: a click elsewhere in the window keeps the name; the window
                // losing the focus (Alt+Tab) leaves the field open.
                InputEvent::Blur if window.is_window_active() && !crate::menu::is_open(window, cx) => {
                    this.commit_rename(window, cx)
                }
                _ => {}
            },
        );
        Rename {
            target,
            input,
            _subscription: subscription,
        }
    }

    /// F2, the double click, the menu: rename a thread in place.
    pub fn start_rename_thread(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .model
            .read(cx)
            .snapshot()
            .thread(id)
            .map(|t| t.title.clone());
        if let Some(current) = current {
            self.start_rename(RenameTarget::Thread(id.to_string()), current, window, cx);
        }
    }

    /// Renames a project (the user's, or an automatic one, which becomes the user's).
    pub fn start_rename_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .model
            .read(cx)
            .snapshot()
            .project(id)
            .filter(|p| p.kind != ProjectKind::None)
            .map(|p| p.name.clone());
        if let Some(current) = current {
            self.start_rename(RenameTarget::Project(id.to_string()), current, window, cx);
        }
    }

    /// Enter or leaving the field: keeps the new name when it is not empty and not the old one.
    pub fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let text = rename.input.read(cx).value().trim().to_string();
        match &rename.target {
            RenameTarget::Thread(id) => {
                let old = self
                    .model
                    .read(cx)
                    .snapshot()
                    .thread(id)
                    .map(|t| t.title.clone());
                if !text.is_empty() && old.as_deref() != Some(text.as_str()) {
                    self.apply(
                        Op::Rename {
                            id: id.clone(),
                            title: text,
                        },
                        cx,
                    );
                }
            }
            RenameTarget::Project(id) => {
                let old = self
                    .model
                    .read(cx)
                    .snapshot()
                    .project(id)
                    .map(|p| p.name.clone());
                if !text.is_empty() && old.as_deref() != Some(text.as_str()) {
                    self.apply_to_project(
                        Op::RenameProject {
                            id: id.clone(),
                            name: text,
                        },
                        cx,
                    );
                }
            }
        }
        self.focus(window, cx);
        cx.notify();
    }

    /// Escape in the rename field.
    pub fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            self.focus(window, cx);
            cx.notify();
        }
    }

    // --- editing -----------------------------------------------------------------------------

    fn apply(&mut self, op: Op, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.apply(op, cx));
    }

    pub fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let pinned = self
            .model
            .read(cx)
            .snapshot()
            .thread(id)
            .is_some_and(|t| t.pinned);
        self.apply(
            Op::Pin {
                id: id.to_string(),
                pinned: !pinned,
            },
            cx,
        );
    }

    pub fn archive(&mut self, id: &str, cx: &mut Context<Self>) {
        self.leave_row(id, cx);
        self.apply(Op::Archive { id: id.to_string() }, cx);
    }

    /// A thread is about to leave the list (archive, delete): the keyboard cursor on it moves to
    /// the next row (or the previous one at the end) so the keyboard is not lost.
    fn leave_row(&mut self, id: &str, cx: &mut Context<Self>) {
        let gone = RowKey::Thread(id.to_string());
        if self.cursor.as_ref() != Some(&gone) {
            return;
        }
        let keys = self.tree(cx).keys();
        self.cursor = step(&keys, Some(&gone), true)
            .filter(|k| *k != gone)
            .or_else(|| step(&keys, Some(&gone), false))
            .filter(|k| *k != gone);
    }

    /// Moves a thread to a project (a drop on its header, or the menu).
    pub fn move_to_project(&mut self, id: &str, project: &str, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let already = model
            .snapshot()
            .thread(id)
            .is_some_and(|t| t.project == project);
        // A project with a folder takes the thread into it; one of the user's without a folder
        // holds it (CP8.3); "No project" takes nothing.
        let can_hold = model
            .snapshot()
            .project(project)
            .is_some_and(|p| p.path.is_some() || p.kind == ProjectKind::User);
        if already || !can_hold {
            return;
        }
        self.apply(
            Op::Move {
                id: id.to_string(),
                project: project.to_string(),
            },
            cx,
        );
    }

    /// Asks before deleting a thread: it clears its whole conversation.
    pub fn request_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let (title, scratch) = {
            let snapshot = self.model.read(cx).snapshot();
            (
                snapshot.thread(id).map(|t| t.display_title().to_string()),
                snapshot.works_in_own_scratch(id),
            )
        };
        if let Some(title) = title {
            self.ask(Self::delete_question(id, &title, scratch), cx);
        }
    }

    fn delete_question(id: &str, title: &str, scratch: bool) -> Confirm {
        Confirm {
            kind: ConfirmKind::DeleteThread(id.to_string()),
            title: format!("Delete “{title}”?"),
            detail: if scratch {
                // `Runtime::delete_session` removes the thread's own folder (unless a branch of
                // it still works there).
                "This permanently clears the conversation and deletes the thread's own folder in \
                 the app's data folder, with the files made there. It cannot be undone."
                    .into()
            } else {
                "This permanently clears the conversation. It cannot be undone.".into()
            },
            accept: "Delete",
        }
    }

    /// Shows a question. One asked from the keyboard (Delete, Enter on a menu item or on the
    /// dialog's "Remove project…") takes Enter only after a key is let go: a held Enter must not
    /// answer the question it opened (`on_activate`, `confirm_armed`).
    fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(confirm);
        self.confirm_armed = false;
        cx.notify();
    }

    /// Asks before removing a project (its threads are archived, nothing on disk is touched), or
    /// says what has to stop first. The question shows at once, from the list; the core's answer
    /// (threads past the list, background work) follows.
    pub fn request_remove_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let question = {
            let snapshot = self.model.read(cx).snapshot();
            let Some(project) = snapshot
                .project(id)
                .filter(|p| p.kind != ProjectKind::None)
            else {
                return;
            };
            let threads = || snapshot.threads.iter().filter(|t| t.project == id);
            match threads().find(|t| t.working || t.waiting) {
                Some(busy) => Self::stop_first(
                    id,
                    &project.name,
                    format!(
                        "“{}” is running. Stop it, then remove the project.",
                        busy.display_title()
                    ),
                ),
                None => Self::remove_question(id, &project.name, threads().count()),
            }
        };
        self.ask(question, cx);
        self.check_removal(id, cx);
    }

    fn remove_question(id: &str, name: &str, threads: usize) -> Confirm {
        let archived = match threads {
            0 => String::new(),
            1 => "Its thread is archived. ".into(),
            n => format!("Its {n} threads are archived. "),
        };
        Confirm {
            kind: ConfirmKind::RemoveProject(id.to_string()),
            title: format!("Remove “{name}”?"),
            detail: format!("{archived}Nothing on disk is touched."),
            accept: "Remove",
        }
    }

    fn stop_first(id: &str, name: &str, why: String) -> Confirm {
        Confirm {
            kind: ConfirmKind::StopFirst(id.to_string()),
            title: format!("Remove “{name}”?"),
            detail: why,
            accept: "OK",
        }
    }

    /// Asks the core what Remove would do, in the background, and brings the open question up to
    /// date (it keeps whether Enter may answer it). A card that says to stop something first never
    /// turns into the question: a click on its OK would remove the project.
    fn check_removal(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(backend) = self.model.read(cx).backend() else {
            return;
        };
        let asked = id.to_string();
        cx.spawn(async move |this, cx| {
            let id = asked.clone();
            let found = cx
                .background_spawn(async move { backend.project_removal(&id) })
                .await;
            // A failure here is said by Remove itself.
            if let Ok(found) = found {
                let _ = this.update(cx, |this, cx| this.removal_found(&asked, found, cx));
            }
        })
        .detach();
    }

    fn removal_found(&mut self, id: &str, found: ProjectRemoval, cx: &mut Context<Self>) {
        let about_it = self.confirm.as_ref().is_some_and(|c| match &c.kind {
            ConfirmKind::RemoveProject(p) => p == id,
            ConfirmKind::StopFirst(p) => p == id && found.blocked.is_some(),
            ConfirmKind::DeleteThread(_) => false,
        });
        let name = self
            .model
            .read(cx)
            .snapshot()
            .project(id)
            .map(|p| p.name.clone());
        if let (true, Some(name)) = (about_it, name) {
            self.confirm = Some(match found.blocked {
                Some(why) => Self::stop_first(id, &name, why),
                None => Self::remove_question(id, &name, found.threads),
            });
            cx.notify();
        }
    }

    /// The accept button (or Enter) of the question.
    pub fn accept_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        match confirm.kind {
            ConfirmKind::DeleteThread(id) => {
                self.leave_row(&id, cx);
                self.apply(Op::Delete { id }, cx);
            }
            ConfirmKind::RemoveProject(id) => {
                if self.cursor == Some(RowKey::Folder(id.clone())) {
                    self.cursor = None;
                }
                // Its remembered colour and closed state go with it (native-ui.json does not
                // keep entries for projects that no longer exist).
                let color = self.prefs.colors.remove(&id);
                let closed = self.prefs.collapsed.remove(&id);
                if color.is_some() || closed {
                    self.prefs_changed(cx);
                }
                let model = self.model.read(cx);
                self.removing = Some(Removing {
                    color,
                    closed,
                    open: if model.current_project() == Some(id.as_str()) {
                        model.selected().clone()
                    } else {
                        Selection::None
                    },
                    threads: model
                        .snapshot()
                        .threads
                        .iter()
                        .filter(|t| t.project == id)
                        .map(|t| t.id.clone())
                        .collect(),
                    id: id.clone(),
                });
                self.apply(Op::RemoveProject { id }, cx);
            }
            ConfirmKind::StopFirst(_) => {}
        }
        cx.notify();
    }

    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            cx.notify();
        }
    }

    /// Delete on the row under the cursor.
    pub fn delete_cursor(&mut self, cx: &mut Context<Self>) {
        match self.cursor.clone() {
            Some(RowKey::Thread(id)) => self.request_delete(&id, cx),
            Some(RowKey::Folder(project)) => self.request_remove_project(&project, cx),
            _ => {}
        }
    }

    /// F2 on the row under the cursor.
    pub fn rename_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.cursor.clone() {
            Some(RowKey::Thread(id)) => self.start_rename_thread(&id, window, cx),
            Some(RowKey::Folder(project)) => self.start_rename_project(&project, window, cx),
            _ => {}
        }
    }

    // --- the project dialog (CP8.3) ----------------------------------------------------------

    /// The open project dialog, for the workspace to draw.
    pub fn dialog(&self) -> Option<&Entity<ProjectDialog>> {
        self.dialog.as_ref()
    }

    /// "New project": a dialog for a name, an icon and folders (none needed).
    pub fn open_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dialog(DialogTarget::New, window, cx);
    }

    /// "Edit project…" (the header's gear, its menu) and an automatic project's "Change
    /// icon…", which makes it the user's when saved.
    pub fn open_edit_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editable = self
            .model
            .read(cx)
            .snapshot()
            .project(id)
            .is_some_and(|p| p.kind != ProjectKind::None);
        if editable {
            self.open_dialog(DialogTarget::Edit(id.to_string()), window, cx);
        }
    }

    fn open_dialog(&mut self, target: DialogTarget, window: &mut Window, cx: &mut Context<Self>) {
        let project = match &target {
            DialogTarget::Edit(id) => self.model.read(cx).snapshot().project(id).cloned(),
            DialogTarget::New => None,
        }
        .map(|mut project| {
            // An automatic project is its one folder.
            if project.kind == ProjectKind::Auto {
                project.folders = project.path.iter().cloned().collect();
            }
            project
        });
        let color = project.as_ref().map_or_else(
            || super::color::ProjectColor::for_name("project"),
            |p| {
                self.prefs
                    .colors
                    .get(&p.id)
                    .and_then(|name| super::color::ProjectColor::from_name(name))
                    .unwrap_or_else(|| super::color::ProjectColor::for_name(&p.name))
            },
        );
        let dialog = cx.new(|cx| ProjectDialog::new(target, project.as_ref(), color, window, cx));
        let subscription = cx.subscribe_in(
            &dialog,
            window,
            |this, _, event: &DialogEvent, window, cx| match event {
                DialogEvent::Done(op) => {
                    if let Some(op) = op.clone() {
                        this.apply_to_project(op, cx);
                    }
                    this.close_dialog(window, cx);
                }
                DialogEvent::Remove(id) => {
                    let id = id.clone();
                    this.close_dialog(window, cx);
                    this.request_remove_project(&id, cx);
                }
            },
        );
        dialog.update(cx, |d, cx| d.focus(window, cx));
        self.dialog = Some(dialog);
        self._dialog = Some(subscription);
        cx.emit(SidebarEvent::DialogChanged);
        cx.notify();
    }

    /// Closes the dialog; the keyboard comes back to the list.
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            self._dialog = None;
            self.focus(window, cx);
            cx.emit(SidebarEvent::DialogChanged);
            cx.notify();
        }
    }

    // --- making an automatic project the user's ----------------------------------------------

    /// [`Self::apply`] for an edit of a project, noting when it makes an automatic one the
    /// user's.
    fn apply_to_project(&mut self, op: Op, cx: &mut Context<Self>) {
        let folder = match &op {
            Op::RenameProject { id, .. } => Some((id, Some(id.clone()))),
            Op::EditProject { id, folders, .. } => Some((id, folders.first().cloned())),
            _ => None,
        };
        let snapshot = self.model.read(cx).snapshot();
        if let Some((id, Some(folder))) = folder
            && snapshot
                .project(id)
                .is_some_and(|p| p.kind == ProjectKind::Auto)
        {
            let adopting = Adopting {
                old: id.clone(),
                folder: path_key(&folder),
                had: snapshot
                    .projects
                    .iter()
                    .filter(|p| p.kind == ProjectKind::User)
                    .map(|p| p.id.clone())
                    .collect(),
            };
            self.adopting.push(adopting);
        }
        self.apply(op, cx);
    }

    /// Once the list holds the project an automatic one became, its colour, closed state, the
    /// keyboard's row and its new-thread screen (with what was typed there) move to the new id.
    fn follow_adoptions(&mut self, cx: &mut Context<Self>) {
        for adopting in std::mem::take(&mut self.adopting) {
            if let Some(waiting) = self.follow_adoption(adopting, cx) {
                self.adopting.push(waiting);
            }
        }
    }

    /// One of them; given back while the list does not say yet.
    fn follow_adoption(
        &mut self,
        adopting: Adopting,
        cx: &mut Context<Self>,
    ) -> Option<Adopting> {
        let (new, refused) = {
            let snapshot = self.model.read(cx).snapshot();
            let new = snapshot
                .projects
                .iter()
                .find(|p| {
                    p.kind == ProjectKind::User
                        && p.id != adopting.old
                        && !adopting.had.contains(&p.id)
                        && p.path.as_deref().map(path_key).as_ref() == Some(&adopting.folder)
                })
                .map(|p| p.id.clone());
            let refused = snapshot
                .project(&adopting.old)
                .is_some_and(|p| p.kind == ProjectKind::Auto);
            (new, refused)
        };
        let Some(new) = new else {
            return (!refused).then_some(adopting);
        };
        let old = adopting.old;
        let color = self.prefs.colors.remove(&old);
        let closed = self.prefs.collapsed.remove(&old);
        if color.is_some() || closed {
            if let Some(color) = color {
                self.prefs.colors.insert(new.clone(), color);
            }
            if closed {
                self.prefs.collapsed.insert(new.clone());
            }
            self.prefs_changed(cx);
        }
        if self.cursor == Some(RowKey::Folder(old.clone())) {
            self.cursor = Some(RowKey::Folder(new.clone()));
        }
        cx.emit(SidebarEvent::ProjectAdopted {
            old: old.clone(),
            new: new.clone(),
        });
        // Deferred, so the frame has heard the event: the new screen starts from the draft kept
        // for the new id.
        let model = self.model.clone();
        cx.defer(move |cx| {
            model.update(cx, |model, cx| {
                if matches!(model.selected(), Selection::Draft(p) if *p == old) {
                    model.new_thread(&new, cx);
                }
            });
        });
        None
    }

    /// A removal the core refused: the project is back in the list, so its colour, its closed
    /// state and what was open of it come back too.
    fn follow_removal(&mut self, cx: &mut Context<Self>) {
        let back = self.removing.as_ref().is_some_and(|removing| {
            let snapshot = self.model.read(cx).snapshot();
            snapshot.project(&removing.id).is_some()
                && (removing.threads.is_empty()
                    || snapshot
                        .threads
                        .iter()
                        .any(|t| t.project == removing.id && removing.threads.contains(&t.id)))
        });
        if !back {
            return;
        }
        let Some(removing) = self.removing.take() else {
            return;
        };
        if removing.color.is_some() || removing.closed {
            if let Some(color) = removing.color {
                self.prefs.colors.insert(removing.id.clone(), color);
            }
            if removing.closed {
                self.prefs.collapsed.insert(removing.id.clone());
            }
            self.prefs_changed(cx);
        }
        self.model.update(cx, |model, cx| {
            if *model.selected() == Selection::None {
                match &removing.open {
                    Selection::Thread(id) => model.open(id, cx),
                    Selection::Draft(project) => model.new_thread(project, cx),
                    Selection::None => {}
                }
            }
        });
    }

    // --- adding a project --------------------------------------------------------------------

    /// The folder picker; the chosen folder becomes a project.
    pub fn add_project_dialog(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add project".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.add_project(folder, cx));
            }
        })
        .detach();
    }

    /// Adds a folder as a project (named after the folder).
    pub fn add_project(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let path = folder.display().to_string();
        // A folder that already is one of the user's projects is not added twice (Windows paths:
        // case and a trailing separator do not make another folder).
        let key = |p: &str| p.trim_end_matches(['/', '\\']).to_lowercase();
        let existing = self
            .model
            .read(cx)
            .snapshot()
            .projects
            .iter()
            .find(|p| p.kind == ProjectKind::User && p.path.as_deref().map(key) == Some(key(&path)))
            .map(|p| p.id.clone());
        if let Some(id) = existing {
            self.set_folder_closed(&id, false, cx);
            self.cursor = Some(RowKey::Folder(id));
            cx.notify();
            return;
        }
        let name = folder
            .file_name()
            .map_or_else(|| path.clone(), |n| n.to_string_lossy().to_string());
        self.apply(Op::AddProject { folder: path, name }, cx);
    }

    // --- clipboard ---------------------------------------------------------------------------

    /// A project's folder on the clipboard.
    pub fn copy_project_path(&mut self, project: &str, cx: &mut Context<Self>) {
        let path = self
            .model
            .read(cx)
            .snapshot()
            .project(project)
            .and_then(|p| p.path.clone());
        if let Some(path) = path {
            cx.write_to_clipboard(ClipboardItem::new_string(path));
        }
    }

    pub fn copy_thread_id(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
    }

    // --- key actions -------------------------------------------------------------------------

    pub(super) fn on_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            self.cancel_confirm(cx);
        } else if self.rename.is_some() {
            self.cancel_rename(window, cx);
        } else if self.filter.is_some() {
            self.close_filter(window, cx);
        }
    }

    /// Whether the list's keys are the sidebar's: the list, the question card itself or one of
    /// its text fields has the keyboard. With a button of the sidebar focused the key is the
    /// button's (Enter presses it; Del must not delete the row under the cursor), so the action
    /// is passed on.
    fn keys_are_ours(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        let ours = self.focus.is_focused(window)
            || self.modal.handle.is_focused(window)
            || self.typing(window, cx);
        if !ours {
            cx.propagate();
        }
        ours
    }

    pub(super) fn on_activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keys_are_ours(window, cx) {
            return;
        }
        if self.confirm.is_some() {
            // A held Enter (the one that opened the question, repeating) answers nothing.
            if self.confirm_armed {
                self.accept_confirm(cx);
            }
        } else if !self.typing(window, cx) {
            self.activate_cursor(cx);
        }
    }

    pub(super) fn on_move(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keys_are_ours(window, cx) {
            return;
        }
        if self.confirm.is_some() || self.rename.is_some() {
            return;
        }
        // From the filter box, the arrows go to the list and the keyboard follows them.
        if self.typing(window, cx) {
            self.focus(window, cx);
        }
        self.move_cursor(down, cx);
    }

    pub(super) fn on_jump(&mut self, last: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keys_are_ours(window, cx) {
            return;
        }
        if self.confirm.is_none() && !self.typing(window, cx) {
            self.jump_cursor(last, cx);
        }
    }

    pub(super) fn on_fold(&mut self, closed: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keys_are_ours(window, cx) {
            return;
        }
        if self.confirm.is_some() || self.typing(window, cx) {
            return;
        }
        if let Some(RowKey::Folder(project)) = self.cursor.clone() {
            self.set_folder_closed(&project, closed, cx);
        }
    }

    pub(super) fn on_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keys_are_ours(window, cx) {
            return;
        }
        if self.confirm.is_none() && !self.typing(window, cx) {
            self.rename_cursor(window, cx);
        }
    }

    pub(super) fn on_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keys_are_ours(window, cx) {
            return;
        }
        if self.confirm.is_none() && !self.typing(window, cx) {
            self.delete_cursor(cx);
        }
    }
}
