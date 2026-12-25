//! The diff tab: the changed files of a scope as a list (flat or as a folder tree, status letter
//! and `+N -M` for each) over an accordion of the files (each a header row that opens its unified
//! or split diff, with syntax highlighting), a scope switch (this turn, the working
//! tree against `HEAD`, the branch since it left its trunk), revert of a file after a
//! confirmation, and "open in editor".
//!
//! **The divider.** The list and the diff share the height under the toolbar. The list is as tall as
//! its rows (seven at most) until the border under it is dragged ([`crate::design::resize`], the
//! frame's handles); then it keeps the height it was dragged to, at least [`LIST_MIN`] and never
//! so much that the diff gets less than [`DIFF_MIN`] (a lower window shrinks it the same way, and
//! the height chosen comes back with the room). A double click puts it back to its rows. The
//! owner keeps the height in `native-ui.json` ([`DiffPanelEvent::ListResized`]).
//!
//! **What keeps it fast (CP8.8).** The tab reads the scope's *list* first: paths, statuses and
//! counts, no hunks ([`crate::model::Backend::diff_list`]: `git diff --raw --numstat` and the
//! untracked files counted in-process, three `git` calls whatever the number of files). Every
//! file opens **collapsed**; the hunks of a file are read when it is opened
//! ([`crate::model::Backend::diff_files`], one call for every file opened at once), parsed on a
//! background thread, and only then given to GPUI Kit. A file that was never opened is a
//! header-only stub in Kit (`DiffFile::unchanged(path, "")`), so Kit's background preparation
//! (syntax colours and word-level changes, which it does for every file it holds, collapsed or
//! not: 9.4 s of CPU for 200 files in a debug build before CP8.8) costs nothing for it. A file of
//! more than [`HUGE_FILE`] changed lines, or an untracked file over the core's read limit (an
//! attachment copy of up to 1 GiB), is never read: opening it says so. Files over
//! [`HIGHLIGHT_MAX`] changed lines are drawn without syntax colours. Every read runs off the UI
//! thread, one generation at a time: a read or a load answered after a newer one (a scope or
//! thread switch, a refresh) is dropped.
//!
//! **Refreshes keep the view.** The files the user opened stay open across refreshes (a turn
//! ending, the window coming back); their hunks are read again and, when they are the same, Kit
//! is not touched. When Kit must be given new files (`DiffState::set_files` scrolls to the top),
//! the view goes back to the file whose header was the topmost one on screen.
//!
//! The idea of the two steps is Zed's (`crates/project/src/git_store`: the status list and `git
//! diff --numstat` counts first; `crates/git_ui/src/diff_multibuffer.rs`: files loaded one by one
//! in the background, stale loads dropped with their task; anchors keyed by path); no Zed code is
//! in here.
//!
//! The diff itself is GPUI Kit's `Diff` ("readonly, virtualized patch display inspired by Diffs
//! from Pierre", `gpui_kit::component::diff`): one virtual list of every file's rows, hunk
//! separators, word-level changes, its own selection and copy, and horizontal scroll (or soft
//! wrap). Its own file header (with a collapse arrow) is hidden; each file's header is ours, drawn
//! as a file annotation ([`file_header`]): the whole row opens or closes the file, it is lit on
//! hover, the keyboard reaches it (Enter and Space) and a screen reader hears whether it is open.
//!
//! The panel never reads the core: it asks the [`crate::model::Backend`] (through the app model)
//! on a background task.
//!
//! t3code: `apps/web/src/components/DiffPanel.tsx` (the toolbar: counts, refresh, collapse all,
//! unified or split, wrap; the accordion of files, collapsed by key; the segmented controls),
//! `diffs/diffHeaderClick.ts` (a click on a header toggles its file, its buttons keep their own
//! clicks), `diffs/DiffFileTree.tsx` + `diffFileTree.logic.ts` (the list as a tree, a status for
//! each file), `diffs/DiffFileStatus.tsx` (a partial diff's mark), `diffs/StyledDiffCodeView.tsx`
//! (the code's colours). References: `sidebar-diff.png` (the toolbar and the collapsed file
//! rows), `sidebar-diff-content.png` (an opened file: line numbers, added lines in green).
//! Gallery story: `panel-diff`.
//!
//! Not copied: t3code's review comments on lines, the pierre file-tree icons, the "hide test
//! files" switch.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use crate::design::a11y::AccessibleExt as _;
use athena_core::project_path::{lexical, plain};
use athena_core::projects::path_key;
use gpui_kit::{
    MouseDownEvent,
    MouseButton, DragMoveEvent, canvas,
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _, Size as KitSize,
        diff::{Diff, DiffAnnotation, DiffFile, DiffMode, DiffState},
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::data::{
    DiffList, DiffRequest, Entry, Revert, Scope, Status, blob_of, names_file, parse_patch,
    sections_of,
};
use crate::design::{
    MiddleTruncate, Palette, ToastSpec,
    button::{Button, Size, Variant, icon_button},
    icons::icon,
    resize,
    toast,
    tokens::{radius, text},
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
/// The file list shows at most this many rows before it scrolls, until the divider under it is
/// dragged.
pub const LIST_ROWS_MAX: usize = 7;
/// The lowest the file list can be dragged: two rows.
pub const LIST_MIN: f32 = crate::ui_state::diff_list::MIN;
/// What a drag of the divider leaves the diff under the file list, at least.
pub const DIFF_MIN: f32 = 120.;
/// A file's header row in the diff.
pub const HEADER_ROW: f32 = 32.;
/// The width of Kit's vertical scrollbar strip (`gpui-base` `scrollbar.rs`, `WIDTH`), drawn over
/// the list's right edge.
pub const SCROLLBAR_STRIP: gpui_kit::Pixels = px(16.);

/// The payload of a drag of the divider between the file list and the diff.
#[derive(Clone, Copy)]
struct DividerDrag;

/// The file list's height: the one the user dragged it to (`chosen`), else as tall as its `rows`
/// up to [`LIST_ROWS_MAX`]; never more than leaves the diff [`DIFF_MIN`] of `area` (the room under
/// the toolbar; 0 before the first frame is measured: no limit then), and never less than
/// [`LIST_MIN`] once dragged (a list of one file is one row tall until then). A window made
/// smaller shrinks the list this way; the height chosen is kept for when there is room again.
pub fn list_height_for(chosen: Option<f32>, rows: usize, area: f32) -> f32 {
    let fit = rows.min(LIST_ROWS_MAX) as f32 * LIST_ROW;
    let (want, floor) = match chosen {
        Some(height) => (height, LIST_MIN),
        None => (fit, fit.min(LIST_MIN)),
    };
    let most = if area > 0. { area - DIFF_MIN } else { f32::MAX };
    want.min(most).max(floor)
}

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
    /// Changes when the hunks change: what Kit holds is compared by it.
    id: u64,
    blob: Option<String>,
    /// Read since the list was last read (a refresh marks every load stale).
    fresh: bool,
}

/// What an opened file shows under its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileShow {
    /// Closed.
    Collapsed,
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
    /// The divider under the file list was dragged (`Some`: the list's height) or reset with a
    /// double click (`None`: as tall as its rows): the owner remembers it in `native-ui.json`.
    ListResized(Option<f32>),
}

pub struct DiffPanel {
    app: Entity<AppModel>,
    thread: Option<Entity<ThreadModel>>,
    scope: Scope,
    phase: Phase,
    shown: Option<Shown>,
    diff: Entity<DiffState>,
    generation: u64,
    split: bool,
    wrap: bool,
    list_open: bool,
    tree_view: bool,
    /// The file list's height the user dragged the divider to (`None`: as tall as its rows, at
    /// most [`LIST_ROWS_MAX`]).
    list_height: Option<f32>,
    /// The height under the toolbar shared by the file list and the diff, in the last frame (0
    /// before the first): the list never takes so much of it that the diff gets less than
    /// [`DIFF_MIN`].
    split_area: f32,
    closed: HashSet<String>,
    rows: Arc<Vec<ListRow>>,
    list_scroll: UniformListScrollHandle,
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
    /// The files the user opened (kept across refreshes and scopes; a thread switch clears them).
    expanded: HashSet<String>,
    /// The hunks read, by path.
    loaded: HashMap<String, Loaded>,
    /// Files whose hunks are being read.
    loading: HashSet<String>,
    /// Files whose hunks could not be read: why.
    failed: HashMap<String, String>,
    next_load: u64,
    /// What Kit holds: each file's path and its load (0: a header-only stub).
    installed: Vec<(String, u64)>,
    /// The headers drawn in the frame being drawn, and in the last one: the topmost one is where
    /// the view goes back to when Kit is given new files.
    seen_headers: Rc<RefCell<Vec<SharedString>>>,
    last_headers: Vec<SharedString>,
    /// Reads of hunks started (tests: a collapsed file is never read).
    file_reads: usize,
    /// Bumped each time a list is shown: a load started before it is dropped.
    load_epoch: u64,
}

impl EventEmitter<DiffPanelEvent> for DiffPanel {}

impl DiffPanel {
    pub fn new(app: Entity<AppModel>, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffState::new(Vec::new(), cx).with_mode(DiffMode::Unified));
        Self {
            app,
            thread: None,
            scope: Scope::default(),
            phase: Phase::Idle,
            shown: None,
            diff,
            generation: 0,
            split: false,
            wrap: true,
            list_open: true,
            tree_view: false,
            list_height: None,
            split_area: 0.,
            closed: HashSet::new(),
            rows: Arc::default(),
            list_scroll: UniformListScrollHandle::new(),
            confirm: None,
            busy: false,
            pending: None,
            reads: 0,
            visible: false,
            stale: false,
            last: None,
            reading: None,
            expanded: HashSet::new(),
            loaded: HashMap::new(),
            loading: HashSet::new(),
            failed: HashMap::new(),
            next_load: 0,
            installed: Vec::new(),
            seen_headers: Rc::default(),
            last_headers: Vec::new(),
            file_reads: 0,
            load_epoch: 0,
        }
    }

    // --- what the owner asks and learns ---------------------------------------------------------

    /// The thread whose changes are shown (`None`: no thread open). A different thread drops what
    /// was shown and what was opened; the owner refreshes when the panel is visible.
    pub fn set_thread(&mut self, thread: Option<Entity<ThreadModel>>, cx: &mut Context<Self>) {
        if self.thread == thread {
            return;
        }
        self.thread = thread;
        self.generation += 1;
        self.shown = None;
        self.confirm = None;
        self.phase = Phase::Idle;
        self.reading = None;
        self.rows = Arc::default();
        self.expanded.clear();
        self.forget_loads();
        self.diff.update(cx, |s, cx| s.set_files(Vec::new(), cx));
        cx.notify();
    }

    /// Drops every read hunk (another thread or scope: they compare something else).
    fn forget_loads(&mut self) {
        self.loaded.clear();
        self.loading.clear();
        self.failed.clear();
        self.installed.clear();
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

    pub fn list_open(&self) -> bool {
        self.list_open
    }

    /// Whether `path` (as a card or a link spelled it) is one of the shown changes: `None` while
    /// no read has finished.
    pub fn has_file(&self, path: &str) -> Option<bool> {
        let shown = self.shown.as_ref()?;
        Some(shown.entries.iter().any(|e| names_file(path, &e.path)))
    }

    /// Whether `path` is changed in the working tree, as far as the working tree's changes have
    /// been read (`None`: they have not: another scope is shown, or nothing was read).
    pub fn working_tree_has(&self, path: &str) -> Option<bool> {
        let shown = self.shown.as_ref()?;
        (shown.scope == Scope::WorkingTree)
            .then(|| shown.entries.iter().any(|e| names_file(path, &e.path)))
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

    /// Whether `path` is open (its header says so; its hunks show once read).
    pub fn is_expanded(&self, path: &str) -> bool {
        self.expanded.contains(path)
    }

    /// How many reads of hunks were started (tests: a collapsed file is never read).
    pub fn file_reads(&self) -> usize {
        self.file_reads
    }

    /// Whether `path`'s hunks have been read.
    pub fn is_loaded(&self, path: &str) -> bool {
        self.loaded.contains_key(path)
    }

    /// Which read of `path`'s hunks Kit shows (a new number when they changed; tests).
    pub fn load_id(&self, path: &str) -> Option<u64> {
        self.loaded.get(path).map(|l| l.id)
    }

    /// What the file `path` shows under its header.
    pub fn file_show(&self, path: &str) -> FileShow {
        if !self.expanded.contains(path) {
            return FileShow::Collapsed;
        }
        if let Some(why) = self.failed.get(path) {
            return FileShow::Failed(why.clone());
        }
        let entry = self.entries().iter().find(|e| e.path == path);
        if let Some(why) = entry.and_then(not_shown_why) {
            return FileShow::NotShown(why);
        }
        if self.loaded.contains_key(path) {
            FileShow::Open
        } else {
            FileShow::Loading
        }
    }

    /// Scrolls to the file `path` names, opening it; when the changes are not read yet, once they
    /// are.
    pub fn show_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let found = self
            .shown
            .as_ref()
            .and_then(|s| {
                // The file of exactly that path before one it only ends like (`README.md` for
                // `web/README.md`).
                let exact = s.entries.iter().find(|e| e.path == path);
                exact.or_else(|| s.entries.iter().find(|e| names_file(path, &e.path)))
            })
            .map(|e| e.path.clone());
        match found {
            Some(found) => {
                self.pending = None;
                self.reveal(&found, cx);
            }
            None => self.pending = Some(path.to_string()),
        }
    }

    // --- reading ----------------------------------------------------------------------------------

    fn request(&self, cx: &App) -> Option<DiffRequest> {
        let thread = self.thread.as_ref()?.read(cx);
        Some(DiffRequest {
            session: thread.session().to_string(),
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
        match read {
            Ok(list) => {
                // Loads under way were read against the list being replaced: dropped when they
                // answer (`ensure_loaded` below asks again for what is still open).
                self.load_epoch += 1;
                // A confirmation for a file that is no longer listed is dropped (one whose
                // content changed is dropped when its hunks are read again).
                if let Some(confirm) = &self.confirm
                    && (!list.entries.iter().any(|e| e.path == confirm.path)
                        || scope != Scope::WorkingTree)
                {
                    self.confirm = None;
                }
                if self.shown.as_ref().is_some_and(|s| s.scope == scope) {
                    // The same view read again: what was read is out of date until read again.
                    for load in self.loaded.values_mut() {
                        load.fresh = false;
                    }
                    self.loading.clear();
                    self.failed.clear();
                } else {
                    self.forget_loads();
                }
                let unreadable = list.unreadable.clone();
                self.shown = Some(Shown {
                    scope,
                    entries: Arc::new(list.entries.clone()),
                    unreadable,
                    note: list.note.clone(),
                    skipped: list.skipped,
                    revert: list.revert,
                    list: Arc::new(list),
                });
                self.phase = Phase::Ready;
                self.rebuild_rows();
                self.install(cx);
                if let Some(path) = self.pending.take() {
                    self.show_file(&path, cx);
                }
                self.ensure_loaded(cx);
                cx.emit(DiffPanelEvent::Loaded);
            }
            Err(why) => {
                // A failed read of another scope must not leave the old scope's files under it.
                if self.shown.as_ref().is_some_and(|s| s.scope != scope) {
                    self.shown = None;
                    self.rows = Arc::default();
                    self.forget_loads();
                    self.diff.update(cx, |s, cx| s.set_files(Vec::new(), cx));
                }
                self.phase = Phase::Failed(why);
            }
        }
        cx.notify();
    }

    /// Gives Kit what it should hold: every listed file, as its read hunks or as a header-only
    /// stub, open when the user opened it and its hunks are in. Kit is given new files only when
    /// something it holds changed (that scrolls it to the top: the view goes back to the topmost
    /// header that was on screen); otherwise only the open and closed states change.
    fn install(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let key: Vec<(String, u64)> = shown
            .entries
            .iter()
            .map(|e| (e.path.clone(), self.loaded.get(&e.path).map_or(0, |l| l.id)))
            .collect();
        let open: Vec<SharedString> = shown
            .entries
            .iter()
            .filter(|e| self.expanded.contains(&e.path) && self.loaded.contains_key(&e.path))
            .map(|e| SharedString::from(e.path.clone()))
            .collect();
        if key != self.installed {
            let anchor = (!self.installed.is_empty())
                .then(|| self.top_header(&shown.entries))
                .flatten()
                .filter(|path| {
                    shown
                        .entries
                        .first()
                        .is_none_or(|first| &first.path != path)
                });
            let files: Vec<DiffFile> = shown
                .entries
                .iter()
                .map(|e| match self.loaded.get(&e.path) {
                    Some(load) => load.file.clone(),
                    None => DiffFile::unchanged(e.path.clone(), ""),
                })
                .collect();
            self.diff.update(cx, |state, cx| {
                state.set_files(files, cx);
                state.set_all_files_collapsed(true, cx);
                state.set_files_collapsed(open, false, cx);
                if let Some(anchor) = anchor {
                    state.scroll_to_file(&anchor, cx);
                }
            });
            self.installed = key;
        } else {
            let state = self.diff.read(cx);
            let opening: Vec<SharedString> = open
                .iter()
                .filter(|p| state.is_file_collapsed(p))
                .cloned()
                .collect();
            let closing: Vec<SharedString> = shown
                .entries
                .iter()
                .filter(|e| {
                    !open.iter().any(|o| o.as_ref() == e.path) && !state.is_file_collapsed(&e.path)
                })
                .map(|e| SharedString::from(e.path.clone()))
                .collect();
            self.diff.update(cx, |state, cx| {
                state.set_files_collapsed(closing, true, cx);
                state.set_files_collapsed(opening, false, cx);
            });
        }
    }

    /// The topmost file header drawn in the last frame, if any.
    fn top_header(&self, entries: &[Entry]) -> Option<String> {
        entries
            .iter()
            .find(|e| self.last_headers.iter().any(|h| h.as_ref() == e.path))
            .map(|e| e.path.clone())
    }

    /// Reads, in one background job, the hunks of every opened file that has none (or stale
    /// ones), unless it is never read ([`not_shown_why`]). A list read meanwhile drops the answer
    /// (it asks again for what is still open).
    fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        let (Some(shown), Some(mut request)) = (&self.shown, self.request(cx)) else {
            return;
        };
        // The hunks of the list shown (a read of another scope may be under way).
        request.scope = shown.scope;
        let want: Vec<Entry> = shown
            .entries
            .iter()
            .filter(|e| {
                self.expanded.contains(&e.path)
                    && self.loaded.get(&e.path).is_none_or(|l| !l.fresh)
                    && !self.loading.contains(&e.path)
                    && !self.failed.contains_key(&e.path)
                    && not_shown_why(e).is_none()
            })
            .cloned()
            .collect();
        if want.is_empty() {
            return;
        }
        let list = shown.list.clone();
        let (known, asked): (Vec<Entry>, Vec<Entry>) = want
            .iter()
            .cloned()
            .partition(|e| list.sections.contains_key(&e.path));
        let backend = if asked.is_empty() {
            None
        } else {
            match self.app.read(cx).backend() {
                Some(backend) => Some(backend),
                None => return,
            }
        };
        for entry in &want {
            self.loading.insert(entry.path.clone());
        }
        if !asked.is_empty() {
            self.file_reads += 1;
        }
        let key = (self.generation, self.load_epoch);
        cx.spawn(async move |this, cx| {
            let loads = cx
                .background_spawn(async move {
                    let mut texts: Vec<(Entry, Result<String, String>)> = known
                        .into_iter()
                        .map(|e| {
                            let text = list.sections.get(&e.path).cloned().unwrap_or_default();
                            (e, Ok(text))
                        })
                        .collect();
                    if let Some(backend) = backend {
                        match backend.diff_files(&request, &list, &asked) {
                            Ok(patch) => {
                                let sections = sections_of(&patch);
                                for entry in asked {
                                    let text = sections
                                        .iter()
                                        .find(|s| section_names(s, &entry))
                                        .cloned()
                                        .ok_or_else(|| {
                                            "It has no changes now (the list is out of date): refresh."
                                                .to_string()
                                        });
                                    texts.push((entry, text));
                                }
                            }
                            Err(why) => {
                                for entry in asked {
                                    texts.push((entry, Err(why.clone())));
                                }
                            }
                        }
                    }
                    texts
                        .into_iter()
                        .map(|(entry, text)| {
                            let parsed = text.and_then(|text| parse_one(&entry, &text).map(|f| (f, text)));
                            (entry.path, parsed)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| this.loads_in(key, loads, cx));
        })
        .detach();
    }

    /// `key`: the list read and the load epoch a load was started in; an answer from before a
    /// newer list was shown is dropped (it may hold another scope's or another target's hunks).
    fn loads_in(
        &mut self,
        key: (u64, u64),
        loads: Vec<(String, Result<(DiffFile, String), String>)>,
        cx: &mut Context<Self>,
    ) {
        if key != (self.generation, self.load_epoch) {
            return;
        }
        for (path, load) in loads {
            self.loading.remove(&path);
            match load {
                Ok((file, text)) => {
                    let blob = blob_of(&text);
                    if let Some(confirm) = &mut self.confirm
                        && confirm.path == path
                    {
                        match &confirm.seen {
                            // The confirmation was asked before the hunks were in: it is for
                            // what they say.
                            None => confirm.seen = blob.clone(),
                            Some(seen) if Some(seen) != blob.as_ref() => self.confirm = None,
                            Some(_) => {}
                        }
                    }
                    if let Some(old) = self.loaded.get_mut(&path)
                        && old.text == text
                    {
                        old.fresh = true;
                        continue;
                    }
                    self.next_load += 1;
                    self.loaded.insert(
                        path,
                        Loaded {
                            file,
                            text,
                            id: self.next_load,
                            blob,
                            fresh: true,
                        },
                    );
                }
                Err(why) => {
                    self.failed.insert(path, why);
                }
            }
        }
        self.install(cx);
        cx.notify();
    }

    /// Shows `data` as if it had just been read (the gallery and the tests: no background read).
    /// The opened files' hunks are parsed here at once, so a story's first frame has them.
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
        let generation = self.generation;
        self.listed(generation, scope, Ok(list), cx);
        self.load_known_now(cx);
    }

    /// Opens `paths` and parses their known sections at once (the gallery: no background task).
    pub fn show_open(&mut self, paths: &[&str], cx: &mut Context<Self>) {
        self.expanded.extend(paths.iter().map(|p| p.to_string()));
        self.load_known_now(cx);
    }

    fn load_known_now(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let loads: Vec<(String, Result<(DiffFile, String), String>)> = shown
            .entries
            .iter()
            .filter(|e| self.expanded.contains(&e.path) && !self.loaded.contains_key(&e.path))
            .filter_map(|e| {
                let text = shown.list.sections.get(&e.path)?.clone();
                Some((e.path.clone(), parse_one(e, &text).map(|f| (f, text))))
            })
            .collect();
        let key = (self.generation, self.load_epoch);
        self.loads_in(key, loads, cx);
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

    pub fn toggle_list(&mut self, cx: &mut Context<Self>) {
        self.list_open = !self.list_open;
        cx.notify();
    }

    /// The file list's height the user chose (`None`: as tall as its rows).
    pub fn list_height(&self) -> Option<f32> {
        self.list_height
    }

    /// Sets the file list's height (what `native-ui.json` remembered; `None`: as tall as its rows).
    /// Announces nothing: the owner already knows.
    pub fn set_list_height(&mut self, height: Option<f32>, cx: &mut Context<Self>) {
        self.list_height = height.filter(|h| h.is_finite()).map(|h| h.max(LIST_MIN));
        cx.notify();
    }

    /// The divider under the file list dragged to `pointer_y` (window coordinates) in the part of
    /// the panel that starts at `top` and is `area` high: the list ends at the pointer, within
    /// [`LIST_MIN`] and what leaves the diff [`DIFF_MIN`].
    pub fn drag_divider(&mut self, pointer_y: f32, top: f32, area: f32, cx: &mut Context<Self>) {
        let most = (area - DIFF_MIN).max(LIST_MIN);
        let height = (pointer_y - top).round().clamp(LIST_MIN, most);
        if self.list_height == Some(height) {
            return;
        }
        self.list_height = Some(height);
        cx.emit(DiffPanelEvent::ListResized(self.list_height));
        cx.notify();
    }

    /// A double click on the divider: the list is as tall as its rows again.
    pub fn reset_divider(&mut self, cx: &mut Context<Self>) {
        self.list_height = None;
        cx.emit(DiffPanelEvent::ListResized(None));
        cx.notify();
    }

    pub fn toggle_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.closed.remove(path) {
            self.closed.insert(path.to_string());
        }
        self.rebuild_rows();
        cx.notify();
    }

    /// Closes every file, or opens them all when none is open (their hunks are read in one go).
    pub fn toggle_all_files(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let any_open = shown
            .entries
            .iter()
            .any(|e| self.expanded.contains(&e.path));
        if any_open {
            for entry in shown.entries.iter() {
                self.expanded.remove(&entry.path);
            }
        } else {
            self.expanded
                .extend(shown.entries.iter().map(|e| e.path.clone()));
        }
        self.install(cx);
        self.ensure_loaded(cx);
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

    /// Clicking a row of the list: the diff scrolls to that file, opened.
    pub fn reveal(&mut self, path: &str, cx: &mut Context<Self>) {
        self.set_expanded(path, true, cx);
        self.diff.update(cx, |s, cx| s.scroll_to_file(path, cx));
    }

    /// Opens or closes one file: its hunks are read when it opens the first time.
    pub fn set_expanded(&mut self, path: &str, open: bool, cx: &mut Context<Self>) {
        let changed = if open {
            self.expanded.insert(path.to_string())
        } else {
            self.expanded.remove(path)
        };
        if open {
            // A failed read is tried again when the file is opened again.
            self.failed.remove(path);
        }
        if changed || open {
            self.install(cx);
            self.ensure_loaded(cx);
            cx.notify();
        }
    }

    /// A click on a file's header (or Enter or Space on it): opens or closes the file.
    pub fn toggle_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let open = !self.expanded.contains(path);
        self.set_expanded(path, open, cx);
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

    /// Asks the user to confirm putting `path` back.
    pub fn ask_revert(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(entry) = self.entries().iter().find(|e| e.path == path).cloned() else {
            return;
        };
        if let Ok(kind) = self.revert_state(&entry) {
            // What is reverted is shown: the file opens at the top of the list, and the
            // confirmation is for the hunks it shows (read now when they were not).
            let seen = self.loaded.get(path).and_then(|l| l.blob.clone());
            self.confirm = Some(Confirm {
                path: path.to_string(),
                kind,
                seen,
            });
            self.reveal(path, cx);
            cx.notify();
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
            .is_some_and(|c| c.seen.is_none() && self.loading.contains(&c.path))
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
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let opened = {
                let path = path.clone();
                cx.background_spawn(async move { backend.open_in_editor(&session, &path, None) })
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

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let (files, added, removed) = super::data::totals(self.entries());
        let refreshing = self.phase == Phase::Loading;
        let summary = div()
            .id("diff-summary")
            .control(gpui_kit::Role::Button, "Changed files", palette.ring.hsla())
            .aria_expanded(self.list_open)
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(24.))
            .px(px(4.))
            .rounded(radius::MD)
            .cursor_pointer()
            .hover(move |s| s.bg(palette.accent.hsla().opacity(0.6)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_list(cx)))
            .child(
                div()
                    .text_color(palette.muted_foreground.hsla())
                    .child(sized(
                        if self.list_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        14.,
                    )),
            )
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
                    "diff-collapse",
                    IconName::ChevronsDownUp,
                    "Collapse all",
                )
                .variant(Variant::GhostMuted)
                .size(Size::Xs)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_all_files(cx))),
            )
            .child(
                icon_button(
                    "diff-split",
                    if self.split {
                        IconName::Columns2
                    } else {
                        IconName::Rows3
                    },
                    if self.split {
                        "Unified view"
                    } else {
                        "Side by side"
                    },
                )
                .variant(Variant::GhostMuted)
                .size(Size::Xs)
                .selected(self.split)
                .on_click(cx.listener(|this, _, _, cx| this.set_split(!this.split, cx))),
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

    /// The file list and its height (the divider under it sits there).
    fn list(&self, cx: &mut Context<Self>) -> Option<(AnyElement, f32)> {
        let shown = self.shown.as_ref()?;
        if !self.list_open || shown.entries.is_empty() {
            return None;
        }
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let rows = self.rows.clone();
        let entries = shown.entries.clone();
        let panel = cx.entity();
        let height = list_height_for(self.list_height, rows.len(), self.split_area);
        let count = rows.len();
        Some((
            div()
                .id("diff-list-box")
                .flex_shrink_0()
                .border_b_1()
                .border_color(palette.border.hsla())
                .child(
                    uniform_list("diff-list", count, move |range: Range<usize>, _, _| {
                        range
                            .map(|ix| list_row(&panel, &rows[ix], ix, &entries, &palette, &mono))
                            .collect::<Vec<_>>()
                    })
                    .track_scroll(&self.list_scroll)
                    .h(px(height))
                    .probe(),
                )
                .probe()
                .into_any_element(),
            height,
        ))
    }

    /// Everything under the toolbar: the file list, the divider under it, the notes and the diff.
    /// The divider is drawn last, over the border between the list and what follows, so the
    /// list's rows and the diff do not take the pointer from it.
    fn split(&self, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let list = if open { self.list(cx) } else { None };
        let divider = list.as_ref().map(|(_, height)| {
            let panel = cx.weak_entity();
            // Centred on the list's 1 px bottom border.
            resize::handle("diff-divider", DividerDrag, true, move |_, cx| {
                let _ = panel.update(cx, |this, cx| this.reset_divider(cx));
            })
            .left_0()
            .right_0()
            .top(px(height + 0.5 - resize::BAND / 2.))
            .h(px(resize::BAND))
            .probe()
        });
        let this = cx.weak_entity();
        div()
            .id("diff-sections")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            // How much room there is: the list leaves the diff its share of it.
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = this.update(cx, |view, cx| {
                            let area = bounds.size.height.as_f32();
                            if view.split_area != area {
                                view.split_area = area;
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DividerDrag>, _, cx| {
                this.drag_divider(
                    event.event.position.y.as_f32(),
                    event.bounds.top().as_f32(),
                    event.bounds.size.height.as_f32(),
                    cx,
                );
            }))
            .children(list.map(|(list, _)| list))
            .when(open, |d| d.children(self.notes(cx)))
            .child(self.body(cx))
            .children(divider)
            .probe()
            .into_any_element()
    }

    fn notes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = cx.design_theme().palette;
        let shown = self.shown.as_ref()?;
        let mut lines: Vec<(String, bool)> = Vec::new();
        // A refresh that failed leaves the list as it was, and says so.
        if let Phase::Failed(why) = &self.phase {
            lines.push((format!("Could not refresh the changes: {why}"), true));
        }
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
        for entry in shown.entries.iter().filter(|e| {
            self.loaded
                .get(&e.path)
                .is_some_and(|l| l.file.is_truncated())
        }) {
            lines.push((
                format!(
                    "{} is too large to show in full; its counts include every change",
                    entry.path
                ),
                false,
            ));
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
                                .disabled(self.loading.contains(&confirm.path))
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_revert(cx))),
                        ),
                )
                .probe()
                .into_any_element(),
        )
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let message = |text: String, id: &'static str| {
            div()
                .id(id)
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.))
                .text_size(text::XS.size())
                .text_center()
                .text_color(palette.muted_foreground.hsla())
                .child(text)
                .probe()
                .into_any_element()
        };
        if self.thread.is_none() {
            return message(
                "Open a thread to see its changes.".to_string(),
                "diff-empty",
            );
        }
        match (&self.phase, &self.shown) {
            (Phase::Failed(why), None) => {
                return div()
                    .id("diff-failed")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .p(px(24.))
                    .text_size(text::XS.size())
                    .text_center()
                    .text_color(palette.destructive_foreground.hsla())
                    .child(why.clone())
                    .child(
                        Button::new("diff-retry", "Try again")
                            .variant(Variant::Outline)
                            .size(Size::Xs)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    )
                    .probe()
                    .into_any_element();
            }
            (Phase::Idle | Phase::Loading, None) => {
                return message("Reading the changes...".to_string(), "diff-loading");
            }
            _ => {}
        }
        let shown = self.shown.as_ref().expect("a read finished");
        if shown.entries.is_empty() && shown.unreadable.is_empty() {
            let text = match &shown.note {
                Some(note) => note.clone(),
                None => match shown.scope {
                    Scope::Turn => "The latest turn changed nothing.",
                    Scope::WorkingTree => "No changes against HEAD.",
                    Scope::Branch => "This branch has changed nothing since it left its trunk.",
                }
                .to_string(),
            };
            return message(text, "diff-empty");
        }
        // Kit's own header (a collapse arrow and the path) is hidden; each file's header is ours,
        // drawn as the file's annotation: the whole row opens or closes it.
        let panel = cx.entity();
        let seen = self.seen_headers.clone();
        let annotations: Vec<DiffAnnotation> = shown
            .entries
            .iter()
            .map(|e| {
                DiffAnnotation::file(
                    ElementId::Name(format!("diff-head:{}", e.path).into()),
                    e.path.clone(),
                )
            })
            .collect();
        let diff = Diff::new(&self.diff)
            .soft_wrap(self.wrap)
            .header_visible(false)
            .annotations(annotations)
            .render_annotation(move |annotation, window, cx| {
                seen.borrow_mut().push(annotation.path().clone());
                // Kit puts an annotation in a padded, bordered box (`px_3 py_3`): the header
                // reaches out to the row's edges over it.
                let inset = window.rem_size() * 0.75;
                div()
                    .mx(-inset)
                    .my(-inset)
                    .child(file_header(&panel, annotation.path(), cx))
            });
        div()
            .id("diff-view")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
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
                    .child(diff.size_full())
                    .probe(),
            )
            .probe()
            .into_any_element()
    }
}

/// A file's header in the diff (CP8.8, finding 25): one row, lit on hover, that opens or closes
/// the file wherever it is clicked (its buttons keep their own clicks, as t3code's
/// `diffHeaderClick.ts`); a Tab stop that Enter and Space toggle, named by its path and saying
/// whether it is open (what Kit's arrow said to a screen reader). Under it, while the file is
/// open: why its hunks do not show (being read, too large, a failed read).
fn file_header(panel: &Entity<DiffPanel>, path: &SharedString, cx: &mut App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let mono = cx.theme().mono_font_family.clone();
    let p = panel.read(cx);
    let Some((ix, entry)) = p
        .entries()
        .iter()
        .enumerate()
        .find(|(_, e)| e.path.as_str() == path.as_ref())
        .map(|(ix, e)| (ix, e.clone()))
    else {
        return div().into_any_element();
    };
    let show = p.file_show(&entry.path);
    let open = show != FileShow::Collapsed;
    let revert_kind = p.shown.as_ref().map_or(Revert::None, |s| s.revert);
    let revert = p.revert_state(&entry);
    let busy = p.busy;
    let deleted = entry.status == Status::Deleted;
    // A sidebar thread's hover fill: plainly visible on the dark theme (whose `accent` is white
    // at 4%), the same as `accent` on the light one.
    let hover = palette.sidebar_accent.hsla();
    let muted = palette.muted_foreground.hsla();
    // A rename: the new path is the title, the old one a muted "from ..." that gives way first.
    let from = entry.original.clone();
    let (toggle_panel, open_panel, revert_panel) = (panel.clone(), panel.clone(), panel.clone());
    let (toggle_path, open_path, revert_path) =
        (entry.path.clone(), entry.path.clone(), entry.path.clone());
    // The row's own buttons: their click is theirs alone (it must not also toggle the file).
    let actions = div()
        .flex()
        .items_center()
        .gap(px(1.))
        .flex_shrink_0()
        .child(
            icon_button(
                ElementId::Name(format!("diff-open:{}", entry.path).into()),
                IconName::ExternalLink,
                if deleted {
                    "File deleted".to_string()
                } else {
                    "Open in editor".to_string()
                },
            )
            .variant(Variant::GhostMuted)
            .size(Size::Micro)
            .disabled(deleted)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                open_panel.update(cx, |p, cx| p.open_in_editor(&open_path, cx))
            }),
        )
        .when(revert_kind != Revert::None, |row| {
            let (enabled, why) = match revert {
                Ok(_) => (!busy, "Revert file".to_string()),
                Err(why) => (false, why.to_string()),
            };
            row.child(
                icon_button(
                    ElementId::Name(format!("diff-revert:{}", entry.path).into()),
                    IconName::Undo2,
                    if revert_kind == Revert::ToHead && enabled {
                        "Discard changes (no undo)".to_string()
                    } else {
                        why
                    },
                )
                .variant(Variant::GhostMuted)
                .size(Size::Micro)
                .disabled(!enabled)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    revert_panel.update(cx, |p, cx| p.ask_revert(&revert_path, cx))
                }),
            )
        });
    let row = div()
        .id(id2("diff-file-row", ix))
        .control(
            gpui_kit::Role::Button,
            entry.path.clone(),
            palette.ring.hsla(),
        )
        .aria_expanded(open)
        .flex()
        .items_center()
        .gap(px(8.))
        .w_full()
        .h(px(HEADER_ROW))
        .pl(px(10.))
        // Kit's scrollbar strip lies over the list's right edge once the list overflows: the
        // buttons stay left of it, or it takes their clicks.
        .pr(px(6.) + SCROLLBAR_STRIP)
        .overflow_hidden()
        .cursor_pointer()
        .bg(palette.background.hsla())
        .hover(move |s| s.bg(hover))
        .on_click(move |_, _, cx| toggle_panel.update(cx, |p, cx| p.toggle_file(&toggle_path, cx)))
        .child(letter_box(
            id2("diff-file-letter", ix),
            entry.status,
            &palette,
            &mono,
        ))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(text::XS.size())
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.foreground.hsla())
                .child(MiddleTruncate::new(id2("diff-file-path", ix), entry.path.clone()).tail(18)),
        )
        .when_some(from, |d, from| {
            d.child(
                div()
                    .min_w_0()
                    .flex_shrink(1.)
                    .max_w(gpui_kit::relative(0.4))
                    .text_size(text::XXS3.size())
                    .text_color(muted)
                    .child(
                        MiddleTruncate::new(id2("diff-file-from", ix), format!("from {from}"))
                            .tail(12),
                    ),
            )
        })
        .when(entry.binary, |d| {
            d.child(
                div()
                    .text_size(text::XXS3.size())
                    .text_color(muted)
                    .child("binary"),
            )
        })
        .when(entry.untracked, |d| {
            d.child(
                div()
                    .text_size(text::XXS3.size())
                    .text_color(muted)
                    .child("new"),
            )
        })
        .child(counts(
            id2("diff-file-stat", ix),
            true,
            entry.added,
            entry.removed,
            &palette,
            &mono,
        ))
        .child(actions)
        .probe();
    let note = match &show {
        FileShow::Loading => Some(("Reading the changes...".to_string(), false)),
        FileShow::NotShown(why) => Some((format!("{why} Open it in the editor to see it."), false)),
        FileShow::Failed(why) => Some((format!("Could not read its changes: {why}"), true)),
        FileShow::Collapsed | FileShow::Open => None,
    };
    div()
        .id(id2("diff-file-box", ix))
        .w_full()
        .flex()
        .flex_col()
        .when(ix > 0, |d| d.border_t_1())
        .border_b_1()
        .border_color(palette.border.hsla())
        .child(row)
        .children(note.map(|(line, bad)| {
            div()
                .id(id2("diff-file-note", ix))
                .px(px(12.))
                .py(px(8.))
                .text_size(text::XXS2.size())
                .text_color(if bad {
                    palette.destructive_foreground.hsla()
                } else {
                    muted
                })
                .child(line)
                .probe()
        }))
        .probe()
        .into_any_element()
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
                .on_click(move |_, _, cx| panel.update(cx, |p, cx| p.reveal(&path, cx)))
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
        // The headers the last frame drew (Kit's list draws only what is on screen).
        let drawn = std::mem::take(&mut *self.seen_headers.borrow_mut());
        if !drawn.is_empty() {
            self.last_headers = drawn;
        }
        let palette = cx.design_theme().palette;
        let open = self.thread.is_some();
        div()
            .id("diff-panel")
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .text_color(palette.foreground.hsla())
            // No thread, nothing to scope or count: the message alone.
            .when(open, |d| d.child(self.toolbar(cx)))
            .child(self.split(open, cx))
            .when(open, |d| d.children(self.confirm_bar(cx)))
            .probe()
    }
}
