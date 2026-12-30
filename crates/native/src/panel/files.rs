//! The Files tab: a folder as a tree you open folder by folder, and the file view
//! ([`super::viewer`]) it opens files in. **Tree mode** shows a toolbar (refresh, a "Search files"
//! field that opens the finder, collapse all) over the tree; **file mode** replaces it with the
//! file and a back button, so a narrow panel is never split in two.
//!
//! **Which folder (CP11.15):** one of the folders of the open thread's project
//! ([`super::folders`]; the thread's own folder without one), chosen per thread in the tab's menu
//! ([`FilesPanel::choose_folder`], [`FilesEvent::FolderChosen`]) and starting at the primary one
//! (at the thread's own folder when that is none of the project's, [`Folders::start`]).
//! Everything here is about that folder: the tree, the finder, the view, the writes, Reveal and
//! Open in editor, each call carrying it ([`Place`]). Another folder forgets the tree and the file,
//! as another thread does. A link in the conversation opens in the folder that holds it. The
//! agent's folder does not change.
//!
//! **Lazy:** only the root is read when the tab is first shown; a folder is read when it is
//! opened (on a background task, through the backend: [`crate::model::Backend::project_list`]),
//! never one that is closed, so a `node_modules` or `target` costs nothing until it is opened;
//! what git ignores is shown dimmed; a folder listing is cut at [`super::fs::LIST_LIMIT`] entries
//! and says how many were left out. The visible rows are one flat list ([`super::tree::Tree`])
//! drawn by a virtual list, so only the rows on screen are built, however many folders are open.
//! A refresh (the button, the window coming forward, a turn ending) lists the root and the open
//! folders again and keeps the rows meanwhile.
//!
//! **Keys** (while the tree has the focus): Up and Down move, Left closes a folder or goes to the
//! one above, Right opens a folder or goes into it, Home and End, Enter and Space open a file or
//! toggle a folder.
//!
//! A file asked for by [`FilesPanel::open`] (a link in a message, the finder) is read and shown;
//! when it is read the tree opens the folders above it and selects it. Anything outside the
//! folder, credentials or links out are refused by the backend and shown as a message.
//!
//! t3code: `apps/web/src/components/files/FileBrowserPanel.tsx` (the toolbar: refresh, "Search
//! files", expand and collapse all; the tree; dimmed ignored folders), `FileExplorerPane.tsx`,
//! `useDirectoryEntries.ts`, `loadFileAncestors.ts`, `RightPanelTabs.tsx` (the Files tab).
//! Reference: `sidebar-filetree.png`. Gallery story: `panel-files`.
//!
//! **CP10.11: hidden files and the right-click menu.** The tree leaves out dot-files,
//! dot-folders and (CP11.9) what git ignores unless the toolbar's "Show hidden and ignored files"
//! button is on (kept in `native-ui.json`, [`FilesEvent::HiddenChanged`]; the listing still reads
//! every entry, the tree filters: [`super::tree`]); shown, the ignored ones are dimmed. A right
//! click on a row or on the empty part of the list opens the app's menu
//! ([`crate::menu::tree_items`]: New file, New folder, Reveal in File Explorer, Open in default
//! app (Zed's, `Ctrl+Shift+Enter`), Open in editor, Cut, Copy, Paste, Duplicate, Copy path, Copy relative path, Mention in the
//! message, Rename, Delete, Collapse all). The writes are `athena_core::file_ops`' through the
//! backend (`project_new`, `project_rename`, `project_paste`, `project_duplicate`,
//! `project_delete`), each on a background task, and the tree is listed again after each. **A name
//! is typed in the tree itself** (as Zed's project panel does): "New file" and "New folder" add a
//! row at the top of the folder with a field, "Rename" turns the row's name into one; Enter
//! commits (a refused name is said in a notice and the field stays), Escape or leaving the field
//! cancels. **Delete asks first**, in a bar under the tree, and goes to the Recycle Bin. The
//! cut and copied entries are held by the tree (not the system's clipboard: Explorer cannot paste
//! them, and what is on the system clipboard is not touched); a cut entry is dimmed. F2 renames
//! the selected row and Delete asks to delete it.
//!
//! Not copied: the resizable tree column beside the file (the tree and the file share the panel by
//! turns), drag-to-mention, git status dots on folders, per-type colour icons. Zed's project
//! panel (the item set of the menu, and the name typed in the row) is a reference for what is
//! offered only; none of its code is here.

use std::ops::Range;

use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Render, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, UniformListScrollHandle, Window,
    actions,
    assets::IconName,
    component::{
        Sizable as _, Size as KitSize,
        input::{Input, InputEvent, InputState},
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use std::rc::Rc;

use std::collections::HashMap;

use super::data::Status;
use super::diff::{letter_box, status_color};
use super::folders::{self, Choices, Folders, Place, same_folder};
use gpui_kit::component::ActiveTheme as _;
use super::tree::{Row, RowKind, Step, Tree};
use super::viewer::{FileView, ViewEvent};
use crate::design::{
    Confirm, KbdGroup, Palette, ToastSpec,
    button::{Size, Variant, icon_button},
    icons::icon,
    toast,
    tokens::{radius, text},
};
use crate::menu::{self, TreeAction, TreeMenu, TreeTarget};
use crate::dev::ProbeExt as _;
use crate::keymap;
use crate::model::AppModel;
use crate::theme::DesignTheme as _;
use crate::thread::ThreadModel;

actions!(
    athena_files,
    [
        /// Down: the next row.
        TreeDown,
        /// Up: the previous row.
        TreeUp,
        /// Home: the first row.
        TreeFirst,
        /// End: the last row.
        TreeLast,
        /// Right: open a folder, or go into it.
        TreeExpand,
        /// Left: close a folder, or go to the one above.
        TreeCollapse,
        /// Enter and Space: open the file, or open or close the folder.
        TreeActivate,
        /// F2: rename the selected row.
        TreeRename,
        /// Delete: ask to move the selected row to the Recycle Bin.
        TreeDelete,
        /// Ctrl+Shift+Enter (Zed's): open the selected row in its default app.
        TreeOpenDefault,
        /// Escape: leave a name being typed, or the question.
        TreeCancel,
    ]
);

/// The key context the tree declares.
pub const CONTEXT: &str = "FileTree";

/// Registers the tree's keys.
pub fn bind(cx: &mut App) {
    use gpui_kit::KeyBinding;
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", TreeDown, context),
        KeyBinding::new("up", TreeUp, context),
        KeyBinding::new("home", TreeFirst, context),
        KeyBinding::new("end", TreeLast, context),
        KeyBinding::new("right", TreeExpand, context),
        KeyBinding::new("left", TreeCollapse, context),
        KeyBinding::new("enter", TreeActivate, context),
        KeyBinding::new("space", TreeActivate, context),
        KeyBinding::new("f2", TreeRename, context),
        KeyBinding::new("delete", TreeDelete, context),
        KeyBinding::new("ctrl-shift-enter", TreeOpenDefault, context),
        KeyBinding::new("escape", TreeCancel, context),
    ]);
}

/// A row of the tree.
pub const ROW_HEIGHT: f32 = 26.;
/// How far each level of folders is indented.
pub const INDENT: f32 = 14.;
/// How far the name field reaches left of the row's name: its 1 px border and its text's inner
/// padding, so the typed name starts where the row's name did.
pub const NAME_FIELD_INSET: f32 = 4.;

/// The icon of a file: text, picture, code, or any.
pub fn file_icon(name: &str) -> IconName {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" | "mdx" | "txt" | "log" | "rst" => IconName::FileText,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "tif" | "tiff" => {
            IconName::FileImage
        }
        "rs" | "py" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "json" | "toml" | "yaml" | "yml"
        | "sh" | "ps1" | "c" | "h" | "cpp" | "hpp" | "go" | "java" | "rb" | "css" | "html"
        | "xml" | "sql" | "lua" | "kt" | "cs" | "php" | "swift" => IconName::FileCode,
        _ => IconName::File,
    }
}

/// What the tab shows: the tree, or one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tree,
    File,
}

/// What the Files tab tells the panel.
#[derive(Clone, Debug)]
pub enum FilesEvent {
    Notice(ToastSpec),
    /// "View diff" for this file.
    ViewDiff(String),
    /// The search field was clicked.
    OpenFinder,
    /// A file was shown (its canonical path): the panel can tell whether it has changes.
    Shown(String),
    /// "Show hidden and ignored files" was switched (the workspace remembers it).
    HiddenChanged(bool),
    /// "Mention in the message": the reference text (`@file:src/a.rs`, `@folder:src/`).
    Mention(String),
    /// Thread's folder was chosen (`None`: back on the one it starts on); the workspace remembers it.
    FolderChosen(String, Option<String>),
}

/// What was cut or copied in the tree, waiting for a paste.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub items: Vec<String>,
    /// Cut (a paste moves them) rather than copied.
    pub cut: bool,
}

/// A name being typed in the tree.
enum EditKind {
    /// The draft row of the tree ([`Tree::draft`]) holds the folder and kind.
    New,
    Rename(String),
}

struct Edit {
    kind: EditKind,
    input: Entity<InputState>,
    /// The write is in flight.
    busy: bool,
    _subscription: Subscription,
}

/// The question "move this to the Recycle Bin?".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub path: String,
    pub folder: bool,
}

pub struct FilesPanel {
    app: Entity<AppModel>,
    thread: Option<Entity<ThreadModel>>,
    session: Option<String>,
    /// The thread's folders, as the list on screen has them.
    folders: Folders,
    /// They were taken from a list that shows an edit the backend had not done yet: what it
    /// answered meanwhile may be a refusal.
    early: bool,
    /// Counts what was asked to open, so that an answer that comes late opens nothing.
    opens: u64,
    /// The one shown (`None`: the list has not named them yet; the backend takes the first shown).
    folder: Option<String>,
    /// The folder each thread was left on (kept in `native-ui.json`).
    choices: Choices,
    tree: Tree,
    view: Entity<FileView>,
    mode: Mode,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    visible: bool,
    /// Bumped when the thread changes: an answer for an older one is dropped.
    generation: u64,
    /// The file the tree is to scroll to once its folders are listed.
    reveal: Option<String>,
    /// Listings in flight.
    pending: usize,
    /// Listings asked for, for the tests.
    lists: Vec<String>,
    /// The changed files by their path in the tree (CP12.13), and the folders that hold one,
    /// each with the status all its changes share ([`Status::Modified`] when they differ).
    changes: HashMap<String, Status>,
    changed_dirs: HashMap<String, Status>,
    /// The newest read of the changes: an older one's answer is dropped.
    changes_read: u64,
    last: Option<std::time::Instant>,
    clip: Option<Clip>,
    edit: Option<Edit>,
    ask: Option<Ask>,
    /// Writes in flight (the tree waits for them before it lists again).
    writing: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FilesEvent> for FilesPanel {}

impl Focusable for FilesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FilesPanel {
    pub fn new(app: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = cx.new(|_| FileView::new(app.clone()));
        let subscription = cx.subscribe_in(&view, window, Self::on_view_event);
        // A project's folders are added and taken out while the tab is open.
        let folders = cx.observe(&app, |this, _, cx| this.sync_folders(cx));
        Self {
            app,
            thread: None,
            session: None,
            folders: Folders::default(),
            early: false,
            opens: 0,
            folder: None,
            choices: Choices::default(),
            tree: Tree::new(),
            view,
            mode: Mode::Tree,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            visible: false,
            generation: 0,
            reveal: None,
            pending: 0,
            lists: Vec::new(),
            changes: HashMap::new(),
            changed_dirs: HashMap::new(),
            changes_read: 0,
            last: None,
            clip: None,
            edit: None,
            ask: None,
            writing: 0,
            _subscriptions: vec![subscription, folders],
        }
    }

    /// Gives the tree its listings and open folders directly (stories: nothing is read).
    pub fn seed(
        &mut self,
        listings: Vec<(String, super::fs::Listing)>,
        open: &[&str],
        selected: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        for (dir, listing) in listings {
            self.tree.apply(&dir, Ok(listing));
        }
        for dir in open {
            self.tree.open_dir(dir);
        }
        if let Some(path) = selected {
            self.tree.select(path);
        }
        cx.notify();
    }

    /// Shows the project's folder as still being read, or with what a read of it gave (stories):
    /// a read on its way is dropped.
    pub fn show_root(&mut self, answer: Option<Result<super::fs::Listing, String>>, cx: &mut Context<Self>) {
        self.generation += 1;
        match answer {
            Some(answer) => self.tree.apply("", answer),
            None => self.tree.hold_loading(),
        }
        cx.notify();
    }

    /// Gives the tree its changed files directly (stories).
    pub fn seed_changes(&mut self, changes: &[(&str, Status)], cx: &mut Context<Self>) {
        let changes = changes
            .iter()
            .map(|(path, status)| (path.to_string(), *status))
            .collect();
        self.set_changes(changes, cx);
    }

    fn set_changes(&mut self, changes: HashMap<String, Status>, cx: &mut Context<Self>) {
        let mut dirs: HashMap<String, Status> = HashMap::new();
        for (path, status) in &changes {
            let mut path = path.as_str();
            while let Some((dir, _)) = path.rsplit_once('/') {
                dirs.entry(dir.to_string())
                    .and_modify(|held| {
                        if held != status {
                            *held = Status::Modified;
                        }
                    })
                    .or_insert(*status);
                path = dir;
            }
        }
        if changes != self.changes {
            self.changes = changes;
            self.changed_dirs = dirs;
            cx.notify();
        }
    }

    /// The mark of the file at `path`.
    pub fn change_of(&self, path: &str) -> Option<Status> {
        self.changes.get(path).copied()
    }

    /// The mark of the folder at `path`: something in it changed.
    pub fn changed_dir(&self, path: &str) -> Option<Status> {
        self.changed_dirs.get(path).copied()
    }

    /// How often the changes were asked for, for the tests.
    pub fn change_reads(&self) -> u64 {
        self.changes_read
    }

    /// Reads which files changed, off the interface's thread.
    fn read_changes(&mut self, cx: &mut Context<Self>) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        self.changes_read += 1;
        let (generation, read) = (self.generation, self.changes_read);
        cx.spawn(async move |this, cx| {
            let changes = cx
                .background_spawn(async move { backend.tree_changes(&at) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation && this.changes_read == read {
                    this.set_changes(changes, cx);
                }
            });
        })
        .detach();
    }

    /// Shows the file view (stories).
    pub fn show_file_mode(&mut self, cx: &mut Context<Self>) {
        self.mode = Mode::File;
        cx.notify();
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub fn view(&self) -> &Entity<FileView> {
        &self.view
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Every folder listing asked for so far (`""` is the project), in order.
    pub fn lists(&self) -> &[String] {
        &self.lists
    }

    pub fn pending(&self) -> usize {
        self.pending
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The thread whose folder the tab shows. Another thread forgets the tree and the file.
    pub fn set_thread(&mut self, thread: Option<Entity<ThreadModel>>, cx: &mut Context<Self>) {
        if self.thread == thread {
            return;
        }
        let session = thread.as_ref().map(|t| t.read(cx).session().to_string());
        self.thread = thread;
        self.session = session.clone();
        self.folders = session
            .as_deref()
            .map(|s| folders::folders_of(self.app.read(cx).snapshot(), s))
            .unwrap_or_default();
        self.early = self.app.read(cx).pending_edits() > 0;
        self.folder = self.chosen_folder();
        self.reset(cx);
    }

    /// The folder to show for the open thread: its choice while the project has it, else the one
    /// it starts on ([`Folders::start`]).
    fn chosen_folder(&self) -> Option<String> {
        let session = self.session.as_deref()?;
        self.folders
            .shown(self.choices.get(session))
            .map(str::to_string)
    }

    /// Forgets the tree and the file, and reads the folder now shown.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.tree.clear();
        self.lists.clear();
        self.changes.clear();
        self.changed_dirs.clear();
        self.reveal = None;
        self.pending = 0;
        self.clip = None;
        self.edit = None;
        self.ask = None;
        self.mode = Mode::Tree;
        let (at, base) = (self.place(), self.elsewhere().map(str::to_string));
        self.view.update(cx, |v, cx| v.set_place(at, base, cx));
        if self.visible {
            self.show(cx);
        }
        cx.notify();
    }

    /// The list changed: a folder was added, taken out, or made the primary one.
    fn sync_folders(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        // The list shows an edit at once, the backend refuses its folders until it is done: wait
        // for that (the model tells again).
        if self.app.read(cx).pending_edits() > 0 {
            return;
        }
        let early = std::mem::take(&mut self.early);
        let folders = folders::folders_of(self.app.read(cx).snapshot(), &session);
        // A list being read again may not have the thread for a moment: what is shown stays.
        if folders.list.is_empty() || folders == self.folders {
            if early {
                self.refresh(cx);
            }
            return;
        }
        let before = self.folder.take();
        self.folders = folders;
        self.folder = self.chosen_folder();
        // Before the list named the folders, the one it starts on was read.
        let was = before.as_deref().or(self.folders.start());
        if was.zip(self.folder.as_deref()).is_some_and(|(a, b)| !same_folder(a, b)) {
            self.reset(cx);
            return;
        }
        let (at, base) = (self.place(), self.elsewhere().map(str::to_string));
        if let Some(at) = at {
            self.view.update(cx, |v, _| v.name_folder(at, base));
        }
        cx.notify();
    }

    /// The saved choices, from `native-ui.json`, when the app starts.
    pub fn set_folder_choices(&mut self, choices: Choices, cx: &mut Context<Self>) {
        self.choices = choices;
        if self.session.is_some() {
            self.folder = self.chosen_folder();
            self.reset(cx);
        }
    }

    /// Shows `folder`, one of the thread's (any other is ignored), and remembers it for this
    /// thread.
    pub fn choose_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(folder) = self.folders.find(folder).map(str::to_string) else {
            return;
        };
        let keep = (self.folders.start() != Some(folder.as_str())).then_some(folder.as_str());
        if self.choices.set(&session, keep) {
            cx.emit(FilesEvent::FolderChosen(session, keep.map(str::to_string)));
        }
        if self.folder.as_deref().is_some_and(|f| same_folder(f, &folder)) {
            self.mode = Mode::Tree;
            cx.notify();
        } else {
            self.folder = Some(folder);
            self.reset(cx);
        }
    }

    /// The open thread's folders: the project's, and the one the agent works in.
    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    /// The folder shown.
    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }

    /// The thread and folder every call of the tab is about.
    pub fn place(&self) -> Option<Place> {
        Some(Place {
            session: self.session.clone()?,
            folder: self.folder.clone(),
        })
    }

    /// The folder shown, when it is not the one the agent works in.
    pub fn elsewhere(&self) -> Option<&str> {
        self.folder
            .as_deref()
            .filter(|f| !same_folder(f, &self.folders.own))
    }

    /// Whether the tab is on screen: it reads nothing while it is not.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            if visible {
                self.show(cx);
            }
        }
    }

    /// Reads the project's folder when the tab is on screen and has not yet.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        if self.visible && self.session.is_some() && self.tree.begin("") {
            self.list("".to_string(), cx);
            self.read_changes(cx);
        }
    }

    /// Lists the project and every open folder again (rows stay until the answers land).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        if !self.tree.started() {
            self.show(cx);
            return;
        }
        self.last = Some(std::time::Instant::now());
        for dir in self.tree.invalidate() {
            self.list(dir, cx);
        }
        self.read_changes(cx);
    }

    /// [`Self::refresh`] when on screen and the last read is over two seconds old (the window
    /// coming back to the front, a turn that ended).
    pub fn refresh_if_stale(&mut self, cx: &mut Context<Self>) {
        let old = self
            .last
            .is_none_or(|last| last.elapsed() > std::time::Duration::from_secs(2));
        if self.visible && self.session.is_some() && old && self.pending == 0 {
            self.refresh(cx);
        }
    }

    fn list(&mut self, dir: String, cx: &mut Context<Self>) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        let inherit = self.tree.is_ignored(&dir);
        let generation = self.generation;
        self.pending += 1;
        self.lists.push(dir.clone());
        self.last = Some(std::time::Instant::now());
        cx.spawn(async move |this, cx| {
            let answer = {
                let dir = dir.clone();
                cx.background_spawn(async move { backend.project_list(&at, &dir, inherit) })
                    .await
            };
            let _ = this.update(cx, |this, cx| this.listed(generation, dir, answer, cx));
        })
        .detach();
    }

    fn listed(
        &mut self,
        generation: u64,
        dir: String,
        answer: Result<super::fs::Listing, super::fs::Refused>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.pending = self.pending.saturating_sub(1);
        self.tree.apply(&dir, answer.map_err(|r| r.message()));
        self.scroll_to_reveal();
        cx.notify();
    }

    /// Scrolls to the file being revealed once its row exists.
    fn scroll_to_reveal(&mut self) {
        if let Some(path) = self.reveal.clone()
            && let Some(ix) = self.tree.row_of(&path)
        {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
            self.reveal = None;
        }
    }

    // --- opening ---

    /// Shows a file the conversation names (relative to the agent's folder, absolute or a `file:`
    /// link), with `line` selected: the tree goes to the project's folder that holds it
    /// ([`folders::route`]).
    pub fn open(
        &mut self,
        path: &str,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.folder.clone() else {
            self.open_shown(path, line, window, cx);
            return;
        };
        let (folder, full) = folders::route(&self.folders, path);
        if let Some(folder) = folder {
            if !same_folder(&folder, &shown) {
                self.choose_folder(&folder, cx);
            }
            self.open_shown(&full, line, window, cx);
            return;
        }
        if self.folders.list.len() < 2 {
            self.open_shown(path, line, window, cx);
            return;
        }
        // None of the folders holds it as text. One may as the disk spells it (a junction's
        // target, a short name): the backend looks, and refuses what is outside them all.
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        self.opens += 1;
        let (opens, generation) = (self.opens, self.generation);
        cx.spawn_in(window, async move |this, cx| {
            let found = {
                let full = full.clone();
                cx.background_spawn(async move { backend.project_folder_of(&at.session, &full) })
                    .await
            };
            let _ = this.update_in(cx, |this, window, cx| {
                // Something else was opened or shown meanwhile.
                if this.opens != opens || this.generation != generation {
                    return;
                }
                if let Some(folder) = found
                    && !same_folder(&folder, &shown)
                {
                    this.choose_folder(&folder, cx);
                }
                this.open_shown(&full, line, window, cx);
            });
        })
        .detach();
    }

    /// A pick in the finder: `path` inside the folder that was searched.
    pub fn open_picked(
        &mut self,
        at: &Place,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.as_deref() != Some(at.session.as_str()) {
            return;
        }
        if let Some(folder) = &at.folder
            && !self.folder.as_deref().is_some_and(|f| same_folder(f, folder))
        {
            if self.folders.find(folder).is_none() {
                let why = super::fs::Refused::NotInProject.message();
                self.notice(toast::Kind::Error, "Could not open the file", why, cx);
                return;
            }
            self.choose_folder(folder, cx);
        }
        self.open_shown(path, None, window, cx);
    }

    /// Shows a file of the folder shown. The tree catches up when the file has been read (its
    /// folders open, it is selected).
    fn open_shown(
        &mut self,
        path: &str,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.opens += 1;
        self.mode = Mode::File;
        self.view.update(cx, |v, cx| v.open(path, line, window, cx));
        cx.notify();
    }

    /// Shows the text of the skill `name`. It works without a thread: a skill belongs to none.
    pub fn open_skill(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.opens += 1;
        self.mode = Mode::File;
        self.view.update(cx, |v, cx| v.open_skill(name, window, cx));
        cx.notify();
    }

    /// The file's canonical path arrived: reveal it in the tree.
    fn on_shown(&mut self, rel: &str, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        if self.tree.begin("") {
            self.list(String::new(), cx);
        }
        for dir in self.tree.reveal(rel) {
            self.list(dir, cx);
        }
        self.reveal = Some(rel.to_string());
        self.scroll_to_reveal();
        cx.emit(FilesEvent::Shown(rel.to_string()));
        cx.notify();
    }

    fn on_view_event(
        &mut self,
        _: &Entity<FileView>,
        event: &ViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ViewEvent::Back => self.back(window, cx),
            ViewEvent::Notice(spec) => cx.emit(FilesEvent::Notice(spec.clone())),
            ViewEvent::ViewDiff(path) => cx.emit(FilesEvent::ViewDiff(path.clone())),
            ViewEvent::Shown(rel) => self.on_shown(rel, cx),
        }
    }

    /// Back from a file to the tree.
    pub fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = Mode::Tree;
        self.focus.focus(window, cx);
        // The file's row is where the tree was left.
        if let Some(path) = self.view.read(cx).shown().map(str::to_string) {
            self.reveal = Some(path);
            self.scroll_to_reveal();
        }
        cx.notify();
    }

    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.tree.collapse_all();
        cx.notify();
    }

    /// A click on row `ix`.
    fn click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let Some(row) = self.tree.rows().get(ix).cloned() else {
            return;
        };
        self.activate_row(&row, window, cx);
    }

    fn activate_row(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        match row.kind {
            RowKind::Note { .. } | RowKind::Draft { .. } => {}
            RowKind::Dir { .. } => {
                self.tree.select(&row.path);
                if let Some(dir) = self.tree.toggle(&row.path) {
                    self.list(dir, cx);
                }
            }
            RowKind::File => {
                self.tree.select(&row.path);
                self.open_shown(&row.path, None, window, cx);
            }
        }
        cx.notify();
    }

    fn key(&mut self, step: Step, cx: &mut Context<Self>) {
        // A name is being typed: the arrows, Home and End are the field's.
        if self.edit.is_some() {
            cx.propagate();
            return;
        }
        if let Some(dir) = self.tree.step(step) {
            self.list(dir, cx);
        }
        if let Some(ix) = self.tree.selected_row() {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn key_activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tree.selected_row() else {
            return;
        };
        if let Some(row) = self.tree.rows().get(ix).cloned() {
            self.activate_row(&row, window, cx);
        }
    }
}


// --- hidden files, the menu and the writes (CP10.11) --------------------------------------------------

impl FilesPanel {
    /// Whether dot-files and ignored entries are shown.
    pub fn show_hidden(&self) -> bool {
        self.tree.show_hidden()
    }

    /// Sets "Show hidden and ignored files" without telling anyone (the saved choice, when the
    /// app starts).
    pub fn set_show_hidden(&mut self, yes: bool, cx: &mut Context<Self>) {
        self.tree.set_show_hidden(yes);
        cx.notify();
    }

    /// The toolbar's button.
    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let yes = !self.tree.show_hidden();
        self.tree.set_show_hidden(yes);
        cx.emit(FilesEvent::HiddenChanged(yes));
        cx.notify();
    }

    /// Selects a row by its path (tests, and the menu's own paths).
    pub fn tree_select(&mut self, path: &str, cx: &mut Context<Self>) {
        self.tree.select(path);
        cx.notify();
    }

    /// What was cut or copied.
    pub fn clip(&self) -> Option<&Clip> {
        self.clip.as_ref()
    }

    /// The question waiting for an answer.
    pub fn asking(&self) -> Option<&Ask> {
        self.ask.as_ref()
    }

    /// Whether a name is being typed in the tree.
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The field a name is typed in.
    pub fn edit_input(&self) -> Option<&Entity<InputState>> {
        self.edit.as_ref().map(|e| &e.input)
    }

    /// Writes (new, rename, paste, duplicate, delete) in flight.
    pub fn writing(&self) -> usize {
        self.writing
    }

    fn notice(&mut self, kind: toast::Kind, title: &str, why: impl Into<String>, cx: &mut Context<Self>) {
        cx.emit(FilesEvent::Notice(ToastSpec::new(kind, title.to_string()).description(why)));
    }

    /// The folder an action on `path` works in: the folder itself, or the one a file is in.
    fn dir_of(&self, path: &str) -> String {
        match self.tree.rows().iter().find(|r| r.is_entry() && r.path == path) {
            Some(row) if row.is_dir() => path.to_string(),
            _ => super::tree::parent_of(path).to_string(),
        }
    }

    // --- the menu ---

    /// A right press on row `ix` (`None`: the empty part of the list, the project's folder): the
    /// tree's menu for what it is.
    fn context_menu(
        &mut self,
        ix: Option<usize>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The press is the tree's: not the list's behind a row, not the panel's.
        cx.stop_propagation();
        if self.edit.is_some() || self.session.is_none() {
            return;
        }
        let (path, target) = match ix {
            None => (None, TreeTarget::Background),
            Some(ix) => {
                let Some(row) = self.tree.rows().get(ix).cloned() else {
                    return;
                };
                // A note, the draft, or a link that leads out: nothing to do with it.
                if !row.is_entry() || row.escapes {
                    return;
                }
                let target = match (row.ignored, row.is_dir()) {
                    (true, folder) => TreeTarget::Ignored { folder },
                    (false, true) => TreeTarget::Folder,
                    (false, false) => TreeTarget::File,
                };
                self.tree.select(&row.path);
                (Some(row.path), target)
            }
        };
        self.focus.focus(window, cx);
        let panel = cx.weak_entity();
        let generation = self.generation;
        let can_mention = path.as_deref().is_some_and(|path| {
            folders::mention_path(&self.folders, self.folder.as_deref(), path).is_some()
        });
        let items = menu::tree_items(TreeMenu {
            target,
            can_mention,
            can_paste: self.clip.is_some(),
            any_open: self.tree.any_open(),
            run: Rc::new(move |action, window, cx| {
                let (panel, path) = (panel.clone(), path.clone());
                // After the menu has closed and given the focus back: a name typed in the tree
                // takes the focus, and must keep it.
                window.defer(cx, move |window, cx| {
                    let _ = panel.update(cx, |this, cx| {
                        // The row was of the folder the menu opened on, not of another since.
                        if this.generation == generation {
                            this.act(path.as_deref(), action, window, cx);
                        }
                    });
                });
            }),
        });
        menu::at_press(items, event, window, cx);
        cx.notify();
    }

    /// What a choice of the menu does; `path` is the row it was opened on (none: the project).
    pub fn act(
        &mut self,
        path: Option<&str>,
        action: TreeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = path.unwrap_or("");
        match action {
            TreeAction::NewFile => self.start_new(&self.dir_of(here), false, window, cx),
            TreeAction::NewFolder => self.start_new(&self.dir_of(here), true, window, cx),
            TreeAction::Reveal => self.reveal_in_explorer(here, cx),
            TreeAction::OpenDefault => self.open_default(here, cx),
            TreeAction::OpenInEditor => self.open_in_editor(here, cx),
            TreeAction::CopyPath => self.copy_abs_path(here, cx),
            TreeAction::CopyRelativePath => {
                cx.write_to_clipboard(ClipboardItem::new_string(here.to_string()));
                self.notice(toast::Kind::Info, "Path copied", here.to_string(), cx);
            }
            TreeAction::Cut | TreeAction::Copy => {
                if path.is_some() {
                    self.clip = Some(Clip {
                        items: vec![here.to_string()],
                        cut: action == TreeAction::Cut,
                    });
                    cx.notify();
                }
            }
            TreeAction::Paste => self.paste_into(&self.dir_of(here), cx),
            TreeAction::Duplicate => self.duplicate(here, cx),
            TreeAction::Rename => self.start_rename(here, window, cx),
            TreeAction::Delete => self.ask_delete(here, cx),
            TreeAction::Mention => self.mention(here, cx),
            TreeAction::CollapseAll => self.collapse_all(cx),
        }
    }

    /// The `@` reference of `path` goes to the composer.
    fn mention(&mut self, path: &str, cx: &mut Context<Self>) {
        use crate::thread::composer::mention::{Chip, ChipKind};
        let folder = self
            .tree
            .rows()
            .iter()
            .any(|r| r.is_entry() && r.path == path && r.is_dir());
        // A reference is read against the agent's folder: one of another folder is a full path
        // (as the composer's `@` menu names it).
        let Some(path) = folders::mention_path(&self.folders, self.folder.as_deref(), path) else {
            return;
        };
        let chip = if folder {
            Chip::of(ChipKind::Folder, &format!("{path}/"))
        } else {
            Chip::of(ChipKind::File, &path)
        };
        cx.emit(FilesEvent::Mention(chip.text));
    }

    /// What a call needs: the folder shown when it is asked, so that an answer or a write is of
    /// that folder whatever is shown when it lands.
    fn backend_call(&self, cx: &Context<Self>) -> Option<(Place, std::sync::Arc<dyn crate::model::Backend>)> {
        Some((self.place()?, self.app.read(cx).backend()?))
    }

    fn reveal_in_explorer(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let shown = cx
                .background_spawn(async move { backend.project_reveal(&at, &path) })
                .await;
            if let Err(why) = shown {
                let _ = this.update(cx, |this, cx| {
                    this.notice(toast::Kind::Error, "Could not open Explorer", why, cx)
                });
            }
        })
        .detach();
    }

    fn open_default(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move { backend.project_open_default(&at, &path) })
                .await;
            if let Err(why) = opened {
                let _ = this.update(cx, |this, cx| {
                    this.notice(toast::Kind::Error, "Could not open in the default app", why, cx)
                });
            }
        })
        .detach();
    }

    fn open_in_editor(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let opened = {
                let path = path.clone();
                cx.background_spawn(async move { backend.project_open(&at, &path, None) })
                    .await
            };
            let _ = this.update(cx, |this, cx| match opened {
                Ok(name) => this.notice(toast::Kind::Info, &format!("Opened in {name}"), path, cx),
                Err(why) => this.notice(toast::Kind::Error, "Could not open the file", why, cx),
            });
        })
        .detach();
    }

    fn copy_abs_path(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let abs = cx
                .background_spawn(async move { backend.project_abs(&at, &path) })
                .await;
            let _ = this.update(cx, |this, cx| match abs {
                Ok(abs) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(abs.clone()));
                    this.notice(toast::Kind::Info, "Path copied", abs, cx);
                }
                Err(why) => this.notice(toast::Kind::Error, "Could not copy the path", why, cx),
            });
        })
        .detach();
    }

    // --- a name typed in the tree ---

    fn make_edit(
        &mut self,
        kind: EditKind,
        text: String,
        select: Option<std::ops::Range<usize>>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Edit {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder(placeholder)
        });
        input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            match select {
                Some(range) => input.set_selected_range(range, cx),
                None => input.select_all(window, cx),
            }
            input.focus(window, cx);
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_edit(window, cx),
                // A click elsewhere in the window leaves the name unsaved; the window losing the
                // focus (Alt+Tab) or a menu opening on the field leaves it open.
                InputEvent::Blur if window.is_window_active() && !menu::is_open(window, cx) => {
                    this.cancel_edit(window, cx)
                }
                _ => {}
            },
        );
        Edit {
            kind,
            input,
            busy: false,
            _subscription: subscription,
        }
    }

    /// "New file" / "New folder" in folder `dir` (a path below the project, empty for the
    /// project): the folder opens and its first row is a field for the name.
    pub fn start_new(&mut self, dir: &str, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        self.drop_edit();
        self.ask = None;
        self.mode = Mode::Tree;
        if let Some(asked) = self.tree.begin_draft(dir, folder) {
            self.list(asked, cx);
        }
        let placeholder = if folder { "Folder name" } else { "File name" };
        let edit = self.make_edit(EditKind::New, String::new(), None, placeholder, window, cx);
        self.edit = Some(edit);
        if let Some(ix) = self.tree.draft_row() {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// F2 / "Rename": the row's name becomes a field, the name without its extension selected.
    pub fn start_rename(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_none() || path.is_empty() {
            return;
        }
        let Some(ix) = self.tree.row_of(path) else {
            return;
        };
        self.drop_edit();
        self.ask = None;
        let row = self.tree.rows()[ix].clone();
        let stem = match row.name.rfind('.') {
            Some(dot) if dot > 0 && !row.is_dir() => dot,
            _ => row.name.len(),
        };
        self.tree.select(path);
        let edit = self.make_edit(
            EditKind::Rename(path.to_string()),
            row.name.clone(),
            Some(0..stem),
            "Name",
            window,
            cx,
        );
        self.edit = Some(edit);
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Forgets the name being typed (and the draft row) without touching the focus.
    fn drop_edit(&mut self) {
        self.edit = None;
        self.tree.end_draft();
    }

    /// Escape, or leaving the field: nothing is made or renamed.
    pub fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.as_ref().is_none_or(|e| e.busy) {
            return;
        }
        self.drop_edit();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Enter: makes the file or folder, or renames. A name the core refuses is said in a notice
    /// and the field stays.
    pub fn commit_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        if edit.busy {
            return;
        }
        let name = edit.input.read(cx).value().trim().to_string();
        let rename = match &edit.kind {
            EditKind::Rename(path) => Some(path.clone()),
            EditKind::New => None,
        };
        let unchanged = rename
            .as_deref()
            .is_some_and(|p| p.rsplit('/').next() == Some(name.as_str()));
        if name.is_empty() || unchanged {
            self.cancel_edit(window, cx);
            return;
        }
        let draft = self.tree.draft().map(|(dir, folder)| (dir.to_string(), folder));
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        if let Some(edit) = self.edit.as_mut() {
            edit.busy = true;
        }
        let generation = self.generation;
        self.writing += 1;
        cx.spawn_in(window, async move |this, cx| {
            let asked = at.clone();
            let done = cx
                .background_spawn(async move {
                    match (&rename, &draft) {
                        (Some(path), _) => backend.project_rename(&at, path, &name),
                        (None, Some((dir, folder))) => {
                            backend.project_new(&at, dir, &name, *folder)
                        }
                        (None, None) => Err("There is nowhere to make it.".to_string()),
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.writing = this.writing.saturating_sub(1);
                if generation != this.generation {
                    this.landed_late(&asked, "Could not save the name", done.err(), cx);
                    return;
                }
                if let Some(edit) = this.edit.as_mut() {
                    edit.busy = false;
                }
                match done {
                    Ok(path) => {
                        this.drop_edit();
                        this.focus.focus(window, cx);
                        this.after_write(Some(path), cx);
                    }
                    Err(why) => {
                        this.notice(toast::Kind::Error, "Could not save the name", why, cx);
                        if let Some(edit) = &this.edit {
                            edit.input.update(cx, |input, cx| input.focus(window, cx));
                        }
                    }
                }
            });
        })
        .detach();
    }

    // --- the other writes ---

    /// The tree lists again after a write: the project and every open folder, with the folders
    /// above `select` opened and the entry selected and scrolled to.
    fn after_write(&mut self, select: Option<String>, cx: &mut Context<Self>) {
        let mut dirs = std::collections::BTreeSet::new();
        if let Some(path) = &select {
            dirs.extend(self.tree.reveal(path));
            self.reveal = Some(path.clone());
        }
        dirs.extend(self.tree.invalidate());
        for dir in dirs {
            self.list(dir, cx);
        }
        self.read_changes(cx);
        self.scroll_to_reveal();
        cx.notify();
    }

    /// A write of `asked` was answered after another folder or thread was shown: a failure is said
    /// all the same (nothing on screen would), and the tree lists again if that folder is back.
    fn landed_late(
        &mut self,
        asked: &Place,
        failure: &'static str,
        why: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(why) = why {
            self.notice(toast::Kind::Error, failure, why, cx);
        }
        if self.place().as_ref() == Some(asked) {
            self.refresh(cx);
        }
    }

    /// Runs `write` (a backend call) on a background task; `then` gets what it answered.
    fn write<T: Send + 'static>(
        &mut self,
        failure: &'static str,
        write: impl FnOnce(&dyn crate::model::Backend, &Place) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some((at, backend)) = self.backend_call(cx) else {
            return;
        };
        let generation = self.generation;
        self.writing += 1;
        cx.spawn(async move |this, cx| {
            let asked = at.clone();
            let done = cx
                .background_spawn(async move { write(backend.as_ref(), &at) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.writing = this.writing.saturating_sub(1);
                if generation != this.generation {
                    this.landed_late(&asked, failure, done.err(), cx);
                    return;
                }
                match done {
                    Ok(value) => then(this, value, cx),
                    Err(why) => {
                        this.notice(toast::Kind::Error, failure, why, cx);
                        // What was refused may have changed meanwhile: look again.
                        this.after_write(None, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Ctrl+V / "Paste": what was cut or copied goes into folder `dest`.
    pub fn paste_into(&mut self, dest: &str, cx: &mut Context<Self>) {
        let Some(clip) = self.clip.clone() else {
            return;
        };
        let dest = dest.to_string();
        let target = dest.clone();
        self.write(
            if clip.cut { "Could not move" } else { "Could not paste" },
            {
                let clip = clip.clone();
                move |backend, at| backend.project_paste(at, &clip.items, &dest, clip.cut)
            },
            move |this, pasted, cx| {
                if clip.cut {
                    this.clip = None;
                }
                this.tree.open_dir(&target);
                this.after_write(pasted.first().cloned(), cx);
            },
            cx,
        );
    }

    pub fn duplicate(&mut self, path: &str, cx: &mut Context<Self>) {
        let path = path.to_string();
        self.write(
            "Could not duplicate",
            move |backend, at| backend.project_duplicate(at, &path),
            |this, copy, cx| this.after_write(Some(copy), cx),
            cx,
        );
    }

    /// Delete: asks first, in a bar under the tree.
    pub fn ask_delete(&mut self, path: &str, cx: &mut Context<Self>) {
        if path.is_empty() || self.session.is_none() {
            return;
        }
        let folder = self
            .tree
            .rows()
            .iter()
            .any(|r| r.is_entry() && r.path == path && r.is_dir());
        self.drop_edit();
        self.ask = Some(Ask {
            path: path.to_string(),
            folder,
        });
        cx.notify();
    }

    pub fn cancel_ask(&mut self, cx: &mut Context<Self>) {
        if self.ask.take().is_some() {
            cx.notify();
        }
    }

    /// "Move to Recycle Bin" in the question.
    pub fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.take() else {
            return;
        };
        let path = ask.path.clone();
        self.write(
            "Could not delete",
            move |backend, at| backend.project_delete(at, &ask.path),
            move |this, (), cx| {
                // What was waiting to be pasted from there is gone with it.
                let below = format!("{path}/");
                if let Some(clip) = &mut this.clip {
                    clip.items.retain(|i| *i != path && !i.starts_with(&below));
                    if clip.items.is_empty() {
                        this.clip = None;
                    }
                }
                this.after_write(None, cx);
            },
            cx,
        );
        cx.notify();
    }

    /// F2.
    fn key_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() || !self.focus.contains_focused(window, cx) {
            cx.propagate();
            return;
        }
        if let Some(path) = self.tree.selected().map(str::to_string) {
            self.start_rename(&path, window, cx);
        }
    }

    /// Ctrl+Shift+Enter.
    fn key_open_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() || !self.focus.is_focused(window) {
            cx.propagate();
            return;
        }
        if let Some(path) = self.tree.selected().map(str::to_string) {
            self.open_default(&path, cx);
        }
    }

    /// Delete.
    fn key_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() || !self.focus.is_focused(window) {
            cx.propagate();
            return;
        }
        if let Some(path) = self.tree.selected().map(str::to_string) {
            self.ask_delete(&path, cx);
        }
    }

    /// Escape.
    fn key_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() {
            self.cancel_edit(window, cx);
        } else if self.ask.is_some() {
            self.cancel_ask(cx);
        } else {
            cx.propagate();
        }
    }
}

// --- drawing ----------------------------------------------------------------------------------------

fn sized(name: IconName, size: f32) -> gpui_kit::component::Icon {
    icon(name).with_size(KitSize::Size(px(size)))
}

fn id2(name: &'static str, n: usize) -> ElementId {
    ElementId::NamedInteger(name.into(), n as u64)
}

impl FilesPanel {
    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let refreshing = self.pending > 0;
        let any_open = self.tree.any_open();
        let shortcut = keymap::find("files.find")
            .and_then(keymap::shortcut_label)
            .unwrap_or_default();
        div()
            .id("files-toolbar")
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(crate::design::panel::HEADER_HEIGHT))
            .flex_shrink_0()
            // The refresh icon over the rows' chevrons; the buttons as high as the search beside
            // them (CP12.14, look 1).
            .pl(px(2.))
            .pr(px(8.))
            .border_b_1()
            .border_color(palette.border.hsla())
            .child(
                icon_button("files-refresh", IconName::RefreshCw, "Refresh")
                    .variant(Variant::GhostMuted)
                    .size(Size::Sm)
                    .disabled(refreshing)
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .child(
                div()
                    .id("files-search")
                    .control(gpui_kit::Role::Button, "Search files", palette.ring.hsla())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_size(text::XS.size())
                    .text_color(palette.muted_foreground.hsla())
                    .hover(move |s| s.bg(palette.accent.hsla().opacity(0.6)))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FilesEvent::OpenFinder)))
                    .child(sized(IconName::Search, 14.))
                    .child(div().flex_1().min_w_0().truncate().child("Search files"))
                    .when(!shortcut.is_empty(), |d| d.child(KbdGroup::new(&shortcut)))
                    .probe(),
            )
            .child(
                icon_button("files-hidden", IconName::Eye, "Show hidden and ignored files")
                    .variant(Variant::GhostMuted)
                    .size(Size::Sm)
                    .selected(self.tree.show_hidden())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_hidden(cx))),
            )
            .child(
                icon_button(
                    "files-collapse",
                    IconName::ChevronsDownUp,
                    "Collapse all",
                )
                .variant(Variant::GhostMuted)
                .size(Size::Sm)
                .disabled(!any_open)
                .on_click(cx.listener(|this, _, _, cx| this.collapse_all(cx))),
            )
            .probe()
            .into_any_element()
    }

    fn row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let Some(row) = self.tree.rows().get(ix) else {
            return div().h(px(ROW_HEIGHT)).into_any_element();
        };
        let muted = palette.muted_foreground.hsla();
        let left = px(8. + row.depth as f32 * INDENT);
        let selected = self.tree.selected() == Some(row.path.as_str()) && !row.is_note();
        let base = div()
            .id(id2("file-row", ix))
            .flex()
            .w_full()
            .items_center()
            .gap(px(6.))
            .h(px(ROW_HEIGHT))
            .pl(left)
            .pr(px(8.))
            .overflow_hidden();
        match &row.kind {
            RowKind::Draft { dir } => {
                let dir = *dir;
                let input = self.edit.as_ref().map(|e| e.input.clone());
                base.child(div().flex_shrink_0().size(px(14.)))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(muted)
                            .child(sized(
                                if dir { IconName::FolderClosed } else { IconName::File },
                                14.,
                            )),
                    )
                    .child(self.name_field(input, if dir { "Folder name" } else { "File name" }, &palette))
                    .probe()
                    .into_any_element()
            }
            RowKind::Note { error } => base
                .pl(left + px(20.))
                .text_size(text::XXS2.size())
                .text_color(if *error {
                    palette.destructive_foreground.hsla()
                } else {
                    muted
                })
                .child(div().min_w_0().truncate().child(super::fs::shown_name(&row.name)))
                .probe()
                .into_any_element(),
            kind => {
                let is_dir = matches!(kind, RowKind::Dir { .. });
                let open = matches!(kind, RowKind::Dir { open: true });
                let cut = self
                    .clip
                    .as_ref()
                    .is_some_and(|c| c.cut && c.items.iter().any(|i| *i == row.path));
                let dim = row.ignored || row.escapes || cut;
                // Muted and not faded: a dimmed name is still read (4.5:1, CP12.7).
                let name_color = if dim {
                    muted
                } else {
                    palette.foreground.hsla()
                };
                let renaming = match &self.edit {
                    Some(Edit { kind: EditKind::Rename(path), input, .. }) if *path == row.path => {
                        Some(input.clone())
                    }
                    _ => None,
                };
                base.cursor_pointer()
                    // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.context_menu(Some(ix), event, window, cx)
                        }),
                    )
                    .named(gpui_kit::Role::TreeItem, super::fs::shown_name(&row.name))
                    .aria_selected(selected)
                    .when(is_dir, |d| d.aria_expanded(open))
                    .when(selected, |d| d.aria_active_descendant())
                    .when(selected, |d| d.bg(palette.accent.hsla()))
                    .hover(move |s| s.bg(palette.accent.hsla().opacity(0.6)))
                    .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
                    .child(
                        div()
                            .id(id2("file-chevron", ix))
                            .flex_shrink_0()
                            .size(px(14.))
                            .text_color(muted)
                            .when(is_dir, |d| {
                                d.child(sized(
                                    if open {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    },
                                    14.,
                                ))
                            })
                            .probe(),
                    )
                    .child(
                        div()
                            .id(id2("file-icon", ix))
                            .flex_shrink_0()
                            .text_color(if dim { muted.opacity(0.6) } else { muted })
                            .child(sized(
                                match (is_dir, open) {
                                    (true, true) => IconName::FolderOpen,
                                    (true, false) => IconName::FolderClosed,
                                    (false, _) => file_icon(&row.name),
                                },
                                14.,
                            ))
                            .probe(),
                    )
                    .child(match renaming {
                        Some(input) => self.name_field(Some(input), "Name", &palette),
                        None => div()
                            .id(id2("file-name", ix))
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(text::XS.size())
                            .text_color(name_color)
                            .child(SharedString::from(super::fs::shown_name(&row.name)))
                            .probe()
                            .into_any_element(),
                    })
                    .children(match (is_dir, self.change_of(&row.path)) {
                        // As the Diff tab marks a file: its letter in its colour.
                        (false, Some(status)) => Some(letter_box(
                            id2("file-change", ix),
                            status,
                            &palette,
                            &cx.theme().mono_font_family.clone(),
                        )),
                        // A folder that holds a change: a dot.
                        (true, _) => self.changed_dir(&row.path).map(|status| {
                            div()
                                .id(id2("file-change-dot", ix))
                                .flex_shrink_0()
                                .size(px(16.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .size(px(6.))
                                        .rounded_full()
                                        .bg(status_color(status, &palette)),
                                )
                                .probe()
                                .into_any_element()
                        }),
                        _ => None,
                    })
                    .when(row.escapes, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_color(muted)
                                .child(sized(IconName::Lock, 12.)),
                        )
                    })
                    .probe()
                    .into_any_element()
            }
        }
    }

    /// The field a name is typed in, in a row: Zed's project panel look (an inset field with a
    /// ring, filling the row's name), on the panel's own surface (the canvas, `background`, is
    /// pure black in the dark theme and stood out darker than the panel around it).
    ///
    /// The text is the rows' size and starts where the row's name does, so a name does not jump
    /// when Rename opens: Kit's `Input` sets its own text size and padding (a wrapper's
    /// `text_size` does not reach it), so both are set on the `Input`, and the field is pulled
    /// left by its border and inner padding ([`NAME_FIELD_INSET`]).
    fn name_field(
        &self,
        input: Option<Entity<InputState>>,
        label: &'static str,
        palette: &Palette,
    ) -> AnyElement {
        let Some(input) = input else {
            return div().flex_1().into_any_element();
        };
        div()
            .id("files-name-field")
            .flex_1()
            .min_w_0()
            .h(px(22.))
            .ml(px(-NAME_FIELD_INSET))
            .flex()
            .items_center()
            .rounded(radius::SM)
            .border_1()
            .border_color(palette.ring.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .overflow_hidden()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&input)
                        .aria_label(label)
                        .appearance(false)
                        .xsmall()
                        .text_size(text::XS.size())
                        .pl(px(NAME_FIELD_INSET - 1.))
                        .pr(px(4.)),
                ),
            )
            .probe()
            .into_any_element()
    }

    /// "Move X to the Recycle Bin?", under the tree (the diff tab's revert bar, the same shape).
    fn ask_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.ask.as_ref()?;
        let palette = cx.design_theme().palette;
        let name = ask.path.rsplit('/').next().unwrap_or(&ask.path).to_string();
        let (cancel, accept) = (cx.entity(), cx.entity());
        let question = Confirm::new(
            "files-confirm",
            format!("Move {} to the Recycle Bin?", super::fs::shown_name(&name)),
            "Move to Recycle Bin",
        )
        .line(if ask.folder {
            "The folder and everything in it. You can put it back from the Recycle Bin."
        } else {
            "You can put it back from the Recycle Bin."
        })
        // It can be put back: never red.
        .accept_id("files-confirm-ok")
        .on_cancel(move |_, cx| cancel.update(cx, |this, cx| this.cancel_ask(cx)))
        .on_accept(move |_, cx| accept.update(cx, |this, cx| this.confirm_delete(cx)));
        Some(
            div()
                .id("files-confirm")
                .flex_shrink_0()
                .p(px(10.))
                .border_t_1()
                .border_color(palette.border.hsla())
                .bg(palette.warning_surface.hsla())
                .child(question)
                .probe()
                .into_any_element(),
        )
    }

    fn message(
        &self,
        id: &'static str,
        text_: String,
        palette: &Palette,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id(id)
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .p(px(24.))
            .text_size(text::XS.size())
            .text_center()
            .text_color(palette.muted_foreground.hsla())
            .child(text_)
    }

    fn tree_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        if self.session.is_none() {
            return self
                .message(
                    "files-empty",
                    "Open a thread to see its files.".to_string(),
                    &palette,
                )
                .probe()
                .into_any_element();
        }
        if let Some(why) = self.tree.root_failure() {
            return self
                .message("files-failed", why.to_string(), &palette)
                .text_color(palette.destructive_foreground.hsla())
                .child(
                    crate::design::button::Button::new("files-retry", "Try again")
                        .variant(Variant::Outline)
                        .size(Size::Xs)
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
                .probe()
                .into_any_element();
        }
        if !self.tree.root_loaded() {
            return self
                .message(
                    "files-loading",
                    "Reading the folder...".to_string(),
                    &palette,
                )
                .probe()
                .into_any_element();
        }
        if self.tree.rows().is_empty() {
            let text = if self.tree.show_hidden() || self.tree.root_empty() {
                "This folder is empty."
            } else {
                "This folder has only hidden or ignored files. Turn on \"Show hidden and ignored files\" to see them."
            };
            return self
                .message("files-empty", text.to_string(), &palette)
                .probe()
                .into_any_element();
        }
        let panel = cx.entity();
        let count = self.tree.rows().len();
        div()
            .id("files-list")
            .flex_1()
            .min_h_0()
            // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.context_menu(None, event, window, cx)
                }),
            )
            .child(
                uniform_list("files-rows", count, move |range: Range<usize>, _, cx| {
                    panel.update(cx, |p, cx| {
                        range.map(|ix| p.row(ix, cx)).collect::<Vec<_>>()
                    })
                })
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .probe()
            .into_any_element()
    }
}

impl Render for FilesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let root = div()
            .id("files-panel")
            .probe()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .control(gpui_kit::Role::Tree, "Project files", palette.ring.hsla())
            // With a button of the toolbar focused, Enter and Space are the button's.
            .on_action(cx.listener(|this, _: &TreeDown, _, cx| this.key(Step::Down, cx)))
            .on_action(cx.listener(|this, _: &TreeUp, _, cx| this.key(Step::Up, cx)))
            .on_action(cx.listener(|this, _: &TreeFirst, _, cx| this.key(Step::First, cx)))
            .on_action(cx.listener(|this, _: &TreeLast, _, cx| this.key(Step::Last, cx)))
            .on_action(cx.listener(|this, _: &TreeExpand, _, cx| this.key(Step::Expand, cx)))
            .on_action(cx.listener(|this, _: &TreeCollapse, _, cx| this.key(Step::Collapse, cx)))
            .on_action(cx.listener(|this, _: &TreeRename, window, cx| this.key_rename(window, cx)))
            .on_action(cx.listener(|this, _: &TreeDelete, window, cx| this.key_delete(window, cx)))
            .on_action(cx.listener(|this, _: &TreeCancel, window, cx| this.key_cancel(window, cx)))
            .on_action(cx.listener(|this, _: &TreeOpenDefault, window, cx| {
                this.key_open_default(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &TreeActivate, window, cx| {
                    if !this.focus.is_focused(window) {
                        cx.propagate();
                        return;
                    }
                    this.key_activate(window, cx)
                }),
            )
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .text_color(palette.foreground.hsla());
        match self.mode {
            Mode::File => root.child(self.view.clone()),
            Mode::Tree => root
                .child(self.toolbar(cx))
                .child(self.tree_body(cx))
                .children(self.ask_bar(cx)),
        }
    }
}
