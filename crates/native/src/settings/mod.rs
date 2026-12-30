//! The settings screen (CP7.1): a left list of sections (with a search box) and a scrolling page
//! of rows, each a label, a description and one control. Since CP8.9 it is t3code's large modal
//! (`AppRouteModal.tsx`, drawn by `workspace.rs`: `settings_modal`); Escape, the close button
//! (top right) or a press on the backdrop closes it. The welcome page is the one mode that still
//! takes the main area. Opened from the title bar's Settings button, the palette
//! ("Open settings"), `/settings` in the composer and `Ctrl+,`.
//!
//! How it is built:
//! - [`pages`] makes each section's page as plain data ([`spec::GroupSpec`]), from one read of
//!   the core ([`api::Data`]) and the app's own preferences ([`pages::Native`]); [`render`] draws
//!   it with the design layer; this module holds the state and turns a press on a control into a
//!   change ([`SettingsView::press`]).
//! - Every change goes through the app model's backend ([`api::SettingsApi`], implemented over the
//!   real core in [`backend`] and over fake data in [`fixture`]) on GPUI's background executor, then
//!   the page is read again, so what is shown is what the core has. A refusal comes back as the
//!   core's text under the row and changes nothing. Nothing blocks the UI thread.
//! - Native-only preferences (notifications, the editor, the theme) are the workspace's: the view
//!   says so with a [`SettingsEvent`] and the workspace keeps them in `native-ui.json`.
//! - CP7.2's pages (Memory, Skills, Staging, Review results) are in [`athena`]; they read their
//!   own data when shown. CP7.3's Usage page is in [`usage`], the same way.
//!
//! t3code: `apps/web/src/routes/_chat.settings.tsx` (the page), `components/settings/
//! SettingsSidebarNav.tsx` (the section list: 240 px, an icon rail below `md`, the search box with
//! its results, arrow keys), `settingsLayout.tsx` (rows and groups), `settingsSearch.ts`. No
//! screenshot of t3code's settings was taken (its window cannot be driven from here): the sizes
//! follow that source and the tokens. Gallery story: `settings`.

pub mod api;
pub mod backend;
pub mod editor;
pub mod fixture;
pub mod import;
pub mod athena;
pub mod pages;
pub mod redact;
pub mod render;
pub mod schema;
pub mod spec;
pub mod updates;
pub mod usage;

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    PathPromptOptions, ScrollHandle, Subscription, Window, actions, assets::IconName,
    component::input::{InputEvent, InputState, TextareaState},
    component::text::TextViewState,
};
use serde_json::{Value, json};

pub use api::{Op, SettingsApi};
use api::{Data, EndpointForm, Folder};
use editor::Editor;
use pages::{Ctx, Draft, ModelOpt, Native, TestState, ThemeInfo};
use spec::{Control, FieldKind, GroupSpec, Press, RowSpec, RowState};

use crate::design::toast::{Kind, ToastSpec};
use crate::model::AppModel;
use crate::theme::{Source, Themes};

actions!(
    settings,
    [CloseSettings, FocusSearch, NavNext, NavPrevious, SearchNext, SearchPrevious]
);

/// Binds the screen's keys, each in its own context so none leaks.
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseSettings, Some("Settings")),
        KeyBinding::new("ctrl-f", FocusSearch, Some("Settings")),
        KeyBinding::new("down", NavNext, Some("SettingsNav")),
        KeyBinding::new("up", NavPrevious, Some("SettingsNav")),
        KeyBinding::new("down", SearchNext, Some("SettingsSearch")),
        KeyBinding::new("up", SearchPrevious, Some("SettingsSearch")),
    ]);
}

/// The window is narrower than this: the section list is an icon rail (t3code's `md`).
pub const COMPACT_BELOW: f32 = 720.;
/// The section list's width, and the rail's.
pub const NAV_WIDTH: f32 = 240.;
pub const RAIL_WIDTH: f32 = 56.;
/// The page's widest content (`max-w-4xl`).
pub const PAGE_MAX: f32 = 896.;

/// A section of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Appearance,
    Providers,
    Models,
    Budget,
    Tools,
    Sandbox,
    Keybindings,
    Archived,
    Maintenance,
    Data,
    About,
    /// CP7.2.
    Memory,
    Skills,
    /// CP11.26.
    Agents,
    Staging,
    /// What the reviews learned.
    Learning,
    /// CP7.3.
    Usage,
}

/// The list's groups (flaw 61), in the order they stand in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    App,
    Models,
    Agent,
    Data,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::App, Group::Models, Group::Agent, Group::Data];

    pub fn label(self) -> &'static str {
        match self {
            Group::App => "App",
            Group::Models => "Models",
            Group::Agent => "Agent",
            Group::Data => "Data",
        }
    }
}

impl Section {
    /// In the order the list shows them, group by group (the arrow keys follow it).
    pub const ALL: [Section; 18] = [
        Section::General,
        Section::Appearance,
        Section::Keybindings,
        Section::About,
        Section::Providers,
        Section::Models,
        Section::Budget,
        Section::Usage,
        Section::Tools,
        Section::Sandbox,
        Section::Memory,
        Section::Skills,
        Section::Agents,
        Section::Staging,
        Section::Learning,
        Section::Archived,
        Section::Data,
        Section::Maintenance,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Providers => "Providers",
            Section::Models => "Models",
            Section::Budget => "Budget and limits",
            Section::Tools => "Tools",
            Section::Sandbox => "Sandbox",
            Section::Keybindings => "Keybindings",
            Section::Archived => "Archived threads",
            Section::Maintenance => "Maintenance",
            Section::Data => "Data",
            Section::About => "About",
            Section::Memory => "Memory",
            Section::Skills => "Skills",
            Section::Agents => "Agents",
            Section::Staging => "Staging",
            Section::Learning => "Review results",
            Section::Usage => "Usage",
        }
    }

    /// The section whose [`slug`](Self::slug) is `slug`.
    pub fn from_slug(slug: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.slug() == slug)
    }

    pub fn slug(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Appearance => "appearance",
            Section::Providers => "providers",
            Section::Models => "models",
            Section::Budget => "budget",
            Section::Tools => "tools",
            Section::Sandbox => "sandbox",
            Section::Keybindings => "keybindings",
            Section::Archived => "archived",
            Section::Maintenance => "maintenance",
            Section::Data => "data",
            Section::About => "about",
            Section::Memory => "memory",
            Section::Skills => "skills",
            Section::Agents => "agents",
            Section::Staging => "staging",
            Section::Learning => "learned",
            Section::Usage => "usage",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Section::General => IconName::Settings,
            Section::Appearance => IconName::Palette,
            Section::Providers => IconName::Network,
            Section::Models => IconName::Bot,
            Section::Budget => IconName::ChartPie,
            Section::Tools => IconName::Wrench,
            Section::Sandbox => IconName::ShieldCheck,
            Section::Keybindings => IconName::Command,
            Section::Archived => IconName::Archive,
            Section::Maintenance => IconName::Clock,
            Section::Data => IconName::HardDrive,
            Section::About => IconName::Info,
            Section::Memory => IconName::Brain,
            Section::Skills => IconName::Lightbulb,
            Section::Agents => IconName::Users,
            Section::Staging => IconName::Inbox,
            Section::Learning => IconName::Sparkles,
            Section::Usage => IconName::ChartColumn,
        }
    }

    /// One of the pages that read their own data ([`athena`]).
    pub fn is_reference(self) -> bool {
        matches!(
            self,
            Section::Memory
                | Section::Skills
                | Section::Agents
                | Section::Staging
                | Section::Learning
        )
    }

    /// Whether the page reads its own data when shown, so it has a
    /// loading and a failed state of its own.
    pub fn reads_own_data(self) -> bool {
        self.is_reference() || self == Section::Usage
    }

    /// The group of the list it stands in.
    pub fn group(self) -> Group {
        match self {
            Section::General | Section::Appearance | Section::Keybindings | Section::About => {
                Group::App
            }
            Section::Providers | Section::Models | Section::Budget | Section::Usage => {
                Group::Models
            }
            Section::Tools
            | Section::Sandbox
            | Section::Memory
            | Section::Skills
            | Section::Agents
            | Section::Staging
            | Section::Learning => Group::Agent,
            Section::Archived | Section::Data | Section::Maintenance => Group::Data,
        }
    }
}

/// What the view tells the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent {
    /// Back to the thread.
    Close,
    Notice(ToastSpec),
    /// A skill went to the archive: the frame offers "Undo" (CP12.13).
    SkillArchived { name: String, folder: String },
    /// Notifications switched on or off (`native-ui.json`).
    Notifications(bool),
    /// The count on the taskbar icon switched on or off (`native-ui.json`, CP11.16).
    TaskbarCount(bool),
    /// "Show threads as tabs" switched on or off (`native-ui.json`, CP11.5).
    Tabs(bool),
    /// The editor "open in editor" starts.
    Editor(Editor),
    /// The theme picked; `None` follows the system.
    Theme(Option<String>),
    /// The text sizes or the density changed (`native-ui.json`; applied at once).
    Text(crate::ui_state::TextPrefs),
    /// Leave the settings for this thread (a review's "Open thread").
    OpenThread(String),
    /// The welcome page's "Start" (or "Start without a model"): not shown again.
    WelcomeDone,
    /// The welcome page's "Add folder".
    AddProject,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

/// Where the read of the core stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    Loading,
    Ready,
    Failed(String),
}

/// A field's input: one line, or several ([`FieldKind::Multiline`]).
#[derive(Clone)]
pub(crate) enum FieldState {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

impl FieldState {
    pub fn value(&self, cx: &App) -> String {
        match self {
            FieldState::Line(s) => s.read(cx).value().to_string(),
            FieldState::Lines(s) => s.read(cx).value().to_string(),
        }
    }

    pub fn set_value(&self, text: impl Into<String>, window: &mut Window, cx: &mut App) {
        let text = text.into();
        match self {
            FieldState::Line(s) => s.update(cx, |s, cx| s.set_value(text, window, cx)),
            FieldState::Lines(s) => s.update(cx, |s, cx| s.set_value(text, window, cx)),
        }
    }

    pub fn focused(&self, window: &Window, cx: &App) -> bool {
        match self {
            FieldState::Line(s) => s.read(cx).focus_handle(cx).is_focused(window),
            FieldState::Lines(s) => s.read(cx).focus_handle(cx).is_focused(window),
        }
    }
}

/// A text field of the page.
pub(crate) struct Field {
    pub state: FieldState,
    /// What the core had when the text was last set from it: the text is "unsaved" while it
    /// differs.
    pub committed: String,
    pub auto: bool,
    /// The placeholder it shows: follows the page's (Context window's "Auto (131,072)" changes
    /// once the endpoint has listed its models).
    placeholder: String,
    _sub: Subscription,
}

/// A question the user must answer before something is done.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub detail: String,
    pub accept: String,
    pub danger: bool,
    pub row: String,
    /// What accepting does; `None`: drop the endpoint form's unsaved changes and close the screen.
    pub op: Option<Op>,
}

/// What to do when a change was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    Nothing,
    CloseForm,
    ClearField,
    /// Say what happened in a toast with this title (the row it happened to may be gone).
    Notice(&'static str),
    /// Tell the frame the skill was archived.
    SkillArchived(String),
    /// Close the editor and say so (the toast's title).
    CloseEditor(&'static str),
}

/// The search result list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub section: Section,
    pub row: String,
    pub title: String,
}

/// The settings screen.
pub struct SettingsView {
    pub(crate) app: Entity<AppModel>,
    pub(crate) api: Option<Arc<dyn SettingsApi>>,
    pub(crate) data: Option<Data>,
    pub(crate) load: Load,
    reads: usize,
    pub(crate) section: Section,
    /// The screen is the first-run welcome page (`onboarding.rs`).
    pub(crate) welcome: bool,
    pub(crate) native: Native,
    pub(crate) rows: HashMap<String, RowState>,
    pub(crate) fields: HashMap<String, Field>,
    pub(crate) open_select: Option<String>,
    pub(crate) draft: Option<Draft>,
    /// The discover switch of the endpoint form (not a text field).
    pub(crate) draft_discover: bool,
    /// Models picked under Models ▸ Context window ▸ Another model, waiting for a window.
    pub(crate) context_added: Vec<(String, String)>,
    pub(crate) confirm: Option<Confirm>,
    /// The question card's keyboard.
    pub(crate) modal: crate::design::a11y::Modal,
    /// Import threads' card, while it is open (CP11.19), and the count of its questions.
    pub(crate) import: Option<import::Dialog>,
    import_questions: u64,
    pub(crate) models: Vec<ModelOpt>,
    /// The favourite and recently picked models, as the model list has them.
    pub(crate) model_memory: crate::thread::composer::data::ModelMemory,
    /// The same as an open select's list is arranged by: a star moves no row under the pointer.
    pub(crate) listed_memory: crate::thread::composer::data::ModelMemory,
    pub(crate) models_loaded: bool,
    /// The models were asked for (once per opening of the screen).
    models_asked: bool,
    /// The app's model list the screen follows (CP8.10), and when the read it took ended.
    models_list: Option<(gpui_kit::Subscription, Option<std::time::Instant>)>,
    /// Why the endpoints' models could not be listed.
    pub(crate) models_error: Option<String>,
    /// The Memory, Skills, Staging and Review results pages' data and state.
    pub(crate) athena: athena::Athena,
    /// The Usage page's report (CP7.3).
    pub(crate) usage: usage::Usage,
    /// The rendered markdown of the shown blocks, by block id.
    pub(crate) markdown: HashMap<String, (String, Entity<TextViewState>)>,
    pub(crate) query: Entity<InputState>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) hit: usize,
    /// The row a search result named: scrolled to and outlined once.
    pub(crate) target: Option<String>,
    /// A row the page scrolls to without outlining it (a story's view of a group further down).
    pub(crate) scroll_to: Option<usize>,
    /// The section list's scrolling, and whether the next draw brings the chosen section into
    /// view (at small heights the list scrolls).
    pub(crate) nav_scroll: ScrollHandle,
    pub(crate) nav_reveal: bool,
    /// The page stays scrolled to its end (stories: an editor grows after the first frame).
    pub(crate) pin_end: bool,
    /// The width the frame gives the screen.
    pub(crate) width: f32,
    /// See [`Self::set_corner`].
    pub(crate) corner: f32,
    /// The section list shown over the page in compact mode.
    pub(crate) nav_open: bool,
    pub(crate) focus: FocusHandle,
    pub(crate) nav_focus: FocusHandle,
    pub(crate) scroll: ScrollHandle,
    pub(crate) now_ms: i64,
    pending_clear: Option<String>,
    pending_text: Option<(String, String, bool)>,
    _subs: Vec<Subscription>,
}

impl SettingsView {
    /// The screen over `app`'s backend, showing `section`, with the app's own preferences.
    pub fn new(
        app: Entity<AppModel>,
        section: Section,
        native: Native,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let api = app.read(cx).backend().and_then(|b| b.settings());
        let query = cx.new(|cx| InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Search settings"));
        let subs = vec![
            cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => this.search_changed(cx),
                InputEvent::PressEnter { .. } => this.open_hit(cx),
                _ => {}
            }),
            // The curator's run is the app's: the page follows it. A review or a curator run
            // that ended changed what the Athena pages show.
            cx.observe(&app, |this: &mut Self, app, cx| {
                let revision = app.read(cx).learning_revision();
                if this.athena.revision != revision {
                    this.athena.revision = revision;
                    this.load_reference(this.section, cx);
                }
                cx.notify();
            }),
        ];
        let mut view = Self {
            app,
            api,
            data: None,
            load: Load::Loading,
            reads: 0,
            section,
            welcome: false,
            native,
            rows: HashMap::new(),
            fields: HashMap::new(),
            open_select: None,
            draft: None,
            draft_discover: true,
            context_added: Vec::new(),
            confirm: None,
            modal: crate::design::a11y::Modal::new(cx),
            import: None,
            import_questions: 0,
            models: Vec::new(),
            model_memory: Default::default(),
            listed_memory: Default::default(),
            models_loaded: false,
            models_asked: false,
            models_list: None,
            models_error: None,
            athena: athena::Athena::default(),
            usage: usage::Usage::default(),
            markdown: HashMap::new(),
            query,
            hits: Vec::new(),
            hit: 0,
            target: None,
            scroll_to: None,
            nav_scroll: ScrollHandle::new(),
            nav_reveal: true,
            pin_end: false,
            width: 1100.,
            corner: 0.,
            nav_open: false,
            focus: cx.focus_handle(),
            nav_focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            now_ms: crate::model::system_now_ms(),
            pending_clear: None,
            pending_text: None,
            _subs: subs,
        };
        view.section = section;
        view.athena.revision = view.app.read(cx).learning_revision();
        view.reload(cx);
        view.load_own(section, cx);
        view
    }

    /// The first-run welcome page: the providers' rows and a folder, with its form already open
    /// when there is no endpoint ([`crate::onboarding`]).
    pub fn welcome(
        app: Entity<AppModel>,
        native: Native,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new(app, Section::Providers, native, window, cx);
        view.welcome = true;
        view
    }

    pub fn is_welcome(&self) -> bool {
        self.welcome
    }

    /// Reads a section's own data when it has some: the Athena pages, or the Usage page (CP7.3).
    pub(crate) fn load_own(&mut self, section: Section, cx: &mut Context<Self>) {
        if section == Section::Usage {
            self.load_usage(cx);
        } else {
            self.load_reference(section, cx);
        }
    }

    /// "Try again" on a page that could not be read: reads it once more.
    pub(crate) fn retry_page(&mut self, cx: &mut Context<Self>) {
        if self.section.reads_own_data() {
            self.load_own(self.section, cx);
        } else {
            self.load = Load::Loading;
            self.reload(cx);
        }
        cx.notify();
    }

    /// Opens on a section of the Athena group too (a card's "Open memory").
    pub fn section(&self) -> Section {
        self.section
    }

    pub fn load(&self) -> &Load {
        &self.load
    }

    pub fn data(&self) -> Option<&Data> {
        self.data.as_ref()
    }

    pub fn native(&self) -> &Native {
        &self.native
    }

    pub fn state_of(&self, row: &str) -> Option<&RowState> {
        self.rows.get(row)
    }

    pub fn confirm_open(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }

    pub fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    /// The frame tells the screen how wide it is.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    /// The radius of the frame the settings are drawn in (0: none). What paints to the edges
    /// rounds its own corners: GPUI clips children to a rectangle only.
    pub fn set_corner(&mut self, corner: f32) {
        self.corner = corner;
    }

    /// Keeps the page scrolled to its end (stories).
    pub fn pin_page_to_end(&mut self) {
        self.pin_end = true;
    }

    /// Shows the screen while its data is read, or after a read that failed (stories): a read on
    /// its way is dropped.
    pub fn show_load(&mut self, load: Load, cx: &mut Context<Self>) {
        self.reads += 1;
        self.load = load;
        cx.notify();
    }

    /// The clock the ages are told from (fixtures: a fixed one).
    pub fn set_now(&mut self, now_ms: i64) {
        self.now_ms = now_ms;
    }

    /// The app's own preferences changed elsewhere (the title bar's theme button).
    pub fn set_native(&mut self, native: Native, cx: &mut Context<Self>) {
        if self.native != native {
            self.native = native;
            cx.notify();
        }
    }

    /// The editors found on this machine changed (looked for again as the screen opened): only
    /// the list, so a choice being made (a custom command not typed yet) stays.
    pub fn set_editors(&mut self, editors: Vec<editor::EditorChoice>, cx: &mut Context<Self>) {
        if self.native.editors != editors {
            self.native.editors = editors;
            cx.notify();
        }
    }

    pub fn focus_handle_root(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Shows a section.
    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.open_select = None;
        self.nav_open = false;
        self.scroll_to = Some(0);
        self.nav_reveal = true;
        // "Skills" means the list, unless an editor of a skill is open.
        if section == Section::Skills && self.athena.editing.is_none() {
            self.athena.open_skill = None;
            self.athena.detail = None;
            self.athena.files.clear();
        }
        self.load_own(section, cx);
        cx.notify();
    }

    /// The next (`1`) or previous (`-1`) section that has a page or a placeholder.
    pub fn step_section(&mut self, by: isize, cx: &mut Context<Self>) {
        let at = Section::ALL.iter().position(|s| *s == self.section).unwrap_or(0) as isize;
        let next = (at + by).rem_euclid(Section::ALL.len() as isize) as usize;
        self.show(Section::ALL[next], cx);
    }

    // --- reading ------------------------------------------------------------------------------

    /// "Undo" brought an archived skill back: the screen reads it again.
    pub fn reread_skills(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
        self.load_reference(self.section, cx);
    }

    /// Reads everything again, off the UI thread; an older answer than the newest ask is dropped.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else {
            self.load = Load::Failed("The settings are not available here.".into());
            return;
        };
        self.reads += 1;
        let ask = self.reads;
        cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move { api.read() }).await;
            let _ = this.update(cx, |this, cx| {
                if ask != this.reads {
                    return;
                }
                match read {
                    Ok(data) => {
                        let first = this.data.is_none();
                        let none = data.endpoints.is_empty();
                        this.data = Some(data);
                        this.load = Load::Ready;
                        // The first thing a new user needs is the form.
                        if this.welcome && first && none && this.draft.is_none() {
                            this.open_new_endpoint("", cx);
                        }
                    }
                    Err(why) => {
                        if this.data.is_none() {
                            this.load = Load::Failed(why);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The endpoints' models: the app's list ([`ModelList`](crate::model::models::ModelList),
    /// read at start-up and kept, CP8.10), followed while the screen is open. The endpoints are
    /// asked only when there is no list yet; until then the pages show a note.
    pub(crate) fn load_models(&mut self, cx: &mut Context<Self>) {
        if self.models_asked || self.models_loaded {
            return;
        }
        self.models_asked = true;
        let Some(backend) = self.app.read(cx).backend() else {
            self.models_loaded = true;
            return;
        };
        let list = crate::model::models::ModelList::shared(&backend, cx);
        let followed = cx.observe(&list, |this, list, cx| this.take_models(&list, cx));
        self.models_list = Some((followed, None));
        list.update(cx, |list, cx| list.ensure(cx));
        self.take_models(&list, cx);
    }

    /// Takes the list's models, or why there are none; nothing while the first read is on its way.
    fn take_models(
        &mut self,
        list: &Entity<crate::model::models::ModelList>,
        cx: &mut Context<Self>,
    ) {
        let (choices, read_at, memory) = {
            let list = list.read(cx);
            (list.choices(), list.read_at(), list.memory().clone())
        };
        if self.model_memory != memory {
            self.model_memory = memory;
            cx.notify();
        }
        match choices {
            crate::thread::composer::Choices::Ready(choices) => {
                self.models_error = None;
                self.models = choices
                    .entries
                    .into_iter()
                    .collect();
            }
            // Shown under the default model's row (masked: a provider's error may quote its URL
            // or a key).
            crate::thread::composer::Choices::Failed(why) => {
                self.models_error = Some(redact::shown(&why))
            }
            _ => return,
        }
        self.models_loaded = true;
        // A new read also said what the models take: read the image input rows again.
        let fresh = self
            .models_list
            .as_mut()
            .is_some_and(|(_, seen)| std::mem::replace(seen, read_at) != read_at);
        let unsaid = self
            .data
            .as_ref()
            .is_some_and(|d| d.vision.iter().any(|v| v.listed.is_none()));
        if fresh && unsaid {
            self.reload(cx);
        }
        cx.notify();
    }

    /// Stars a model in a select's list, or takes its star off.
    pub(crate) fn toggle_favourite(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        let Some(backend) = self.app.read(cx).backend() else {
            return;
        };
        let list = crate::model::models::ModelList::shared(&backend, cx);
        list.update(cx, |list, cx| list.toggle_favourite(provider, model, cx));
        self.model_memory = list.read(cx).memory().clone();
        cx.notify();
    }

    /// Whether the models were asked for and answered.
    pub fn models_ready(&self) -> bool {
        self.models_loaded
    }

    // --- pages --------------------------------------------------------------------------------

    /// The themes the user can pick.
    pub(crate) fn theme_list(cx: &App) -> Vec<ThemeInfo> {
        Themes::global(cx)
            .all()
            .iter()
            .map(|t| ThemeInfo {
                name: t.name.clone(),
                source: match t.source {
                    Source::Builtin => "Built in",
                    Source::Bundled => "Bundled",
                    Source::User(_) => "Your folder",
                }
                .to_string(),
                dark: t.appearance.is_dark(),
            })
            .collect()
    }

    /// The groups of `section`'s page now (nothing before the first read).
    pub fn groups(&self, section: Section, cx: &App) -> Vec<GroupSpec> {
        if section == Section::Usage {
            // The app's clock, not the screen's opening time: "Resets in" counts down.
            let now = self.app.read(cx).now_ms();
            return usage::page(self.usage.report(), now, self.usage.metric);
        }
        if section.is_reference() {
            let query = self.text_of("skills.search", cx);
            let typed = self.text_of("edit.text", cx);
            return athena::pages::page(
                section,
                &athena::pages::Ctx {
                    athena: &self.athena,
                    reviews: self.app.read(cx).reviews(),
                    now_ms: self.now_ms,
                    query: &query,
                    typed: &typed,
                },
            );
        }
        let Some(data) = &self.data else {
            return Vec::new();
        };
        let themes = Self::theme_list(cx);
        let curator = self.app.read(cx).curator().clone();
        let update = self.app.read(cx).update().clone();
        let importing = match self.app.read(cx).import_run() {
            crate::model::import::ImportRun::Running(running) => {
                Some((running.done(), running.total))
            }
            _ => None,
        };
        let ctx = Ctx {
            data,
            native: &self.native,
            themes: &themes,
            models: &self.models,
            memory: &self.listed_memory,
            models_loaded: self.models_loaded,
            models_error: self.models_error.as_deref(),
            draft: self.draft.as_ref(),
            context_added: &self.context_added,
            curator: &curator,
            version: env!("CARGO_PKG_VERSION"),
            update: &update,
            importing,
            now_ms: self.now_ms,
        };
        pages::page(section, &ctx)
    }

    // --- search -------------------------------------------------------------------------------

    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let words: Vec<String> = self
            .query
            .read(cx)
            .value()
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        self.hits.clear();
        self.hit = 0;
        // The new results start at the top, wherever the arrow keys had scrolled the last ones;
        // with the search emptied the sections are back, at the open one.
        crate::design::scroll::reveal(&self.nav_scroll, 0, 0);
        self.nav_reveal = true;
        if !words.is_empty() {
            let mut hits = Vec::new();
            for section in Section::ALL.iter().copied() {
                for group in self.groups(section, cx) {
                    // An explanation is a line, not a row: it finds its group.
                    if let Some(about) = group.about.as_ref().filter(|a| a.matches(&words)) {
                        hits.push(Hit {
                            section,
                            row: about.id.clone(),
                            title: match group.title.is_empty() {
                                true => section.label().to_string(),
                                false => group.title.clone(),
                            },
                        });
                    }
                    for row in group.all_rows() {
                        if !row.title.is_empty() && row.matches(&words) {
                            hits.push(Hit {
                                section,
                                row: row.id.clone(),
                                // A long memory entry is its own title: its first line names it.
                                title: row.title.lines().next().unwrap_or_default().to_string(),
                            });
                        }
                    }
                }
                // A section's own name finds the section (its first row).
                if section.label().to_lowercase().contains(&words.join(" ")) && hits.iter().all(|h| h.section != section) {
                    // (A page may open with a line of text: the first row of the first group
                    // that has rows.)
                    if let Some(first) = self.groups(section, cx).iter().flat_map(|g| &g.rows).next() {
                        hits.push(Hit {
                            section,
                            row: first.id.clone(),
                            title: section.label().to_string(),
                        });
                    }
                }
            }
            hits.truncate(30);
            self.hits = hits;
        }
        cx.notify();
    }

    pub(crate) fn move_hit(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            return;
        }
        self.hit = (self.hit as isize + by).rem_euclid(self.hits.len() as isize) as usize;
        self.nav_reveal = true;
        cx.notify();
    }

    /// Shows the row of the chosen search result and clears the search.
    pub fn open_hit(&mut self, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(self.hit).cloned() else {
            return;
        };
        self.pick_hit(&hit, cx);
    }

    pub(crate) fn pick_hit(&mut self, hit: &Hit, cx: &mut Context<Self>) {
        if hit.section != self.section {
            self.load_own(hit.section, cx);
        }
        self.section = hit.section;
        self.target = Some(hit.row.clone());
        self.scroll_to = Some(usize::MAX);
        self.nav_reveal = true;
        self.hits.clear();
        self.nav_open = false;
        cx.notify();
    }

    /// Clears the search text (Escape in the search box).
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_value("", window, cx));
        self.hits.clear();
        self.nav_reveal = true;
        cx.notify();
    }

    /// Types into the search box (tests, and `/` style jumps).
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_value(text, window, cx));
        self.search_changed(cx);
    }

    // --- fields -------------------------------------------------------------------------------

    /// The input of field `id`, made on first use and kept; follows the core's value while the
    /// user is not editing it.
    pub(crate) fn field(
        &mut self,
        id: &str,
        spec: &spec::FieldSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldState {
        if let Some(field) = self.fields.get_mut(id) {
            if field.committed != spec.value {
                let state = field.state.clone();
                let typed = state.value(cx);
                if typed == field.committed && spec.kind != FieldKind::Secret {
                    state.set_value(spec.value.clone(), window, cx);
                }
                field.committed = spec.value.clone();
            }
            if field.placeholder != spec.placeholder {
                field.placeholder = spec.placeholder.clone();
                if let FieldState::Line(state) = &field.state {
                    let placeholder = spec.placeholder.clone();
                    state.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
                }
            }
            return field.state.clone();
        }
        let secret = spec.kind == FieldKind::Secret;
        let placeholder = spec.placeholder.clone();
        let state = if spec.kind == FieldKind::Multiline {
            FieldState::Lines(cx.new(|cx| {
                TextareaState::new(window, cx)
                    .context_menu(false)
                    .auto_grow(3, 18)
                    .placeholder(placeholder)
            }))
        } else {
            FieldState::Line(cx.new(|cx| {
                let state = InputState::new(window, cx)
                    .context_menu(false)
                    .placeholder(placeholder);
                if secret { state.masked(true) } else { state }
            }))
        };
        if !spec.value.is_empty() {
            state.set_value(spec.value.clone(), window, cx);
        }
        let key = id.to_string();
        let changed = move |this: &mut Self,
                            event: &InputEvent,
                            window: &mut Window,
                            cx: &mut Context<Self>| match event {
            InputEvent::PressEnter { .. } => this.field_done(&key, window, cx),
            InputEvent::Blur if !crate::menu::is_open(window, cx) => {
                this.field_done(&key, window, cx)
            }
            InputEvent::Change => cx.notify(),
            _ => {}
        };
        let sub = match &state {
            FieldState::Line(s) => cx.subscribe_in(s, window, move |this, _, event, window, cx| {
                changed(this, event, window, cx)
            }),
            FieldState::Lines(s) => cx.subscribe_in(s, window, move |this, _, event, window, cx| {
                changed(this, event, window, cx)
            }),
        };
        self.fields.insert(
            id.to_string(),
            Field {
                state: state.clone(),
                committed: spec.value.clone(),
                placeholder: spec.placeholder.clone(),
                auto: spec.auto,
                _sub: sub,
            },
        );
        state
    }

    /// The text typed in field `id`.
    pub fn text_of(&self, id: &str, cx: &App) -> String {
        self.fields
            .get(id)
            .map(|f| f.state.value(cx))
            .unwrap_or_default()
    }

    /// Types into field `id` (tests) without saving.
    pub fn type_into(&mut self, id: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(id) {
            field.state.set_value(text, window, cx);
            cx.notify();
        }
    }

    /// Whether field `id` holds text the core does not have.
    pub fn is_dirty(&self, id: &str, cx: &App) -> bool {
        self.fields
            .get(id)
            .is_some_and(|f| f.auto && f.state.value(cx) != f.committed)
    }

    /// Saves every auto field that holds new text (the screen is closing: a field that is dropped
    /// with the focus in it never sees its blur).
    pub fn commit_dirty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty: Vec<String> = self
            .fields
            .iter()
            .filter(|(_, f)| f.auto && f.state.value(cx) != f.committed)
            .map(|(id, _)| id.clone())
            .collect();
        for id in dirty {
            self.field_done(&id, window, cx);
        }
    }

    /// Enter in a field, or leaving it: an auto field with new text is saved.
    pub fn field_done(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(id) else {
            return;
        };
        if !field.auto {
            return;
        }
        let text = field.state.value(cx);
        if text == field.committed {
            return;
        }
        self.press(id, Press::Text(text), window, cx);
    }

    /// Puts an auto field back to what the core has (Escape).
    pub fn revert_field(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(id) {
            let committed = field.committed.clone();
            field.state.set_value(committed, window, cx);
        }
        self.rows.remove(id);
        cx.notify();
    }

    /// The id of the focused auto field that holds unsaved text.
    fn focused_dirty(&self, window: &Window, cx: &App) -> Option<String> {
        self.fields.iter().find_map(|(id, f)| {
            (f.auto && f.state.value(cx) != f.committed && f.state.focused(window, cx))
                .then(|| id.clone())
        })
    }

    /// Escape: the unsaved text goes back, else an open list closes, else a question is dropped,
    /// else the screen closes.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.focused_dirty(window, cx) {
            self.revert_field(&id, window, cx);
        } else if self.confirm.is_some() {
            self.confirm = None;
            cx.notify();
        } else if self.import.is_some() {
            self.close_import(cx);
        } else if self.open_select.is_some() {
            self.open_select = None;
            cx.notify();
        } else if !self.hits.is_empty() || !self.query.read(cx).value().is_empty() {
            self.clear_search(window, cx);
        } else if self.nav_open {
            self.nav_open = false;
            cx.notify();
        } else if !self.welcome {
            // Escape never skips the welcome page: its buttons do.
            self.request_close(cx);
        }
    }

    /// Closes the screen (Escape, the back button), asking first when the endpoint form holds
    /// changes that would be lost. Other text fields save when they lose the focus.
    pub fn request_close(&mut self, cx: &mut Context<Self>) {
        if self.editor_dirty(cx) {
            self.confirm = Some(Confirm {
                title: "Discard what you wrote?".into(),
                detail: "The editor holds changes that are not saved.".into(),
                accept: "Discard".into(),
                danger: true,
                row: "edit.actions".into(),
                op: None,
            });
            cx.notify();
        } else if self.form_dirty(cx) {
            self.confirm = Some(Confirm {
                title: "Discard the endpoint's changes?".into(),
                detail: "The form has changes that are not saved.".into(),
                accept: "Discard".into(),
                danger: true,
                row: "form.actions".into(),
                op: None,
            });
            cx.notify();
        } else {
            cx.emit(SettingsEvent::Close);
        }
    }

    /// The endpoint form is open and differs from what it opened with (a typed key counts).
    pub fn form_dirty(&self, cx: &App) -> bool {
        let Some(draft) = &self.draft else {
            return false;
        };
        if !self.fields.contains_key("form.name") {
            return false;
        }
        self.form_values(cx).map_or(true, |form| form != draft.initial)
    }

    // --- writing ------------------------------------------------------------------------------

    fn notice(&mut self, kind: Kind, title: &str, detail: &str, cx: &mut Context<Self>) {
        let mut spec = ToastSpec::new(kind, title);
        if !detail.is_empty() {
            spec = spec.description(detail);
        }
        cx.emit(SettingsEvent::Notice(spec));
    }

    fn saved(&mut self, row: &str, message: &str, cx: &mut Context<Self>) {
        self.rows.insert(row.to_string(), RowState::Saved(message.to_string()));
        cx.notify();
    }

    fn failed(&mut self, row: &str, why: impl Into<String>, cx: &mut Context<Self>) {
        self.rows.insert(row.to_string(), RowState::Failed(why.into()));
        cx.notify();
    }

    /// Makes one change in the background; the row shows "Saving", then "Saved" or the core's
    /// refusal; on success the page is read again.
    pub(crate) fn write(&mut self, row: &str, op: Op, then: Then, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else {
            self.failed(row, "The settings are not available here.", cx);
            return;
        };
        self.rows.insert(row.to_string(), RowState::Saving);
        cx.notify();
        let row = row.to_string();
        // A change of the endpoints changes the models they offer: the app's list is read again
        // (CP8.10).
        let endpoints = matches!(
            op,
            Op::SaveEndpoint(_) | Op::DeleteEndpoint(_) | Op::ActivateEndpoint(_)
        );
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { api.apply(&op) }).await;
            // What the core says is shown masked (an error may quote a URL with credentials).
            let _ = this.update(cx, |this, cx| match done {
                Ok(done) => {
                    if endpoints && let Some(backend) = this.app.read(cx).backend() {
                        crate::model::models::invalidate(&backend, cx);
                    }
                    this.saved(&row, &redact::shown(&done.message), cx);
                    match then {
                        Then::Nothing => {}
                        Then::CloseForm => this.close_form(),
                        Then::ClearField => {
                            if let Some(f) = this.fields.get_mut(&row) {
                                f.committed.clear();
                            }
                            this.pending_clear = Some(row.clone());
                        }
                        Then::Notice(title) => {
                            this.notice(Kind::Success, title, &redact::shown(&done.message), cx)
                        }
                        Then::SkillArchived(name) => {
                            let folder = done.archived_as.unwrap_or_else(|| name.clone());
                            cx.emit(SettingsEvent::SkillArchived { name, folder })
                        }
                        Then::CloseEditor(title) => {
                            this.close_editor();
                            this.notice(Kind::Success, title, &redact::shown(&done.message), cx)
                        }
                    }
                    this.reload(cx);
                    this.load_reference(this.section, cx);
                }
                Err(why) => {
                    this.failed(&row, redact::shown(&why), cx);
                    // What was refused may have changed underneath (a stale entry or item).
                    this.load_reference(this.section, cx);
                }
            });
        })
        .detach();
    }

    fn config_op(&mut self, row: &str, key: &str, value: Value, cx: &mut Context<Self>) {
        self.write(row, Op::Config { key: key.to_string(), value }, Then::Nothing, cx);
    }

    /// What a field's text means for a config key.
    fn config_value(key: &str, text: &str) -> Result<Value, String> {
        match schema::kind_of(key) {
            Some(schema::Kind::Count(min, max)) => text
                .trim()
                .parse::<u64>()
                .map(|n| json!(n))
                .map_err(|_| format!("Enter a whole number from {min} to {max}.")),
            Some(schema::Kind::Budget) => schema::typed_number(text),
            Some(schema::Kind::Names) => Ok(json!(
                text.split(',').map(|n| n.trim()).filter(|n| !n.is_empty()).collect::<Vec<_>>()
            )),
            _ => Ok(json!(text)),
        }
    }

    fn grants(&self) -> Vec<String> {
        self.data
            .as_ref()
            .and_then(|d| d.get("terminal.sandbox_grants").as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    }

    /// What the user did to a control. Every change of a setting is made here.
    pub fn press(&mut self, row: &str, press: Press, window: &mut Window, cx: &mut Context<Self>) {
        self.open_select = None;
        if self.section.is_reference() {
            return self.press_reference(row, press, window, cx);
        }
        match (row, press) {
            ("import.threads", Press::Button(_)) => self.open_import(cx),
            ("native.notifications", Press::Toggle(on)) => {
                self.native.notifications = on;
                cx.emit(SettingsEvent::Notifications(on));
                self.saved(row, "", cx);
            }
            ("native.taskbar_count", Press::Toggle(on)) => {
                self.native.taskbar_count = on;
                cx.emit(SettingsEvent::TaskbarCount(on));
                self.saved(row, "", cx);
            }
            ("native.tabs", Press::Toggle(on)) => {
                self.native.tabs = on;
                cx.emit(SettingsEvent::Tabs(on));
                self.saved(row, "", cx);
            }
            ("text.ui" | "text.chat" | "text.code", Press::Button(step)) => {
                // A pixel smaller or larger, held at the size's bounds (the button is disabled
                // there too).
                let Some(&(_, kind, ..)) = pages::TEXT_ROWS.iter().find(|r| r.0 == row) else {
                    return;
                };
                let now = self.native.text.get(kind);
                let size = match step.as_str() {
                    "down" => now.saturating_sub(1),
                    "up" => now + 1,
                    _ => return,
                };
                let text = self.native.text.with(kind, size);
                if text != self.native.text {
                    self.native.text = text;
                    cx.emit(SettingsEvent::Text(text));
                    self.saved(row, "", cx);
                }
            }
            ("text.reset", Press::Button(_)) => {
                let text = self.native.text.reset_sizes();
                if text != self.native.text {
                    self.native.text = text;
                    cx.emit(SettingsEvent::Text(text));
                    self.saved(row, "", cx);
                }
            }
            ("usage.metric", Press::Pick(key)) => {
                self.usage.metric = Some(usage::Metric::from_key(&key));
                cx.notify();
            }
            ("text.density", Press::Pick(key)) => {
                use crate::design::tokens::scale::Density;
                self.native.text.density = if key == "compact" { Density::Compact } else { Density::Comfortable };
                cx.emit(SettingsEvent::Text(self.native.text));
                self.saved(row, "", cx);
            }
            ("native.editor", Press::Pick(key)) => {
                let kept = self.native.editor.command().to_string();
                match Editor::from_key(&key, &kept) {
                    Some(Editor::Custom(command)) if command.is_empty() => {
                        // Waits for a command: nothing changes until one is valid.
                        self.native.editor = Editor::Custom(String::new());
                        cx.notify();
                    }
                    Some(editor) => {
                        self.native.editor = editor.clone();
                        cx.emit(SettingsEvent::Editor(editor));
                        self.saved(row, "", cx);
                    }
                    None => self.failed(row, "That is not an editor.", cx),
                }
            }
            ("native.editor.command", Press::Text(text)) => {
                // Looking the program up reads the disk (every PATH folder, maybe a network
                // one): off the UI thread.
                self.rows.insert(row.to_string(), RowState::Saving);
                cx.notify();
                let row = row.to_string();
                let typed = text.clone();
                cx.spawn(async move |this, cx| {
                    let checked = cx
                        .background_spawn(async move {
                            let path_var = std::env::var_os("PATH").unwrap_or_default();
                            let find = |name: &str| crate::panel::data::find_on_path(&path_var, name);
                            editor::check_custom(&typed, &find)
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| match checked {
                        Ok(_) => {
                            let editor = Editor::Custom(text.trim().to_string());
                            this.native.editor = editor.clone();
                            if let Some(f) = this.fields.get_mut(&row) {
                                f.committed = text.clone();
                            }
                            cx.emit(SettingsEvent::Editor(editor));
                            this.saved(&row, "", cx);
                        }
                        Err(why) => this.failed(&row, why, cx),
                    });
                })
                .detach();
            }
            ("theme.mode", Press::Pick(mode)) => {
                let theme = match mode.as_str() {
                    "light" => Some(pages::LIGHT_THEME.to_string()),
                    "dark" => Some(pages::DARK_THEME.to_string()),
                    _ => None,
                };
                self.native.theme = theme.clone();
                cx.emit(SettingsEvent::Theme(theme));
                self.saved(row, "", cx);
            }
            ("theme.pick", Press::Pick(name)) => {
                self.native.theme = Some(name.clone());
                cx.emit(SettingsEvent::Theme(Some(name)));
                self.saved(row, "", cx);
            }
            ("theme.folder", Press::Button(_)) => self.open_folder(Folder::Themes, cx),
            ("group:endpoints", Press::Button(_)) => self.open_form("", window, cx),
            ("form.discover", Press::Toggle(on)) => {
                self.draft_discover = on;
                cx.notify();
            }
            ("form.test", Press::Button(_)) => self.test_form(cx),
            ("form.actions", Press::Button(button)) => match button.as_str() {
                "save" => self.save_form(cx),
                _ => self.close_form_and_notify(cx),
            },
            ("model.default", Press::Pick(value)) => match pages::split_model(&value) {
                Some((provider, model)) => {
                    self.write(row, Op::DefaultModel { provider, model }, Then::Nothing, cx)
                }
                None => self.failed(row, "Choose a model.", cx),
            },
            ("vision.add", Press::Pick(value)) => match pages::split_model(&value) {
                Some((provider, model)) => self.write(
                    row,
                    Op::ModelVision {
                        provider,
                        model,
                        vision: Some(true),
                    },
                    Then::Nothing,
                    cx,
                ),
                None => self.failed(row, "Choose a model.", cx),
            },
            // A row to type the model's window into; nothing is written until one is typed.
            ("ctx.add", Press::Pick(value)) => match pages::split_model(&value) {
                Some(picked) => {
                    if !self.context_added.contains(&picked) {
                        self.context_added.push(picked);
                    }
                    cx.notify();
                }
                None => self.failed(row, "Choose a model.", cx),
            },
            ("aux.reset", Press::Button(_)) => self.write(row, Op::ResetAux, Then::Nothing, cx),
            ("fb.add", Press::Button(button)) => self.fallbacks(row, &button, cx),
            ("maint.schedule", Press::Toggle(on)) => {
                self.write(row, Op::CuratorPaused(!on), Then::Nothing, cx)
            }
            ("maint.run", Press::Button(_)) => self.write(row, Op::RunCurator, Then::Nothing, cx),
            // CP10.6: every step is a press; the model does the work (it outlives this screen).
            ("about.update", Press::Button(button)) => self.update_press(&button, row, cx),
            ("data.open", Press::Button(button)) => match button.as_str() {
                "open" => self.open_folder(Folder::Data, cx),
                _ => {
                    let path = self.data.as_ref().map(|d| d.data_dir.clone()).unwrap_or_default();
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(path));
                    self.saved(row, "Copied.", cx);
                }
            },
            ("data.export", Press::Button(_)) => self.pick_export_folder(cx),
            ("about.notices", Press::Button(_)) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(pages::NOTICES.to_string()));
                self.saved(row, "Copied.", cx);
            }
            ("grant.add", Press::Text(path)) => {
                let mut grants = self.grants();
                grants.push(path.trim().to_string());
                self.write(
                    row,
                    Op::Config { key: "terminal.sandbox_grants".into(), value: json!(grants) },
                    Then::ClearField,
                    cx,
                );
            }
            (id, press) => self.press_dynamic(id, press, window, cx),
        }
    }

    /// The rows whose id carries a name or an index.
    fn press_dynamic(&mut self, id: &str, press: Press, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = id.strip_prefix("cfg:") {
            let value = match press {
                Press::Toggle(on) => Ok(Value::Bool(on)),
                Press::Pick(text) => Ok(json!(text)),
                Press::Text(text) => Self::config_value(key, &text),
                Press::Button(_) => return,
            };
            match value {
                Ok(value) => self.config_op(id, key, value, cx),
                Err(why) => self.failed(id, why, cx),
            }
        } else if let Some(endpoint) = id.strip_prefix("ep:") {
            let Press::Button(button) = press else { return };
            match button.as_str() {
                "default" => self.write(id, Op::ActivateEndpoint(endpoint.to_string()), Then::Nothing, cx),
                "edit" => {
                    if self.draft.as_ref().is_some_and(|d| d.id == endpoint) {
                        self.close_form_and_notify(cx);
                    } else {
                        self.open_form(endpoint, window, cx);
                    }
                }
                "delete" => {
                    let name = self
                        .data
                        .as_ref()
                        .and_then(|d| d.endpoints.iter().find(|e| e.id == endpoint))
                        .map(|e| e.name.clone())
                        .unwrap_or_default();
                    self.confirm = Some(Confirm {
                        title: format!("Remove {name}?"),
                        detail: "The endpoint and its stored API key are removed. Threads that use it keep their history but cannot send until you pick another model.".into(),
                        accept: "Remove".into(),
                        danger: true,
                        row: id.to_string(),
                        op: Some(Op::DeleteEndpoint(endpoint.to_string())),
                    });
                    cx.notify();
                }
                _ => {}
            }
        } else if let Some(endpoint) = id.strip_prefix("limit:") {
            let Press::Text(text) = press else { return };
            let text = text.trim();
            let limit = if text.is_empty() {
                Ok(None)
            } else {
                text.parse::<u32>().ok().filter(|n| *n > 0).map(Some).ok_or("Enter a whole number above 0, or leave it empty.")
            };
            match limit {
                Ok(limit) => self.write(id, Op::EndpointLimit { id: endpoint.to_string(), limit }, Then::Nothing, cx),
                Err(why) => self.failed(id, why, cx),
            }
        } else if id.starts_with("ctx.") {
            let Press::Text(text) = press else { return };
            let Some((provider, model)) = self.context_target(id) else {
                return;
            };
            match parse_window(&text) {
                Ok(tokens) => self.write(
                    id,
                    Op::ModelContext {
                        provider,
                        model,
                        tokens,
                    },
                    Then::Nothing,
                    cx,
                ),
                Err(why) => self.failed(id, why, cx),
            }
        } else if let Some(at) = id
            .strip_prefix("vision.")
            .and_then(|n| n.parse::<usize>().ok())
        {
            let Press::Pick(value) = press else { return };
            let shown = self.data.as_ref().and_then(|d| d.vision.get(at));
            let Some((provider, model)) = shown.map(|v| (v.provider.clone(), v.model.clone()))
            else {
                return;
            };
            let vision = match value.as_str() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            };
            let op = Op::ModelVision {
                provider,
                model,
                vision,
            };
            self.write(id, op, Then::Nothing, cx);
        } else if matches!(id, "subagents.model" | "subagents.effort") {
            let Press::Pick(value) = press else { return };
            let Some(data) = self.data.as_ref() else { return };
            let effort = Some(data.text("subagents.effort")).filter(|e| !e.is_empty());
            let pick = if id == "subagents.effort" {
                Some(athena_core::ModelPick {
                    provider: data.text("subagents.provider"),
                    model: data.text("subagents.model"),
                    effort: Some(value).filter(|e| !e.is_empty()),
                })
            } else if value == pages::SAME_MODEL {
                None
            } else {
                match pages::split_model(&value) {
                    Some((provider, model)) => Some(athena_core::ModelPick { provider, model, effort }),
                    None => return self.failed(id, "Choose a model.", cx),
                }
            };
            self.write(id, Op::SubagentModel(pick), Then::Nothing, cx);
        } else if let Some(rest) = id.strip_prefix("aux.") {
            let (slot, effort_row) = match rest.strip_suffix(".effort") {
                Some(slot) => (slot, true),
                None => (rest, false),
            };
            let Press::Pick(value) = press else { return };
            let current = self
                .data
                .as_ref()
                .and_then(|d| d.aux.tasks.iter().find(|t| t.slot == slot))
                .map(|t| (t.provider.clone(), t.model.clone(), t.effort.clone()));
            let Some((provider, model, effort)) = current else { return };
            let op = if effort_row {
                Op::AssignAux {
                    task: slot.to_string(),
                    provider,
                    model,
                    effort: Some(value).filter(|v| !v.is_empty()),
                }
            } else if value == "auto" {
                Op::AssignAux { task: slot.to_string(), provider: "auto".into(), model: String::new(), effort: None }
            } else {
                match pages::split_model(&value) {
                    Some((provider, model)) => Op::AssignAux { task: slot.to_string(), provider, model, effort },
                    None => return self.failed(id, "Choose a model.", cx),
                }
            };
            self.write(id, op, Then::Nothing, cx);
        } else if let Some(at) = id.strip_prefix("fb.").and_then(|n| n.parse::<usize>().ok()) {
            let Press::Pick(value) = press else { return };
            let mut chain = self.chain();
            match (pages::split_model(&value), chain.get_mut(at)) {
                (Some(entry), Some(slot)) => {
                    *slot = entry;
                    self.write(id, Op::Fallbacks(chain), Then::Nothing, cx);
                }
                _ => self.failed(id, "Choose a model.", cx),
            }
        } else if let Some(name) = id.strip_prefix("tool:") {
            if let Press::Toggle(on) = press {
                self.write(id, Op::Toolset { name: name.to_string(), enabled: on }, Then::Nothing, cx);
            }
        } else if let Some(at) = id.strip_prefix("grant.").and_then(|n| n.parse::<usize>().ok()) {
            let mut grants = self.grants();
            if at < grants.len() {
                grants.remove(at);
                self.write(
                    id,
                    Op::Config { key: "terminal.sandbox_grants".into(), value: json!(grants) },
                    Then::Nothing,
                    cx,
                );
            }
        } else if let Some(at) = id.strip_prefix("allow.").and_then(|n| n.parse::<usize>().ok()) {
            let key = self.data.as_ref().and_then(|d| d.allowlist.get(at).cloned());
            // The exact entry is named in the question and carried by the operation, so a list
            // that changed in between cannot revoke another one.
            if let Some(key) = key {
                self.confirm = Some(Confirm {
                    title: "Stop always allowing this command?".into(),
                    detail: format!("\"{key}\": from the next command on, it is asked about again (or follows the approval mode)."),
                    accept: "Revoke".into(),
                    danger: false,
                    row: id.to_string(),
                    op: Some(Op::ForgetAllowed(key)),
                });
                cx.notify();
            }
        } else if let Some(thread) = id.strip_prefix("arch:") {
            let Press::Button(button) = press else { return };
            if button == "restore" {
                self.write(id, Op::Unarchive(thread.to_string()), Then::Nothing, cx);
            } else {
                let title = self
                    .data
                    .as_ref()
                    .and_then(|d| d.archived.iter().find(|a| a.id == thread))
                    .map(|a| a.title.clone())
                    .unwrap_or_default();
                self.confirm = Some(Confirm {
                    title: format!("Delete \"{title}\"?"),
                    detail: "The thread and all its messages are deleted for good. This cannot be undone.".into(),
                    accept: "Delete".into(),
                    danger: true,
                    row: id.to_string(),
                    op: Some(Op::DeleteArchived(thread.to_string())),
                });
                cx.notify();
            }
        }
    }

    /// The endpoint and model of Context window row `id` (`ctx.<hash>`), among the rows shown.
    fn context_target(&self, id: &str) -> Option<(String, String)> {
        let data = self.data.as_ref()?;
        pages::context_models(data, &self.context_added)
            .into_iter()
            .find(|(provider, model, ..)| pages::context_row_id(provider, model) == id)
            .map(|(provider, model, ..)| (provider, model))
    }

    /// The fallback chain as it is, for editing.
    fn chain(&self) -> Vec<(String, String)> {
        self.data
            .as_ref()
            .map(|d| d.fallbacks.iter().map(|f| (f.provider.clone(), f.model.clone())).collect())
            .unwrap_or_default()
    }

    fn fallbacks(&mut self, row: &str, button: &str, cx: &mut Context<Self>) {
        let mut chain = self.chain();
        if button == "clear" {
            chain.clear();
        } else {
            let main = self.data.as_ref().map(|d| (d.current.provider.clone(), d.current.model.clone()));
            let next = self.models.iter().find(|m| {
                let entry = (m.provider.clone(), m.model.clone());
                Some(&entry) != main.as_ref() && !chain.contains(&entry)
            });
            match next {
                Some(m) => chain.push((m.provider.clone(), m.model.clone())),
                None => return self.failed(row, "There is no other model to add.", cx),
            }
        }
        self.write(row, Op::Fallbacks(chain), Then::Nothing, cx);
    }

    /// The question's answer: do it.
    pub fn accept_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.confirm.take() else {
            return;
        };
        match c.op {
            Some(op) => {
                let then = match &op {
                    Op::MemoryDelete(_) => Then::Notice("Memory deleted"),
                    Op::StagedDiscard { .. } => Then::Notice("Change discarded"),
                    Op::StagedDiscardAll(_) => Then::Notice("Changes discarded"),
                    _ => Then::Nothing,
                };
                self.write(&c.row, op, then, cx);
            }
            None if c.row == "about.update" => {
                self.app.update(cx, |app, cx| app.install_update(cx));
            }
            None => {
                self.close_form();
                self.close_editor();
                cx.emit(SettingsEvent::Close);
            }
        }
    }

    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }

    /// A press in About's Updates row: check, download, or (after a second question) install.
    fn update_press(&mut self, button: &str, row: &str, cx: &mut Context<Self>) {
        match button {
            "check" => self.app.update(cx, |app, cx| app.check_for_updates(cx)),
            "download" => self.app.update(cx, |app, cx| app.download_update(cx)),
            "install" => {
                let version = match self.app.read(cx).update() {
                    crate::model::update::UpdateState::Ready { release, .. } => release.version.clone(),
                    _ => return,
                };
                self.confirm = Some(Confirm {
                    title: format!("Install {version} and restart?"),
                    detail: "Athena closes, the installer replaces its files, and you start it again from the last page of the installer. Your threads, settings and keys are not touched. Anything running in a thread stops; save what you are doing first.".into(),
                    accept: "Install and restart".into(),
                    danger: false,
                    row: row.to_string(),
                    op: None,
                });
                cx.notify();
            }
            _ => {}
        }
    }

    fn open_folder(&mut self, which: Folder, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { api.open_folder(which) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = done {
                    this.notice(Kind::Error, "Could not open the folder", &why, cx);
                }
            });
        })
        .detach();
    }

    fn pick_export_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Export threads here".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.export_to(folder, cx));
            }
        })
        .detach();
    }

    /// Saves every thread as Markdown in `folder`.
    pub fn export_to(&mut self, folder: std::path::PathBuf, cx: &mut Context<Self>) {
        self.write("data.export", Op::ExportAll(folder), Then::Nothing, cx);
    }

    /// A folder picked for a path field (Browse).
    pub fn browse(&mut self, id: &str, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder".into()),
        });
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.pending_text = Some((id, folder.display().to_string(), true));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // --- the endpoint form --------------------------------------------------------------------

    /// Opens the form for endpoint `id` (empty: a new one).
    pub fn open_form(&mut self, id: &str, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_endpoint(id, cx);
    }

    /// [`Self::open_form`] where there is no window (the first read of the welcome page).
    fn open_new_endpoint(&mut self, id: &str, cx: &mut Context<Self>) {
        self.drop_form_fields();
        let found = self.data.as_ref().and_then(|d| d.endpoints.iter().find(|e| e.id == id)).cloned();
        let initial = match &found {
            Some(e) => EndpointForm {
                id: e.id.clone(),
                name: e.name.clone(),
                base_url: e.base_url.clone(),
                model: e.model.clone(),
                discover_models: e.discover_models,
                context_length: e.context_length.map(|n| n as u64),
                daily_limit: e.daily_request_limit,
                api_key: None,
                make_default: false,
            },
            None => EndpointForm { discover_models: true, ..EndpointForm::default() },
        };
        self.draft_discover = initial.discover_models;
        self.draft = Some(Draft {
            id: id.to_string(),
            key_preview: found.and_then(|e| e.api_key_preview),
            initial,
            test: TestState::Idle,
        });
        cx.notify();
    }

    fn drop_form_fields(&mut self) {
        self.fields.retain(|id, _| !id.starts_with("form."));
        self.rows.retain(|id, _| !id.starts_with("form."));
    }

    fn close_form(&mut self) {
        self.draft = None;
        self.drop_form_fields();
    }

    fn close_form_and_notify(&mut self, cx: &mut Context<Self>) {
        self.close_form();
        cx.notify();
    }

    /// The form as typed, or why it cannot be sent.
    pub(crate) fn form_values(&self, cx: &App) -> Result<EndpointForm, String> {
        let draft = self.draft.as_ref().ok_or("There is no form.")?;
        let number = |id: &str, what: &str| -> Result<Option<u64>, String> {
            let text = self.text_of(id, cx);
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse::<u64>().map(Some).map_err(|_| format!("{what} is a whole number."))
        };
        let key = self.text_of("form.key", cx);
        Ok(EndpointForm {
            id: draft.id.clone(),
            name: self.text_of("form.name", cx),
            base_url: self.text_of("form.url", cx),
            model: self.text_of("form.model", cx),
            discover_models: self.draft_discover,
            context_length: number("form.context", "The context window")?,
            daily_limit: number("form.limit", "The daily request limit")?
                .map(|n| u32::try_from(n).map_err(|_| "The daily request limit is too large.".to_string()))
                .transpose()?,
            api_key: Some(key).filter(|k| !k.trim().is_empty()),
            make_default: false,
        })
    }

    fn save_form(&mut self, cx: &mut Context<Self>) {
        match self.form_values(cx) {
            Ok(mut form) => {
                // The first endpoint of the welcome page is the one new threads use.
                form.make_default =
                    self.welcome && self.data.as_ref().is_some_and(|d| d.endpoints.is_empty());
                self.write("form.actions", Op::SaveEndpoint(form), Then::CloseForm, cx)
            }
            Err(why) => self.failed("form.actions", why, cx),
        }
    }

    fn test_form(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(draft)) = (self.api.clone(), self.draft.clone()) else {
            return;
        };
        let url = self.text_of("form.url", cx);
        let key = Some(self.text_of("form.key", cx)).filter(|k| !k.trim().is_empty());
        if let Some(d) = &mut self.draft {
            d.test = TestState::Running;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let id = draft.id.clone();
            let found = cx
                .background_spawn(async move { api.test_endpoint(&id, &url, key.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(d) = &mut this.draft {
                    d.test = match found {
                        Ok(t) => TestState::Done(api::Tested {
                            message: redact::shown(&t.message),
                            url: redact::shown(&t.url),
                            ..t
                        }),
                        Err(why) => TestState::Refused(redact::shown(&why)),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Applies what [`Self::browse`] and a cleared field left for the next frame (they need a
    /// window to set an input's text).
    pub(crate) fn apply_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.pending_clear.take()
            && let Some(f) = self.fields.get(&id)
        {
            f.state.set_value("", window, cx);
        }
        if let Some((id, text, commit)) = self.pending_text.take() {
            if self.fields.contains_key(&id) {
                self.type_into(&id, &text, window, cx);
                if commit {
                    self.field_done(&id, window, cx);
                }
            } else {
                // The field is made by the next frame; try again then.
                self.pending_text = Some((id, text, commit));
            }
        }
    }

    /// Gives the screen what the core would have said, without reading (the gallery's stories and
    /// the snapshot harness draw a frame twice and must not wait for a background read).
    pub fn show_data(&mut self, data: Data, models: Vec<ModelOpt>, cx: &mut Context<Self>) {
        // The read the screen began with would put its own data over this one.
        self.reads += 1;
        self.data = Some(data);
        self.load = Load::Ready;
        self.models = models;
        self.models_loaded = true;
        cx.notify();
    }

    /// Types `text` into field `id` at the next frame that has it, without saving (a story's
    /// "unsaved" state).
    pub fn preset_text(&mut self, id: &str, text: &str) {
        self.pending_text = Some((id.to_string(), text.to_string(), false));
    }

    /// Shows what a row last did (a story's "saved" and "error" states).
    pub fn preset_state(&mut self, id: &str, state: RowState) {
        self.rows.insert(id.to_string(), state);
    }

    /// Asks the question `confirm` (a story's confirmation).
    pub fn preset_confirm(&mut self, confirm: Confirm) {
        self.confirm = Some(confirm);
    }

    /// The control spec of row `id` on the shown page (tests).
    pub fn control_of(&self, id: &str, cx: &App) -> Option<Control> {
        self.groups(self.section, cx)
            .iter()
            .flat_map(|g| g.all_rows().into_iter().cloned().collect::<Vec<RowSpec>>())
            .find(|r| r.id == id)
            .map(|r| r.control)
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a Context window field holds: empty is Auto (`None`); a whole number may be typed with
/// thousands separators ("131,072", "131 072", "131_072"). The bounds are the core's.
fn parse_window(text: &str) -> Result<Option<u64>, String> {
    let digits: String = text
        .trim()
        .chars()
        .filter(|c| !matches!(c, ',' | '_' | ' ' | '.' | '\u{a0}' | '\u{202f}'))
        .collect();
    if digits.is_empty() {
        return Ok(None);
    }
    digits
        .parse::<u64>()
        .map(Some)
        .map_err(|_| athena_core::endpoints::window_refused_text())
}

#[cfg(test)]
mod window_tests {
    use super::parse_window;

    #[test]
    fn a_window_may_be_typed_with_separators_and_empty_is_auto() {
        assert_eq!(parse_window(""), Ok(None));
        assert_eq!(parse_window("  "), Ok(None));
        assert_eq!(parse_window("131072"), Ok(Some(131_072)));
        assert_eq!(parse_window("131,072"), Ok(Some(131_072)));
        assert_eq!(parse_window(" 131 072 "), Ok(Some(131_072)));
        assert!(parse_window("128k").is_err());
        assert!(parse_window("-5").is_err());
    }
}
