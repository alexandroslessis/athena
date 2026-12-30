//! The app frame: the window's regions and what they do. A sidebar at the left (resizable,
//! collapsible), a content column to its right with the title bar on top and below it the main
//! area and a right panel (resizable, closed by default); the command palette and the toast stack
//! float over everything. All the sizes are remembered in `native-ui.json`
//! ([`crate::ui_state`]). (CP6.3's bottom drawer of terminals was removed in CP11.6.)
//!
//! Sizes are decided in one pure function, [`frame_layout`]: from the window's size and the
//! remembered state it gives each region's size, so the rules (the sidebar between 208 and 640
//! px, the right panel between 280 and 720, the middle never under 320, the right panel hiding
//! itself when the window is too narrow for it) are tested without a window. The view only draws
//! what it says. The borders are dragged with our own thin handles (GPUI's `on_drag`): each
//! handle moves *one* size and nothing else, so dragging one border past its limit can never
//! shift space onto another pane. That is the behaviour GPUI Kit's `h_resizable` lacked
//! (`docs/PITFALLS.md`, Native UI), and `dragging_a_border_past_its_limit_*` below is the CP0.1
//! test again for this frame.
//!
//! The sidebar is the real one since Phase 3 ([`crate::sidebar`], over the app model
//! [`crate::model::AppModel`]); the main area shows the empty states of the sidebar's world (no
//! project yet, no open thread) or the open thread ([`crate::thread::ThreadView`], Phase 4); the
//! right panel is [`crate::panel::RightPanel`] (Phase 6: its tab strip and the diff tab; "Open
//! diff" and a file link, [`crate::thread::OpenDiffTab`] and [`crate::thread::OpenFileInPanel`],
//! open it).
//!
//! t3code: `apps/web/src/components/AppSidebarLayout.tsx` (the frame, the sidebar width limits:
//! `threadSidebarWidth.ts`), `components/ui/sidebar.tsx` (`Sidebar`, `SidebarRail`: the drag
//! handle), `RightPanelTabs.tsx` / `rightPanelLayout.ts` (the right panel), `shortcuts/*` (what
//! the toggles are bound to). Reference: `app-empty-dark.png` (the frame: a 254 px sidebar with
//! its toggle, search row and thread rows, the topbar across the rest),
//! `app-sidebar_collapsed.png` (the sidebar collapsed: the toggle moves to the topbar),
//! `sidebar-right.png` (the right panel).

use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    component::FocusTrapElement as _,
    Action, AnyElement, App, AppContext as _, Bounds, Context, DragMoveEvent, Entity, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels,
    Render, Size, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    WindowBounds, assets::IconName, div, point, prelude::FluentBuilder as _, px, size,
};

use athena_core::find::ThreadMatch;

use crate::{
    design::{
        a11y::AccessibleExt as _,
        Button, EmptyState, Panel, Toasts,
        button::{self, Variant, icon_button},
        panel::Edge,
        empty_state::sentence,
        toast::{self, ToastId, ToastSpec},
        tokens::{Appearance, radius, text},
    },
    dev::ProbeExt as _,
    keymap::{self, *},
    notify::{self, Attention, Notifier, Policy},
    taskbar::Taskbar,
    model::{AppModel, ModelEvent, Selection, ToastLink, Undo, fixture},
    palette::{self, Item, Kind, Mode, Palette, PaletteEvent},
    settings::{Section, SettingsEvent, SettingsView, api::Op as SettingsOp, pages::Native},
    thread::composer::data::QueueOp,
    panel::{
        RightPanel, RightPanelEvent,
        finder::{FileFinder, FinderEvent},
        folders::Place,
    },
    sidebar::{Sidebar, SidebarEvent, data::Snapshot, empty},
    theme::{self, DesignTheme as _, Themes},
    thread::{
        model::{ThreadModel, ThreadPhase},
        ComposerView, ComposerViewEvent, DetailsEvent, HeaderEvent, OpenDiffTab, OpenFileInPanel,
        OpenScreen, OpenSkillInPanel, OpenSubagent, ThreadDetails, ThreadHeader, ThreadView,
        new_thread::{DraftCard, NewThreadEvent, NewThreadRow},
        composer::{Target, data::new_thread_key, mention::Typed},
        header_data::GitState,
    },
    titlebar::{self, TitleBar},
    ui_state::{self, MIN_WINDOW, UiState},
};

/// Opening a thread: how long what is drawn stays while the new thread's history is read, so
/// that there is no empty page (CP12.8). After it the page changes and says it is loading.
pub const OPEN_HOLD: Duration = Duration::from_millis(150);
/// The middle never gets narrower than this (docs/PITFALLS.md: the CP0.1 report).
pub const MAIN_MIN_WIDTH: f32 = 320.;
/// How wide the invisible band that grabs a border is.
pub const HANDLE: f32 = crate::design::resize::BAND;
/// How often the frame looks for a click on a notification.
const CLICK_POLL: Duration = Duration::from_millis(250);
/// The title bar's right-hand block: Settings and Usage (two 28 px buttons), a 1 px divider, the
/// right panel toggle (one more), 4 px gaps between the four pieces and 8 px of padding; with a
/// thread open a further toggle (thread details) and another gap.
pub(crate) const TOGGLES_WIDTH: f32 = 105.;
pub(crate) const DETAILS_TOGGLE_WIDTH: f32 = 32.;
/// The Usage button and its gap. It is the first thing to go when a thread's header is left with
/// under [HEADER_NEEDS]: only at the smallest window with a wider sidebar. Usage
/// is also a page of Settings, /usage and the palette, and Settings itself never goes.
pub(crate) const USAGE_BUTTON_WIDTH: f32 = 32.;
/// What a thread's header needs at least: the project's monogram alone (see the header's
/// PROJECT_NAME_ROOM), a slash and the title's 40 px with its chevron, at the default text size.
pub(crate) const HEADER_NEEDS: f32 = 70.;
gpui_kit::actions!(
    athena_workspace,
    [
        /// `Esc` while the details card is over the conversation: close it.
        CloseDetails
    ]
);

/// The key context of the workspace while the details card is over the conversation.
pub const DETAILS_OVER: &str = "DetailsOver";

/// Binds the keys of the frame that are not commands.
pub fn bind(cx: &mut App) {
    cx.bind_keys([gpui_kit::KeyBinding::new(
        "escape",
        CloseDetails,
        Some(DETAILS_OVER),
    )]);
}
/// The title bar's left block while the sidebar is collapsed: padding and the sidebar's toggle (no
/// icon since v0.5.1, no name since v0.5.16; the collapse test in `workspace_tests` pins it).
const TOGGLE_BLOCK: f32 = 38.;
/// The narrowest a notice is drawn beside the panel or the thread's card, before it lies over them.
const TOAST_LEAST: f32 = 280.;

/// The sizes of the regions for one window size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameLayout {
    /// The sidebar's width, 0 when collapsed.
    pub sidebar: f32,
    /// The right panel's width, 0 when closed or when the window is too narrow for it.
    pub right: f32,
    /// The main area's width.
    pub main: f32,
}

/// Decides the regions' sizes for a window of `window` size (logical pixels) from `state`.
///
/// - The sidebar keeps its width, clamped to its limits and to what leaves the middle its minimum.
/// - The right panel takes what is left over the middle minimum; if even its minimum does not fit,
///   the sidebar gives up width down to its own minimum first; if it still does not fit, the panel
///   has no place beside (its state is kept: it comes back when the window is wide enough). Asked
///   for there, it lies over the conversation ([`Workspace::right_shown`]).
pub fn frame_layout(window: Size<Pixels>, state: &UiState) -> FrameLayout {
    let w = window.width.as_f32();
    let mut sidebar = if state.sidebar.open {
        state
            .sidebar
            .size
            .clamp(ui_state::sidebar::MIN, ui_state::sidebar::MAX)
            .min((w - MAIN_MIN_WIDTH).max(ui_state::sidebar::MIN))
    } else {
        0.
    };
    let mut right = 0.;
    if state.right_panel.open {
        // The sidebar gives up width, but only if that is what makes the panel fit.
        let squeezed = w - MAIN_MIN_WIDTH - ui_state::right_panel::MIN;
        if w - sidebar - MAIN_MIN_WIDTH < ui_state::right_panel::MIN
            && squeezed >= ui_state::sidebar::MIN
        {
            sidebar = squeezed.min(sidebar);
        }
        let room = w - sidebar - MAIN_MIN_WIDTH;
        if room >= ui_state::right_panel::MIN {
            right = state
                .right_panel
                .size
                .clamp(ui_state::right_panel::MIN, ui_state::right_panel::MAX)
                .min(room);
        }
    }
    FrameLayout {
        sidebar,
        right,
        main: w - sidebar - right,
    }
}

/// The window bounds to open with: the saved ones when they are still on a screen, else the
/// saved size centred on the first (primary) display.
pub fn restore_window(saved: &ui_state::WindowState, displays: &[Bounds<Pixels>]) -> WindowBounds {
    let window_size = size(px(saved.width), px(saved.height));
    let centred = || {
        let screen = displays
            .first()
            .copied()
            .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.))));
        let width = window_size.width.min(screen.size.width);
        let height = window_size.height.min(screen.size.height);
        Bounds::new(
            point(
                screen.origin.x + (screen.size.width - width) / 2.,
                screen.origin.y + (screen.size.height - height) / 2.,
            ),
            size(width, height),
        )
    };
    let bounds = match (saved.x, saved.y) {
        (Some(x), Some(y)) => {
            let origin = point(px(x), px(y));
            // At least a 120 x 40 piece of the title bar must be on some screen, or the window
            // could not be grabbed (a monitor that was unplugged).
            let grab = Bounds::new(origin, size(px(120.), px(40.)));
            match displays.iter().find(|d| d.intersect(&grab) == grab) {
                // No bigger than that screen (a size saved on a larger monitor).
                Some(screen) => Bounds::new(
                    origin,
                    size(
                        window_size.width.min(screen.size.width),
                        window_size.height.min(screen.size.height),
                    ),
                ),
                None => centred(),
            }
        }
        _ => centred(),
    };
    if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// Which border a drag moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// The sidebar's right edge.
    Sidebar,
    /// The right panel's left edge.
    Right,
}

/// The payload of a border drag.
#[derive(Clone, Copy)]
struct ResizeDrag(Pane);

/// A thread being opened: its history is being read ([`Workspace::holds`]).
struct PendingThread {
    thread: Entity<ThreadModel>,
    _watch: Subscription,
    _timeout: Task<()>,
}

/// Records where its parent is drawn, for a press that must know.
fn where_drawn(into: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    gpui_kit::canvas(move |bounds, _, _| into.set(bounds), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// The app frame view.
pub struct Workspace {
    state: UiState,
    data_dir: Option<PathBuf>,
    /// The folder the failed start's "Open data folder" shows: `data_dir`, or a story's, which
    /// nothing is written to.
    shown_data_dir: Option<PathBuf>,
    maximized: bool,
    toasts: Toasts,
    started: Instant,
    toast_timer: Option<Task<()>>,
    palette: Option<Entity<Palette>>,
    /// The settings' endpoints are being read to see whether this is the first run, or were.
    first_run_checked: bool,
    /// The focus traps of the palette and the finder (both modal).
    palette_trap: FocusHandle,
    /// What had the focus when the palette opened.
    palette_return: Option<FocusHandle>,
    /// The thread whose find bar is to be shown once its view is made ([`Self::open_said`]).
    show_find: Option<String>,
    finder_trap: FocusHandle,
    palette_subscription: Option<Subscription>,
    /// What had the focus when the finder opened: closing gives it back.
    finder_return: Option<FocusHandle>,
    /// The file finder (`Ctrl+P`) while open.
    finder: Option<Entity<FileFinder>>,
    finder_subscription: Option<Subscription>,
    /// The settings screen while open: it takes the place of the thread and the right panel (CP7.1).
    settings: Option<Entity<SettingsView>>,
    settings_subscription: Option<Subscription>,
    /// What had the focus when the settings opened.
    settings_return: Option<FocusHandle>,
    /// What was selected when the settings opened: picking another thread closes them.
    settings_selection: Selection,
    /// The focus trap of the settings modal, and whether the press that may close it began on the
    /// backdrop (a text selection that ends there is no click).
    settings_trap: FocusHandle,
    backdrop_press: bool,
    /// A closed settings screen kept alive a moment so a write it started finishes.
    settings_closing: Option<Task<()>>,
    /// The gallery draws the frame in a cell smaller than its window: the size to lay out for.
    frame_size: Option<Size<Pixels>>,
    focus: FocusHandle,
    save_task: Option<Task<()>>,
    /// Follows the model list for the favourites and recent picks to keep (made once there is a
    /// backend).
    model_memory: Option<Subscription>,
    model: Entity<AppModel>,
    sidebar: Entity<Sidebar>,
    /// What a toast's action opens.
    toast_links: HashMap<ToastId, ToastLink>,
    /// The open thread's view (made when the model opens a thread).
    thread_view: Option<Entity<ThreadView>>,
    /// The thread being opened while the old page is still drawn, and what that page is.
    pending: Option<PendingThread>,
    shown: Selection,
    /// A page was drawn since the list came: until then a thread being opened has none to keep.
    listed: bool,
    /// The open thread's header, in the title bar (made and dropped with the view).
    thread_header: Option<Entity<ThreadHeader>>,
    header_subscription: Option<Subscription>,
    /// The open thread's details card, the box at the top right of the thread (CP8.2).
    thread_details: Option<Entity<ThreadDetails>>,
    /// The new-thread screen's folder and branch row, and the card its button opens (CP12.10).
    new_thread: Option<Entity<NewThreadRow>>,
    draft_card: Option<Entity<DraftCard>>,
    new_thread_subscription: Option<Subscription>,
    /// Rows left while their checkout runs. Back on the project's screen, such a row holds Send
    /// again; and it still says what git refused.
    left_rows: Vec<(Entity<NewThreadRow>, Subscription)>,
    details_subscription: Option<Subscription>,
    /// The card is open over the conversation: there is no room beside it (CP12.8).
    details_over: bool,
    /// The right panel was asked for in a window with no room beside the conversation: it lies
    /// over it (CP12.14). Not kept: a window made narrow, or opened so, shows the conversation.
    right_over: bool,
    /// Whether the panel stood beside the conversation at the last frame.
    right_beside: bool,
    /// The data has been opening for longer than [`OPEN_HOLD`]: the page says so. An ordinary
    /// start is shorter, and must not flash the word.
    slow_start: bool,
    /// Where that card and the title bar's toggle were last drawn: a press on neither closes it.
    details_card_bounds: Rc<Cell<Bounds<Pixels>>>,
    details_toggle_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// How wide the thread area was at the last frame (whether the card fits beside the lane).
    main_width: f32,
    /// Whether the sidebar was hidden at the last frame: the text column may then move left for
    /// the card (CP8.10).
    sidebar_hidden: bool,
    /// The composer under the open thread, or in the new-thread screen.
    composer_view: Option<Entity<ComposerView>>,
    /// The edits of sent messages that were open when their threads were left, by thread, until
    /// the app closes (a draft of the message box is kept longer, in `native-ui.json`).
    unsent_edits: std::collections::HashMap<String, crate::thread::model::editing::UnsentEdit>,
    composer_subscription: Option<Subscription>,
    /// What tells the user a thread waits (CP5.3, [`crate::notify`]); none in a fixture.
    notifier: Option<Rc<dyn Notifier>>,
    notify_policy: Policy,
    /// Where the count of the threads that need the user is shown (CP11.16, [`crate::taskbar`]);
    /// none in a fixture. `badge` is the count it shows.
    taskbar: Option<Rc<dyn Taskbar>>,
    badge: usize,
    /// Requests held back before they are announced, by thread.
    holding: HashMap<String, Task<()>>,
    /// Reads the clicks on a notification.
    clicks: Option<Task<()>>,
    /// Tests say whether the window is in front (the headless one has no answer).
    active_override: Option<bool>,
    /// The right panel: the tab strip and the diff (Phase 6).
    right_panel: Entity<RightPanel>,
    /// The session tabs' sideways scroll (CP11.5, `workspace_tabs.rs`).
    tab_scroll: gpui_kit::ScrollHandle,
    /// The tabs kept from the last run were shown (once the list is read), or there was no need.
    tabs_restored: bool,
    /// What was shown at the last sync of the tabs: a thread made from the new-thread screen gets
    /// a kept tab.
    tabs_last: Selection,
    /// The composer whose sends keep its thread's tab.
    tabs_composer: Option<(gpui_kit::EntityId, Subscription)>,
    _bounds: Subscription,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    /// The frame over fake projects and threads ([`fixture`]): the gallery, the snapshots and the
    /// tests. `state` is what was remembered; `data_dir` is where `native-ui.json` is written
    /// (`None`: not saved).
    pub fn new(
        state: UiState,
        data_dir: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = cx.new(AppModel::fixture);
        Self::with_model(state, data_dir, model, window, cx)
    }

    /// The frame over `model` (the real core's, from the app).
    pub fn with_model(
        state: UiState,
        data_dir: Option<PathBuf>,
        model: Entity<AppModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        state.text.apply();
        let notifications = state.notifications;
        let editor = state.editor.clone();
        model.update(cx, |m, _| m.set_editor(editor));
        let focus = cx.focus_handle();
        let bounds = cx.observe_window_bounds(window, |this, window, cx| {
            this.window_moved(window, cx);
        });
        let sidebar = cx.new(|cx| Sidebar::new(model.clone(), state.sidebar_list.clone(), cx));
        let tabs_on = state.thread_tabs;
        sidebar.update(cx, |s, _| s.set_tabs(tabs_on));
        let right_panel = cx.new(|cx| RightPanel::new(model.clone(), window, cx));
        // The panel reads only while it is open: it is open from the start when it was left open.
        let open = state.right_panel.open;
        right_panel.update(cx, |panel, cx| panel.set_visible(open, cx));
        // The wrap switches as they were left (CP12.12).
        cx.set_global(crate::thread::blocks::BlockPrefs {
            wrap_code: !state.code_unwrapped,
            wrap_output: state.output_wrapped,
        });
        let show_hidden = state.show_hidden;
        let (files_folders, diff_folders) =
            (state.panel_folders.clone(), state.diff_folders.clone());
        right_panel.update(cx, |panel, cx| {
            panel.files().update(cx, |files, cx| files.set_show_hidden(show_hidden, cx));
            panel.set_folder_choices(files_folders, diff_folders, cx);
        });
        let subscriptions = vec![
            cx.subscribe_in(&right_panel, window, Self::on_panel_event),
            cx.subscribe_in(&sidebar, window, Self::on_sidebar_event),
            cx.subscribe_in(&model, window, Self::on_model_event),
            // The palette's list, the title and the open thread follow the model.
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.sync_thread_view(window, cx);
                this.sync_model_memory(cx);
                this.check_first_run(window, cx);
                this.sync_badge(cx);
                cx.notify();
            }),
            // The thread on screen is looked at only while the window is in front.
            cx.observe_window_activation(window, |this, window, cx| {
                this.window_activated(window, cx);
            }),
            cx.observe_global::<crate::thread::blocks::BlockPrefs>(|this, cx| {
                let prefs = crate::thread::blocks::prefs(cx);
                if (this.state.code_unwrapped, this.state.output_wrapped)
                    != (!prefs.wrap_code, prefs.wrap_output)
                {
                    this.state.code_unwrapped = !prefs.wrap_code;
                    this.state.output_wrapped = prefs.wrap_output;
                    this.changed(cx);
                }
            }),
        ];
        let listed = !matches!(model.read(cx).phase(), crate::model::Phase::Starting);
        let mut this = Self {
            state,
            shown_data_dir: data_dir.clone(),
            data_dir,
            maximized: window.is_maximized(),
            toasts: Toasts::new(),
            started: Instant::now(),
            toast_timer: None,
            palette: None,
            palette_trap: cx.focus_handle(),
            palette_return: None,
            show_find: None,
            first_run_checked: false,
            finder_trap: cx.focus_handle(),
            palette_subscription: None,
            finder: None,
            finder_subscription: None,
            finder_return: None,
            settings: None,
            settings_subscription: None,
            settings_return: None,
            settings_selection: Selection::None,
            settings_trap: cx.focus_handle(),
            backdrop_press: false,
            settings_closing: None,
            frame_size: None,
            focus,
            save_task: None,
            model_memory: None,
            model,
            sidebar,
            toast_links: HashMap::new(),
            thread_view: None,
            pending: None,
            shown: Selection::None,
            listed,
            thread_header: None,
            header_subscription: None,
            thread_details: None,
            new_thread: None,
            draft_card: None,
            new_thread_subscription: None,
            left_rows: Vec::new(),
            details_subscription: None,
            details_over: false,
            right_over: false,
            right_beside: false,
            slow_start: false,
            details_card_bounds: Rc::default(),
            details_toggle_bounds: Rc::default(),
            main_width: 0.,
            sidebar_hidden: false,
            composer_view: None,
            unsent_edits: Default::default(),
            composer_subscription: None,
            notifier: None,
            notify_policy: Policy::new(notifications),
            taskbar: None,
            badge: 0,
            holding: HashMap::new(),
            clicks: None,
            active_override: None,
            right_panel,
            tab_scroll: gpui_kit::ScrollHandle::new(),
            tabs_restored: false,
            tabs_last: Selection::None,
            tabs_composer: None,
            _bounds: bounds,
            _subscriptions: subscriptions,
        };
        // A backend that is there from the start (not the real app, whose core comes later).
        this.sync_model_memory(cx);
        this.check_first_run(window, cx);
        if !listed {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(OPEN_HOLD).await;
                let _ = this.update(cx, |this, cx| this.say_starting(cx));
            })
            .detach();
        }
        // The tabs of the last run, when the list is already there (a fixture).
        this.sync_tabs(cx);
        this
    }

    /// Gives the model list the favourites and recent picks `native-ui.json` kept, and keeps what
    /// the pickers change in them (CP12.9).
    fn sync_model_memory(&mut self, cx: &mut Context<Self>) {
        if self.model_memory.is_some() {
            return;
        }
        let Some(backend) = self.model.read(cx).backend() else {
            return;
        };
        let list = crate::model::models::ModelList::shared(&backend, cx);
        let kept = self.state.models.clone();
        list.update(cx, |list, cx| list.set_memory(kept, cx));
        self.model_memory = Some(cx.observe(&list, |this, list, cx| {
            let memory = list.read(cx).memory();
            if this.state.models != *memory {
                this.state.models = memory.clone();
                this.changed(cx);
            }
        }));
    }

    /// The composer of the open thread or of the new-thread screen.
    pub fn composer_view(&self) -> Option<&Entity<ComposerView>> {
        self.composer_view.as_ref()
    }

    /// The open thread's view.
    pub fn thread_view(&self) -> Option<&Entity<ThreadView>> {
        self.thread_view.as_ref()
    }

    /// The right panel.
    pub fn right_panel(&self) -> &Entity<RightPanel> {
        &self.right_panel
    }

    /// What the right panel says: toasts, and a revert changing the folder's git state.
    fn on_panel_event(
        &mut self,
        _: &Entity<RightPanel>,
        event: &RightPanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            RightPanelEvent::OpenFinder => self.open_finder(window, cx),
            RightPanelEvent::Notice(spec) => {
                self.push_toast(spec.clone(), cx);
            }
            RightPanelEvent::Reverted => {
                if let Some(thread) = self.model.read(cx).thread().cloned() {
                    thread.update(cx, |t, cx| t.refresh_header(cx));
                }
            }
            RightPanelEvent::ShowHidden(yes) => {
                self.state.show_hidden = *yes;
                self.changed(cx);
            }
            RightPanelEvent::Mention(reference) => self.mention(reference, window, cx),
            RightPanelEvent::FolderChosen(tab, session, folder) => {
                let choices = match tab {
                    crate::panel::Tab::Diff => &mut self.state.diff_folders,
                    _ => &mut self.state.panel_folders,
                };
                if choices.set(session, folder.as_deref()) {
                    self.changed(cx);
                }
            }
        }
    }

    /// "Mention in the message" in the Files tab: the reference goes at the end of the open
    /// thread's draft (a space before it when the text does not end in one) and the cursor into
    /// the composer.
    pub fn mention(&mut self, reference: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composer) = self.composer_view.clone() else {
            return;
        };
        composer.update(cx, |view, cx| view.mention(reference, window, cx));
    }

    /// Whether the thread the model opened is waited for: its history is still being read, so
    /// the page drawn now stays, for at most [`OPEN_HOLD`].
    fn holds(
        &mut self,
        wanted: Option<&Entity<ThreadModel>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.thread_view.as_ref().map(|v| v.read(cx).model().clone());
        let loading = wanted.filter(|thread| {
            Some(*thread) != current.as_ref() && *thread.read(cx).phase() == ThreadPhase::Loading
        });
        let Some(thread) = loading else {
            self.pending = None;
            return false;
        };
        if self.pending.as_ref().is_some_and(|p| p.thread == *thread) {
            return true;
        }
        let watch = cx.observe_in(thread, window, |this, thread, window, cx| {
            if *thread.read(cx).phase() != ThreadPhase::Loading {
                this.sync_thread_view(window, cx);
                cx.notify();
            }
        });
        let timeout = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(OPEN_HOLD).await;
            let _ = this.update_in(cx, |this, window, cx| this.stop_holding(window, cx));
        });
        self.pending = Some(PendingThread {
            thread: thread.clone(),
            _watch: watch,
            _timeout: timeout,
        });
        true
    }

    /// The history is taking long: the thread's page is made now, and says it is loading.
    pub(crate) fn stop_holding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.open_thread_view(Some(pending.thread), window, cx);
        self.listed = true;
        self.shown = self.model.read(cx).selected().clone();
        cx.notify();
    }

    /// What the main area is about: the selection, or what is still drawn while a thread opens.
    fn drawn(&self, cx: &App) -> Selection {
        match self.pending {
            Some(_) => self.shown.clone(),
            None => self.model.read(cx).selected().clone(),
        }
    }

    /// Makes the view of the model's open thread, or drops it when none is open.
    fn sync_thread_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() && *self.model.read(cx).selected() != self.settings_selection {
            self.close_settings(window, cx);
        }
        self.prune_drafts(cx);
        self.sync_tabs(cx);
        let thread = self.model.read(cx).thread().cloned();
        let holds = self.holds(thread.as_ref(), window, cx);
        // The message box changes at once, and takes the keyboard: what is typed or sent while
        // the old page is still drawn is for the thread that was picked.
        let wanted_composer = self.model.read(cx).composer().cloned();
        let current_composer = self
            .composer_view
            .as_ref()
            .map(|view| view.read(cx).model().clone());
        if wanted_composer != current_composer {
            self.make_composer_view(wanted_composer, window, cx);
        }
        if holds {
            return;
        }
        self.listed |= !matches!(self.model.read(cx).phase(), crate::model::Phase::Starting);
        self.shown = self.model.read(cx).selected().clone();
        self.open_thread_view(thread, window, cx);
    }

    /// The thread's view, header, card and the right panel's thread.
    fn open_thread_view(
        &mut self,
        thread: Option<Entity<ThreadModel>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.right_panel
            .update(cx, |panel, cx| panel.set_thread(thread.clone(), cx));
        let current = self
            .thread_view
            .as_ref()
            .map(|v| v.read(cx).model().clone());
        if thread == current {
            return self.show_found(window, cx);
        }
        self.details_over = false;
        // Another thread was picked: its conversation is what is wanted, not the panel over it.
        self.right_over = false;
        // A menu or a selection of the thread left behind is not this one's.
        crate::menu::close(window, cx);
        crate::select::clear(cx);
        // An edit of a sent message that was not sent waits for its thread.
        if let Some((session, edit)) = self.thread_view.as_ref().and_then(|left| {
            let left = left.read(cx);
            let session = left.model().read(cx).session().to_string();
            left.unsent_edit(cx).map(|edit| (session, edit))
        }) {
            self.unsent_edits.insert(session, edit);
        }
        if let Some(thread) = &thread
            && let Some(edit) = self.unsent_edits.remove(thread.read(cx).session())
        {
            thread.update(cx, |thread, cx| thread.go_on_editing(edit, cx));
        }
        let composer = self.composer_view.clone();
        self.thread_view = thread
            .clone()
            .map(|thread| cx.new(|cx| ThreadView::new(thread, composer, window, cx)));
        // The header is the title bar's middle while a thread is open; the details card is the
        // box at the top right of the thread.
        let app = self.model.clone();
        let composer = self.model.read(cx).composer().cloned();
        self.thread_details = thread.clone().map(|thread| {
            let app = app.clone();
            cx.new(|cx| ThreadDetails::new(app, thread, composer, cx))
        });
        self.details_subscription = self.thread_details.as_ref().map(|details| {
            cx.subscribe(details, |this, _, event: &DetailsEvent, cx| match event {
                DetailsEvent::Notice(spec) => {
                    this.push_toast(spec.clone(), cx);
                }
                // What it asked for opens in the right panel: a card over the conversation is
                // in the way then.
                DetailsEvent::OpenDiff => {
                    this.details_over = false;
                    this.open_diff_tab(&OpenDiffTab { path: None }, cx)
                }
                DetailsEvent::ListSubagents => {
                    this.details_over = false;
                    this.list_subagents(cx)
                }
            })
        });
        self.thread_header =
            thread.map(|thread| cx.new(|cx| ThreadHeader::new(app, thread, window, cx)));
        self.header_subscription = self.thread_header.as_ref().map(|header| {
            cx.subscribe_in(
                header,
                window,
                |this, _, event: &HeaderEvent, window, cx| match event {
                    HeaderEvent::Notice(spec) => {
                        this.push_toast(spec.clone(), cx);
                    }
                    HeaderEvent::RenameEnded => this.focus(window, cx),
                },
            )
        });
        self.show_found(window, cx);
    }

    /// The open thread's header.
    /// Makes the composer's view over `model` (starting from the draft kept for it), or drops it.
    fn make_composer_view(
        &mut self,
        model: Option<Entity<crate::thread::ComposerModel>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer_view = model.map(|model| {
            let key = match model.read(cx).target() {
                Target::Thread(id) => id.clone(),
                Target::Draft(project) => new_thread_key(project),
                // The thread view makes that one, and it keeps no draft.
                Target::Edit(sent) => sent.session.clone(),
                // The right panel makes that one, and keeps its draft.
                Target::Subagent(subagent) => subagent.session.clone(),
            };
            let draft = self.state.drafts.typed(&key).cloned();
            cx.new(|cx| ComposerView::new(model, key, draft, window, cx))
        });
        self.make_new_thread_row(window, cx);
        self.composer_subscription = self.composer_view.as_ref().map(|view| {
            cx.subscribe_in(view, window, |this, _, event: &ComposerViewEvent, window, cx| {
                match event {
                    ComposerViewEvent::Draft { key, draft } => {
                        this.set_draft(key, draft.clone(), cx)
                    }
                    ComposerViewEvent::Notice(spec) => {
                        this.push_toast(spec.clone(), cx);
                    }
                    // A command of the app typed in the composer (`/new`, `/settings`): the same
                    // handler the palette and the shortcuts reach.
                    ComposerViewEvent::App(id) => this.run_command(id, window, cx),
                    ComposerViewEvent::Discarded {
                        session,
                        admission_id,
                        text,
                    } => this.offer_queued(session, admission_id, text, cx),
                }
            })
        });
    }

    /// The folder and branch under the message box of the new-thread screen (CP12.10), made anew
    /// for each project; none under a thread's.
    fn make_new_thread_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.composer_view.as_ref().and_then(|view| {
            match view.read(cx).model().read(cx).target() {
                Target::Draft(project) => Some(project.clone()),
                _ => None,
            }
        });
        self.details_over = false;
        if let (Some(row), Some(subscription)) =
            (self.new_thread.take(), self.new_thread_subscription.take())
            && row.read(cx).switching()
        {
            self.left_rows.push((row, subscription));
        }
        self.draft_card = None;
        let (Some(project), Some(view)) = (project, self.composer_view.clone()) else {
            return;
        };
        let left = self
            .left_rows
            .iter()
            .position(|(row, _)| row.read(cx).project() == project);
        let (row, subscription) = match left {
            Some(at) => self.left_rows.swap_remove(at),
            None => {
                let app = self.model.clone();
                let row = cx.new(|cx| NewThreadRow::new(app, project, window, cx));
                let subscription = cx.subscribe(&row, Self::on_new_thread_row);
                (row, subscription)
            }
        };
        if row.read(cx).switching() {
            let composer = view.read(cx).model().clone();
            composer.update(cx, |c, cx| c.hold_send(true, cx));
        }
        view.update(cx, |view, cx| view.set_under(row.clone().into(), cx));
        self.draft_card = Some(cx.new(|cx| DraftCard::new(row.clone(), cx)));
        self.new_thread_subscription = Some(subscription);
        self.new_thread = Some(row);
    }

    fn on_new_thread_row(
        &mut self,
        row: Entity<NewThreadRow>,
        event: &NewThreadEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            NewThreadEvent::Pick(project) => self.move_new_thread(project, cx),
            NewThreadEvent::CheckingOut(on) => {
                // The message box of this project, when it is the one on screen.
                let project = row.read(cx).project();
                let composer = self.model.read(cx).composer().filter(|c| {
                    matches!(c.read(cx).target(), Target::Draft(p) if p == project)
                });
                if let Some(composer) = composer.cloned() {
                    composer.update(cx, |c, cx| c.hold_send(*on, cx));
                }
                if !on {
                    self.left_rows.retain(|(left, _)| *left != row);
                }
            }
            NewThreadEvent::Notice(spec) => {
                self.push_toast(spec.clone(), cx);
            }
        }
    }

    /// The folder was picked on the new-thread screen: what was typed goes with the thread to
    /// `project`, unless something is already waiting there. The attachments, mode, effort, model
    /// and agent are part of the same message and always go (they are kept nowhere else).
    fn move_new_thread(&mut self, project: &str, cx: &mut Context<Self>) {
        let composer = self.model.read(cx).composer().cloned();
        // A first message on its way belongs to the folder it was sent in, and a file still
        // being read would land in the composer left behind.
        if composer.as_ref().is_some_and(|c| c.read(cx).sending() || c.read(cx).preparing() > 0) {
            return;
        }
        let carried = composer.map(|c| c.read(cx).hand_over());
        if let Some(row) = &self.new_thread {
            let from = new_thread_key(row.read(cx).project());
            let to = new_thread_key(project);
            if let Some(typed) = self.state.drafts.typed(&from).cloned()
                && self.state.drafts.typed(&to).is_none()
            {
                self.set_draft(&to, typed, cx);
                self.set_draft(&from, Typed::default(), cx);
            }
        }
        self.model.update(cx, |m, cx| m.new_thread(project, cx));
        if let (Some(carried), Some(composer)) = (carried, self.model.read(cx).composer().cloned()) {
            composer.update(cx, |c, cx| c.take_over(carried, cx));
        }
    }

    /// The new-thread screen's row.
    pub fn new_thread_row(&self) -> Option<&Entity<NewThreadRow>> {
        self.new_thread.as_ref()
    }

    /// Whether the main area shows the new-thread screen of a project with a folder, whose
    /// details card the title bar's button opens.
    fn draft_has_card(&self, cx: &App) -> bool {
        match self.drawn(cx) {
            Selection::Draft(project) => {
                let listed = self.model.read(cx).snapshot().project(&project);
                // A folder that is not there has no card to show.
                let gone = self.new_thread.as_ref().is_some_and(|row| {
                    let place = row.read(cx).place();
                    place.is_some_and(|p| p.git == GitState::NoFolder)
                });
                listed.is_some_and(|p| p.has_folder()) && !gone
            }
            _ => false,
        }
    }

    /// Keeps `draft` as the draft of `key` and writes `native-ui.json` after a pause.
    fn set_draft(&mut self, key: &str, draft: Typed, cx: &mut Context<Self>) {
        if self
            .state
            .drafts
            .set(key, draft, crate::model::system_now_ms())
        {
            self.changed(cx);
        }
    }

    /// Drops the drafts of threads and projects the list no longer has once they are a week old
    /// (a deleted thread's draft does not stay forever; an archived one keeps it a while).
    fn prune_drafts(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if !matches!(model.phase(), crate::model::Phase::Ready) || self.state.drafts.is_empty() {
            return;
        }
        let snapshot = model.snapshot();
        // What "Undo" can still bring back keeps its draft however old it is.
        let listed = |key: &str| {
            model.taken_away(key.strip_prefix("new:").unwrap_or(key))
                || match key.strip_prefix("new:") {
                    Some(project) => snapshot.project(project).is_some(),
                    None => snapshot.thread(key).is_some(),
                }
        };
        if self
            .state
            .drafts
            .prune(listed, crate::model::system_now_ms())
        {
            self.changed(cx);
        }
    }

    /// The open thread's details card.
    pub fn thread_details(&self) -> Option<&Entity<ThreadDetails>> {
        self.thread_details.as_ref()
    }

    pub fn thread_header(&self) -> Option<&Entity<ThreadHeader>> {
        self.thread_header.as_ref()
    }

    /// A file link was clicked: the right panel opens on the file (in the diff when it is
    /// changed, else the Files tab's placeholder until CP6.2).
    pub fn open_file_in_panel(
        &mut self,
        file: &OpenFileInPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_right_panel(cx);
        self.right_panel
            .update(cx, |panel, cx| panel.open_file(file, window, cx));
        cx.notify();
    }

    /// A skill's chip was clicked: the right panel opens on the skill's text.
    pub fn open_skill_in_panel(
        &mut self,
        skill: &OpenSkillInPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A details card over the conversation is in the way of it.
        self.details_over = false;
        self.open_right_panel(cx);
        self.right_panel
            .update(cx, |panel, cx| panel.open_skill(&skill.name, window, cx));
        cx.notify();
    }

    /// The file finder, while open.
    pub fn finder(&self) -> Option<&Entity<FileFinder>> {
        self.finder.as_ref()
    }

    /// Opens the finder over the open thread's folder (`Ctrl+P`), or closes it when open.
    pub fn open_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finder.is_some() {
            self.close_finder(window, cx);
            return;
        }
        let Some(session) = self
            .model
            .read(cx)
            .thread()
            .map(|t| t.read(cx).session().to_string())
        else {
            self.push_toast(
                ToastSpec::new(toast::Kind::Info, "Open a thread to search its files."),
                cx,
            );
            return;
        };
        // Closing gives the focus back where it was (the composer, the tree).
        self.finder_return = window.focused(cx);
        let app = self.model.clone();
        // The folder the Files tab shows is the one searched.
        let at = self
            .right_panel
            .read(cx)
            .files()
            .read(cx)
            .place()
            .filter(|at| at.session == session)
            .unwrap_or_else(|| Place::primary(&session));
        let finder = cx.new(|cx| FileFinder::new(app, at, window, cx));
        self.finder_subscription = Some(cx.subscribe_in(
            &finder,
            window,
            |this, finder, event: &FinderEvent, window, cx| match event {
                FinderEvent::Dismiss => this.close_finder(window, cx),
                FinderEvent::Open(path) => {
                    let at = finder.read(cx).place().clone();
                    // The file view takes it from here.
                    this.finder_return = None;
                    this.close_finder(window, cx);
                    this.open_right_panel(cx);
                    this.right_panel
                        .update(cx, |panel, cx| panel.open_picked(&at, path, window, cx));
                    cx.notify();
                }
            },
        ));
        finder.update(cx, |f, cx| f.focus_input(window, cx));
        self.finder = Some(finder);
        cx.notify();
    }

    pub fn close_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder = None;
        self.finder_subscription = None;
        match self.finder_return.take() {
            Some(back) => window.focus(&back, cx),
            None => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    /// A card or the turn footer asked for the diff tab: the right panel opens on it.
    pub fn open_diff_tab(&mut self, diff: &OpenDiffTab, cx: &mut Context<Self>) {
        self.open_right_panel(cx);
        self.right_panel
            .update(cx, |panel, cx| panel.open_diff(diff.path.as_deref(), cx));
        cx.notify();
    }

    /// A subagent's line was clicked: the right panel opens on it.
    pub fn open_subagent(&mut self, subagent: &OpenSubagent, cx: &mut Context<Self>) {
        self.details_over = false;
        self.open_right_panel(cx);
        self.right_panel
            .update(cx, |panel, cx| panel.open_subagent(subagent, cx));
        cx.notify();
    }

    /// The details card's "Show subagents": the right panel on their list. Unlike the command of
    /// that name it closes nothing.
    pub fn list_subagents(&mut self, cx: &mut Context<Self>) {
        self.open_right_panel(cx);
        self.right_panel.update(cx, |panel, cx| panel.list_subagents(cx));
        cx.notify();
    }

    /// "Show subagents": the right panel on the thread's subagents; closed again when it already
    /// shows them. Nothing in a thread that has had none.
    fn show_subagents(&mut self, cx: &mut Context<Self>) {
        if self.right_panel.read(cx).has_subagents() {
            self.toggle_panel_tab(crate::panel::Tab::Subagents, cx);
        }
    }

    /// Whether the right panel is on screen: beside the conversation, or over it.
    pub fn right_shown(&self) -> bool {
        self.state.right_panel.open && (self.right_beside || self.right_over)
    }

    /// Opens the right panel when it is closed.
    fn open_right_panel(&mut self, cx: &mut Context<Self>) {
        // Where it fits beside, the next frame takes this back.
        self.right_over = true;
        // Two things over the conversation would hide each other.
        self.details_over = false;
        if !self.state.right_panel.open {
            self.state.right_panel.open = true;
            self.changed(cx);
        }
    }

    /// A memory or skill write card, or a toast, asked for its page of the settings.
    pub fn open_screen(&mut self, screen: &OpenScreen, window: &mut Window, cx: &mut Context<Self>) {
        let (section, target) = match screen.screen.as_str() {
            "skill" | "skills" => (Section::Skills, screen.target.as_str()),
            "staging" => (Section::Staging, ""),
            "learned" => (Section::Learning, ""),
            "providers" => (Section::Providers, ""),
            "user" => (Section::Memory, "user"),
            _ => (Section::Memory, "memory"),
        };
        self.open_settings(Some(section), window, cx);
        if let Some(view) = self.settings.clone() {
            view.update(cx, |v, cx| v.open_target(section, target, cx));
        }
    }

    /// The settings screen, while open.
    pub fn settings(&self) -> Option<&Entity<SettingsView>> {
        self.settings.as_ref()
    }

    /// What the settings screen shows of the app's own preferences.
    fn native_prefs(&self, cx: &App) -> Native {
        Native {
            notifications: self.state.notifications,
            taskbar_count: self.state.taskbar_count,
            editor: self.state.editor.clone(),
            editors: self.model.read(cx).editors().to_vec(),
            theme: self.state.theme.clone(),
            dark: cx.design_theme().appearance.is_dark(),
            text: self.state.text,
            tabs: self.state.thread_tabs,
        }
    }

    /// Once the core is there: with no endpoint configured (and the page not passed before),
    /// shows the welcome page ([`crate::onboarding`]). Reads in the background, once.
    pub fn check_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.first_run_checked || self.state.welcome_done {
            return;
        }
        let model = self.model.read(cx);
        if *model.phase() != crate::model::Phase::Ready {
            return;
        }
        let Some(api) = model.backend().and_then(|b| b.settings()) else {
            return;
        };
        self.first_run_checked = true;
        let dir = self.data_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (read, unreadable) = cx
                .background_spawn(async move {
                    // A `config.json` that is there but does not parse reads as "no endpoint",
                    // and saving one from the page would write a new file over it: no page.
                    let unreadable = dir.as_deref().is_some_and(crate::onboarding::config_unreadable);
                    (api.read(), unreadable)
                })
                .await;
            // A read that failed is no first run: Settings says why when opened.
            if !unreadable && read.is_ok_and(|data| data.endpoints.is_empty()) {
                let _ = this.update_in(cx, |this, window, cx| this.open_welcome(window, cx));
            }
        })
        .detach();
    }

    /// No welcome page in this run (the developer flags, which bring their own provider).
    pub fn skip_welcome(&mut self) {
        self.first_run_checked = true;
    }

    fn open_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        self.settings_return = None;
        self.settings_selection = self.model.read(cx).selected().clone();
        let (app, native) = (self.model.clone(), self.native_prefs(cx));
        let view = cx.new(|cx| SettingsView::welcome(app, native, window, cx));
        self.show_screen(view, window, cx);
    }

    /// Puts a settings screen (or the welcome page) in the main area and gives it the keyboard.
    fn show_screen(
        &mut self,
        view: Entity<SettingsView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, emitter, event: &SettingsEvent, window, cx| {
                // A closed screen kept alive for its writes (`close_settings`) may still report
                // one: a custom editor command checked off the UI thread, a failure's toast.
                // Nothing else from it may act on the open screen (CP8.9 review).
                let current = this.settings.as_ref().is_some_and(|v| v == emitter);
                let told = matches!(
                    event,
                    SettingsEvent::Editor(_)
                        | SettingsEvent::Notice(_)
                        | SettingsEvent::SkillArchived { .. }
                );
                if current || told {
                    this.on_settings_event(event, window, cx)
                }
            },
        ));
        let focus = view.read(cx).focus_handle_root();
        self.settings = Some(view);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Shows the settings in the main area (on `section`, or where they were left), or brings
    /// the open ones forward.
    pub fn open_settings(&mut self, section: Option<Section>, window: &mut Window, cx: &mut Context<Self>) {
        // The welcome page gives way to the settings (it comes back at the next start unless
        // passed).
        if self.settings.as_ref().is_some_and(|v| v.read(cx).is_welcome()) {
            self.close_settings(window, cx);
        }
        if let Some(view) = self.settings.clone() {
            view.update(cx, |v, cx| {
                if let Some(section) = section {
                    v.show(section, cx);
                }
            });
            let focus = view.read(cx).focus_handle_root();
            window.focus(&focus, cx);
            return;
        }
        self.settings_return = window.focused(cx);
        self.settings_selection = self.model.read(cx).selected().clone();
        // The editor list of Settings ▸ General: looked for again, shown when found.
        self.model.update(cx, |m, cx| m.refresh_editors(cx));
        let (app, native) = (self.model.clone(), self.native_prefs(cx));
        // Where the user left them, unless the opener names a page.
        let section = section
            .or_else(|| self.state.settings_section.as_deref().and_then(Section::from_slug))
            .unwrap_or(Section::General);
        let view = cx.new(|cx| SettingsView::new(app, section, native, window, cx));
        self.show_screen(view, window, cx);
    }

    /// Closes the settings and gives the focus back.
    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.settings.take() else {
            return;
        };
        if !view.read(cx).is_welcome() {
            // What was typed is saved (a field dropped with the focus in it never sees its
            // blur), the section is remembered, and the screen lives a moment more so a write
            // it started is not cut off.
            view.update(cx, |v, cx| v.commit_dirty(window, cx));
            let slug = view.read(cx).section().slug().to_string();
            if self.state.settings_section.as_deref() != Some(slug.as_str()) {
                self.state.settings_section = Some(slug);
                self.changed(cx);
            }
            // Its subscription lives as long (a write's result, such as a custom editor command
            // checked off the UI thread, still reaches `native-ui.json`; CP8.9 review).
            let subscription = self.settings_subscription.take();
            self.settings_closing = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                drop(subscription);
                drop(view);
                let _ = this.update(cx, |this, _| this.settings_closing = None);
            }));
        }
        // A setting may have changed what the composer shows (the default mode for new threads,
        // the default model, the agents of a new thread).
        if let Some(composer) = self.model.read(cx).composer().cloned() {
            composer.update(cx, |composer, cx| {
                composer.invalidate(cx);
                composer.refresh_agents(cx);
            });
        }
        self.settings_subscription = None;
        match self.settings_return.take() {
            Some(back) => window.focus(&back, cx),
            None => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    fn on_settings_event(&mut self, event: &SettingsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SettingsEvent::Close => self.close_settings(window, cx),
            SettingsEvent::WelcomeDone => {
                self.state.welcome_done = true;
                self.changed(cx);
                self.close_settings(window, cx);
            }
            SettingsEvent::AddProject => {
                self.sidebar
                    .update(cx, |s, cx| s.add_project_dialog(cx));
            }
            SettingsEvent::OpenThread(thread) => {
                self.close_settings(window, cx);
                let thread = thread.clone();
                self.model.update(cx, |m, cx| m.open(&thread, cx));
            }
            SettingsEvent::Notice(spec) => {
                self.push_toast(spec.clone(), cx);
            }
            SettingsEvent::SkillArchived { name, folder } => {
                let undo = Undo::Skill {
                    name: name.clone(),
                    folder: folder.clone(),
                };
                self.offer_undo("Skill archived", name.clone(), undo, cx);
            }
            SettingsEvent::Notifications(on) => {
                self.set_notifications(*on);
                self.changed(cx);
            }
            SettingsEvent::TaskbarCount(on) => {
                self.set_taskbar_count(*on, cx);
                self.changed(cx);
            }
            SettingsEvent::Tabs(on) => self.set_thread_tabs(*on, cx),
            SettingsEvent::Editor(editor) => {
                self.state.editor = editor.clone();
                let editor = editor.clone();
                self.model.update(cx, |m, _| m.set_editor(editor));
                self.changed(cx);
            }
            SettingsEvent::Text(prefs) => self.set_text(*prefs, window, cx),
            SettingsEvent::Theme(name) => {
                let themes = Themes::global(cx);
                let def = match name {
                    Some(name) => themes.find(name).cloned(),
                    None => Some(
                        themes
                            .default_for(if window.appearance() == gpui_kit::WindowAppearance::Dark {
                                Appearance::Dark
                            } else {
                                Appearance::Light
                            })
                            .clone(),
                    ),
                };
                if let Some(def) = def {
                    theme::apply(&def, cx);
                    self.state.theme = name.clone();
                    self.changed(cx);
                    window.refresh();
                }
            }
        }
    }

    /// Puts the text sizes and density in use, at once, and keeps them. An open settings screen
    /// shows them (they may come from the keys, not from the screen).
    pub fn set_text(&mut self, prefs: crate::ui_state::TextPrefs, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = prefs.sanitized();
        if prefs == self.state.text {
            return;
        }
        self.state.text = prefs;
        prefs.apply();
        // Kit's own sizes (inputs, markdown, code) come from the theme: apply it again.
        let def = cx.design_theme().clone();
        theme::apply(&def, cx);
        if let Some(view) = self.settings.clone() {
            let native = self.native_prefs(cx);
            view.update(cx, |v, cx| v.set_native(native, cx));
        }
        self.changed(cx);
        window.refresh();
    }

    /// `Ctrl+=` / `Ctrl+-` (Zed's keys): every text size `delta` pixels larger, each held at its
    /// bounds (`TextPrefs::stepped`).
    pub fn step_text(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = self.state.text.stepped(delta);
        self.set_text(prefs, window, cx);
    }

    /// `Ctrl+0`: the default text sizes (the density stays).
    pub fn reset_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = self.state.text.reset_sizes();
        self.set_text(prefs, window, cx);
    }

    /// Lays the frame out for `size` instead of the window's (stories only).
    pub fn set_frame_size(&mut self, size: Option<Size<Pixels>>) {
        self.frame_size = size;
    }

    /// The app model (projects, threads, the open one).
    pub fn model(&self) -> &Entity<AppModel> {
        &self.model
    }

    /// The sidebar view.
    pub fn sidebar_view(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    fn on_sidebar_event(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SidebarEvent::ToggleSidebar => self.toggle_sidebar(cx),
            SidebarEvent::OpenPalette => self.open_palette(Mode::All, window, cx),
            SidebarEvent::DialogChanged => cx.notify(),
            SidebarEvent::PrefsChanged(prefs) => {
                self.state.sidebar_list = prefs.clone();
                self.changed(cx);
            }
            SidebarEvent::KeepThread(id) => self.keep_tab(id, cx),
            SidebarEvent::NextNeedsYou => self.next_needing_you(cx),
            SidebarEvent::ProjectAdopted { old, new } => {
                let old = new_thread_key(old);
                if let Some(draft) = self.state.drafts.typed(&old).cloned() {
                    self.state.drafts.remove(&old);
                    self.set_draft(&new_thread_key(new), draft, cx);
                }
            }
        }
    }

    fn on_model_event(
        &mut self,
        _: &Entity<AppModel>,
        event: &ModelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ModelEvent::Toast { spec, open } => {
                let id = self.push_toast(spec.clone(), cx);
                if let Some(link) = open {
                    self.toast_links.insert(id, link.clone());
                }
            }
            ModelEvent::Waiting { session } => self.hold_announcement(session, window, cx),
            ModelEvent::Resumed { session } => {
                // Answered or settled before the hold ran out: nothing is announced; and the
                // thread's next wait is a new one.
                self.holding.remove(session);
                self.notify_policy.resumed(session);
            }
            ModelEvent::TurnFinished { session, failed } => {
                self.announce_end(session, *failed, window, cx);
            }
            ModelEvent::EditorsFound => {
                if let Some(view) = self.settings.clone() {
                    let editors = self.model.read(cx).editors().to_vec();
                    view.update(cx, |v, cx| v.set_editors(editors, cx));
                }
            }
            // An update's installer is running and waits for this process to exit (CP10.6).
            ModelEvent::InstallStarted { .. } => cx.quit(),
        }
    }

    // --- a thread waits for the user (CP5.3) ----------------------------------------------------

    /// Gives the frame what tells the user (the app's [`notify::OsNotifier`], or a test's), and
    /// the channel the notification's clicks arrive on.
    pub fn set_notifier(
        &mut self,
        notifier: Rc<dyn Notifier>,
        clicked: Option<std::sync::mpsc::Receiver<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.notifier = Some(notifier);
        self.clicks = clicked.map(|clicked| {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    match clicked.try_recv() {
                        Ok(session) => {
                            let done = this.update_in(cx, |this, window, cx| {
                                this.model.update(cx, |m, cx| m.open(&session, cx));
                                window.activate_window();
                            });
                            if done.is_err() {
                                break;
                            }
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            cx.background_executor().timer(CLICK_POLL).await;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            })
        });
    }

    /// Makes the frame believe the window is in front (`Some(true)`) or behind (`Some(false)`):
    /// for tests, since a headless window has no focus to ask.
    pub fn force_window_active(
        &mut self,
        active: Option<bool>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.active_override = active;
        self.window_activated(window, cx);
    }

    /// Whether the window is the one in front.
    fn in_front(&self, window: &Window) -> bool {
        self.active_override
            .unwrap_or_else(|| window.is_window_active())
    }

    // --- the count on the taskbar icon (CP11.16) ------------------------------------------------

    /// Gives the frame the taskbar (the app's `taskbar::OsTaskbar`, or a test's).
    pub fn set_taskbar(&mut self, taskbar: Rc<dyn Taskbar>, window: &Window, cx: &mut Context<Self>) {
        self.taskbar = Some(taskbar);
        self.window_activated(window, cx);
    }

    /// Shows the count or not (the `taskbar_count` setting).
    pub fn set_taskbar_count(&mut self, on: bool, cx: &mut Context<Self>) {
        self.state.taskbar_count = on;
        self.sync_badge(cx);
    }

    /// The window came to the front or went behind: the open thread is looked at, or not any more.
    fn window_activated(&mut self, window: &Window, cx: &mut Context<Self>) {
        let in_front = self.in_front(window);
        self.model.update(cx, |m, cx| m.set_in_front(in_front, cx));
        self.sync_badge(cx);
    }

    /// Shows the count of the threads that need the user, when it is not the one shown.
    fn sync_badge(&mut self, cx: &App) {
        let Some(taskbar) = &self.taskbar else {
            return;
        };
        let count = if self.state.taskbar_count {
            self.model.read(cx).need_you()
        } else {
            0
        };
        if count != self.badge {
            self.badge = count;
            taskbar.show(count);
        }
    }

    /// Turns announcing on or off (the `notifications` setting).
    pub fn set_notifications(&mut self, on: bool) {
        self.state.notifications = on;
        self.notify_policy.set_enabled(on);
    }

    /// A thread began to wait: announce it after [`notify::HOLD`] unless it was answered by then.
    fn hold_announcement(&mut self, session: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.notifier.is_none() || self.holding.contains_key(session) {
            return;
        }
        let key = session.to_string();
        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(notify::HOLD).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.holding.remove(&key);
                this.announce(&key, window, cx);
            });
        });
        self.holding.insert(session.to_string(), task);
    }

    /// Flashes the taskbar and shows a notification for `session`, if it still waits and the user
    /// is not looking at it ([`Policy`]).
    fn announce(&mut self, session: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(notifier) = self.notifier.clone() else {
            return;
        };
        let attention = {
            let model = self.model.read(cx);
            let title = model.thread_title(session);
            Attention::of(model.asks(), session, &title)
        };
        let Some(attention) = attention else {
            return;
        };
        let active = self.in_front(window);
        let open = self.model.read(cx).open_thread().map(str::to_string);
        if !self
            .notify_policy
            .should_announce(session, open.as_deref(), active)
        {
            return;
        }
        // The taskbar button of a window that is in front does not need to flash.
        if !active {
            notifier.flash(window);
        }
        notifier.toast(&attention);
    }

    /// Shows a notification that `session`'s turn ended, if the window is not the one in front
    /// ([`Policy::should_announce_end`]). No taskbar flash: that is for a thread that waits.
    fn announce_end(
        &mut self,
        session: &str,
        failed: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(notifier) = self.notifier.clone() else {
            return;
        };
        let active = self.in_front(window);
        if !self.notify_policy.should_announce_end(active) {
            return;
        }
        let title = self.model.read(cx).thread_title(session);
        notifier.toast(&Attention::ended(session, &title, failed));
    }

    /// The remembered state (what the next save writes).
    pub fn state(&self) -> &UiState {
        &self.state
    }

    /// The toasts, for tests.
    pub fn toasts(&self) -> &Toasts {
        &self.toasts
    }

    /// Whether the palette is open.
    pub fn palette_open(&self) -> bool {
        self.palette.is_some()
    }

    /// The palette entity while open.
    pub fn palette(&self) -> Option<&Entity<Palette>> {
        self.palette.as_ref()
    }

    /// Focuses the frame (so its shortcuts work).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    fn window_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.maximized = window.is_maximized();
        match window.window_bounds() {
            WindowBounds::Windowed(b) => {
                self.state.window = ui_state::WindowState {
                    x: Some(b.origin.x.as_f32()),
                    y: Some(b.origin.y.as_f32()),
                    width: b.size.width.as_f32(),
                    height: b.size.height.as_f32(),
                    maximized: false,
                };
            }
            WindowBounds::Maximized(b) => {
                // The restore bounds are kept, so un-maximising next time goes back to them.
                self.state.window.maximized = true;
                self.state.window.x = Some(b.origin.x.as_f32());
                self.state.window.y = Some(b.origin.y.as_f32());
                self.state.window.width = b.size.width.as_f32();
                self.state.window.height = b.size.height.as_f32();
            }
            WindowBounds::Fullscreen(_) => {}
        }
        self.state = std::mem::take(&mut self.state).sanitized();
        self.changed(cx);
    }

    /// Something remembered changed: redraw and write the file after a pause.
    fn changed(&mut self, cx: &mut Context<Self>) {
        // The right panel reads only while it is open.
        let open = self.state.right_panel.open;
        self.right_panel
            .update(cx, |panel, cx| panel.set_visible(open, cx));
        cx.notify();
        let Some(dir) = self.data_dir.clone() else {
            return;
        };
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ui_state::SAVE_AFTER).await;
            let Ok(state) = this.read_with(cx, |this, _| this.state.clone()) else {
                return;
            };
            // The file is written off the UI thread (ground rule 5).
            let written = cx.background_spawn(async move { state.save(&dir) }).await;
            if let Err(error) = written {
                tracing::warn!("could not write native-ui.json: {error}");
            }
        }));
    }

    /// Writes the file now (at quit).
    pub fn save_now(&self) {
        if let Some(dir) = &self.data_dir
            && let Err(error) = self.state.save(dir)
        {
            tracing::warn!("could not write native-ui.json: {error}");
        }
    }

    /// A story's data folder for the failed start's button: shown, never written to.
    pub(crate) fn name_data_folder(&mut self, dir: PathBuf) {
        self.shown_data_dir = Some(dir);
    }

    /// The data has been opening for long ([`OPEN_HOLD`]; stories call it).
    pub(crate) fn say_starting(&mut self, cx: &mut Context<Self>) {
        self.slow_start = true;
        cx.notify();
    }

    /// Collapses or opens the sidebar.
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.state.sidebar.open = !self.state.sidebar.open;
        self.changed(cx);
    }

    /// Opens or closes the right panel.
    pub fn toggle_right_panel(&mut self, cx: &mut Context<Self>) {
        if self.right_shown() {
            self.close_right_panel(cx);
        } else {
            self.open_right_panel(cx);
            cx.notify();
        }
    }

    fn close_right_panel(&mut self, cx: &mut Context<Self>) {
        self.state.right_panel.open = false;
        self.right_over = false;
        self.changed(cx);
    }

    /// Whether the thread area has room for the details card beside the message lane (CP8.2.5):
    /// computed from the area's width every frame, so the card goes and comes back by itself as
    /// the sidebar, the right panel and the window are resized.
    pub fn details_fit(&self) -> bool {
        crate::thread::details::fits(self.main_width, self.sidebar_hidden)
    }

    /// How far left of the centre the open thread's text column sits: with the sidebar hidden
    /// and the card shown, as far as the card needs (CP8.10); else 0.
    pub fn lane_shift(&self) -> f32 {
        if self.sidebar_hidden && self.details_shown() {
            crate::thread::details::lane_shift(self.main_width)
        } else {
            0.
        }
    }

    /// Whether the user hid the card with the title bar's toggle (kept in `native-ui.json`, and
    /// kept through any resizing).
    pub fn details_hidden(&self) -> bool {
        self.state.details == Some(false)
    }

    /// Whether the thread details card is shown beside the message lane: there is room for it
    /// and the user has not hidden it.
    pub fn details_shown(&self) -> bool {
        self.details_fit() && !self.details_hidden()
    }

    /// Whether the card is open over the conversation, where there is no room beside it.
    pub fn details_over(&self) -> bool {
        // The new-thread screen's card is only ever over the screen (CP12.10).
        self.details_over && (self.new_thread.is_some() || !self.details_fit())
    }

    /// The card's toggle (the title bar's first button, "Toggle thread details"). With room
    /// beside the text it hides the card or shows it again, and remembers the choice. Without,
    /// it opens the card over the conversation until a press elsewhere, `Esc` or the toggle.
    pub fn toggle_details(&mut self, cx: &mut Context<Self>) {
        if self.new_thread.is_some() {
            self.details_over = !self.details_over && self.draft_has_card(cx);
            self.right_over &= !self.details_over;
            cx.notify();
            return;
        }
        if !self.details_fit() {
            // No thread, no card.
            self.details_over = !self.details_over && self.thread_details.is_some();
            self.right_over &= !self.details_over;
            cx.notify();
            return;
        }
        self.state.details = if self.details_hidden() { None } else { Some(false) };
        self.changed(cx);
    }

    /// A press at `at` while the card is over the conversation: elsewhere, it closes it. A menu
    /// of the card's may reach past it, so none closes it.
    fn press_beside_details(&mut self, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        if !self.details_over
            || self.details_card_bounds.get().contains(&at)
            || self.details_toggle_bounds.get().contains(&at)
            || self.details_menu_open(cx)
        {
            return;
        }
        self.close_details(cx);
    }

    /// `Esc` anywhere under the card over the conversation closes the card, and does nothing else.
    fn escape_details(&mut self, window: &Window, cx: &mut Context<Self>) {
        let above = crate::menu::is_open(window, cx)
            || self.palette.is_some()
            || self.finder.is_some()
            || self.settings.is_some();
        let menu = self.details_menu_open(cx);
        if self.details_over() && !above && !menu {
            self.close_details(cx);
            cx.stop_propagation();
        }
    }

    /// A menu or a list of the card's (or of the new-thread screen's row) is open.
    fn details_menu_open(&self, cx: &App) -> bool {
        match &self.new_thread {
            Some(row) => row.read(cx).has_menu(),
            None => self
                .thread_details
                .as_ref()
                .is_some_and(|card| card.read(cx).has_menu()),
        }
    }

    fn close_details(&mut self, cx: &mut Context<Self>) {
        self.details_over = false;
        cx.notify();
    }

    /// `Ctrl+O`: the thread's folder in the editor the card's button names (the card exists for
    /// any open thread, shown or not).
    pub fn open_in_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = &self.new_thread
            && self.draft_has_card(cx)
        {
            row.clone().update(cx, |row, cx| row.open_with(None, cx));
            return;
        }
        if !matches!(self.model.read(cx).selected(), Selection::Thread(_)) {
            return;
        }
        if let Some(card) = self.thread_details.clone() {
            card.update(cx, |card, cx| card.open_with(None, cx));
        }
    }

    /// `Ctrl+F` with the focus outside the thread (the panel, the title bar): the open thread's
    /// find bar (CP10.7). Nothing without an open thread. (Inside the thread view the view answers
    /// it itself; in the sidebar and Settings their own `Ctrl+F` comes first.)
    pub fn find_in_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.model.read(cx).selected(), Selection::Thread(_)) {
            return;
        }
        if let Some(view) = self.thread_view.clone() {
            self.right_over = false;
            view.update(cx, |view, cx| view.open_find(window, cx));
        }
    }

    /// JetBrains' tool windows (`Alt+1`, `Alt+0`): the right panel on `tab`; when it already shows
    /// that tab, the panel closes. The files tab gets the keyboard.
    pub fn toggle_panel_tab(&mut self, tab: crate::panel::Tab, cx: &mut Context<Self>) {
        let showing = self.right_shown() && self.right_panel.read(cx).active_tab() == tab;
        if showing {
            self.close_right_panel(cx);
            return;
        }
        self.open_right_panel(cx);
        self.right_panel.update(cx, |panel, cx| panel.show_tab(tab, cx));
        cx.notify();
    }

    /// Moves a border to the pointer at `pointer` (window coordinates) in a window of `window`
    /// size: sets that one size, within its limits, and nothing else.
    pub fn drag_border(
        &mut self,
        pane: Pane,
        pointer: gpui_kit::Point<Pixels>,
        window: Size<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let w = window.width.as_f32();
        let frame = frame_layout(window, &self.state);
        match pane {
            Pane::Sidebar => {
                let room = w - frame.right - MAIN_MIN_WIDTH;
                self.state.sidebar.size = pointer.x.as_f32().clamp(
                    ui_state::sidebar::MIN,
                    ui_state::sidebar::MAX.min(room.max(ui_state::sidebar::MIN)),
                );
            }
            Pane::Right => {
                let room = w - frame.sidebar - MAIN_MIN_WIDTH;
                self.state.right_panel.size = (w - pointer.x.as_f32()).clamp(
                    ui_state::right_panel::MIN,
                    ui_state::right_panel::MAX.min(room.max(ui_state::right_panel::MIN)),
                );
            }
        }
        self.changed(cx);
    }

    /// Puts a size back to its default (a double click on its border).
    pub fn reset_border(&mut self, pane: Pane, cx: &mut Context<Self>) {
        match pane {
            Pane::Sidebar => self.state.sidebar.size = ui_state::sidebar::DEFAULT,
            Pane::Right => self.state.right_panel.size = ui_state::right_panel::DEFAULT,
        }
        self.changed(cx);
    }

    // --- toasts ---------------------------------------------------------------------------

    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    /// Shows a notice.
    pub fn push_toast(&mut self, spec: ToastSpec, cx: &mut Context<Self>) -> ToastId {
        let now = self.now();
        let id = self.toasts.push(spec, now);
        self.arm_toast_timer(cx);
        cx.notify();
        id
    }

    /// A toast's action button: opens what the notice is about (a thread, a settings page),
    /// and the notice goes.
    pub fn run_toast_action(&mut self, id: ToastId, window: &mut Window, cx: &mut Context<Self>) {
        match self.toast_links.remove(&id) {
            Some(ToastLink::Thread(thread)) => self.model.update(cx, |m, cx| m.open(&thread, cx)),
            Some(ToastLink::Screen { screen, target }) => {
                self.open_screen(&OpenScreen { screen, target }, window, cx)
            }
            Some(ToastLink::Undo(undo)) => self.undo(undo, cx),
            None => {}
        }
        self.dismiss_toast(id, cx);
    }

    /// "Go to the next thread that needs you" (CP12.13).
    fn next_needing_you(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.model.read(cx).next_needing() {
            self.model.update(cx, |m, cx| m.open(&id, cx));
        }
    }

    /// Offers "Undo" for a toast that is not the model's own.
    fn offer_undo(&mut self, title: &str, description: String, undo: Undo, cx: &mut Context<Self>) {
        let id = self.push_toast(crate::model::undo_toast(title, description), cx);
        self.toast_links.insert(id, ToastLink::Undo(undo));
    }

    fn offer_queued(
        &mut self,
        session: &str,
        admission_id: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let undo = Undo::Queued {
            session: session.to_string(),
            admission_id: admission_id.to_string(),
        };
        let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or(text);
        self.offer_undo("Removed from the queue", line.trim().to_string(), undo, cx);
    }

    /// "Undo" on a toast: brings back what it says was taken.
    fn undo(&mut self, undo: Undo, cx: &mut Context<Self>) {
        match undo {
            Undo::Thread { id, pinned, reopen } => {
                self.state.tabs.put_back(&id);
                self.model
                    .update(cx, |m, cx| m.restore_thread(&id, pinned, reopen, cx));
            }
            Undo::Project { id, reopen } => {
                let threads = self
                    .sidebar
                    .update(cx, |s, cx| s.undo_remove_project(&id, reopen, cx));
                for thread in threads {
                    self.state.tabs.put_back(&thread);
                }
            }
            Undo::Skill { name, folder } => self.restore_skill(name, folder, cx),
            Undo::Queued {
                session,
                admission_id,
            } => self.restore_queued(session, admission_id, cx),
        }
    }

    fn restore_skill(&mut self, name: String, folder: String, cx: &mut Context<Self>) {
        let api = self.model.read(cx).backend().and_then(|b| b.settings());
        let Some(api) = api else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { api.apply(&SettingsOp::SkillUnarchive { name, folder }) })
                .await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(_) => {
                    if let Some(view) = this.settings.clone() {
                        view.update(cx, |view, cx| view.reread_skills(cx));
                    }
                }
                Err(why) => {
                    let spec = ToastSpec::new(toast::Kind::Error, "Could not bring the skill back")
                        .description(crate::settings::redact::shown(&why));
                    this.push_toast(spec, cx);
                }
            });
        })
        .detach();
    }

    fn restore_queued(&mut self, session: String, admission_id: String, cx: &mut Context<Self>) {
        let Some(backend) = self.model.read(cx).backend() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    backend.queue_op(&session, &QueueOp::Restore(admission_id))
                })
                .await;
            if let Err(why) = done {
                let _ = this.update(cx, |this, cx| {
                    let spec =
                        ToastSpec::new(toast::Kind::Error, "Could not bring the prompt back")
                            .description(why);
                    this.push_toast(spec, cx);
                });
            }
        })
        .detach();
    }

    /// The settings as t3code's large modal (`AppRouteModal.tsx`): a centred panel over a dimmed
    /// backdrop, at most 80 x 60 rem, a border and a deep shadow. Esc (the view's own key), the
    /// close button (the view's) and a press that begins and ends on the backdrop close it; a
    /// press that begins in the panel (a text selection) never does. The focus stays inside.
    fn settings_modal(
        &mut self,
        view: Entity<SettingsView>,
        w: f32,
        h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        let inset = modal_inset(w);
        let panel_w = (w - 2. * inset.side).min(MODAL_MAX.0);
        let panel_h = (h - inset.top - inset.bottom).min(MODAL_MAX.1);
        view.update(cx, |v, _| {
            v.set_width(panel_w);
            // Inside the 16 px corner and its 1 px border.
            v.set_corner(if inset.full { 0. } else { 15. });
        });
        let dark = cx.design_theme().appearance.is_dark();
        div()
            .id("settings-layer")
            .probe()
            .absolute()
            .inset_0()
            .pt(px(inset.top))
            .pb(px(inset.bottom))
            .px(px(inset.side))
            .flex()
            .items_center()
            .justify_center()
            // The same dim as the palette's.
            .bg(palette.background.with_alpha(if dark { 163 } else { 153 }).hsla())
            .occlude()
            // a11y: the backdrop (Escape and the close button do the same).
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.backdrop_press = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if std::mem::take(&mut this.backdrop_press) {
                        this.request_close_settings(window, cx);
                    }
                }),
            )
            .child(
                div()
                    .id("settings-box")
                    .probe()
                    .relative()
                    .flex_shrink_0()
                    .w(px(panel_w))
                    .h(px(panel_h))
                    .overflow_hidden()
                    .bg(palette.background.hsla())
                    .when(!inset.full, |d| {
                        d.rounded(px(16.))
                            .border_1()
                            .border_color(palette.border.hsla())
                            .shadow(vec![gpui_kit::BoxShadow {
                                color: gpui_kit::hsla(0., 0., 0., 0.4),
                                offset: point(px(0.), px(25.)),
                                blur_radius: px(50.),
                                spread_radius: px(-12.),
                                inset: false,
                            }])
                    })
                    // a11y: no action, these keep a press in the panel from reaching the backdrop.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.backdrop_press = false;
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // The keys that act on the window behind (panels, the finder, the editor) do
                    // nothing while the modal is open; the palette, new thread and the theme
                    // still work, and F6 moves inside the trap (it leaves a text editor; CP8.9
                    // review: nothing behind gets keys).
                    .on_action(|_: &ToggleSidebar, _, _| {})
                    .on_action(|_: &ToggleRightPanel, _, _| {})
                    .on_action(|_: &OpenFileFinder, _, _| {})
                    .on_action(|_: &ShowFilesTab, _, _| {})
                    .on_action(|_: &ShowChangesTab, _, _| {})
                    .on_action(|_: &ToggleDetails, _, _| {})
                    .on_action(|_: &ShowSubagents, _, _| {})
                    .on_action(|_: &NextThatNeedsYou, _, _| {})
                    .on_action(|_: &OpenInEditor, _, _| {})
                    .on_action(|_: &FindInThread, _, _| {})
                    .named(gpui_kit::Role::Dialog, "Settings")
                    .child(view)
                    .focus_trap("settings-box", &self.settings_trap),
            )
            .into_any_element()
    }

    /// A press on the backdrop: the screen's own way of closing (it asks about unsaved work).
    fn request_close_settings(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.settings.clone() {
            view.update(cx, |v, cx| v.request_close(cx));
        }
    }

    /// The title bar's text: the open thread's project and name (t3code's breadcrumb), the new
    /// thread's project, or "No active thread".
    pub(crate) fn topbar_title(&self, cx: &App) -> String {
        // The welcome page takes the thread's place; the settings modal leaves the title as it is.
        if self.settings.as_ref().is_some_and(|v| v.read(cx).is_welcome()) {
            return "Welcome".to_string();
        }
        let model = self.model.read(cx);
        let snapshot = model.snapshot();
        match &self.drawn(cx) {
            Selection::Thread(id) => match snapshot.thread(id) {
                Some(t) => format!(
                    "{}  /  {}",
                    snapshot.project(&t.project).map_or("", |p| p.name.as_str()),
                    t.display_title()
                ),
                None => "No active thread".to_string(),
            },
            Selection::Draft(project) => format!(
                "{}  /  New thread",
                snapshot.project(project).map_or("", |p| p.name.as_str())
            ),
            Selection::None => "No active thread".to_string(),
        }
    }

    fn dismiss_toast(&mut self, id: ToastId, cx: &mut Context<Self>) {
        self.toast_links.remove(&id);
        self.toasts.dismiss(id);
        self.arm_toast_timer(cx);
        cx.notify();
    }

    /// Removes the toasts due at clock reading `now` (the timer's work; tests call it directly).
    pub fn tick_toasts(&mut self, now: Duration, cx: &mut Context<Self>) {
        if !self.toasts.expire(now).is_empty() {
            cx.notify();
        }
        self.arm_toast_timer(cx);
    }

    /// Sleeps until the next toast is due, then expires it.
    fn arm_toast_timer(&mut self, cx: &mut Context<Self>) {
        self.toast_timer = None;
        let Some(deadline) = self.toasts.next_deadline() else {
            return;
        };
        let wait = deadline.saturating_sub(self.now());
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                let now = this.now();
                this.tick_toasts(now, cx);
            });
        }));
    }

    // --- palette --------------------------------------------------------------------------

    /// The palette's entries for fake data (the gallery's story): every action, the fixture's
    /// threads and projects.
    pub fn palette_items() -> Vec<Item> {
        Self::palette_items_for(&fixture::snapshot())
    }

    /// The palette's entries: every action, then the threads (newest first) and the projects of
    /// `snapshot`.
    pub fn palette_items_for(snapshot: &Snapshot) -> Vec<Item> {
        Self::palette_items_with(snapshot, false, false, None)
    }

    /// [`Self::palette_items_for`], with the session tabs' commands when `tabs` (CP11.5: they do
    /// something only while tabs are on), and "Show subagents" when the open thread has had some.
    /// "New thread" is named after where it opens one: `here` (the open thread's or draft's
    /// project), else where [`Snapshot::new_thread_project`] says.
    pub fn palette_items_with(
        snapshot: &Snapshot,
        tabs: bool,
        subagents: bool,
        here: Option<&str>,
    ) -> Vec<Item> {
        let mut items = palette::action_items();
        let place = snapshot.new_thread_project(here);
        let name = snapshot
            .project(&place)
            .map_or(crate::sidebar::data::NO_PROJECT_LABEL, |p| p.name.as_str());
        for item in items.iter_mut().filter(|i| i.id == palette::NEW_THREAD) {
            item.title = format!("New thread in {name}");
        }
        items.retain(|item| tabs || !keymap::is_tab_command(&item.id));
        items.retain(|item| subagents || item.id != "subagents.show");
        let mut threads: Vec<_> = snapshot.threads.iter().collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.updated_ms));
        for thread in threads {
            let project = snapshot
                .project(&thread.project)
                .map_or("", |p| p.name.as_str());
            items.push(Item {
                kind: Kind::Thread,
                id: thread.id.clone(),
                title: thread.display_title().to_string(),
                subtitle: Some(match &thread.branch {
                    Some(branch) => format!("{project} · {branch}"),
                    None => project.to_string(),
                }),
                shortcut: None,
            });
        }
        for project in snapshot
            .projects
            .iter()
            .filter(|p| p.kind != crate::sidebar::data::ProjectKind::None)
        {
            items.push(Item {
                kind: Kind::Project,
                id: project.id.clone(),
                title: project.name.clone(),
                subtitle: project.path.clone(),
                shortcut: None,
            });
        }
        items
    }

    /// Searches what was said for the palette's `query` ("In threads", CP12.13), off the
    /// interface's thread. The palette drops an answer for text that is no longer in it.
    fn search_said(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(backend) = self.model.read(cx).backend() else {
            if let Some(view) = self.palette.clone() {
                view.update(cx, |palette, cx| palette.set_found(&query, Vec::new(), cx));
            }
            return;
        };
        let asked = query.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    backend.search_threads(&asked, palette::SAID_LIMIT)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(view) = this.palette.clone() else {
                    return;
                };
                let found = found.unwrap_or_else(|why| {
                    tracing::warn!("searching the threads: {why}");
                    Vec::new()
                });
                let snapshot = this.model.read(cx).snapshot();
                let found = found
                    .into_iter()
                    .filter_map(|found| {
                        let title = snapshot.thread(&found.session_id)?.display_title();
                        Some((found, title.to_string()))
                    })
                    .collect();
                view.update(cx, |palette, cx| palette.set_found(&query, found, cx));
            });
        })
        .detach();
    }

    /// Opens the thread of a line the palette found, at that place (the thread's find, on it).
    fn open_said(&mut self, found: &ThreadMatch, window: &mut Window, cx: &mut Context<Self>) {
        let id = found.session_id.clone();
        self.model.update(cx, |m, cx| m.open(&id, cx));
        let Some(thread) = self.model.read(cx).thread().cloned() else {
            return;
        };
        if thread.read(cx).session() != id {
            return;
        }
        thread.update(cx, |thread, cx| thread.find_at(found, cx));
        self.show_find = Some(id);
        self.show_found(window, cx);
    }

    /// Shows the find bar [`Self::open_said`] asked for, once the thread's view is the one.
    fn show_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.thread_view.clone() else {
            return;
        };
        let session = view.read(cx).model().read(cx).session().to_string();
        if self.show_find.as_deref() == Some(session.as_str()) {
            self.show_find = None;
            self.right_over = false;
            view.update(cx, |view, cx| view.open_find(window, cx));
        }
    }

    /// Opens the palette in `mode`, or closes it when it is already open in that mode.
    pub fn open_palette(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let items = Self::palette_items_with(
            self.model.read(cx).snapshot(),
            self.state.thread_tabs,
            self.right_panel.read(cx).has_subagents(),
            self.model.read(cx).current_project(),
        );
        let palette = cx.new(|cx| Palette::new(mode, items, window, cx));
        self.palette_subscription = Some(cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &PaletteEvent, window, cx| match event {
                PaletteEvent::Dismiss => this.close_palette(window, cx),
                PaletteEvent::Typed(query) => this.search_said(query.clone(), cx),
                PaletteEvent::Open(found) => {
                    let found = found.clone();
                    this.palette_return = None;
                    this.close_palette(window, cx);
                    this.focus(window, cx);
                    this.open_said(&found, window, cx);
                }
                PaletteEvent::Run(item) => {
                    let item = item.clone();
                    // What runs may take away what had the keyboard (another thread, a
                    // collapsed sidebar): the frame gets it, and the command moves it on.
                    this.palette_return = None;
                    this.close_palette(window, cx);
                    this.run_item(&item, window, cx);
                }
            },
        ));
        self.palette_return = window.focused(cx);
        palette.update(cx, |p, cx| p.focus_input(window, cx));
        self.palette = Some(palette);
        cx.notify();
    }

    /// Closes the palette and gives the focus back to the frame.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.palette_subscription = None;
        // Back to what had the keyboard (the frame, if that is gone).
        match self.palette_return.take() {
            Some(back) => window.focus(&back, cx),
            None => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    /// Does what a palette entry means.
    pub fn run_item(&mut self, item: &Item, window: &mut Window, cx: &mut Context<Self>) {
        match item.kind {
            Kind::Action => self.run_command(&item.id, window, cx),
            // A line found in a thread opens it at its place (`PaletteEvent::Open`).
            Kind::Thread | Kind::Said => {
                self.model.update(cx, |m, cx| m.open(&item.id, cx));
            }
            // A project: a new thread in it (what t3code's palette does).
            Kind::Project => {
                self.model.update(cx, |m, cx| m.new_thread(&item.id, cx));
            }
        }
    }

    /// Runs the command called `id` (a name from [`keymap::COMMANDS`]).
    pub fn run_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "commandPalette.toggle" => self.open_palette(Mode::All, window, cx),
            "commandPalette.actions" => self.open_palette(Mode::Actions, window, cx),
            "files.find" => self.open_finder(window, cx),
            "sidebar.toggle" => self.toggle_sidebar(cx),
            "rightPanel.toggle" => self.toggle_right_panel(cx),
            "appearance.cycle" => self.cycle_theme(cx),
            "workspace.focusNext" => window.focus_next(cx),
            "workspace.focusPrevious" => window.focus_prev(cx),
            "chat.new" => self.sidebar.update(cx, |s, cx| s.new_thread_here(cx)),
            "settings.open" => self.open_settings(None, window, cx),
            "files.show" => self.toggle_panel_tab(crate::panel::Tab::Files, cx),
            "changes.show" => self.toggle_panel_tab(crate::panel::Tab::Diff, cx),
            "details.toggle" => self.toggle_details(cx),
            "subagents.show" => self.show_subagents(cx),
            "textSize.increase" => self.step_text(1, window, cx),
            "textSize.decrease" => self.step_text(-1, window, cx),
            "textSize.reset" => self.reset_text(window, cx),
            "thread.find" => self.find_in_thread(window, cx),
            "thread.nextNeedsYou" => self.next_needing_you(cx),
            "tabs.next" if self.state.thread_tabs => self.walk_tabs(false, cx),
            "tabs.previous" if self.state.thread_tabs => self.walk_tabs(true, cx),
            "tabs.close" if self.state.thread_tabs => self.close_active_tab(cx),
            "tabs.reopen" if self.state.thread_tabs => self.reopen_tab(cx),
            "tabs.next" | "tabs.previous" | "tabs.close" | "tabs.reopen" => {}
            other => tracing::warn!("no handler for command {other}"),
        }
    }

    /// Switches to the next theme of the list (built in, bundled, the user's folder).
    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let themes = Themes::global(cx);
        let names: Vec<String> = themes.all().iter().map(|t| t.name.clone()).collect();
        let current = cx.design_theme().name.clone();
        let next = names
            .iter()
            .position(|n| *n == current)
            .map_or(0, |ix| (ix + 1) % names.len());
        if let Some(def) = themes.find(&names[next]).cloned() {
            theme::apply(&def, cx);
            self.state.theme = Some(def.name);
            self.changed(cx);
        }
    }

    // --- drawing --------------------------------------------------------------------------

    fn panel_toggles(&self, with_details: bool, with_usage: bool, cx: &mut Context<Self>) -> AnyElement {
        let divider = cx.design_theme().palette.border.hsla();
        div()
            .id("panel-toggles")
            .flex()
            .items_center()
            .gap(px(4.))
            .pr(px(8.))
            // Settings and Usage (CP10.9; they were the sidebar's bottom bar), then a thin divider
            // and the panel toggles. Always there, with or without a thread, so Settings stays
            // reachable on the welcome page, on an empty window and with the sidebar collapsed.
            .child(
                icon_button("open-settings", IconName::Settings, "Settings (Ctrl+,)")
                    .variant(Variant::Ghost)
                    .size(button::Size::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run_command("settings.open", window, cx)
                    })),
            )
            .when(with_usage, |d| {
                d.child(
                    icon_button("open-usage", IconName::ChartColumn, "Usage")
                        .variant(Variant::Ghost)
                        .size(button::Size::Sm)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings(Some(Section::Usage), window, cx)
                        })),
                )
            })
            .child(
                div()
                    .id("toggles-divider")
                    .flex_shrink_0()
                    .w(px(1.))
                    .h(px(16.))
                    .bg(divider)
                    .probe(),
            )
            .when(with_details, |d| {
                let bounds = self.details_toggle_bounds.clone();
                d.child(
                    div()
                        .relative()
                        .flex()
                        .child(
                            icon_button(
                                "toggle-details",
                                IconName::Info,
                                keymap::tooltip("details.toggle", "Toggle thread details"),
                            )
                            .variant(Variant::Ghost)
                            .size(button::Size::Sm)
                            .selected(match self.new_thread {
                                Some(_) => self.details_over(),
                                None => self.details_shown() || self.details_over(),
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_details(cx))),
                        )
                        .child(where_drawn(bounds)),
                )
            })
            .child(
                icon_button(
                    "toggle-right",
                    IconName::PanelRight,
                    keymap::tooltip("rightPanel.toggle", "Toggle right panel"),
                )
                .variant(Variant::Ghost)
                .size(button::Size::Sm)
                .selected(self.right_shown())
                .on_click(cx.listener(|this, _, _, cx| this.toggle_right_panel(cx))),
            )
            .probe()
            .into_any_element()
    }

    fn sidebar_toggle(&self, cx: &mut Context<Self>) -> AnyElement {
        icon_button(
            "toggle-sidebar",
            IconName::PanelLeft,
            keymap::tooltip("sidebar.toggle", "Toggle sidebar"),
        )
        .variant(Variant::Ghost)
        .size(button::Size::Sm)
        .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)))
        .into_any_element()
    }

    fn sidebar(&self, width: f32, window: &Window, cx: &mut App) -> AnyElement {
        div()
            .id("sidebar-slot")
            .flex_shrink_0()
            .w(px(width))
            .h_full()
            // Reused from the last frame while the thread's rings turn (CP8.10).
            .child(crate::design::motion::embed(
                self.sidebar.clone(),
                gpui_kit::StyleRefinement::default().size_full(),
                window,
                cx,
            ))
            .into_any_element()
    }

    /// What the main area is about: the sidebar's empty states, or the open thread.
    fn main_area(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let details: Option<gpui_kit::AnyView> = match self.drawn(cx) {
            Selection::Thread(_) if self.details_shown() || self.details_over() => {
                self.thread_details.clone().map(Into::into)
            }
            Selection::Draft(_) if self.details_over() && self.draft_has_card(cx) => {
                self.draft_card.clone().map(Into::into)
            }
            _ => None,
        };
        let over = self.details_over();
        let palette = cx.design_theme().palette;
        let drawn = self.drawn(cx);
        let model = self.model.read(cx);
        let snapshot = model.snapshot();
        let starting = matches!(model.phase(), crate::model::Phase::Starting);
        let body: AnyElement = match &drawn {
            Selection::Thread(_) => match &self.thread_view {
                Some(view) => div()
                    .id("thread-slot")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(view.clone())
                    .probe()
                    .into_any_element(),
                // The model opens it; the view follows on the next notification.
                None => div().into_any_element(),
            },
            Selection::Draft(project) => {
                let name = snapshot
                    .project(project)
                    .map_or("this project".to_string(), |p| p.name.clone());
                let without = (project != crate::sidebar::data::NO_PROJECT).then(|| {
                    let model = self.model.clone();
                    Button::new("start-without-project", "or start without a project")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Sm)
                        .on_click(move |_, _, cx| {
                            model.update(cx, |m, cx| {
                                m.new_thread(crate::sidebar::data::NO_PROJECT, cx)
                            })
                        })
                        .into_any_element()
                });
                crate::thread::composer::view::hero(
                    &palette,
                    format!("What should we build in {name}?"),
                    without,
                    self.composer_view.clone(),
                )
            }
            // The thread of the last run is being read: nothing was drawn yet that could stay.
            // While the data is opened it says so, once that takes long (CP12.14, look 1).
            Selection::None if starting && self.slow_start => div()
                .id("starting")
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(palette.muted_foreground.hsla())
                .child("Loading\u{2026}")
                .probe()
                .into_any_element(),
            Selection::None if starting || !self.listed => div().into_any_element(),
            Selection::None if matches!(model.phase(), crate::model::Phase::Failed(_)) => {
                let why = match model.phase() {
                    crate::model::Phase::Failed(why) => why.clone(),
                    _ => String::new(),
                };
                // What to do next, then the reason as it came.
                let open = self.shown_data_dir.clone().map(|dir| {
                    Button::new("open-failed-folder", "Open data folder")
                        .variant(Variant::Outline)
                        .size(button::Size::Sm)
                        .on_click(move |_, _, _| {
                            let opened =
                                athena_core::open_file::plan(&dir.display().to_string())
                                    .and_then(|open| athena_core::open_file::run(&open));
                            if let Err(why) = opened {
                                tracing::warn!("the data folder could not be opened: {why}");
                            }
                        })
                        .into_any_element()
                });
                EmptyState::new("open-failed", "Athena could not open its data")
                    .icon(IconName::CircleAlert)
                    .wide()
                    .description(format!(
                        "Close any other copy of Athena, then start it again.\n{}",
                        // A path in it goes to the next line whole.
                        crate::select::unbroken(&sentence(&why))
                    ))
                    .children(open)
                    .into_any_element()
            }
            Selection::None if snapshot.is_empty() => {
                let add = self.sidebar.clone();
                let scratch = self.sidebar.clone();
                empty::no_projects_hero(
                    move |_, cx| add.update(cx, |s, cx| s.add_project_dialog(cx)),
                    move |_, cx| {
                        scratch.update(cx, |s, cx| {
                            s.new_thread(crate::sidebar::data::NO_PROJECT, cx)
                        })
                    },
                )
                .into_any_element()
            }
            Selection::None => {
                let model = self.model.clone();
                let sidebar = self.sidebar.clone();
                empty::no_active_thread(
                    empty::recent_threads(snapshot, self.model.read(cx).now_ms()),
                    move |id, _, cx| model.update(cx, |m, cx| m.open(id, cx)),
                    move |_, cx| sidebar.update(cx, |s, cx| s.new_thread_here(cx)),
                )
                .into_any_element()
            }
        };
        // A sent message open in its editor takes what is dropped; else the message box does.
        let edited = self
            .thread_view
            .as_ref()
            .filter(|_| matches!(model.selected(), Selection::Thread(_)))
            .and_then(|thread| thread.read(cx).open_editor(cx).cloned());
        let dropping = edited
            .or_else(|| self.composer_view.clone())
            .filter(|_| {
                cx.has_active_drag()
                    && matches!(model.selected(), Selection::Thread(_) | Selection::Draft(_))
            })
            .map(|view| {
                let goes = crate::thread::composer::drop::goes_with(&view, cx);
                (view, goes)
            });
        let details_slot = details.map(|card| {
            div()
                .id("details-slot")
                .absolute()
                .top(px(crate::thread::details::GAP))
                .right(px(crate::thread::details::GAP))
                // No taller than the area: the card's list of skills scrolls instead.
                .bottom(px(crate::thread::details::GAP))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("details-box")
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        // Over the conversation: a floating box that keeps its presses and its
                        // wheel.
                        .when(over, |d| {
                            d.occlude()
                                .rounded(radius::XL2)
                                .bg(palette.background.hsla())
                                .shadow_lg()
                        })
                        .child(card)
                        .child(where_drawn(self.details_card_bounds.clone()))
                        .probe(),
                )
        });
        // CP11.5: with tabs on, the bar is over the thread and the rest of the area (and the
        // details card's corner) is below it; with them off the area is as it was.
        let tab_bar = self.state.thread_tabs.then(|| {
            crate::tabs::bar::bar(
                &self.tab_bar_spec(cx),
                Some(self.tab_act(cx)),
                &self.tab_scroll,
                cx,
            )
        });
        let (body, details_slot): (AnyElement, Option<_>) = match tab_bar {
            Some(tab_bar) => (
                div()
                    .id("main-tabs")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(tab_bar)
                    .child(
                        div()
                            .id("main-below-tabs")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .relative()
                            .child(body)
                            .children(details_slot)
                            .probe(),
                    )
                    .probe()
                    .into_any_element(),
                None,
            ),
            None => (body, details_slot),
        };
        div()
            .id("main")
            .flex()
            .flex_1()
            .min_w(px(MAIN_MIN_WIDTH))
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(palette.background.hsla())
            .child(body)
            // The thread details card, at the top right (t3code's inline placement: 12 px from
            // the corner).
            .children(details_slot)
            // Files dragged from outside may be dropped anywhere here (CP8.7); the layer is
            // last, over everything, and only while something is dragged.
            .when_some(dropping, |d, (view, goes)| {
                d.child(
                    div()
                        .id("drop-slot")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .child(crate::thread::composer::drop::layer(
                            view, goes, false, &palette,
                        )),
                )
            })
            .probe()
            .into_any_element()
    }

    fn handle(
        &self,
        id: &'static str,
        pane: Pane,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let this = cx.weak_entity();
        crate::design::resize::handle(id, ResizeDrag(pane), move |_, cx| {
            let _ = this.update(cx, |this, cx| this.reset_border(pane, cx));
        })
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The text sizes this frame draws with (a cheap thread-local write). Applied on each render
        // too, so several frames drawn on one thread (the gallery's states side by side) each
        // use their own (CP8.9 review).
        self.state.text.apply();
        let palette = cx.design_theme().palette;
        let viewport = self.frame_size.unwrap_or_else(|| window.viewport_size());
        let frame = frame_layout(viewport, &self.state);
        let maximized = window.is_maximized();
        self.maximized = maximized;
        let (w, h) = (viewport.width.as_f32(), viewport.height.as_f32());
        // The welcome page takes the place of the thread; the settings are a modal over it.
        let welcome = self.settings.as_ref().is_some_and(|v| v.read(cx).is_welcome());
        let title = self.topbar_title(cx);

        let sidebar_toggle = (frame.sidebar == 0.).then(|| {
            div()
                .id("topbar-left")
                .flex()
                .items_center()
                .pl(px(10.))
                .child(self.sidebar_toggle(cx))
                .probe()
        });
        // With a thread open the bar's middle is its header (interactive: the title edits, a
        // menu opens), told how much room it has; otherwise the text title in the drag zone.
        let thread_open =
            !welcome && matches!(self.drawn(cx), Selection::Thread(_));
        let with_details = thread_open || (!welcome && self.draft_has_card(cx));
        self.main_width = (w - frame.sidebar - frame.right).max(0.);
        self.right_beside = frame.right > 0.;
        if self.right_beside {
            // Beside the text again.
            self.right_over = false;
        }
        self.sidebar_hidden = frame.sidebar == 0.;
        if self.details_fit() && self.new_thread.is_none() {
            // Beside the text again: the card is shown there, or stays hidden.
            self.details_over = false;
        }
        if let Some(view) = &self.thread_view {
            let shift = self.lane_shift();
            view.update(cx, |view, cx| view.set_lane_shift(shift, cx));
        } else if let Some(composer) = &self.composer_view {
            // The new-thread screen: no card, the composer centred.
            composer.update(cx, |c, cx| c.set_lane_shift(0., cx));
        }
        let room = (w - frame.sidebar)
            - if frame.sidebar == 0. { TOGGLE_BLOCK } else { 0. }
            - TOGGLES_WIDTH
            - if with_details { DETAILS_TOGGLE_WIDTH } else { 0. }
            - 3. * titlebar::CAPTION_WIDTH
            - titlebar::DRAG_MIN;
        // A header left with too little drops the Usage button, so the title is cut, and the
        // header kept, before Settings or a toggle is touched.
        let with_usage = !thread_open || room >= HEADER_NEEDS;
        let room = if with_usage { room } else { room + USAGE_BUTTON_WIDTH };
        // A new thread's page in a narrow bar says just that, not half a project name.
        let title = if room < crate::thread::header::PROJECT_NAME_ROOM
            && matches!(self.drawn(cx), Selection::Draft(_))
        {
            "New thread".to_string()
        } else {
            title
        };
        let header = self
            .thread_header
            .clone()
            .filter(|_| !welcome && matches!(self.drawn(cx), Selection::Thread(_)));
        if let Some(header) = &header {
            let colors = &self.state.sidebar_list.colors;
            // The branch is in the details card while it is shown: no chip beside the title then.
            let card = self.details_shown();
            header.update(cx, |header, _| {
                header.set_room(room);
                header.set_colors(colors);
                header.set_git_chip(!card);
            });
        }
        let settings_body = self.settings.clone().filter(|_| welcome);
        if let Some(view) = &settings_body {
            let width = w - frame.sidebar;
            view.update(cx, |v, _| v.set_width(width));
        }
        let settings_layer = self.settings.clone().filter(|_| !welcome).map(|view| self.settings_modal(view, w, h, cx));
        let topbar = TitleBar::new()
            .maximized(maximized)
            .right(self.panel_toggles(with_details, with_usage, cx))
            .when_some(sidebar_toggle, |bar, left| bar.left(left))
            .map(|bar| match header {
                Some(header) => bar.header(header),
                None => bar.title(title),
            });

        let right = (frame.right > 0.).then(|| {
            div()
                .id("right-panel-slot")
                .flex_shrink_0()
                .w(px(frame.right))
                .h_full()
                .child(
                    Panel::pane("right-panel", Edge::Left)
                        .size_full()
                        // Reused from the last frame while the thread's rings turn (CP8.10).
                        .child(crate::design::motion::embed(
                            self.right_panel.clone(),
                            gpui_kit::StyleRefinement::default().size_full(),
                            window,
                            cx,
                        )),
                )
        });
        // Asked for in a window with no room beside the conversation, the panel lies over it
        // (t3code's right panel is a sheet when narrow; CP12.14, look 1).
        let over = !self.right_beside && self.right_shown() && !welcome;
        let right_over = over.then(|| {
            let width = self
                .state
                .right_panel
                .size
                .clamp(ui_state::right_panel::MIN, ui_state::right_panel::MAX)
                .min(w - frame.sidebar);
            div()
                .id("right-panel-over")
                .probe()
                .occlude()
                .absolute()
                .right_0()
                .top(px(titlebar::HEIGHT))
                .bottom_0()
                .w(px(width))
                .shadow_lg()
                .child(
                    Panel::pane("right-panel", Edge::Left)
                        .size_full()
                        .child(crate::design::motion::embed(
                            self.right_panel.clone(),
                            gpui_kit::StyleRefinement::default().size_full(),
                            window,
                            cx,
                        )),
                )
        });
        // Notices stand beside what is at the right (the panel, the thread's card), so that its
        // rows and tabs stay in reach; over it only where there is no room beside (CP12.14).
        let settings_open = welcome || self.settings.is_some();
        let card = (thread_open && self.details_shown()) || self.details_over();
        let card = if card {
            crate::thread::details::GAP + crate::thread::details::WIDTH
        } else {
            0.
        };
        let beside = if settings_open { 0. } else { frame.right + card };
        let area = w - frame.sidebar;
        let beside = if area - beside < TOAST_LEAST + 2. * toast::GAP {
            0.
        } else {
            beside
        };
        let room = area - beside;
        let inset = if room < toast::WIDTH + 2. * toast::INSET {
            toast::GAP
        } else {
            toast::INSET
        };
        let toast_width = toast::WIDTH.min(room - 2. * inset).max(0.);
        // Under what stands at the top right and is pressed there: the settings' close button,
        // the open tabs, the find bar.
        let top = if self.settings.is_some() && !welcome {
            // The panel is centred between its insets, where it has its largest size.
            let inset = modal_inset(w);
            let spare = (h - inset.top - inset.bottom - MODAL_MAX.1).max(0.);
            inset.top + spare / 2. + crate::settings::render::header_height()
        } else {
            let tabs = if self.state.thread_tabs && !welcome {
                crate::tabs::bar::HEIGHT
            } else {
                0.
            };
            let finding = thread_open
                && self
                    .thread_view
                    .as_ref()
                    .is_some_and(|v| v.read(cx).model().read(cx).find_state().is_open());
            titlebar::HEIGHT + tabs + if finding { crate::thread::find::BAND } else { 0. }
        };
        let toasts = (!self.toasts.is_empty()).then(|| {
            let this = cx.entity();
            div()
                .id("toasts")
                // A click on a toast is the toast's: not the backdrop's under it, which would
                // close the settings modal.
                .occlude()
                .absolute()
                // Top right, under the title bar: at the bottom they lay over Send and the
                // model's name (CP12.14, look 1).
                .right(px(beside + inset))
                .top(px(top + toast::TOP_GAP))
                .w(px(toast_width))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(toast::GAP))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    let now = this.now();
                    if *hovered {
                        this.toasts.hold(now);
                    } else {
                        this.toasts.release(now);
                    }
                    this.arm_toast_timer(cx);
                }))
                .children(toast::stack_elements(
                    &self.toasts,
                    {
                        let this = this.clone();
                        move |id| {
                            let this = this.clone();
                            std::rc::Rc::new(move |_, _, cx| {
                                this.update(cx, |this, cx| this.dismiss_toast(id, cx));
                            })
                        }
                    },
                    move |id| {
                        let this = this.clone();
                        std::rc::Rc::new(move |_, window, cx| {
                            this.update(cx, |this, cx| this.run_toast_action(id, window, cx));
                        })
                    },
                ))
                .probe()
        });

        let palette_layer = self.palette.clone().map(|p| {
            // a11y: the backdrop (Escape closes the palette) and the box that keeps its clicks.
            div()
                .id("palette-layer")
                // Nothing behind the palette is under the pointer: the wheel over it must not scroll
                // the conversation, a click on the backdrop must not reach the title bar
                // (`design::scroll`).
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px((h * 0.12).max(24.)))
                // t3code's `dialog-backdrop`: the background at 60% (64% dark); the blur behind
                // it is not reproduced.
                .bg(palette
                    .background
                    .with_alpha(if cx.design_theme().appearance.is_dark() {
                        163
                    } else {
                        153
                    })
                    .hsla())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
                )
                .child(
                    // a11y: no action, it keeps the backdrop from closing.
                    div()
                        .id("palette-box")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .named(gpui_kit::Role::Dialog, "Command palette")
                        .child(p)
                        .focus_trap("palette-box", &self.palette_trap),
                )
        });

        let finder_layer = self.finder.clone().map(|f| {
            // a11y: the backdrop (Escape closes the finder) and the box that keeps its clicks.
            div()
                .id("finder-layer")
                .probe()
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px((h * 0.12).max(24.)))
                .bg(palette
                    .background
                    .with_alpha(if cx.design_theme().appearance.is_dark() {
                        163
                    } else {
                        153
                    })
                    .hsla())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_finder(window, cx)),
                )
                .child(
                    // a11y: no action, it keeps the backdrop from closing.
                    div()
                        .id("finder-box")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .named(gpui_kit::Role::Dialog, "Go to file")
                        .child(f)
                        .focus_trap("finder-box", &self.finder_trap),
                )
        });

        // The sidebar's project dialog (CP8.3), over the window like the palette.
        let dialog_layer = self.sidebar.read(cx).dialog().cloned().map(|dialog| {
            let sidebar = self.sidebar.clone();
            // a11y: the backdrop (Escape and Cancel close the dialog too).
            div()
                .id("project-dialog-layer")
                .probe()
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px((h * 0.08).max(16.)))
                .px(px(16.))
                .bg(palette
                    .background
                    .with_alpha(if cx.design_theme().appearance.is_dark() {
                        163
                    } else {
                        153
                    })
                    .hsla())
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    sidebar.update(cx, |s, cx| s.close_dialog(window, cx));
                })
                .child(
                    // a11y: no action, it keeps the backdrop from closing.
                    div()
                        .id("project-dialog-box")
                        .max_h(px(h - 32.))
                        .overflow_y_scroll()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(dialog),
                )
        });

        let handle_edge = px(HANDLE / 2.);
        div()
            .id("workspace")
            .child(crate::design::tooltip::watch())
            // Right-click on selected text where nothing else answers: Copy.
            // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
            .on_mouse_down(gpui_kit::MouseButton::Right, crate::menu::on_selection)
            .key_context(if self.details_over() {
                "Workspace DetailsOver"
            } else {
                "Workspace"
            })
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseDetails, _, cx| this.close_details(cx)))
            // Before the message box: its Escape declines a request or gives up an edit.
            .capture_action(cx.listener(
                |this, _: &gpui_kit::component::input::Escape, window, cx| {
                    this.escape_details(window, cx)
                },
            ))
            .capture_action(cx.listener(
                |this, _: &crate::thread::composer::editor::CancelEdit, window, cx| {
                    this.escape_details(window, cx)
                },
            ))
            .capture_any_mouse_down(cx.listener(|this, down: &gpui_kit::MouseDownEvent, _, cx| {
                this.press_beside_details(down.position, cx)
            }))
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .bg(palette.background.hsla())
            .text_color(palette.foreground.hsla())
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ToggleRightPanel, _, cx| this.toggle_right_panel(cx)))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.open_palette(Mode::All, window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenFileFinder, window, cx| {
                this.open_finder(window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenActionPalette, window, cx| {
                this.open_palette(Mode::Actions, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NewThread, window, cx| {
                this.run_command("chat.new", window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.run_command("settings.open", window, cx)
            }))
            .on_action(cx.listener(|this, _: &CycleTheme, _, cx| this.cycle_theme(cx)))
            .on_action(cx.listener(|this, _: &ShowFilesTab, _, cx| {
                this.toggle_panel_tab(crate::panel::Tab::Files, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowChangesTab, _, cx| {
                this.toggle_panel_tab(crate::panel::Tab::Diff, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleDetails, _, cx| this.toggle_details(cx)))
            .on_action(cx.listener(|this, _: &ShowSubagents, _, cx| this.show_subagents(cx)))
            .on_action(cx.listener(|this, _: &NextThatNeedsYou, _, cx| this.next_needing_you(cx)))
            .on_action(cx.listener(|this, subagent: &OpenSubagent, _, cx| {
                this.open_subagent(subagent, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenInEditor, _, cx| this.open_in_editor(cx)))
            .on_action(cx.listener(|this, _: &FindInThread, window, cx| {
                this.find_in_thread(window, cx)
            }))
            .on_action(cx.listener(|this, _: &IncreaseTextSize, window, cx| {
                this.step_text(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &DecreaseTextSize, window, cx| {
                this.step_text(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ResetTextSize, window, cx| this.reset_text(window, cx)))
            .on_action(
                cx.listener(|this, file: &OpenFileInPanel, window, cx| {
                    this.open_file_in_panel(file, window, cx)
                }),
            )
            .on_action(cx.listener(|this, diff: &OpenDiffTab, _, cx| this.open_diff_tab(diff, cx)))
            .on_action(cx.listener(|this, skill: &OpenSkillInPanel, window, cx| {
                this.open_skill_in_panel(skill, window, cx)
            }))
            .on_action(cx.listener(|this, screen: &OpenScreen, window, cx| {
                this.open_screen(screen, window, cx)
            }))
            // CP11.5: the tab keys do something only while tabs are on; with tabs off no handler
            // is there, as before.
            .when(self.state.thread_tabs, |d| {
                d.on_action(cx.listener(|this, _: &NextTab, _, cx| this.walk_tabs(false, cx)))
                    .on_action(cx.listener(|this, _: &PreviousTab, _, cx| this.walk_tabs(true, cx)))
                    .on_action(cx.listener(|this, _: &CloseTab, _, cx| this.close_active_tab(cx)))
                    .on_action(cx.listener(|this, _: &ReopenClosedTab, _, cx| this.reopen_tab(cx)))
                    .on_action(cx.listener(|this, tab: &crate::tabs::ActivateTab, _, cx| {
                        this.activate_nth_tab(tab.index, cx)
                    }))
                    .on_modifiers_changed(cx.listener(
                        |this, event: &gpui_kit::ModifiersChangedEvent, _, cx| {
                            if !event.modifiers.control {
                                this.end_tab_walk(cx);
                            }
                        },
                    ))
            })
            .on_action(cx.listener(|_, _: &FocusNextRegion, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPreviousRegion, window, cx| window.focus_prev(cx)))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ResizeDrag>, window, cx| {
                    let pane = event.drag(cx).0;
                    this.drag_border(pane, event.event.position, window.viewport_size(), cx);
                }),
            )
            .when(frame.sidebar > 0., |d| {
                d.child(self.sidebar(frame.sidebar, window, cx))
            })
            .child(
                div()
                    .id("content")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(topbar)
                    .child(
                        div()
                            .id("body")
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .when_some(settings_body.clone(), |d, view| {
                                d.child(
                                    div()
                                        .id("settings-slot")
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .child(view),
                                )
                            })
                            .when(settings_body.is_none(), |d| {
                                d.child(
                                    div()
                                        .id("main-column")
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(self.main_area(cx))
                                        .probe(),
                                )
                                .when_some(right, |d, right| d.child(right))
                            })
                            .probe(),
                    )
                    .probe(),
            )
            .when(frame.sidebar > 0., |d| {
                d.child(
                    // Below the 40 px top row: up there the sidebar header is a drag zone, and
                    // Windows' hit test answers "caption" before any element sees the press.
                    self.handle("sidebar-handle", Pane::Sidebar, cx)
                        .top(px(titlebar::HEIGHT))
                        .bottom_0()
                        .left(px(frame.sidebar) - handle_edge)
                        .w(px(HANDLE))
                        .probe(),
                )
            })
            .when(frame.right > 0., |d| {
                d.child(
                    self.handle("right-handle", Pane::Right, cx)
                        .top(px(titlebar::HEIGHT))
                        .bottom_0()
                        .left(px(w - frame.right) - handle_edge)
                        .w(px(HANDLE))
                        .probe(),
                )
            })
            .when_some(right_over, |d, panel| d.child(panel))
            .when_some(settings_layer, |d, layer| d.child(layer))
            .when_some(toasts, |d, t| d.child(t))
            .when_some(finder_layer, |d, p| d.child(p))
            .when_some(palette_layer, |d, p| d.child(p))
            .when_some(dialog_layer, |d, p| d.child(p))
            .probe()
    }
}

/// The settings modal's largest size: 80 rem by 60 rem (t3code's `sm:max-w-[80rem] sm:max-h-[60rem]`).
pub const MODAL_MAX: (f32, f32) = (1280., 960.);

/// Narrower than this the modal fills the window. t3code does it under `sm` (640 px), which our
/// smallest window (640 px) never is, so it is the settings' own compact width instead.
pub const MODAL_FULL_BELOW: f32 = 720.;

/// How far the modal stands from the window's edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalInset {
    pub top: f32,
    pub side: f32,
    pub bottom: f32,
    /// Fills the window (no border, no rounding, no gap).
    pub full: bool,
}

/// t3code's `sm:p-6 sm:pt-max(1.5rem, titlebar) lg:p-10`, with our title bar for the native one:
/// 40 px from the edges from 1024 px, 24 px (40 at the top, clear of the title bar) from 720 px,
/// and under 720 px the whole window below the title bar.
pub fn modal_inset(width: f32) -> ModalInset {
    if width >= 1024. {
        ModalInset { top: 40., side: 40., bottom: 40., full: false }
    } else if width >= MODAL_FULL_BELOW {
        ModalInset { top: titlebar::HEIGHT.max(24.), side: 24., bottom: 24., full: false }
    } else {
        ModalInset { top: titlebar::HEIGHT, side: 0., bottom: 0., full: true }
    }
}

/// The smallest window the frame is designed for.
pub fn min_window_size() -> Size<Pixels> {
    size(px(MIN_WINDOW.0), px(MIN_WINDOW.1))
}

/// A one-shot helper for tests and the app: the action `id`'s command, boxed.
pub fn command_action(id: &str) -> Option<Box<dyn Action>> {
    keymap::find(id).map(|c| (c.make)())
}

#[path = "workspace_tabs.rs"]
mod tabs_frame;

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
