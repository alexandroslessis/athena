//! The diff tab, two pages in one place as the Files tab is: the changed files of a scope as a
//! list (flat or as a folder tree, status letter and `+N -M` for each), and, for the file that is
//! clicked, its diff with a way back. A scope switch over the list (this turn, the working tree
//! against `HEAD`, the branch since it left its trunk); over a file its counts, line wrap, inline
//! or side by side, "open in editor", and revert after a confirmation.
//!
//! **Which folder (v0.5.16).** A project of more than one folder has the Files tab's folder menu on
//! this tab too ([`super`]), with a choice of its own per thread ([`DiffPanel::choose_folder`],
//! [`DiffPanelEvent::FolderChosen`]). It starts on the folder the agent works in, whose list is that
//! of the whole repository; another folder's list is what changed inside it.
//!
//! **What keeps it fast (CP8.8).** The tab reads the scope's *list* first: paths, statuses and
//! counts, no hunks ([`crate::model::Backend::diff_list`]: `git diff --raw --numstat` and the
//! untracked files counted in-process, three `git` calls whatever the number of files). The hunks
//! of a file are read when it is opened ([`crate::model::Backend::diff_files`]), parsed on a
//! background thread, and only then given to GPUI Kit, which holds that one file (it prepares
//! syntax colours and word-level changes for every file it is given). A file of more than
//! [`HUGE_FILE`] changed lines, or an untracked file over the core's read limit (an attachment
//! copy of up to 1 GiB), is never read: opening it says so. Files over [`HIGHLIGHT_MAX`] changed
//! lines are drawn without syntax colours. Every read runs off the UI thread; an answer to a list
//! or a file that is no longer asked for is dropped.
//!
//! **Refreshes keep the view.** The open file stays open across refreshes (a turn ending, the
//! window coming back) while it is still changed; its hunks are read again and, when they are the
//! same, Kit is not touched. One that is no longer changed gives way to the list.
//!
//! The idea of the two steps is Zed's (`crates/project/src/git_store`: the status list and `git
//! diff --numstat` counts first; `crates/git_ui/src/diff_multibuffer.rs`: files loaded one by one
//! in the background, stale loads dropped with their task); no Zed code is in here.
//!
//! The diff itself is GPUI Kit's `Diff` ("readonly, virtualized patch display inspired by Diffs
//! from Pierre", `gpui_kit::component::diff`): a virtual list of the file's rows, hunk separators,
//! word-level changes, its own selection and copy, and horizontal scroll (or soft wrap). Its own
//! file header is hidden: the page has ours.
//!
//! The panel never reads the core: it asks the [`crate::model::Backend`] (through the app model)
//! on a background task.
//!
//! t3code: `apps/web/src/components/DiffPanel.tsx` (the toolbar: counts, refresh, unified or
//! split, wrap; the segmented controls), `diffs/DiffFileTree.tsx` + `diffFileTree.logic.ts` (the
//! list as a tree, a status for each file), `diffs/DiffFileStatus.tsx` (a partial diff's mark),
//! `diffs/StyledDiffCodeView.tsx` (the code's colours), `files/FilePreviewPanel.tsx` (the file
//! page's header, as [`super::viewer`]). References: `sidebar-diff.png` (the toolbar),
//! `sidebar-diff-content.png` (a file: line numbers, added lines in green). Gallery stories:
//! `panel-diff`, `panel-folders`.
//!
//! Not copied: t3code's accordion of every file's diff under the list (ours until v0.5.16; the
//! user's choice: one file at a time, as the Files tab shows them), review comments on lines, the
//! pierre file-tree icons, the "hide test files" switch.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use crate::design::a11y::AccessibleExt as _;
use athena_core::project_path::{lexical, plain};
use athena_core::projects::path_key;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Render, ScrollStrategy, SharedString, StatefulInteractiveElement as _,
    Styled as _, UniformListScrollHandle, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _, Size as KitSize,
        diff::{Diff, DiffFile, DiffMode, DiffState},
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::data::{
    DiffList, DiffRequest, Entry, Revert, Scope, Status, blob_of, names_file, parse_patch,
    sections_of,
};
use super::folders::{Choices, Folders, same_folder};
use crate::design::{
    MiddleTruncate, Palette, ToastSpec,
    button::{Button, Size, Variant, icon_button},
    icons::icon,
    toast,
    tokens::{TextWeight as _, radius, text},
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::model::AppModel;
use crate::theme::DesignTheme as _;
use crate::thread::cards::diff_colors;
use crate::thread::diff::compact_count;
use crate::thread::{ThreadModel, tools};

/// A file with more changed lines than this is not read: opening it says so (the editor shows it).
pub const HUGE_FILE: usize = 20_000;
/// A file with more changed lines than this is drawn without syntax colours (Kit prepares them
/// on a background thread, about 1.6 ms a line in a debug build).
pub const HIGHLIGHT_MAX: usize = 2_000;
/// A row of the file list.
pub const LIST_ROW: f32 = 26.;

/// The language a file is drawn in when it is not highlighted (Kit skips syntax for it).
const PLAIN: &str = "text";

/// `bytes` for a person: "1.0 GiB", "12 MiB", "640 KiB".
pub fn human_size(bytes: u64) -> String {
    const KIB: f64 = 1024.;
    let b = bytes as f64;
    if b >= KIB * KIB * KIB {
        format!("{:.1} GiB", b / (KIB * KIB * KIB))
    } else if b >= KIB * KIB {
        format!("{:.0} MiB", b / (KIB * KIB))
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} bytes")
    }
}

/// Why `entry`'s hunks are never read (opening it shows this instead), or `None`.
pub fn not_shown_why(entry: &Entry) -> Option<String> {
    let lines = entry.added + entry.removed;
    match entry.size {
        Some(size) if entry.untracked && size > athena_core::git_review::UNTRACKED_READ_MAX => {
            Some(format!(
                "This new file is too large to show here ({}).",
                human_size(size)
            ))
        }
        _ if lines > HUGE_FILE => Some(format!(
            "{} changed lines are too many to show here.",
            compact_count(lines.min(u32::MAX as usize) as u32)
        )),
        _ => None,
    }
}

/// A file's hunks, read and parsed.
struct Loaded {
    file: DiffFile,
    /// The patch section it was parsed from (a refresh that reads the same keeps Kit as it is).
    text: String,
    /// Changes when the hunks change (tests).
    id: u64,
    blob: Option<String>,
    /// Read since the list was last read (a refresh marks it stale).
    fresh: bool,
}

/// The file whose diff is shown.
struct OpenFile {
    path: String,
    loaded: Option<Loaded>,
    /// Its hunks are being read.
    loading: bool,
    /// They could not be read: why.
    failed: Option<String>,
}

/// What the page of the open file shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileShow {
    /// Its hunks are being read.
    Loading,
    /// Kit draws its hunks.
    Open,
    /// It is never read (too large): why.
    NotShown(String),
    /// The read failed: why.
    Failed(String),
}

/// Where the read stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Nothing asked for yet (no thread, or the tab was never shown).
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// A revert the user was asked to confirm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub path: String,
    pub kind: Revert,
    /// The file's blob id in the diff the user was shown: the backend refuses the revert when
    /// the file has changed since.
    pub seen: Option<String>,
}

/// What a read gave, as the panel shows it.
#[derive(Clone)]
struct Shown {
    scope: Scope,
    entries: Arc<Vec<Entry>>,
    unreadable: Vec<(String, String)>,
    note: Option<String>,
    skipped: usize,
    revert: Revert,
    /// The list as the backend answered it (what its files are compared with, the sections it
    /// already had), for the hunks read later.
    list: Arc<DiffList>,
}

/// A row of the file list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRow {
    Dir {
        name: String,
        path: String,
        depth: usize,
        open: bool,
        added: u32,
        removed: u32,
    },
    File {
        /// The index into the entries.
        entry: usize,
        depth: usize,
        /// Shown with its folder (the flat list) rather than by its name alone (the tree).
        full_path: bool,
    },
}

/// What the panel tells its owner.
#[derive(Clone, Debug)]
pub enum DiffPanelEvent {
    /// Something to say with a toast.
    Notice(ToastSpec),
    /// A read finished (the owner may now know whether a file is among the changes).
    Loaded,
    /// A revert went through (the thread's header re-reads git).
    Reverted,
    /// The folder shown was chosen for a thread (`None`: the agent's again): the owner remembers
    /// it in `native-ui.json`.
    FolderChosen(String, Option<String>),
}

pub struct DiffPanel {
    app: Entity<AppModel>,
    thread: Option<Entity<ThreadModel>>,
    /// The thread's folders, as the Files tab has them, and the one shown.
    folders: Folders,
    folder: Option<String>,
    /// The folder each thread was left on.
    choices: Choices,
    scope: Scope,
    phase: Phase,
    shown: Option<Shown>,
    /// The file whose diff is shown instead of the list.
    open: Option<OpenFile>,
    /// What draws it.
    diff: Entity<DiffState>,
    generation: u64,
    split: bool,
    wrap: bool,
    tree_view: bool,
    closed: HashSet<String>,
    rows: Arc<Vec<ListRow>>,
    list_scroll: UniformListScrollHandle,
    focus: FocusHandle,
    confirm: Option<Confirm>,
    /// A revert is under way.
    busy: bool,
    /// A file to show once the next read is in.
    pending: Option<String>,
    /// How many reads were started (tests).
    reads: usize,
    /// The panel is on screen with this tab shown: only then does it read.
    visible: bool,
    /// What was read is out of date (a turn ended while the panel was hidden).
    stale: bool,
    /// When the last read started (the window coming forward reads again after a pause).
    last: Option<std::time::Instant>,
    /// The scope of the read under way.
    reading: Option<Scope>,
    /// Reads of hunks started: the answer to any but the last is dropped, and so is the last one's
    /// when a newer list or another file took its place.
    load: u64,
    next_id: u64,
}

impl EventEmitter<DiffPanelEvent> for DiffPanel {}

impl DiffPanel {
    pub fn new(app: Entity<AppModel>, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffState::new(Vec::new(), cx).with_mode(DiffMode::Unified));
        Self {
            app,
            thread: None,
            folders: Folders::default(),
            folder: None,
            choices: Choices::default(),
            scope: Scope::default(),
            phase: Phase::Idle,
            shown: None,
            open: None,
            diff,
            generation: 0,
            split: false,
            wrap: true,
            tree_view: false,
            closed: HashSet::new(),
            rows: Arc::default(),
            list_scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            confirm: None,
            busy: false,
            pending: None,
            reads: 0,
            visible: false,
            stale: false,
            last: None,
            reading: None,
            load: 0,
            next_id: 0,
        }
    }

    // --- what the owner asks and learns ---------------------------------------------------------

    /// The thread whose changes are shown (`None`: no thread open). A different thread drops what
    /// was shown and what was opened; the owner names its folders ([`Self::set_folders`]) and
    /// refreshes when the panel is visible.
    pub fn set_thread(&mut self, thread: Option<Entity<ThreadModel>>, cx: &mut Context<Self>) {
        if self.thread == thread {
            return;
        }
        self.thread = thread;
        self.folders = Folders::default();
        self.folder = None;
        self.reset(cx);
    }

    /// Forgets what was read: another thread or folder.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.shown = None;
        self.confirm = None;
        self.pending = None;
        self.phase = Phase::Idle;
        self.reading = None;
        self.rows = Arc::default();
        self.closed.clear();
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.close_file(cx);
        cx.notify();
    }

    /// The thread's folders, whenever the owner learns them: the one shown stays while it is one
    /// of them.
    pub fn set_folders(&mut self, folders: &Folders, cx: &mut Context<Self>) {
        if self.folders != *folders {
            self.folders = folders.clone();
            self.follow_choice(cx);
        }
    }

    /// The saved choices, from `native-ui.json`, when the app starts.
    pub fn set_folder_choices(&mut self, choices: Choices, cx: &mut Context<Self>) {
        self.choices = choices;
        self.follow_choice(cx);
    }

    /// Shows the folder chosen for the open thread while the project has it, else the agent's.
    fn follow_choice(&mut self, cx: &mut Context<Self>) {
        let before = self.elsewhere().map(str::to_string);
        self.folder = self
            .session(cx)
            .and_then(|session| self.folders.find(self.choices.get(&session)?))
            .or_else(|| self.folders.find(&self.folders.own))
            .map(str::to_string);
        let same = match (before.as_deref(), self.elsewhere()) {
            (Some(a), Some(b)) => same_folder(a, b),
            (a, b) => a == b,
        };
        if !same {
            self.reset(cx);
            self.show(cx);
        }
    }

    /// Shows the changes in `folder`, one of the thread's (any other is ignored), and remembers it
    /// for this thread. The one shown already goes back to its list.
    pub fn choose_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        let (Some(session), Some(folder)) = (
            self.session(cx),
            self.folders.find(folder).map(str::to_string),
        ) else {
            return;
        };
        let keep = (!same_folder(&folder, &self.folders.own)).then_some(folder.as_str());
        if self.choices.set(&session, keep) {
            cx.emit(DiffPanelEvent::FolderChosen(session, keep.map(str::to_string)));
        }
        if self.folder.as_deref().is_some_and(|f| same_folder(f, &folder)) {
            self.back(cx);
        } else {
            self.follow_choice(cx);
        }
    }

    fn session(&self, cx: &App) -> Option<String> {
        let thread = self.thread.as_ref()?;
        Some(thread.read(cx).session().to_string())
    }

    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    /// The folder shown.
    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }

    /// The folder shown, when it is not the one the agent works in.
    pub fn elsewhere(&self) -> Option<&str> {
        self.folder
            .as_deref()
            .filter(|f| !same_folder(f, &self.folders.own))
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn entries(&self) -> &[Entry] {
        self.shown.as_ref().map_or(&[], |s| s.entries.as_slice())
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn confirm(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }

    pub fn state(&self) -> &Entity<DiffState> {
        &self.diff
    }

    pub fn rows(&self) -> &[ListRow] {
        &self.rows
    }

    pub fn is_split(&self) -> bool {
        self.split
    }

    pub fn is_wrapped(&self) -> bool {
        self.wrap
    }

    pub fn is_tree(&self) -> bool {
        self.tree_view
    }

    /// The entry `path` names (as a card or a link spelled it).
    fn find(&self, path: &str) -> Option<&Entry> {
        // The file of exactly that path before one it only ends like (`README.md` for
        // `web/README.md`).
        let entries = self.entries();
        let exact = entries.iter().find(|e| e.path == path);
        exact.or_else(|| entries.iter().find(|e| names_file(path, &e.path)))
    }

    /// Whether `path` is changed in the working tree, as far as the working tree's changes have
    /// been read (`None`: they have not: another scope is shown, or nothing was read).
    pub fn working_tree_has(&self, path: &str) -> Option<bool> {
        let shown = self.shown.as_ref()?;
        (shown.scope == Scope::WorkingTree).then(|| self.find(path).is_some())
    }

    /// The changed file that is `file` on disk, by its path in the repository (`None`: it is not
    /// changed, or the working tree's changes have not been read). For a file of another of the
    /// project's folders (CP11.15), where the name alone would match a file of the same name.
    pub fn working_tree_change_at(&self, file: &std::path::Path) -> Option<String> {
        let shown = self.shown.as_ref()?;
        if shown.scope != Scope::WorkingTree {
            return None;
        }
        let top = shown.list.top.as_ref()?;
        let key = |p: &std::path::Path| path_key(&lexical(&plain(p)).to_string_lossy());
        let wanted = key(file);
        shown
            .entries
            .iter()
            .find(|e| key(&top.join(&e.path)) == wanted)
            .map(|e| e.path.clone())
    }

    /// The file whose diff is shown (`None`: the list is).
    pub fn open_path(&self) -> Option<&str> {
        self.open.as_ref().map(|o| o.path.as_str())
    }

    /// Which read of the open file's hunks Kit shows (a new number when they changed; tests).
    pub fn load_id(&self) -> Option<u64> {
        self.open.as_ref()?.loaded.as_ref().map(|l| l.id)
    }

    /// What the open file's page shows.
    pub fn file_show(&self) -> Option<FileShow> {
        let open = self.open.as_ref()?;
        let entry = self.entries().iter().find(|e| e.path == open.path);
        Some(if let Some(why) = &open.failed {
            FileShow::Failed(why.clone())
        } else if let Some(why) = entry.and_then(not_shown_why) {
            FileShow::NotShown(why)
        } else if open.loaded.is_some() {
            FileShow::Open
        } else {
            FileShow::Loading
        })
    }

    /// Opens the file `path` names (a card, a link); when it is not among the changes read, once
    /// they are read again ([`Self::show`] follows). One that is not changed shows the list.
    pub fn show_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let current = self.shown.as_ref().is_some_and(|s| s.scope == self.scope);
        let found = current.then(|| self.find(path)).flatten();
        match found.map(|e| e.path.clone()) {
            Some(found) => {
                self.pending = None;
                self.open_file(&found, cx);
            }
            None => {
                self.stale |= current;
                self.pending = Some(path.to_string());
            }
        }
    }

    // --- reading ----------------------------------------------------------------------------------

    fn request(&self, cx: &App) -> Option<DiffRequest> {
        let thread = self.thread.as_ref()?.read(cx);
        Some(DiffRequest {
            session: thread.session().to_string(),
            folder: self.elsewhere().map(str::to_string),
            scope: self.scope,
            turn: thread.turn_context(),
        })
    }

    /// Reads the list of the current scope in the background (paths and counts, no hunks); what
    /// is shown stays until the answer arrives.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.request(cx) else {
            return;
        };
        let Some(backend) = self.app.read(cx).backend() else {
            self.phase = Phase::Failed("Not connected to the core.".to_string());
            cx.notify();
            return;
        };
        self.generation += 1;
        self.reads += 1;
        self.stale = false;
        self.last = Some(std::time::Instant::now());
        self.reading = Some(request.scope);
        let generation = self.generation;
        self.phase = Phase::Loading;
        cx.notify();
        let scope = request.scope;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let mut list = backend.diff_list(&request)?;
                    narrow(&mut list, &request);
                    Ok::<_, String>(list)
                })
                .await;
            let _ = this.update(cx, |this, cx| this.listed(generation, scope, read, cx));
        })
        .detach();
    }

    /// Whether the tab is on screen. It reads when it comes on screen with nothing (or something
    /// out of date) to show, and reads nothing while it is hidden.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            if visible {
                self.show(cx);
            }
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Reads when the tab is on screen and has nothing for the thread and scope, or something out
    /// of date.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.thread.is_none() {
            return;
        }
        // A read under way for this scope will do; one for another scope will not (opening a
        // file from a card switches to the turn while the working tree is being read).
        let needed = match (&self.shown, self.reading) {
            (_, Some(reading)) if reading == self.scope && !self.stale => false,
            (None, _) => true,
            (Some(shown), _) => shown.scope != self.scope || self.stale,
        };
        if needed {
            self.refresh(cx);
        }
    }

    /// What was read may be out of date (a turn ended): read now when on screen, else when shown.
    pub fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        if self.visible && self.thread.is_some() {
            self.refresh(cx);
        }
    }

    /// [`Self::refresh`] when on screen and the last read is over two seconds old (the window
    /// coming back to the front).
    pub fn refresh_if_stale(&mut self, cx: &mut Context<Self>) {
        let old = self
            .last
            .is_none_or(|last| last.elapsed() > std::time::Duration::from_secs(2));
        if self.visible && self.thread.is_some() && old && self.phase != Phase::Loading {
            self.refresh(cx);
        }
    }

    /// Chooses the scope without reading (a read follows).
    pub fn set_scope_quietly(&mut self, scope: Scope) {
        if self.scope != scope {
            self.confirm = None;
        }
        self.scope = scope;
    }

    /// Opening a file from a turn's card or footer: the turn's own changes, when the thread
    /// knows of any.
    pub fn focus_turn(&mut self, cx: &mut Context<Self>) {
        let known = self.thread.as_ref().is_some_and(|t| {
            let turn = t.read(cx).turn_context();
            turn.base.is_some() || !turn.files.is_empty()
        });
        if known && self.scope != Scope::Turn {
            self.set_scope_quietly(Scope::Turn);
            self.confirm = None;
        }
    }

    fn listed(
        &mut self,
        generation: u64,
        scope: Scope,
        read: Result<DiffList, String>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.reading = None;
        let same = self.shown.as_ref().is_some_and(|s| s.scope == scope);
        match read {
            Ok(list) => {
                // A confirmation for a file that is no longer listed is dropped (one whose
                // content changed is dropped when its hunks are read again).
                if let Some(confirm) = &self.confirm
                    && (!list.entries.iter().any(|e| e.path == confirm.path)
                        || scope != Scope::WorkingTree)
                {
                    self.confirm = None;
                }
                self.shown = Some(Shown {
                    scope,
                    entries: Arc::new(list.entries.clone()),
                    unreadable: list.unreadable.clone(),
                    note: list.note.clone(),
                    skipped: list.skipped,
                    revert: list.revert,
                    list: Arc::new(list),
                });
                self.phase = Phase::Ready;
                self.rebuild_rows();
                // Hunks being read were asked against the list replaced: asked for again.
                self.load += 1;
                if let Some(open) = &mut self.open {
                    open.loading = false;
                    open.failed = None;
                    match &mut open.loaded {
                        // The same view read again: shown until its hunks are in again.
                        Some(loaded) if same => loaded.fresh = false,
                        loaded => *loaded = None,
                    }
                }
                // The file to show: the one asked for, else the open one while it is changed.
                let wanted = match self.pending.take() {
                    Some(path) => self.find(&path).map(|e| e.path.clone()),
                    None => self
                        .open_path()
                        .filter(|open| self.entries().iter().any(|e| e.path == *open))
                        .map(str::to_string),
                };
                match wanted {
                    Some(path) => self.open_file(&path, cx),
                    None => self.close_file(cx),
                }
                cx.emit(DiffPanelEvent::Loaded);
            }
            Err(why) => {
                // A failed read of another scope must not leave the old scope's files under it.
                if !same {
                    self.shown = None;
                    self.rows = Arc::default();
                    self.close_file(cx);
                }
                self.phase = Phase::Failed(why);
            }
        }
        cx.notify();
    }

    /// Reads the open file's hunks in the background when there are none (or stale ones), unless
    /// it is never read ([`not_shown_why`]).
    fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        let (Some(shown), Some(mut request)) = (&self.shown, self.request(cx)) else {
            return;
        };
        // The hunks of the list shown (a read of another scope may be under way).
        request.scope = shown.scope;
        let Some(open) = &mut self.open else {
            return;
        };
        let Some(entry) = shown.entries.iter().find(|e| e.path == open.path).cloned() else {
            return;
        };
        if open.loading
            || open.failed.is_some()
            || open.loaded.as_ref().is_some_and(|l| l.fresh)
            || not_shown_why(&entry).is_some()
        {
            return;
        }
        let list = shown.list.clone();
        let known = list.sections.get(&entry.path).cloned();
        let backend = match (&known, self.app.read(cx).backend()) {
            (None, None) => {
                open.failed = Some("Not connected to the core.".to_string());
                return;
            }
            (_, backend) => backend,
        };
        open.loading = true;
        self.load += 1;
        let load = self.load;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let text = match (known, backend) {
                        (Some(text), _) => text,
                        (None, Some(backend)) => {
                            let patch =
                                backend.diff_files(&request, &list, std::slice::from_ref(&entry))?;
                            sections_of(&patch)
                                .into_iter()
                                .find(|s| section_names(s, &entry))
                                .ok_or("It has no changes now (the list is out of date): refresh.")?
                        }
                        (None, None) => return Err("Not connected to the core.".to_string()),
                    };
                    parse_one(&entry, &text).map(|file| (file, text))
                })
                .await;
            let _ = this.update(cx, |this, cx| this.loaded(load, read, cx));
        })
        .detach();
    }

    /// The hunks asked for with number `load` are in; dropped when they are not wanted any more
    /// (they may be another scope's or another file's).
    fn loaded(
        &mut self,
        load: u64,
        read: Result<(DiffFile, String), String>,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_mut().filter(|_| load == self.load) else {
            return;
        };
        open.loading = false;
        match read {
            Ok((file, text)) => {
                let blob = blob_of(&text);
                if let Some(confirm) = &mut self.confirm {
                    match &confirm.seen {
                        // The confirmation was asked before the hunks were in: it is for what
                        // they say.
                        None => confirm.seen = blob.clone(),
                        Some(seen) if Some(seen) != blob.as_ref() => self.confirm = None,
                        Some(_) => {}
                    }
                }
                match &mut open.loaded {
                    Some(old) if old.text == text => old.fresh = true,
                    loaded => {
                        self.next_id += 1;
                        self.diff
                            .update(cx, |state, cx| state.set_files([file.clone()], cx));
                        *loaded = Some(Loaded {
                            file,
                            text,
                            id: self.next_id,
                            blob,
                            fresh: true,
                        });
                    }
                }
            }
            Err(why) => open.failed = Some(why),
        }
        cx.notify();
    }

    /// Shows `data` as if it had just been read (the gallery and the tests: no background read).
    pub fn show_data(&mut self, scope: Scope, data: super::data::DiffData, cx: &mut Context<Self>) {
        self.show_list(scope, DiffList::from_data(data), cx);
    }

    /// Shows a list read beforehand, as a read's answer would (the gallery and the timings).
    pub fn show_list(&mut self, scope: Scope, mut list: DiffList, cx: &mut Context<Self>) {
        self.scope = scope;
        if let Some(request) = self.request(cx) {
            narrow(&mut list, &request);
        }
        self.generation += 1;
        self.listed(self.generation, scope, Ok(list), cx);
    }

    /// Opens `path` and parses its known section at once, so a story's first frame has it.
    pub fn show_open(&mut self, path: &str, cx: &mut Context<Self>) {
        self.open_file(path, cx);
        let known = self.shown.as_ref().and_then(|shown| {
            let entry = shown.entries.iter().find(|e| e.path == path)?;
            let text = shown.list.sections.get(path)?.clone();
            Some(parse_one(entry, &text).map(|file| (file, text)))
        });
        if let Some(read) = known {
            // The read just started is dropped.
            self.load += 1;
            self.loaded(self.load, read, cx);
        }
    }

    // --- choices ----------------------------------------------------------------------------------

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.confirm = None;
        self.refresh(cx);
    }

    /// Side by side, or inline.
    pub fn set_split(&mut self, split: bool, cx: &mut Context<Self>) {
        self.split = split;
        let mode = if split {
            DiffMode::Split
        } else {
            DiffMode::Unified
        };
        self.diff.update(cx, |s, cx| s.set_mode(mode, cx));
        cx.notify();
    }

    pub fn set_wrap(&mut self, wrap: bool, cx: &mut Context<Self>) {
        self.wrap = wrap;
        cx.notify();
    }

    pub fn set_tree(&mut self, tree: bool, cx: &mut Context<Self>) {
        self.tree_view = tree;
        self.rebuild_rows();
        cx.notify();
    }

    pub fn toggle_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.closed.remove(path) {
            self.closed.insert(path.to_string());
        }
        self.rebuild_rows();
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        let Some(shown) = &self.shown else {
            self.rows = Arc::default();
            return;
        };
        let entries = &shown.entries;
        let mut rows = Vec::new();
        if self.tree_view {
            let nodes = super::data::tree(entries);
            for row in tools::tree_rows(&nodes, &self.closed) {
                match row.node {
                    tools::Node::Dir {
                        name,
                        path,
                        additions,
                        deletions,
                        ..
                    } => rows.push(ListRow::Dir {
                        name,
                        path,
                        depth: row.depth,
                        open: row.open,
                        added: additions,
                        removed: deletions,
                    }),
                    tools::Node::File { path, .. } => {
                        if let Some(entry) = entries.iter().position(|e| e.path == path) {
                            rows.push(ListRow::File {
                                entry,
                                depth: row.depth,
                                full_path: false,
                            });
                        }
                    }
                }
            }
        } else {
            rows.extend((0..entries.len()).map(|entry| ListRow::File {
                entry,
                depth: 0,
                full_path: true,
            }));
        }
        self.rows = Arc::new(rows);
    }

    // --- one file ---------------------------------------------------------------------------------

    /// Shows the diff of `path`, one of the list's files, in the list's place. Its hunks are read
    /// now; a failed read is tried again.
    pub fn open_file(&mut self, path: &str, cx: &mut Context<Self>) {
        match &mut self.open {
            Some(open) if open.path == path => open.failed = None,
            _ => {
                self.close_file(cx);
                self.open = Some(OpenFile {
                    path: path.to_string(),
                    loaded: None,
                    loading: false,
                    failed: None,
                });
            }
        }
        self.ensure_loaded(cx);
        cx.notify();
    }

    /// Drops the open file, what Kit holds of it, and a revert asked for it.
    fn close_file(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            self.load += 1;
            self.confirm = None;
            self.diff.update(cx, |s, cx| s.set_files(Vec::new(), cx));
        }
    }

    /// Back from a file to the list, which is where it was left.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        self.close_file(cx);
        cx.notify();
    }

    /// Whether the shown scope lets `entry` be reverted, and if not, why.
    pub fn revert_state(&self, entry: &Entry) -> Result<Revert, &'static str> {
        let Some(shown) = &self.shown else {
            return Err("Nothing is shown");
        };
        match shown.revert {
            Revert::None => Err("Not in this view"),
            kind => {
                if kind == Revert::ToHead
                    && matches!(entry.status, Status::Renamed | Status::Copied)
                {
                    Err("Renamed: no revert")
                } else if kind == Revert::ToHead && entry.status == Status::Conflicted {
                    Err("Resolve the conflict first")
                } else {
                    Ok(kind)
                }
            }
        }
    }

    /// Whether the open file's hunks are being read.
    fn is_loading(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.loading)
    }

    /// Asks the user to confirm putting `path` back.
    pub fn ask_revert(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(entry) = self.entries().iter().find(|e| e.path == path).cloned() else {
            return;
        };
        if let Ok(kind) = self.revert_state(&entry) {
            // What is reverted is shown: the confirmation is for the hunks of the open file (read
            // now when they were not).
            self.open_file(path, cx);
            let loaded = self.open.as_ref().and_then(|o| o.loaded.as_ref());
            self.confirm = Some(Confirm {
                path: path.to_string(),
                kind,
                seen: loaded.and_then(|l| l.blob.clone()),
            });
        }
    }

    pub fn cancel_revert(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            cx.notify();
        }
    }

    /// Does the revert the user confirmed, in the background, then reads the changes again.
    pub fn confirm_revert(&mut self, cx: &mut Context<Self>) {
        // Not while the file's hunks are being read: the revert is for the blob they name.
        if self
            .confirm
            .as_ref()
            .is_some_and(|c| c.seen.is_none() && self.is_loading())
        {
            return;
        }
        let (Some(confirm), Some(request)) = (self.confirm.take(), self.request(cx)) else {
            return;
        };
        // The scope the confirmation was asked in (a scope switch clears it; this is a guard),
        // and one revert at a time.
        if self.busy || request.scope != Scope::WorkingTree {
            cx.notify();
            return;
        }
        let Some(backend) = self.app.read(cx).backend() else {
            return;
        };
        self.busy = true;
        cx.notify();
        let (path, seen) = (confirm.path, confirm.seen);
        cx.spawn(async move |this, cx| {
            let done = {
                let path = path.clone();
                cx.background_spawn(async move {
                    backend.revert_file(&request, &path, seen.as_deref())
                })
                .await
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                let notice = match &done {
                    Ok(()) => {
                        cx.emit(DiffPanelEvent::Reverted);
                        ToastSpec::new(toast::Kind::Success, "File reverted").description(path)
                    }
                    Err(why) => ToastSpec::new(toast::Kind::Error, "Could not revert")
                        .description(why.clone()),
                };
                cx.emit(DiffPanelEvent::Notice(notice));
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Opens `path` in the editor (Zed, VS Code, or the default app: see the backend).
    pub fn open_in_editor(&mut self, path: &str, cx: &mut Context<Self>) {
        let (Some(thread), Some(backend)) = (self.thread.as_ref(), self.app.read(cx).backend())
        else {
            return;
        };
        let session = thread.read(cx).session().to_string();
        let folder = self.elsewhere().map(str::to_string);
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let opened = {
                let path = path.clone();
                cx.background_spawn(async move {
                    backend.open_in_editor(&session, folder.as_deref(), &path, None)
                })
                .await
            };
            let _ = this.update(cx, |_, cx| {
                let notice = match opened {
                    Ok(name) => ToastSpec::new(toast::Kind::Info, format!("Opened in {name}"))
                        .description(path),
                    Err(why) => ToastSpec::new(toast::Kind::Error, "Could not open the file")
                        .description(why),
                };
                cx.emit(DiffPanelEvent::Notice(notice));
            });
        })
        .detach();
    }
}

/// Narrows a list to the turn: the files its edits named when its base is unknown, and no new
/// file it did not write.
fn narrow(list: &mut DiffList, request: &DiffRequest) {
    let named = &request.turn.files;
    let is_named = |path: &str| named.iter().any(|n| names_file(n, path));
    if list.narrowed {
        list.retain(|e| is_named(&e.path) || e.original.as_deref().is_some_and(is_named));
    } else if request.scope == Scope::Turn {
        // Since the turn's base: what git says, minus the untracked files that were already
        // there (a new file counts when a card wrote it).
        list.retain(|e| e.status != Status::Added || is_named(&e.path));
    }
}

/// Whether a patch section is `entry`'s.
fn section_names(section: &str, entry: &Entry) -> bool {
    let path = super::data::section_path(section);
    path == entry.path || entry.original.as_deref() == Some(path.as_str())
}

/// `entry`'s file parsed out of its section (plain text past [`HIGHLIGHT_MAX`] changed lines).
fn parse_one(entry: &Entry, text: &str) -> Result<DiffFile, String> {
    let parsed = parse_patch(text);
    match parsed.files.into_iter().next() {
        Some(file) if entry.added + entry.removed > HIGHLIGHT_MAX => Ok(file.with_language(PLAIN)),
        Some(file) => Ok(file),
        None => Err(parsed
            .unreadable
            .first()
            .map(|(_, why)| why.clone())
            .unwrap_or_else(|| "It could not be read.".to_string())),
    }
}

// --- drawing --------------------------------------------------------------------------------------

fn status_color(status: Status, palette: &Palette) -> gpui_kit::Hsla {
    match status {
        Status::Added => palette.success_foreground.hsla(),
        Status::Deleted => palette.destructive_foreground.hsla(),
        Status::Renamed | Status::Copied => palette.info_foreground.hsla(),
        Status::Modified | Status::Conflicted => palette.warning_foreground.hsla(),
    }
}

fn sized(name: IconName, size: f32) -> gpui_kit::component::Icon {
    icon(name).with_size(KitSize::Size(px(size)))
}

fn id2(name: &'static str, n: usize) -> ElementId {
    ElementId::NamedInteger(name.into(), n as u64)
}

/// `+N -M`: two right-aligned columns when `aligned`, so the counts of a list line up; else
/// side by side as t3code's inline label.
fn counts(
    id: ElementId,
    aligned: bool,
    added: usize,
    removed: usize,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let (add, del) = diff_colors(palette);
    let column = |text: String, color: gpui_kit::Hsla| {
        div()
            .when(aligned, |d| d.min_w(px(34.)))
            .flex()
            .justify_end()
            .text_color(color)
            .child(text)
    };
    div()
        .id(id)
        .flex()
        .gap(px(if aligned { 6. } else { 4. }))
        .flex_shrink_0()
        .font_family(mono.clone())
        .text_size(if aligned {
            text::XXS2.size()
        } else {
            text::XS.size()
        })
        .child(column(
            format!("+{}", compact_count(added.min(u32::MAX as usize) as u32)),
            add,
        ))
        .child(column(
            format!("-{}", compact_count(removed.min(u32::MAX as usize) as u32)),
            del,
        ))
        .probe()
        .into_any_element()
}

/// The status letter in a small tinted box.
fn letter_box(id: ElementId, status: Status, palette: &Palette, mono: &SharedString) -> AnyElement {
    let color = status_color(status, palette);
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(16.))
        .rounded(radius::SM)
        .border_1()
        .border_color(color.opacity(0.55))
        .bg(color.opacity(0.12))
        .text_color(color)
        .font_family(mono.clone())
        .text_size(text::XXS3.size())
        .font_weight(FontWeight::SEMIBOLD)
        .child(status.letter().to_string())
        .probe()
        .into_any_element()
}

impl DiffPanel {
    fn segmented(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        // A segmented control as t3code's (`ui/toggle-group.tsx`, `variant="segmented"`): the
        // chosen segment is lifted off the muted track (the page's ground, a border, the
        // foreground colour, medium weight); the others are muted text that lights on hover.
        // (CP8.8, finding 24: Kit's outline button on the track was not visible as chosen.)
        let (track, lifted, border) = (
            palette.muted.hsla(),
            palette.background.hsla(),
            palette.border.hsla(),
        );
        div()
            .id("diff-scopes")
            .named(gpui_kit::Role::TabList, "Diff scope")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(radius::MD)
            .bg(track)
            .children(Scope::ALL.iter().map(|&scope| {
                let chosen = scope == self.scope;
                let hint: SharedString = scope.hint().into();
                div()
                    .id(SharedString::from(format!("diff-scope-{}", scope.id())))
                    .control(gpui_kit::Role::Tab, scope.label(), palette.ring.hsla())
                    .aria_selected(chosen)
                    .flex()
                    .items_center()
                    .h(px(22.))
                    .px(px(8.))
                    .rounded(radius::SM)
                    .border_1()
                    .text_size(text::XS.size())
                    .cursor_pointer()
                    .map(|d| {
                        if chosen {
                            d.bg(lifted)
                                .border_color(border)
                                .text_color(palette.foreground.hsla())
                                .font_weight(FontWeight::MEDIUM)
                        } else {
                            d.border_color(gpui_kit::transparent_black())
                                .text_color(palette.muted_foreground.hsla())
                                .hover(move |s| {
                                    s.bg(lifted.opacity(0.5))
                                        .text_color(palette.foreground.hsla())
                                })
                        }
                    })
                    .tip(move |window, cx| {
                        crate::design::tooltip::view(hint.clone(), None, window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_scope(scope, cx)))
                    .child(scope.label())
                    .probe()
            }))
            .probe()
            .into_any_element()
    }

    /// Over the list: the scopes, the totals, refresh and the folder tree.
    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let (files, added, removed) = super::data::totals(self.entries());
        let refreshing = self.phase == Phase::Loading;
        let summary = div()
            .id("diff-summary")
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(24.))
            .px(px(4.))
            .child(
                div()
                    .text_size(text::XS.size())
                    .text_color(palette.foreground.hsla())
                    .child(match files {
                        1 => "1 file".to_string(),
                        n => format!("{n} files"),
                    }),
            )
            .child(counts(
                "diff-total".into(),
                false,
                added,
                removed,
                &palette,
                &mono,
            ))
            .probe();
        let tools = div()
            .id("diff-tools")
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                icon_button("diff-refresh", IconName::RotateCcw, "Refresh")
                    .variant(Variant::GhostMuted)
                    .size(Size::Xs)
                    .disabled(refreshing)
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .child(
                icon_button(
                    "diff-tree",
                    IconName::ListTree,
                    if self.tree_view {
                        "Flat list"
                    } else {
                        "Folder tree"
                    },
                )
                .variant(Variant::GhostMuted)
                .size(Size::Xs)
                .selected(self.tree_view)
                .on_click(cx.listener(|this, _, _, cx| this.set_tree(!this.tree_view, cx))),
            )
            .probe();
        div()
            .id("diff-toolbar")
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_shrink_0()
            .px(px(10.))
            .py(px(8.))
            .border_b_1()
            .border_color(palette.border.hsla())
            .child(self.segmented(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(4.))
                    .child(summary)
                    .child(tools),
            )
            .probe()
            .into_any_element()
    }

    /// Lines under the header: a refresh that failed, and what the list or the file leaves out.
    fn notes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = cx.design_theme().palette;
        let shown = self.shown.as_ref()?;
        let mut lines: Vec<(String, bool)> = Vec::new();
        // A refresh that failed leaves the list as it was, and says so.
        if let Phase::Failed(why) = &self.phase {
            lines.push((format!("Could not refresh the changes: {why}"), true));
        }
        if let Some(open) = &self.open {
            if open.loaded.as_ref().is_some_and(|l| l.file.is_truncated()) {
                let line = "Too large to show in full; its counts include every change.";
                lines.push((line.to_string(), false));
            }
        } else {
            if let Some(note) = &shown.note
                && !(shown.entries.is_empty() && shown.unreadable.is_empty())
            {
                lines.push((note.clone(), false));
            }
            if shown.skipped > 0 {
                lines.push((
                    format!(
                        "{} more new file{} not listed (too many to show)",
                        shown.skipped,
                        if shown.skipped == 1 { " is" } else { "s are" }
                    ),
                    false,
                ));
            }
            for (path, why) in &shown.unreadable {
                lines.push((format!("{path} could not be read: {why}"), true));
            }
        }
        (!lines.is_empty()).then(|| {
            div()
                .id("diff-notes")
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_shrink_0()
                .px(px(12.))
                .py(px(6.))
                .text_size(text::XXS2.size())
                .children(lines.into_iter().map(|(line, bad)| {
                    div()
                        .text_color(if bad {
                            palette.destructive_foreground.hsla()
                        } else {
                            palette.muted_foreground.hsla()
                        })
                        .child(line)
                }))
                .probe()
                .into_any_element()
        })
    }

    fn confirm_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let confirm = self.confirm.as_ref()?;
        let palette = cx.design_theme().palette;
        let (question, detail, label) = match confirm.kind {
            Revert::ToHead => (
                format!("Discard all changes to {}?", confirm.path),
                "It goes back to HEAD, staged changes too (a new file is deleted). This cannot be undone.",
                "Discard changes",
            ),
            // No other scope reverts (`Revert::None` asks nothing).
            Revert::None => return None,
        };
        Some(
            div()
                .id("diff-confirm")
                .flex()
                .flex_col()
                .gap(px(6.))
                .flex_shrink_0()
                .p(px(10.))
                .border_t_1()
                .border_color(palette.border.hsla())
                .bg(palette.warning_surface.hsla())
                .text_size(text::XS.size())
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.foreground.hsla())
                        .child(question),
                )
                .child(
                    div()
                        .text_color(palette.muted_foreground.hsla())
                        .child(detail),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            Button::new("diff-confirm-cancel", "Cancel")
                                .variant(Variant::Outline)
                                .size(Size::Xs)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_revert(cx))),
                        )
                        .child(
                            Button::new("diff-confirm-ok", label)
                                .variant(Variant::Destructive)
                                .size(Size::Xs)
                                // The user confirms the hunks they see: not before they are in.
                                .disabled(self.is_loading())
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_revert(cx))),
                        ),
                )
                .probe()
                .into_any_element(),
        )
    }

    /// The page's middle when it has no rows to draw: `text`, with "Try again" when it failed.
    fn message(
        &self,
        id: &'static str,
        text: String,
        retry: Option<(&'static str, fn(&mut Self, &mut Context<Self>))>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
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
            .text_color(if retry.is_some() {
                palette.destructive_foreground.hsla()
            } else {
                palette.muted_foreground.hsla()
            })
            .child(text)
            .when_some(retry, |d, (id, again)| {
                d.child(
                    Button::new(id, "Try again")
                        .variant(Variant::Outline)
                        .size(Size::Xs)
                        .on_click(cx.listener(move |this, _, _, cx| again(this, cx))),
                )
            })
            .probe()
            .into_any_element()
    }

    /// The changed files, or why there are none to show.
    fn list_page(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.thread.is_none() {
            let text = "Open a thread to see its changes.".to_string();
            return self.message("diff-empty", text, None, cx);
        }
        let Some(shown) = &self.shown else {
            return match &self.phase {
                Phase::Failed(why) => {
                    let again: fn(&mut Self, &mut Context<Self>) = |this, cx| this.refresh(cx);
                    self.message("diff-failed", why.clone(), Some(("diff-retry", again)), cx)
                }
                _ => self.message("diff-loading", "Reading the changes...".to_string(), None, cx),
            };
        };
        if shown.entries.is_empty() {
            let text = match &shown.note {
                Some(note) => note.clone(),
                // The notes say what could not be read.
                None if !shown.unreadable.is_empty() => String::new(),
                None => match shown.scope {
                    Scope::Turn => "The latest turn changed nothing.",
                    Scope::WorkingTree => "No changes against HEAD.",
                    Scope::Branch => "This branch has changed nothing since it left its trunk.",
                }
                .to_string(),
            };
            return self.message("diff-empty", text, None, cx);
        }
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let (rows, entries, panel) = (self.rows.clone(), shown.entries.clone(), cx.entity());
        div()
            .id("diff-list-box")
            .flex_1()
            .min_h_0()
            .py(px(4.))
            .child(
                uniform_list("diff-list", rows.len(), move |range: Range<usize>, _, _| {
                    range
                        .map(|ix| list_row(&panel, &rows[ix], ix, &entries, &palette, &mono))
                        .collect::<Vec<_>>()
                })
                .track_scroll(&self.list_scroll)
                .size_full()
                .probe(),
            )
            .probe()
            .into_any_element()
    }

    /// Over a file's diff, two rows as the Files tab's file has: back, its path and its buttons;
    /// then its status and counts, line wrap, and the switch between inline and side by side.
    fn file_header(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let path = self.open_path()?;
        let entry = self.entries().iter().find(|e| e.path == path)?.clone();
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let deleted = entry.status == Status::Deleted;
        let reverts = self.shown.as_ref().is_some_and(|s| s.revert != Revert::None);
        let (can_revert, revert_tip) = match self.revert_state(&entry) {
            Ok(_) => (!self.busy, "Discard changes (no undo)"),
            Err(why) => (false, why),
        };
        let (open_path, revert_path) = (entry.path.clone(), entry.path.clone());
        let title = div()
            .id("diff-file-header")
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(crate::design::panel::HEADER_HEIGHT))
            .flex_shrink_0()
            .px(px(8.))
            .border_b_1()
            .border_color(palette.border.hsla())
            .child(
                icon_button("diff-back", IconName::ArrowLeft, "Back")
                    .variant(Variant::GhostMuted)
                    .size(Size::Xs)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.back(cx);
                        this.focus.focus(window, cx);
                    })),
            )
            .child(
                div()
                    .id("diff-file-path")
                    .flex_1()
                    .min_w_0()
                    .text_size(text::XS.size())
                    .weight_medium()
                    .child(MiddleTruncate::new("diff-file-path-text", entry.path.clone()).tail(24))
                    .probe(),
            )
            .child(
                icon_button(
                    "diff-open",
                    IconName::ExternalLink,
                    if deleted { "File deleted" } else { "Open in editor" },
                )
                .variant(Variant::GhostMuted)
                .size(Size::Xs)
                .disabled(deleted)
                .on_click(cx.listener(move |this, _, _, cx| this.open_in_editor(&open_path, cx))),
            )
            .when(reverts, |d| {
                d.child(
                    icon_button("diff-revert", IconName::Undo2, revert_tip)
                        .variant(Variant::GhostMuted)
                        .size(Size::Xs)
                        .disabled(!can_revert)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.ask_revert(&revert_path, cx)),
                        ),
                )
            })
            .probe();
        // A rename says where from, a file with nothing to count why.
        let mut more = Vec::new();
        if let Some(from) = &entry.original {
            more.push(format!("from {from}"));
        }
        if entry.binary {
            more.push("binary".to_string());
        }
        if entry.untracked {
            more.push("new".to_string());
        }
        let mode = |id: &'static str, label: &'static str, split: bool| {
            Button::new(id, label)
                .variant(if self.split == split {
                    Variant::Outline
                } else {
                    Variant::Ghost
                })
                .size(Size::Xs)
                .on_click(cx.listener(move |this, _, _, cx| this.set_split(split, cx)))
        };
        let modes = div()
            .id("diff-modes")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(radius::MD)
            .bg(palette.muted.hsla())
            .child(mode("diff-mode-inline", "Inline", false))
            .child(mode("diff-mode-split", "Side by side", true))
            .probe();
        let bar = div()
            .id("diff-subbar")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .flex_shrink_0()
            .px(px(12.))
            .border_b_1()
            .border_color(palette.border.hsla())
            .child(letter_box("diff-file-letter".into(), entry.status, &palette, &mono))
            .child(counts(
                "diff-file-stat".into(),
                false,
                entry.added,
                entry.removed,
                &palette,
                &mono,
            ))
            .child(
                div()
                    .id("diff-file-more")
                    .flex_1()
                    .min_w_0()
                    .text_size(text::XXS2.size())
                    .text_color(palette.muted_foreground.hsla())
                    .when(!more.is_empty(), |d| {
                        d.child(MiddleTruncate::new("diff-file-more-text", more.join(", ")).tail(12))
                    })
                    .probe(),
            )
            .child(
                icon_button(
                    "diff-wrap",
                    IconName::TextWrap,
                    if self.wrap {
                        "Scroll long lines"
                    } else {
                        "Wrap long lines"
                    },
                )
                .variant(Variant::GhostMuted)
                .size(Size::Xs)
                .selected(self.wrap)
                .on_click(cx.listener(|this, _, _, cx| this.set_wrap(!this.wrap, cx))),
            )
            .child(modes)
            .probe();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .child(title)
                .child(bar)
                .into_any_element(),
        )
    }

    /// The open file's diff, or why it does not show.
    fn file_page(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.file_show() {
            None | Some(FileShow::Loading) => {
                let text = "Reading the changes...".to_string();
                self.message("diff-file-loading", text, None, cx)
            }
            Some(FileShow::NotShown(why)) => {
                let text = format!("{why} Open it in the editor to see it.");
                self.message("diff-file-note", text, None, cx)
            }
            Some(FileShow::Failed(why)) => {
                let again: fn(&mut Self, &mut Context<Self>) = |this, cx| {
                    if let Some(path) = this.open_path().map(str::to_string) {
                        this.open_file(&path, cx);
                    }
                };
                let text = format!("Could not read its changes: {why}");
                self.message("diff-file-failed", text, Some(("diff-file-retry", again)), cx)
            }
            Some(FileShow::Open) => div()
                .id("diff-code")
                .flex_1()
                .min_h_0()
                // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
                .on_mouse_down(MouseButton::Right, {
                    // Right-click: Copy for the selected lines.
                    let lines = self.diff.clone();
                    move |event: &MouseDownEvent, window, cx| {
                        let text = lines.read(cx).selected_text(cx);
                        let selected = (!text.is_empty())
                            .then_some(text)
                            .or_else(|| crate::menu::selected_anywhere(window, cx));
                        let items = crate::menu::selection_items(selected);
                        crate::menu::at_press(items, event, window, cx);
                    }
                })
                .child(
                    Diff::new(&self.diff)
                        .soft_wrap(self.wrap)
                        .header_visible(false)
                        .size_full(),
                )
                .probe()
                .into_any_element(),
        }
    }
}

/// One row of the file list.
fn list_row(
    panel: &Entity<DiffPanel>,
    row: &ListRow,
    ix: usize,
    entries: &[Entry],
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let muted = palette.muted_foreground.hsla();
    let hover = palette.accent.hsla().opacity(0.6);
    let base = div()
        .id(id2("diff-row", ix))
        .flex()
        .w_full()
        .overflow_hidden()
        .items_center()
        .gap(px(8.))
        .h(px(LIST_ROW))
        .px(px(10.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover));
    match row {
        ListRow::Dir {
            name,
            path,
            depth,
            open,
            added,
            removed,
        } => {
            let (panel, path) = (panel.clone(), path.clone());
            base.pl(px(10. + *depth as f32 * 14.))
                .control(gpui_kit::Role::TreeItem, format!("Folder {name}"), palette.ring.hsla())
                .aria_expanded(*open)
                .on_click(move |_, _, cx| panel.update(cx, |p, cx| p.toggle_folder(&path, cx)))
                .child(div().text_color(muted).child(sized(
                    if *open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                    14.,
                )))
                .child(div().text_color(muted).child(sized(
                    if *open {
                        IconName::FolderOpen
                    } else {
                        IconName::FolderClosed
                    },
                    14.,
                )))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(text::XS.size())
                        .text_color(muted)
                        .child(name.clone()),
                )
                .child(counts(
                    id2("diff-stat", ix),
                    true,
                    *added as usize,
                    *removed as usize,
                    palette,
                    mono,
                ))
                .probe()
                .into_any_element()
        }
        ListRow::File {
            entry,
            depth,
            full_path,
        } => {
            let Some(e) = entries.get(*entry) else {
                return base.into_any_element();
            };
            let (panel, path) = (panel.clone(), e.path.clone());
            let name = e.path.rsplit('/').next().unwrap_or(&e.path).to_string();
            base.pl(px(10. + *depth as f32 * 14.))
                .control(gpui_kit::Role::TreeItem, e.path.clone(), palette.ring.hsla())
                .on_click(move |_, window, cx| {
                    panel.update(cx, |p, cx| {
                        p.open_file(&path, cx);
                        p.focus.focus(window, cx);
                    })
                })
                .child(letter_box(id2("diff-letter", ix), e.status, palette, mono))
                .child(if *full_path {
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(text::XS.size())
                        .text_color(palette.foreground.hsla())
                        .child(MiddleTruncate::new(id2("diff-path", ix), e.path.clone()).tail(18))
                        .into_any_element()
                } else {
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(text::XS.size())
                        .text_color(palette.foreground.hsla())
                        .child(name)
                        .into_any_element()
                })
                .when(e.binary, |d| {
                    d.child(
                        div()
                            .text_size(text::XXS3.size())
                            .text_color(muted)
                            .child("binary"),
                    )
                })
                .child(counts(
                    id2("diff-stat", ix),
                    true,
                    e.added,
                    e.removed,
                    palette,
                    mono,
                ))
                .probe()
                .into_any_element()
        }
    }
}

impl Render for DiffPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let root = div()
            .id("diff-panel")
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .text_color(palette.foreground.hsla())
            // Where the keyboard is after a row opened its file, and after "Back": `Tab` goes on
            // from the page's first button.
            .child(div().absolute().size_0().track_focus(&self.focus));
        // No thread, nothing to scope or count: the message alone.
        let root = if self.thread.is_none() {
            root.child(self.list_page(cx))
        } else if self.open.is_some() {
            root.children(self.file_header(cx))
                .children(self.notes(cx))
                .child(self.file_page(cx))
                .children(self.confirm_bar(cx))
        } else {
            root.child(self.toolbar(cx))
                .children(self.notes(cx))
                .child(self.list_page(cx))
        };
        root.probe()
    }
}
