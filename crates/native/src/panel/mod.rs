//! The right panel (Phase 6): a tab strip over the tab that is open. CP6.1 builds the strip and the
//! **Diff** tab ([`diff`]); CP6.2 the **Files** tab ([`files`]: the tree, the file view, the
//! finder). The strip's "+" button shows t3code's "Open a surface" chooser (Files `F`, Diff `D`)
//! in place of the tab's body. Diff and Files are always in the strip. (CP6.3's Terminal tab, the
//! user's own shells, was removed in CP11.6.)
//!
//! What the panel answers (the workspace forwards them):
//! - **Open diff** ([`crate::thread::OpenDiffTab`], from a file-edit card and the turn footer):
//!   the Diff tab opens; with a path, on this turn's changes, scrolled to that file.
//! - **A file link** ([`crate::thread::OpenFileInPanel`]) and a pick in the finder: the Files tab
//!   opens on that file (at the line the link names). A file that has changes in the working tree
//!   (when the diff has been read) offers "Diff" in its header, which opens the Diff tab on it.
//!
//! The panel never reads the core; [`diff::DiffPanel`] and [`files::FilesPanel`] ask the backend
//! through the app model.
//!
//! t3code: `apps/web/src/components/RightPanelTabs.tsx` (the strip: a tab is `h-6 rounded-md
//! pl-1.5 pr-2 text-xs` with its icon, the active one on `bg-accent`), `rightPanelStore.ts` (which
//! tabs are open), `DiffPanelShell.tsx` (the panel under the strip). Reference:
//! `sidebar-diff.png`, `sidebar-right.png` (the strip: a "Diff" tab with its icon),
//! `sidebar-filetree.png` (a "Files" tab), `sidebar-right.png` ("Open a surface": a centred
//! `max-w-xs` list of `h-8` rows, icon, label, `Kbd` letter). Gallery stories: `panel-diff`,
//! `panel-files`.
//!
//! Not copied: reordering tabs, closing Diff or Files, the terminal, browser, pull request, device
//! and side chat surfaces (dropped by the plan).

pub mod backend;
pub mod data;
pub mod diff;
pub mod files;
pub mod finder;
pub mod fixture;
pub mod fixture_files;
pub mod fs;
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
pub mod tree;
pub mod viewer;

use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, FontWeight,
    SharedString,
    InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    assets::IconName,
    component::{Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    design::{
        ToastSpec,
        icons::icon,
        tokens::{radius, text},
    },
    design::kbd::Kbd,
    dev::ProbeExt as _,
    model::AppModel,
    theme::DesignTheme as _,
    thread::{OpenFileInPanel, ThreadEvent, ThreadModel},
};
use data::Scope;
use diff::{DiffPanel, DiffPanelEvent};
use files::{FilesEvent, FilesPanel};

/// A tab of the right panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Diff,
    /// The project's files: a tree, a file view, the finder.
    Files,
}

impl Tab {
    /// Every tab the panel has, in strip order.
    pub const ALL: [Tab; 2] = [Tab::Diff, Tab::Files];

    /// What the "+" chooser offers, in its order (t3code's: Files, Diff).
    pub const CHOOSER: [Tab; 2] = [Tab::Files, Tab::Diff];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Diff => "Diff",
            Tab::Files => "Files",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Tab::Diff => "panel-tab-diff",
            Tab::Files => "panel-tab-files",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Tab::Diff => IconName::FileDiff,
            Tab::Files => IconName::Folder,
        }
    }

    /// The chooser's letter (t3code's `surfaceShortcutKey`).
    pub fn key(self) -> &'static str {
        match self {
            Tab::Diff => "D",
            Tab::Files => "F",
        }
    }
}

/// Which tab is shown. Both tabs are always in the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    active: Tab,
}

impl Default for Tabs {
    fn default() -> Self {
        Self { active: Tab::Diff }
    }
}

impl Tabs {
    pub fn open(&self) -> &[Tab] {
        &Tab::ALL
    }

    pub fn active(&self) -> Tab {
        self.active
    }

    /// Makes `tab` the active one.
    pub fn show(&mut self, tab: Tab) {
        self.active = tab;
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
    /// The diff tab's divider was dragged or reset: the workspace remembers the list's height.
    DiffListResized(Option<f32>),
    /// "Show hidden files" in the Files tab was switched: the workspace remembers it.
    ShowHidden(bool),
    /// "Mention in the message": the reference (`@file:src/a.rs`) goes into the composer.
    Mention(String),
}

pub struct RightPanel {
    tabs: Tabs,
    diff: Entity<DiffPanel>,
    files: Entity<FilesPanel>,
    /// The "+" chooser is showing in place of the tab's body.
    choosing: bool,
    chooser_focus: FocusHandle,
    thread: Option<Entity<ThreadModel>>,
    visible: bool,
    thread_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RightPanelEvent> for RightPanel {}

impl RightPanel {
    pub fn new(app: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffPanel::new(app.clone(), cx));
        let files = cx.new(|cx| FilesPanel::new(app, window, cx));
        let subscriptions = vec![
            cx.subscribe(&diff, Self::on_diff_event),
            cx.subscribe_in(&files, window, Self::on_files_event),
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
            choosing: false,
            chooser_focus: cx.focus_handle(),
            thread: None,
            visible: false,
            thread_subscription: None,
            _subscriptions: subscriptions,
        }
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

    /// The thread whose changes the panel shows.
    pub fn set_thread(&mut self, thread: Option<Entity<ThreadModel>>, cx: &mut Context<Self>) {
        if self.thread == thread {
            return;
        }
        self.thread = thread.clone();
        self.diff.update(cx, |d, cx| d.set_thread(thread.clone(), cx));
        self.files.update(cx, |f, cx| f.set_thread(thread, cx));
        self.on_thread_changed(cx);
        cx.notify();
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
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The tab the panel shows.
    pub fn active_tab(&self) -> Tab {
        self.tabs.active()
    }

    /// Shows `tab` (a click in the strip, the chooser, the keys); its body reads only while the panel
    /// is on screen.
    pub fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tabs.show(tab);
        self.choosing = false;
        self.apply_visibility(cx);
        cx.notify();
    }

    /// Tells the file view whether the file it shows has changes in the working tree (so its
    /// header can offer the diff), as far as the diff has been read.
    fn sync_diff_flag(&mut self, cx: &mut Context<Self>) {
        let view = self.files.read(cx).view().clone();
        let shown = view.read(cx).shown().map(str::to_string);
        let in_diff = shown
            .and_then(|path| self.diff.read(cx).working_tree_has(&path))
            .unwrap_or(false);
        view.update(cx, |v, cx| v.set_in_diff(in_diff, cx));
    }

    /// "Open diff": the Diff tab, on this turn's changes when `path` names one of its files
    /// (a card or the turn footer), scrolled to that file.
    pub fn open_diff(&mut self, path: Option<&str>, cx: &mut Context<Self>) {
        self.tabs.show(Tab::Diff);
        self.choosing = false;
        self.apply_visibility(cx);
        self.diff.update(cx, |d, cx| {
            if let Some(path) = path {
                d.focus_turn(cx);
                d.show_file(path, cx);
            }
            d.show(cx);
        });
        cx.notify();
    }

    /// A file link or a pick in the finder: the Files tab, on that file (at `file.line`).
    pub fn open_file(
        &mut self,
        file: &OpenFileInPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.show(Tab::Files);
        self.choosing = false;
        self.apply_visibility(cx);
        self.files
            .update(cx, |f, cx| f.open(&file.path, file.line, window, cx));
        cx.notify();
    }

    /// "Diff" in a file's header: the Diff tab on the working tree's changes, at that file.
    pub fn view_diff(&mut self, path: &str, cx: &mut Context<Self>) {
        self.tabs.show(Tab::Diff);
        self.choosing = false;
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
            FilesEvent::ViewDiff(path) => self.view_diff(path, cx),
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
            DiffPanelEvent::ListResized(height) => cx.emit(RightPanelEvent::DiffListResized(*height)),
        }
    }

    // --- the "+" chooser ------------------------------------------------------------------------

    /// The "+" button: shows (or hides) the "Open a surface" chooser.
    pub fn toggle_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing = !self.choosing;
        if self.choosing {
            window.focus(&self.chooser_focus, cx);
        }
        cx.notify();
    }

    pub fn is_choosing(&self) -> bool {
        self.choosing
    }

    /// A pick in the chooser: that tab.
    pub fn choose(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.choosing = false;
        match tab {
            Tab::Diff => self.open_diff(None, cx),
            Tab::Files => self.show_tab(Tab::Files, cx),
        }
    }

    fn chooser_key(&mut self, event: &gpui_kit::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let m = event.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.choosing = false;
                cx.notify();
            }
            key => {
                if let Some(tab) = Tab::CHOOSER
                    .into_iter()
                    .find(|t| t.key().eq_ignore_ascii_case(key))
                {
                    cx.stop_propagation();
                    self.choose(tab, cx);
                }
            }
        }
    }

    /// t3code's "Open a surface": a centred list of rows (icon, label, letter).
    fn chooser(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let rows = Tab::CHOOSER.into_iter().map(|tab| {
            div()
                .id(SharedString::from(format!("surface-{}", tab.label().to_lowercase())))
                .control(gpui_kit::Role::Button, tab.label(), palette.ring.hsla())
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(32.))
                .px(px(10.))
                .rounded(radius::LG)
                .cursor_pointer()
                .text_size(text::SM.size())
                .hover(move |s| s.bg(palette.accent.fade(153).hsla()))
                .on_click(cx.listener(move |this, _, _, cx| this.choose(tab, cx)))
                .child(icon(tab.icon()).with_size(KitSize::Size(px(16.))))
                .child(div().flex_1().min_w_0().child(tab.label()))
                .child(Kbd::new(tab.key()))
                .probe()
        });
        div()
            .id("surface-chooser")
            .track_focus(&self.chooser_focus)
            .on_key_down(cx.listener(Self::chooser_key))
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .px(px(24.))
            .child(
                div()
                    .w_full()
                    .max_w(px(320.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("surface-chooser-title")
                            .mb(px(12.))
                            .text_center()
                            .text_size(text::SM.size())
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.foreground.hsla())
                            .child("Open a surface")
                            .probe(),
                    )
                    .children(rows),
            )
            .probe()
            .into_any_element()
    }
}

/// The tab strip: a `h-10` row with the tabs left and the "+" button after them (t3code's
/// `RightPanelTabs`).
fn tab_strip(
    panel: &Entity<RightPanel>,
    tabs: &Tabs,
    choosing: bool,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let plus = {
        let panel = panel.clone();
        div()
            .id("panel-tab-new")
            .control(gpui_kit::Role::Button, "Open a surface", palette.ring.hsla())
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .flex_shrink_0()
            .rounded(radius::MD)
            .cursor_pointer()
            .text_color(palette.muted_foreground.hsla())
            .when(choosing, |d| {
                d.bg(palette.accent.hsla())
                    .text_color(palette.foreground.hsla())
            })
            .hover(move |s| s.bg(palette.accent.hsla().opacity(0.6)))
            .tooltip(|window, cx| {
                crate::design::tooltip::view("Open a surface".into(), None, window, cx)
            })
            .on_click(move |_, window, cx| panel.update(cx, |p, cx| p.toggle_chooser(window, cx)))
            .child(icon(IconName::Plus).with_size(KitSize::Size(px(14.))))
            .probe()
    };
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
            let active = tab == tabs.active() && !choosing;
            let panel = panel.clone();
            let label = tab.label();
            div()
                .id(tab.id())
                .control(gpui_kit::Role::Tab, label, palette.ring.hsla())
                .aria_selected(active)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(24.))
                .min_w_0()
                .max_w(px(180.))
                .pl(px(6.))
                .pr(px(8.))
                .rounded(radius::MD)
                .cursor_pointer()
                .text_size(text::XS.size())
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    palette.foreground.hsla()
                } else {
                    palette.muted_foreground.hsla()
                })
                .when(active, |d| d.bg(palette.accent.hsla()))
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
                .probe()
        }))
        .child(plus)
        .probe()
        .into_any_element()
}

impl Render for RightPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = cx.entity();
        let body = if self.choosing {
            self.chooser(cx)
        } else {
            match self.tabs.active() {
                Tab::Diff => self.diff.clone().into_any_element(),
                Tab::Files => self.files.clone().into_any_element(),
            }
        };
        div()
            .id("right-body")
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(tab_strip(&panel, &self.tabs, self.choosing, cx))
            .child(div().flex_1().min_h_0().child(body))
            .probe()
    }
}
