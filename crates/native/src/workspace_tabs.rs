//! The frame's half of the session tabs (CP11.5, [`crate::tabs`]): the workspace follows the app
//! model's open thread into its [`crate::tabs::Tabs`], does what the bar, its menu and the keys
//! ask, and keeps the tabs in `native-ui.json`. A child module of `workspace` so it reaches the
//! frame's fields; nothing here runs while Settings ▸ General ▸ "Show threads as tabs" is off.
//!
//! Who decides what is shown stays the app model ([`crate::model::AppModel::open`]): a tab click
//! makes its tab the active one first and then opens the thread, so when the model's change comes
//! back to [`Workspace::sync_tabs`] the two agree and nothing moves. Anything else that opens a
//! thread (the sidebar, the palette, a toast, a notification) reaches the tabs through that sync:
//! the thread goes into the preview tab.
//!
//! t3code: none (Zed's pane, see `tabs/model.rs`).

use gpui_kit::{App, Context, Window};

use super::Workspace;
use crate::{
    model::{Phase, Selection},
    sidebar::data::status_of,
    tabs::bar::{self, Act, BarAction, BarSpec, TabSpec},
    thread::composer::{ComposerEvent, Target},
};

impl Workspace {
    /// Whether threads show as tabs (Settings ▸ General).
    pub fn tabs_on(&self) -> bool {
        self.state.thread_tabs
    }

    /// The tabs (tests).
    pub fn tabs(&self) -> &crate::tabs::Tabs {
        &self.state.tabs
    }

    /// Switches the tabs on or off. On: the thread shown gets a tab; off: the bar goes and the
    /// app is as it was (the tabs are kept for the next time).
    pub fn set_thread_tabs(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.state.thread_tabs == on {
            return;
        }
        self.state.thread_tabs = on;
        // Kept from the file: shown once on, not a second time.
        self.tabs_restored = true;
        self.tabs_last = self.model.read(cx).selected().clone();
        self.tabs_composer = None;
        self.sidebar.update(cx, |s, _| s.set_tabs(on));
        self.sync_tabs(cx);
        self.changed(cx);
    }

    /// Follows the app model into the tabs: tabs of threads that are gone are dropped, the tabs of
    /// the last run are shown once the list is read, a thread shown gets its tab (the preview, or
    /// a kept one when it was just made from the new-thread screen), and the open composer's sends
    /// keep their thread's tab. Called at each change of the model.
    pub(super) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        if !self.state.thread_tabs {
            return;
        }
        let (selected, loaded, composer) = {
            let model = self.model.read(cx);
            (
                model.selected().clone(),
                model.loaded() && matches!(model.phase(), Phase::Ready),
                model.composer().cloned(),
            )
        };
        // Until the list is read nothing is known to be gone, and nothing can be shown.
        if !loaded {
            return;
        }
        let before = self.state.tabs.clone();
        let active_went = {
            let snapshot = self.model.read(cx).snapshot();
            self.state.tabs.retain(|id| snapshot.thread(id).is_some())
        };
        // The thread shown was archived or deleted (the model then shows nothing): as a closed
        // tab, the most recent other tab is shown (Zed's `activate_on_close: history`).
        if active_went
            && self.tabs_restored
            && selected == Selection::None
            && let Some(next) = self.state.tabs.recent().first().cloned()
        {
            self.state.tabs.activate(&next);
            self.model.update(cx, |m, cx| m.open(&next, cx));
            self.tabs_last = Selection::Thread(next);
            self.reveal_active_tab();
            self.changed(cx);
            return;
        }
        if !self.tabs_restored {
            self.tabs_restored = true;
            if selected == Selection::None
                && let Some(active) = self.state.tabs.active().map(str::to_string)
            {
                self.model.update(cx, |m, cx| m.open(&active, cx));
                self.tabs_last = Selection::Thread(active);
                self.follow_composer(composer, cx);
                if self.state.tabs != before {
                    self.changed(cx);
                }
                return;
            }
        }
        match &selected {
            Selection::Thread(id) => {
                if self.state.tabs.active() != Some(id.as_str()) {
                    // The first send of a new thread made it: a thread the user wrote in.
                    let keep = matches!(self.tabs_last, Selection::Draft(_));
                    self.state.tabs.show(id, keep);
                }
            }
            Selection::Draft(_) | Selection::None => {
                if self.state.tabs.active().is_some() {
                    self.state.tabs.show_none();
                }
            }
        }
        self.tabs_last = selected;
        self.follow_composer(composer, cx);
        if self.state.tabs != before {
            self.reveal_active_tab();
            self.changed(cx);
        }
    }

    /// Keeps the tab of the thread whose composer sends a message.
    fn follow_composer(
        &mut self,
        composer: Option<gpui_kit::Entity<crate::thread::ComposerModel>>,
        cx: &mut Context<Self>,
    ) {
        let id = composer.as_ref().map(|c| c.entity_id());
        if self.tabs_composer.as_ref().map(|(i, _)| *i) == id {
            return;
        }
        self.tabs_composer = composer.map(|composer| {
            let subscription =
                cx.subscribe(&composer, |this, composer, event: &ComposerEvent, cx| {
                    if !this.state.thread_tabs || !matches!(event, ComposerEvent::Sent { .. }) {
                        return;
                    }
                    if let Target::Thread(id) = composer.read(cx).target().clone()
                        && this.state.tabs.get(&id).is_some_and(|t| t.preview)
                    {
                        this.state.tabs.keep(&id);
                        this.changed(cx);
                    }
                });
            (composer.entity_id(), subscription)
        });
    }

    /// Brings the active tab into the bar's view.
    fn reveal_active_tab(&self) {
        if let Some(ix) = self
            .state
            .tabs
            .active()
            .and_then(|a| self.state.tabs.open().iter().position(|t| t.id == a))
        {
            self.tab_scroll.scroll_to_item(ix);
        }
    }

    /// Shows `next` (a tab's thread), or nothing.
    fn show_thread(&mut self, next: Option<String>, cx: &mut Context<Self>) {
        self.tabs_last = next.clone().map_or(Selection::None, Selection::Thread);
        match next {
            Some(id) => self.model.update(cx, |m, cx| m.open(&id, cx)),
            None => self.model.update(cx, |m, cx| m.clear_selection(cx)),
        }
        self.reveal_active_tab();
        self.changed(cx);
    }

    /// The active tab is `id`; its thread is shown.
    pub fn activate_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.state.tabs.has(id) {
            return;
        }
        self.state.tabs.activate(id);
        self.show_thread(Some(id.to_string()), cx);
    }

    /// Closes `id`'s tab (the thread stays in the sidebar).
    pub fn close_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        let was_active = self.state.tabs.active() == Some(id);
        let next = self.state.tabs.close(id);
        if was_active {
            self.show_thread(next, cx);
        } else {
            self.changed(cx);
        }
    }

    /// Does what the bar or its menu asks.
    pub fn tab_action(&mut self, action: BarAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            BarAction::Activate(id) => self.activate_tab(&id, cx),
            BarAction::Keep(id) => {
                self.state.tabs.keep(&id);
                self.activate_tab(&id, cx);
            }
            BarAction::Close(id) => self.close_tab(&id, cx),
            BarAction::CloseUnpinned(id) => {
                if self.state.tabs.get(&id).is_some_and(|t| !t.pinned) {
                    self.close_tab(&id, cx);
                }
            }
            BarAction::Menu(id, at) => self.open_tab_menu(&id, at, window, cx),
            BarAction::Move(id, to) => {
                self.state.tabs.move_to(&id, to);
                self.changed(cx);
            }
            BarAction::CloseOthers(id) => {
                if let Some(next) = self.state.tabs.close_others(&id) {
                    self.show_thread(next, cx);
                }
            }
            BarAction::CloseRight(id) => {
                if let Some(next) = self.state.tabs.close_right(&id) {
                    self.show_thread(next, cx);
                }
            }
            BarAction::CloseAll => match self.state.tabs.close_all() {
                Some(next) => self.show_thread(next, cx),
                None => self.changed(cx),
            },
            BarAction::Pin(id, pinned) => {
                self.state.tabs.set_pinned(&id, pinned);
                self.changed(cx);
            }
            BarAction::Back | BarAction::Forward => {
                if let Some(next) = self.state.tabs.go(matches!(action, BarAction::Back)) {
                    self.show_thread(Some(next), cx);
                }
            }
            BarAction::New => self.run_command("chat.new", window, cx),
        }
    }

    /// The right-click menu of `id`'s tab, at `at`.
    fn open_tab_menu(
        &mut self,
        id: &str,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = self.tab_bar_spec(cx);
        let Some(index) = spec.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let items = bar::menu_items(&spec.tabs, index, self.tab_act(cx));
        crate::menu::show(items, at, window, cx);
    }

    /// The callback the bar and its menu call: the action, done on this workspace.
    pub(super) fn tab_act(&self, cx: &mut Context<Self>) -> Act {
        let this = cx.weak_entity();
        std::rc::Rc::new(move |action, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.tab_action(action, window, cx));
        })
    }

    /// What the bar draws: each tab's title and the status the sidebar shows for it.
    pub fn tab_bar_spec(&self, cx: &App) -> BarSpec {
        let model = self.model.read(cx);
        let snapshot = model.snapshot();
        let marks = model.marks();
        let tabs = &self.state.tabs;
        BarSpec {
            tabs: tabs
                .open()
                .iter()
                .map(|tab| {
                    let thread = snapshot.thread(&tab.id);
                    TabSpec {
                        id: tab.id.clone(),
                        title: thread
                            .map_or_else(
                                || "A thread".to_string(),
                                |t| t.display_title().to_string(),
                            )
                            .into(),
                        status: thread.and_then(|t| status_of(t, &marks)),
                        active: tabs.active() == Some(tab.id.as_str()),
                        preview: tab.preview,
                        pinned: tab.pinned,
                    }
                })
                .collect(),
            can_go_back: tabs.can_go_back(),
            can_go_forward: tabs.can_go_forward(),
        }
    }

    // --- the keys -----------------------------------------------------------------------------

    /// `Ctrl+Tab` (`back: false`) and `Ctrl+Shift+Tab`: the next tab in the most recent order.
    pub fn walk_tabs(&mut self, back: bool, cx: &mut Context<Self>) {
        if let Some(next) = self.state.tabs.walk(back) {
            self.show_thread(Some(next), cx);
        }
    }

    /// `Ctrl` was let go: the walk ends where it is.
    pub fn end_tab_walk(&mut self, cx: &mut Context<Self>) {
        if self.state.tabs.walking() {
            self.state.tabs.end_walk();
            self.changed(cx);
        }
    }

    /// `Ctrl+W`: closes the active tab, unless it is pinned.
    pub fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.state.tabs.close_active() {
            self.show_thread(next, cx);
        }
    }

    /// `Ctrl+Shift+T`: the last closed tab, back where it was.
    pub fn reopen_tab(&mut self, cx: &mut Context<Self>) {
        let next = {
            let snapshot = self.model.read(cx).snapshot();
            self.state.tabs.reopen(|id| snapshot.thread(id).is_some())
        };
        if next.is_some() {
            self.show_thread(next, cx);
        }
    }

    /// `Alt+2` to `Alt+9`: the tab at `index`.
    pub fn activate_nth_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.state.tabs.nth(index).map(str::to_string) {
            self.activate_tab(&id, cx);
        }
    }

    /// The sidebar's double click on a row (tabs on): its tab is kept.
    pub(super) fn keep_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state.tabs.show(id, true);
        self.changed(cx);
    }
}
