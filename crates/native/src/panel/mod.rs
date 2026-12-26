//! The right panel (Phase 6): a tab strip over the tab that is open. CP6.1 builds the strip and the
//! **Diff** tab ([`diff`]); CP6.2 the **Files** tab ([`files`]: the tree, the file view, the
//! finder). Diff and Files are always in the strip, which therefore has no "+" button. (CP6.3's
//! Terminal tab, the user's own shells, was removed in CP11.6.) CP12.1 adds **Subagents**
//! ([`subagents`]), third, in a thread that has had one, with a dot while one runs or waits for the
//! user. Which of Diff and Files is open is the panel's; that Subagents is, is each thread's own, so
//! the tab does not change by itself in a thread that has none.
//!
//! What the panel answers (the workspace forwards them):
//! - **Open diff** ([`crate::thread::OpenDiffTab`], from a file-edit card and the turn footer):
//!   the Diff tab opens on the agent's changes; with a path, on this turn's, at that file.
//! - **A file link** ([`crate::thread::OpenFileInPanel`]) and a pick in the finder: the Files tab
//!   opens on that file (at the line the link names). A file that has changes in the working tree
//!   (when the diff has been read) offers "Diff" in its header, which opens the Diff tab on it.
//! - **A subagent** ([`crate::thread::OpenSubagent`], CP12.1): the Subagents tab opens on it.
//! - **A skill's chip** ([`crate::thread::OpenSkillInPanel`], CP11.11): the Files tab opens on the
//!   skill's text, which is usually no file of the project.
//!
//! **The folder menus (CP11.15, the Diff tab's v0.5.16):** a thread of a project with more than one
//! folder gets the Diff and Files tabs as split buttons, like the thread details' "Open in": the
//! main part shows the tab, the chevron lists the project's folders ([`folders`]), primary first
//! (then the thread's own, when it is none of them), the one the tab shows ticked. Each tab has a
//! folder of its own: Files starts on the primary one, Diff on the agent's, which does not change.
//!
//! The panel never reads the core; [`diff::DiffPanel`] and [`files::FilesPanel`] ask the backend
//! through the app model.
//!
//! t3code: `apps/web/src/components/RightPanelTabs.tsx` (the strip: a tab is `h-6 rounded-md
//! pl-1.5 pr-2 text-xs` with its icon, the active one on `bg-accent`), `rightPanelStore.ts` (which
//! tabs are open), `DiffPanelShell.tsx` (the panel under the strip). Reference:
//! `sidebar-diff.png`, `sidebar-right.png` (the strip: a "Diff" tab with its icon),
//! `sidebar-filetree.png` (a "Files" tab). The split button's hairline and chevron:
//! `apps/web/src/components/chat/threadDetailsPanelStyles.ts`. Gallery stories: `panel-diff`,
//! `panel-files`, `panel-folders`.
//!
//! Not copied: the "+" button and its "Open a surface" chooser, reordering tabs, closing Diff or
//! Files, the terminal, browser, pull request, device and side chat surfaces.

pub mod backend;
pub mod data;
pub mod diff;
pub mod files;
pub mod finder;
pub mod fixture;
pub mod fixture_files;
pub mod folders;
pub mod fs;
#[cfg(test)]
mod folder_tests;
#[cfg(test)]
mod finder_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod perf_tests;
#[cfg(test)]
mod diff_tests;
#[cfg(test)]
mod tests;
pub mod subagents;
pub mod tree;
pub mod viewer;

use crate::design::tokens::TextWeight as _;
use std::collections::HashSet;

use crate::design::tooltip::TipExt as _;
use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, EventEmitter,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        Sizable as _, Size as KitSize,
        button::{Button as KitButton, ButtonCustomVariant, ButtonRounded, ButtonVariants as _},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    design::{
        ToastSpec,
        icons::icon,
        kit_menu::{DropdownMenu as _, PopupMenuItem},
        tokens::{radius, text},
    },
    dev::ProbeExt as _,
    model::AppModel,
    theme::DesignTheme as _,
    thread::{
        OpenFileInPanel, OpenSubagent, ThreadEvent, ThreadModel, delegations::Activity,
    },
};
use data::Scope;
use diff::{DiffPanel, DiffPanelEvent};
use files::{FilesEvent, FilesPanel};
use subagents::{SubagentsNotice, SubagentsPanel};

/// A tab of the right panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Diff,
    /// The project's files: a tree, a file view, the finder.
    Files,
    /// The thread's subagents, in a thread that has had one.
    Subagents,
}

impl Tab {
    /// Every tab the panel has, in strip order.
    pub const ALL: [Tab; 3] = [Tab::Diff, Tab::Files, Tab::Subagents];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Diff => "Diff",
            Tab::Files => "Files",
            Tab::Subagents => "Subagents",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Tab::Diff => "panel-tab-diff",
            Tab::Files => "panel-tab-files",
            Tab::Subagents => "panel-tab-subagents",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Tab::Diff => IconName::FileDiff,
            Tab::Files => IconName::Folder,
            Tab::Subagents => IconName::Bot,
        }
    }
}

/// Which tabs there are and which is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    /// Diff or Files.
    active: Tab,
    /// The thread has the Subagents tab.
    subagents: bool,
    /// The thread shows it.
    on_subagents: bool,
}

impl Default for Tabs {
    fn default() -> Self {
        Self {
            active: Tab::Diff,
            subagents: false,
            on_subagents: false,
        }
    }
}

impl Tabs {
    pub fn open(&self) -> &[Tab] {
        &Tab::ALL[..if self.subagents { 3 } else { 2 }]
    }

    pub fn active(&self) -> Tab {
        match self.on_subagents {
            true => Tab::Subagents,
            false => self.active,
        }
    }

    /// Makes `tab` the active one.
    pub fn show(&mut self, tab: Tab) {
        self.on_subagents = tab == Tab::Subagents;
        match tab {
            Tab::Subagents => self.subagents = true,
            tab => self.active = tab,
        }
    }

    /// The thread has the Subagents tab, or has not (then it is not on it either).
    pub fn set_subagents(&mut self, there: bool) {
        self.subagents = there;
        self.on_subagents &= there;
    }
}

/// What the panel tells the workspace.
#[derive(Clone, Debug)]
pub enum RightPanelEvent {
    Notice(ToastSpec),
    /// A file was reverted: the thread's git state changed.
    Reverted,
    /// The Files tab's search field was clicked: the workspace opens the finder.
    OpenFinder,
    /// "Show hidden and ignored files" in the Files tab was switched: the workspace remembers it.
    ShowHidden(bool),
    /// "Mention in the message": the reference (`@file:src/a.rs`) goes into the composer.
    Mention(String),
    /// The folder of the Diff or the Files tab was chosen for a thread (`None`: the one the tab
    /// starts on again): the workspace remembers it.
    FolderChosen(Tab, String, Option<String>),
}

pub struct RightPanel {
    tabs: Tabs,
    diff: Entity<DiffPanel>,
    files: Entity<FilesPanel>,
    subagents: Entity<SubagentsPanel>,
    /// The threads (sessions) left on the Subagents tab.
    on_subagents: HashSet<String>,
    /// The tab's dot, as the strip was last drawn for.
    activity: Option<Activity>,
    thread: Option<Entity<ThreadModel>>,
    visible: bool,
    /// The tab whose folder menu is open: its button stays lit.
    folder_menu: Option<Tab>,
    /// The folders and the ones shown (Files, Diff), as the strip was last drawn for.
    strip: (Vec<String>, [Option<String>; 2]),
    thread_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RightPanelEvent> for RightPanel {}

impl RightPanel {
    pub fn new(app: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffPanel::new(app.clone(), cx));
        let files = cx.new(|cx| FilesPanel::new(app, window, cx));
        let subagents = cx.new(SubagentsPanel::new);
        let subscriptions = vec![
            cx.subscribe(&diff, Self::on_diff_event),
            cx.subscribe_in(&files, window, Self::on_files_event),
            cx.subscribe(&subagents, |_, _, notice: &SubagentsNotice, cx| {
                cx.emit(RightPanelEvent::Notice(notice.0.clone()));
            }),
            // The strip shows both tabs' folders, also while another tab is open. Only a
            // change of those redraws it: the panel is made with others of the tab's settings
            // set, and a frame made while a window is drawn must not ask for another one.
            // A change the panel itself makes is noted where it is made ([`Self::sync_strip`]).
            cx.observe(&files, |this, _, cx| {
                this.share_folders(cx);
                if this.sync_strip(cx) {
                    cx.notify();
                }
            }),
            cx.observe(&diff, |this, _, cx| {
                if this.sync_strip(cx) {
                    cx.notify();
                }
            }),
            // The window coming forward: files may have changed while it was away.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.diff.update(cx, |d, cx| d.refresh_if_stale(cx));
                    this.files.update(cx, |f, cx| f.refresh_if_stale(cx));
                }
            }),
        ];
        Self {
            tabs: Tabs::default(),
            diff,
            files,
            subagents,
            on_subagents: HashSet::new(),
            activity: None,
            thread: None,
            visible: false,
            folder_menu: None,
            strip: Default::default(),
            thread_subscription: None,
            _subscriptions: subscriptions,
        }
    }

    /// Tells the Diff tab the thread's folders, which the Files tab keeps up with.
    fn share_folders(&mut self, cx: &mut Context<Self>) {
        let folders = self.files.read(cx).folders().clone();
        if *self.diff.read(cx).folders() != folders {
            self.diff.update(cx, |d, cx| d.set_folders(&folders, cx));
        }
    }

    /// Notes the folders and the ones shown as the strip draws them; whether they changed.
    fn sync_strip(&mut self, cx: &App) -> bool {
        let (files, diff) = (self.files.read(cx), self.diff.read(cx));
        let shown = [files.folder(), diff.folder()].map(|f| f.map(str::to_string));
        let strip = (files.folders().list.clone(), shown);
        let changed = self.strip != strip;
        self.strip = strip;
        changed
    }

    /// The saved folder choices of the two tabs, from `native-ui.json`, when the app starts.
    pub fn set_folder_choices(
        &mut self,
        files: folders::Choices,
        diff: folders::Choices,
        cx: &mut Context<Self>,
    ) {
        self.files.update(cx, |f, cx| f.set_folder_choices(files, cx));
        self.diff.update(cx, |d, cx| d.set_folder_choices(diff, cx));
        self.sync_strip(cx);
    }

    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub fn diff(&self) -> &Entity<DiffPanel> {
        &self.diff
    }

    pub fn files(&self) -> &Entity<FilesPanel> {
        &self.files
    }

    pub fn subagents(&self) -> &Entity<SubagentsPanel> {
        &self.subagents
    }

    /// The thread whose changes the panel shows.
    pub fn set_thread(&mut self, thread: Option<Entity<ThreadModel>>, cx: &mut Context<Self>) {
        if self.thread == thread {
            return;
        }
        if let Some(left) = &self.thread {
            let session = left.read(cx).session().to_string();
            match self.tabs.active() {
                Tab::Subagents => self.on_subagents.insert(session),
                _ => self.on_subagents.remove(&session),
            };
        }
        self.thread = thread.clone();
        self.subagents.update(cx, |s, cx| s.set_thread(thread.clone(), cx));
        let on_subagents = thread
            .as_ref()
            .is_some_and(|thread| self.on_subagents.contains(thread.read(cx).session()));
        self.tabs.set_subagents(false);
        if on_subagents {
            self.tabs.show(Tab::Subagents);
        }
        self.sync_subagents(cx);
        self.apply_visibility(cx);
        self.diff.update(cx, |d, cx| d.set_thread(thread.clone(), cx));
        self.files.update(cx, |f, cx| f.set_thread(thread, cx));
        self.share_folders(cx);
        self.sync_strip(cx);
        self.on_thread_changed(cx);
        cx.notify();
    }

    /// Notes whether the thread has had a subagent and what they are at, for the strip; whether that
    /// changed. A thread left on the tab keeps it until its list says that there is none.
    fn sync_subagents(&mut self, cx: &mut Context<Self>) -> bool {
        let before = (self.tabs.clone(), self.activity);
        let (there, activity) = self.thread.as_ref().map_or((false, None), |thread| {
            let thread = thread.read(cx);
            let subagents = thread.subagents();
            let unread = !subagents.listed && self.tabs.active() == Tab::Subagents;
            (unread || !subagents.is_empty(), thread.subagents_activity())
        });
        self.tabs.set_subagents(there);
        self.activity = activity;
        if self.tabs.active() != before.0.active() {
            self.apply_visibility(cx);
        }
        before != (self.tabs.clone(), self.activity)
    }

    fn on_thread_changed(&mut self, cx: &mut Context<Self>) {
        self.subscribe_thread(cx);
        if self.visible && self.tabs.active() == Tab::Diff {
            self.diff.update(cx, |d, cx| d.show(cx));
        }
        self.sync_diff_flag(cx);
    }

    fn subscribe_thread(&mut self, cx: &mut Context<Self>) {
        self.thread_subscription = self.thread.as_ref().map(|thread| {
            cx.subscribe(thread, |this, _, event: &ThreadEvent, cx| {
                match event {
                    ThreadEvent::TurnEnded => {
                        this.diff.update(cx, |d, cx| d.invalidate(cx));
                        // The turn may have made or removed files.
                        this.files.update(cx, |f, cx| f.refresh_if_stale(cx));
                    }
                    ThreadEvent::Subagents => {
                        if this.sync_subagents(cx) {
                            cx.notify();
                        }
                    }
                    ThreadEvent::CheckoutChanged => {
                        this.diff.update(cx, |d, cx| d.invalidate(cx));
                        this.files.update(cx, |f, cx| f.refresh(cx));
                    }
                    _ => {}
                }
            })
        });
    }

    /// Whether the panel is on screen: it reads nothing while it is not.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.apply_visibility(cx);
    }

    /// Tells each tab whether it is on screen (the panel is shown and the tab is the active one).
    fn apply_visibility(&mut self, cx: &mut Context<Self>) {
        let (visible, active) = (self.visible, self.tabs.active());
        self.diff
            .update(cx, |d, cx| d.set_visible(visible && active == Tab::Diff, cx));
        self.files
            .update(cx, |f, cx| f.set_visible(visible && active == Tab::Files, cx));
        self.subagents
            .update(cx, |s, cx| s.set_visible(visible && active == Tab::Subagents, cx));
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The tab the panel shows.
    pub fn active_tab(&self) -> Tab {
        self.tabs.active()
    }

    /// Shows `tab` (a click in the strip, the keys); its body reads only while the panel is on
    /// screen.
    pub fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tabs.show(tab);
        self.apply_visibility(cx);
        cx.notify();
    }

    /// Tells the file view whether the file it shows has changes in the working tree (so its
    /// header can offer the diff), as far as the diff has been read.
    fn sync_diff_flag(&mut self, cx: &mut Context<Self>) {
        let view = self.files.read(cx).view().clone();
        let shown = view.read(cx).shown().map(str::to_string);
        let in_diff = shown.is_some_and(|path| self.changed_as(&path, cx).is_some());
        view.update(cx, |v, cx| v.set_in_diff(in_diff, cx));
    }

    /// The working tree's change that the file view's `path` is, as the diff tab can be asked for
    /// it (`None`: not changed, or not read). With both tabs on the agent's folder the path names
    /// it; with one on another of the project's folders (CP11.15) only the file's place on disk
    /// does, or a file of the same name in the other repository would be offered.
    fn changed_as(&self, path: &str, cx: &App) -> Option<String> {
        let (files, diff) = (self.files.read(cx), self.diff.read(cx));
        if files.elsewhere().is_none() && diff.elsewhere().is_none() {
            return diff.working_tree_has(path)?.then(|| path.to_string());
        }
        diff.working_tree_change_at(&folders::join(files.folder()?, path))
    }

    /// "Open diff" in the conversation or the details card, which are about the agent's folder:
    /// the Diff tab on that folder's list, or, with `path` (a card or the turn footer), on this
    /// turn's changes at that file. A file outside the agent's folder is shown in the one that
    /// holds it.
    pub fn open_diff(&mut self, path: Option<&str>, cx: &mut Context<Self>) {
        self.tabs.show(Tab::Diff);
        self.apply_visibility(cx);
        self.diff.update(cx, |d, cx| {
            if path.is_some() {
                d.focus_turn(cx);
            }
            let folder = folders::diff_folder(d.folders(), path);
            d.back(cx);
            d.choose_folder(&folder, cx);
            if let Some(path) = path {
                d.show_file(path, cx);
            }
            d.show(cx);
        });
        cx.notify();
    }

    /// The details card's button: the Subagents tab, on its list.
    pub fn list_subagents(&mut self, cx: &mut Context<Self>) {
        self.subagents.update(cx, |s, cx| s.back(cx));
        self.show_tab(Tab::Subagents, cx);
    }

    /// A subagent's line, its row under the conversation or in the details card, or "Background task
    /// finished": the Subagents tab, on that one.
    pub fn open_subagent(&mut self, subagent: &OpenSubagent, cx: &mut Context<Self>) {
        self.subagents.update(cx, |s, cx| s.open(subagent, cx));
        self.show_tab(Tab::Subagents, cx);
    }

    /// Whether the thread has the Subagents tab.
    pub fn has_subagents(&self) -> bool {
        self.tabs.open().contains(&Tab::Subagents)
    }

    /// A folder menu's choice: its tab, on that folder's tree or changes.
    pub fn choose_folder(&mut self, tab: Tab, folder: &str, cx: &mut Context<Self>) {
        match tab {
            Tab::Diff => self.diff.update(cx, |d, cx| d.choose_folder(folder, cx)),
            _ => self.files.update(cx, |f, cx| f.choose_folder(folder, cx)),
        }
        self.show_tab(tab, cx);
    }

    /// A pick in the finder: the Files tab, on that file of the folder searched.
    pub fn open_picked(
        &mut self,
        at: &folders::Place,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.show(Tab::Files);
        self.apply_visibility(cx);
        self.files
            .update(cx, |f, cx| f.open_picked(at, path, window, cx));
        cx.notify();
    }

    /// A file link: the Files tab, on that file (at `file.line`).
    pub fn open_file(
        &mut self,
        file: &OpenFileInPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.show(Tab::Files);
        self.apply_visibility(cx);
        self.files
            .update(cx, |f, cx| f.open(&file.path, file.line, window, cx));
        cx.notify();
    }

    /// A skill's chip: the Files tab, on that skill's text (no file of the project, so the tree
    /// behind it stays as it was).
    pub fn open_skill(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.show(Tab::Files);
        self.apply_visibility(cx);
        self.files
            .update(cx, |f, cx| f.open_skill(name, window, cx));
        cx.notify();
    }

    /// "Diff" in a file's header: the Diff tab on the working tree's changes, at that file.
    pub fn view_diff(&mut self, path: &str, cx: &mut Context<Self>) {
        self.tabs.show(Tab::Diff);
        self.apply_visibility(cx);
        self.diff.update(cx, |d, cx| {
            d.set_scope_quietly(Scope::WorkingTree);
            d.show_file(path, cx);
            d.show(cx);
        });
        cx.notify();
    }

    fn on_files_event(
        &mut self,
        _: &Entity<FilesPanel>,
        event: &FilesEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FilesEvent::Notice(spec) => cx.emit(RightPanelEvent::Notice(spec.clone())),
            FilesEvent::ViewDiff(path) => {
                let path = self.changed_as(path, cx).unwrap_or_else(|| path.clone());
                self.view_diff(&path, cx)
            }
            FilesEvent::FolderChosen(session, folder) => cx.emit(RightPanelEvent::FolderChosen(
                Tab::Files,
                session.clone(),
                folder.clone(),
            )),
            FilesEvent::OpenFinder => cx.emit(RightPanelEvent::OpenFinder),
            FilesEvent::Shown(_) => self.sync_diff_flag(cx),
            FilesEvent::HiddenChanged(yes) => cx.emit(RightPanelEvent::ShowHidden(*yes)),
            FilesEvent::Mention(reference) => cx.emit(RightPanelEvent::Mention(reference.clone())),
        }
    }

    fn on_diff_event(
        &mut self,
        _: Entity<DiffPanel>,
        event: &DiffPanelEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            DiffPanelEvent::Notice(spec) => cx.emit(RightPanelEvent::Notice(spec.clone())),
            DiffPanelEvent::Reverted => cx.emit(RightPanelEvent::Reverted),
            DiffPanelEvent::Loaded => self.sync_diff_flag(cx),
            DiffPanelEvent::FolderChosen(session, folder) => cx.emit(
                RightPanelEvent::FolderChosen(Tab::Diff, session.clone(), folder.clone()),
            ),
        }
    }
}

/// What the folder menu's chevron says on hover.
pub const FOLDER_TIP: &str = "Show another folder. The agent's folder does not change.";

/// The ids of a split tab: the whole (the hover group too: the hairline shows while the pointer is
/// on it), its menu's button, the part that holds it, and the hairline.
struct SplitIds {
    group: &'static str,
    menu: &'static str,
    chevron: &'static str,
    hairline: &'static str,
}

const FILES_SPLIT: SplitIds = SplitIds {
    group: "panel-files-split",
    menu: "panel-folders",
    chevron: "panel-files-chevron",
    hairline: "panel-files-hairline",
};

const DIFF_SPLIT: SplitIds = SplitIds {
    group: "panel-diff-split",
    menu: "panel-diff-folders",
    chevron: "panel-diff-chevron",
    hairline: "panel-diff-hairline",
};

/// The folder menu of the Diff or the Files tab, when the project has more than one folder.
struct FolderMenu {
    tab: Tab,
    /// The rows ([`folders::labels`]) and the folders they stand for.
    rows: Vec<(SharedString, String)>,
    /// The row of the folder shown.
    shown: usize,
    open: bool,
}

/// The tab strip: a `h-10` row with the tabs left (t3code's `RightPanelTabs`). With a `menu`, the
/// tab is a split button: the tab, a hairline on hover, and a chevron that lists the folders.
fn tab_strip(
    panel: &Entity<RightPanel>,
    tabs: &Tabs,
    activity: Option<Activity>,
    mut menus: Vec<FolderMenu>,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    div()
        .id("panel-tabs")
        .flex()
        .items_center()
        .gap(px(4.))
        .h(px(crate::design::panel::HEADER_HEIGHT))
        .flex_shrink_0()
        .px(px(8.))
        .overflow_hidden()
        .border_b_1()
        .border_color(palette.border.hsla())
        .children(tabs.open().iter().map(|&tab| {
            let active = tab == tabs.active();
            let menu = menus.iter().position(|m| m.tab == tab).map(|ix| menus.remove(ix));
            let split = menu.is_some();
            let menu_of = panel.clone();
            let panel = panel.clone();
            let label = tab.label();
            let activity = activity.filter(|_| tab == Tab::Subagents);
            let spoken = match activity {
                Some(Activity::Running) => format!("{label}, running"),
                Some(Activity::Waiting) => format!("{label}, waiting for you"),
                None => label.to_string(),
            };
            let button = div()
                .id(tab.id())
                .control(gpui_kit::Role::Tab, spoken, palette.ring.hsla())
                .aria_selected(active)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(24.))
                .min_w_0()
                .max_w(px(180.))
                .pl(px(6.))
                .pr(px(if split { 4. } else { 8. }))
                .rounded(radius::MD)
                .when(split, |d| d.rounded_r_none())
                .cursor_pointer()
                .text_size(text::XS.size())
                .when(active, |d| d.weight_medium())
                .text_color(if active {
                    palette.foreground.hsla()
                } else {
                    palette.muted_foreground.hsla()
                })
                // Split, the fill is the whole button's.
                .when(active && !split, |d| d.bg(palette.accent.hsla()))
                .hover(move |s| s.bg(palette.accent.hsla().opacity(0.6)))
                .on_click(move |_, _, cx| panel.update(cx, |p, cx| p.show_tab(tab, cx)))
                .child(icon(tab.icon()).with_size(KitSize::Size(px(14.))))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(label),
                )
                .when_some(activity, |d, activity| {
                    d.child(
                        div()
                            .id("panel-subagents-dot")
                            .ml(px(2.))
                            .flex_shrink_0()
                            .size(px(6.))
                            .rounded_full()
                            .bg(match activity {
                                Activity::Running => palette.info_foreground.hsla(),
                                Activity::Waiting => palette.warning_foreground.hsla(),
                            })
                            .probe(),
                    )
                })
                .probe();
            match menu {
                Some(menu) => split_tab(button.into_any_element(), active, menu, &menu_of, cx),
                None => button.into_any_element(),
            }
        }))
        .probe()
        .into_any_element()
}

/// A tab with its folder menu (the thread details' split row, at a tab's size: the whole
/// takes the fill, the part under the pointer a second, the hairline shows on hover).
fn split_tab(
    button: AnyElement,
    active: bool,
    menu: FolderMenu,
    panel: &Entity<RightPanel>,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let fill = palette.accent.hsla().opacity(0.6);
    let hairline = palette.border.hsla().opacity(0.65);
    let FolderMenu { tab, rows, shown, open } = menu;
    let ids = match tab {
        Tab::Diff => DIFF_SPLIT,
        _ => FILES_SPLIT,
    };
    let (choose, change) = (panel.clone(), panel.clone());
    let tint = ButtonCustomVariant::new(cx).foreground(palette.muted_foreground.hsla());
    // Kit draws an icon button's glyph at 3/4 of the button's size: a 12 px chevron is a button
    // of 16 px, then stretched to fill the 20 px chevron part.
    let chevron = KitButton::new(ids.menu)
        .custom(tint)
        .with_size(KitSize::Size(px(16.)))
        .w(px(20.))
        .h(px(24.))
        .rounded(ButtonRounded::Size(radius::MD))
        .icon(IconName::ChevronDown)
        .accessibility_label("Choose folder")
        .dropdown_menu_with_anchor(Anchor::TopLeft, move |popup, _, _| {
            rows.iter()
                .enumerate()
                .fold(popup.min_w(px(160.)), |popup, (ix, (label, folder))| {
                    let (choose, folder) = (choose.clone(), folder.clone());
                    popup.item(
                        PopupMenuItem::new(label.clone())
                            .checked(ix == shown)
                            .on_click(move |_, _, cx| {
                                choose.update(cx, |p, cx| p.choose_folder(tab, &folder, cx));
                            }),
                    )
                })
        })
        .on_open_change(move |open, _, cx| {
            let open = *open;
            change.update(cx, |p, cx| {
                p.folder_menu = open.then_some(tab);
                cx.notify();
            });
        });
    div()
        .id(ids.group)
        .group(ids.group)
        .flex()
        .items_center()
        .min_w_0()
        .h(px(24.))
        .rounded(radius::MD)
        .when(active || open, |d| d.bg(palette.accent.hsla()))
        .child(button)
        .child(
            div()
                .id(ids.chevron)
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .w(px(20.))
                .h_full()
                .rounded_r(radius::MD)
                .hover(move |s| s.bg(fill))
                .tip(|window, cx| {
                    crate::design::tooltip::view(FOLDER_TIP.into(), None, window, cx)
                })
                .child(
                    div()
                        .id(ids.hairline)
                        .absolute()
                        .left(px(-0.5))
                        .top(px(6.))
                        .w(px(1.))
                        .h(px(12.))
                        .when(open, |d| d.bg(hairline))
                        .group_hover(ids.group, move |s| s.bg(hairline))
                        .probe(),
                )
                .child(chevron)
                .probe(),
        )
        .probe()
        .into_any_element()
}

impl Render for RightPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = cx.entity();
        let menus: Vec<FolderMenu> = {
            let (files, diff) = (self.files.read(cx), self.diff.read(cx));
            let list = &files.folders().list;
            [(Tab::Diff, diff.folder()), (Tab::Files, files.folder())]
                .into_iter()
                .filter(|_| list.len() > 1)
                .map(|(tab, shown)| FolderMenu {
                    tab,
                    shown: shown
                        .and_then(|shown| list.iter().position(|f| folders::same_folder(f, shown)))
                        .unwrap_or(0),
                    rows: folders::menu_labels(files.folders())
                        .into_iter()
                        .map(SharedString::from)
                        .zip(list.iter().cloned())
                        .collect(),
                    open: self.folder_menu == Some(tab),
                })
                .collect()
        };
        // A menu that is gone (another thread) is not open.
        if menus.is_empty() {
            self.folder_menu = None;
        }
        let body = match self.tabs.active() {
            Tab::Diff => self.diff.clone().into_any_element(),
            Tab::Files => self.files.clone().into_any_element(),
            Tab::Subagents => self.subagents.clone().into_any_element(),
        };
        div()
            .id("right-body")
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(tab_strip(&panel, &self.tabs, self.activity, menus, cx))
            .child(div().flex_1().min_h_0().child(body))
            .probe()
    }
}
