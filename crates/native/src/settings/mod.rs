//! The settings screen (CP7.1): a left list of sections (with a search box) and a scrolling page
//! of rows, each a label, a description and one control, in the main area of the window (not a
//! modal; Escape or the back button closes it). Opened from the sidebar footer, the palette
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
//! - CP7.2 and CP7.3 plug in by giving a [`Section`] with `is_built()` a page; until then their
//!   entries (Memory, Skills, Staging, Usage) say which checkpoint brings them.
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
pub mod pages;
pub mod redact;
pub mod render;
pub mod schema;
pub mod spec;

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    PathPromptOptions, ScrollHandle, Subscription, Window, actions, assets::IconName,
    component::input::{InputEvent, InputState},
};
use serde_json::{Value, json};

pub use api::{Op, SettingsApi};
use api::{Data, EndpointForm, Folder};
use editor::Editor;
use pages::{Ctx, Draft, ModelOpt, Native, ScanState, TestState, ThemeInfo};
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
    Staging,
    /// CP7.3.
    Usage,
}

impl Section {
    pub const ALL: [Section; 16] = [
        Section::General,
        Section::Appearance,
        Section::Providers,
        Section::Models,
        Section::Budget,
        Section::Tools,
        Section::Sandbox,
        Section::Keybindings,
        Section::Archived,
        Section::Maintenance,
        Section::Data,
        Section::About,
        Section::Memory,
        Section::Skills,
        Section::Staging,
        Section::Usage,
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
            Section::Staging => "Staging",
            Section::Usage => "Usage",
        }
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
            Section::Staging => "staging",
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
            Section::Staging => IconName::Inbox,
            Section::Usage => IconName::ChartColumn,
        }
    }

    /// Whether it has a page. The last four are other checkpoints' screens (reserved here).
    pub fn is_built(self) -> bool {
        !matches!(
            self,
            Section::Memory | Section::Skills | Section::Staging | Section::Usage
        )
    }

    /// Which checkpoint brings a section that is not built.
    pub fn arrives_in(self) -> &'static str {
        match self {
            Section::Usage => "CP7.3",
            _ => "CP7.2",
        }
    }

    /// The nav group: 0 the settings, 1 the Hermes screens.
    pub fn group(self) -> usize {
        usize::from(!matches!(
            self,
            Section::General
                | Section::Appearance
                | Section::Providers
                | Section::Models
                | Section::Budget
                | Section::Tools
                | Section::Sandbox
                | Section::Keybindings
                | Section::Archived
                | Section::Maintenance
                | Section::Data
                | Section::About
        ))
    }
}

/// What the view tells the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent {
    /// Back to the thread.
    Close,
    Notice(ToastSpec),
    /// Notifications switched on or off (`native-ui.json`).
    Notifications(bool),
    /// The editor "open in editor" starts.
    Editor(Editor),
    /// The theme picked; `None` follows the system.
    Theme(Option<String>),
}

impl EventEmitter<SettingsEvent> for SettingsView {}

/// Where the read of the core stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    Loading,
    Ready,
    Failed(String),
}

/// A text field of the page.
pub(crate) struct Field {
    pub state: Entity<InputState>,
    /// What the core had when the text was last set from it: the text is "unsaved" while it
    /// differs.
    pub committed: String,
    pub auto: bool,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    Nothing,
    CloseForm,
    ClearField,
    ScanAgain,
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
    pub(crate) native: Native,
    pub(crate) rows: HashMap<String, RowState>,
    pub(crate) fields: HashMap<String, Field>,
    pub(crate) open_select: Option<String>,
    pub(crate) draft: Option<Draft>,
    /// The discover switch of the endpoint form (not a text field).
    pub(crate) draft_discover: bool,
    pub(crate) confirm: Option<Confirm>,
    pub(crate) models: Vec<ModelOpt>,
    pub(crate) models_loaded: bool,
    /// The models were asked for (once per opening of the screen).
    models_asked: bool,
    /// Why the endpoints' models could not be listed.
    pub(crate) models_error: Option<String>,
    pub(crate) scan: ScanState,
    pub(crate) query: Entity<InputState>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) hit: usize,
    /// The row a search result named: scrolled to and outlined once.
    pub(crate) target: Option<String>,
    pub(crate) scroll_to: Option<usize>,
    /// The width the frame gives the screen.
    pub(crate) width: f32,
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
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let subs = vec![
            cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => this.search_changed(cx),
                InputEvent::PressEnter { .. } => this.open_hit(cx),
                _ => {}
            }),
            // The curator's run is the app's: the page follows it.
            cx.observe(&app, |_, _, cx| cx.notify()),
        ];
        let mut view = Self {
            app,
            api,
            data: None,
            load: Load::Loading,
            reads: 0,
            section: if section.is_built() { section } else { Section::General },
            native,
            rows: HashMap::new(),
            fields: HashMap::new(),
            open_select: None,
            draft: None,
            draft_discover: true,
            confirm: None,
            models: Vec::new(),
            models_loaded: false,
            models_asked: false,
            models_error: None,
            scan: ScanState::Idle,
            query,
            hits: Vec::new(),
            hit: 0,
            target: None,
            scroll_to: None,
            width: 1100.,
            nav_open: false,
            focus: cx.focus_handle(),
            nav_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            now_ms: crate::model::system_now_ms(),
            pending_clear: None,
            pending_text: None,
            _subs: subs,
        };
        view.section = section;
        view.reload(cx);
        view
    }

    /// Opens on a section of the Hermes group too (a card's "Open memory").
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

    pub fn scan(&self) -> &ScanState {
        &self.scan
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    /// The frame tells the screen how wide it is.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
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

    pub fn focus_handle_root(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Shows a section.
    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.open_select = None;
        self.nav_open = false;
        self.scroll_to = Some(0);
        cx.notify();
    }

    /// The next (`1`) or previous (`-1`) section that has a page or a placeholder.
    pub fn step_section(&mut self, by: isize, cx: &mut Context<Self>) {
        let at = Section::ALL.iter().position(|s| *s == self.section).unwrap_or(0) as isize;
        let next = (at + by).rem_euclid(Section::ALL.len() as isize) as usize;
        self.show(Section::ALL[next], cx);
    }

    // --- reading ------------------------------------------------------------------------------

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
                        this.data = Some(data);
                        this.load = Load::Ready;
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

    /// Asks the endpoints for their models (once per opening of the screen; the network may be
    /// slow, so the pages show a note until it answers).
    pub(crate) fn load_models(&mut self, cx: &mut Context<Self>) {
        if self.models_asked || self.models_loaded {
            return;
        }
        self.models_asked = true;
        let Some(backend) = self.app.read(cx).backend() else {
            self.models_loaded = true;
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { backend.model_choices(None) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.models_loaded = true;
                match found {
                    Ok(choices) => {
                        this.models = choices
                            .entries
                            .into_iter()
                            .map(|e| ModelOpt {
                                provider: e.provider,
                                provider_name: e.provider_name,
                                model: e.model,
                            })
                            .collect();
                    }
                    // Shown under the default model's row (masked: a provider's error may quote
                    // its URL or a key).
                    Err(why) => this.models_error = Some(redact::shown(&why)),
                }
                cx.notify();
            });
        })
        .detach();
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
        let Some(data) = &self.data else {
            return Vec::new();
        };
        let themes = Self::theme_list(cx);
        let curator = self.app.read(cx).curator().clone();
        let ctx = Ctx {
            data,
            native: &self.native,
            themes: &themes,
            models: &self.models,
            models_loaded: self.models_loaded,
            models_error: self.models_error.as_deref(),
            draft: self.draft.as_ref(),
            curator: &curator,
            scan: &self.scan,
            version: env!("CARGO_PKG_VERSION"),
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
        if !words.is_empty() {
            let mut hits = Vec::new();
            for section in Section::ALL.iter().copied().filter(|s| s.is_built()) {
                for group in self.groups(section, cx) {
                    for row in group.all_rows() {
                        if !row.title.is_empty() && row.matches(&words) {
                            hits.push(Hit {
                                section,
                                row: row.id.clone(),
                                title: row.title.clone(),
                            });
                        }
                    }
                }
                // A section's own name finds the section (its first row).
                if section.label().to_lowercase().contains(&words.join(" ")) && hits.iter().all(|h| h.section != section) {
                    if let Some(first) = self.groups(section, cx).first().and_then(|g| g.rows.first()) {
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
        self.section = hit.section;
        self.target = Some(hit.row.clone());
        self.scroll_to = Some(usize::MAX);
        self.hits.clear();
        self.nav_open = false;
        cx.notify();
    }

    /// Clears the search text (Escape in the search box).
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_value("", window, cx));
        self.hits.clear();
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
    ) -> Entity<InputState> {
        if let Some(field) = self.fields.get_mut(id) {
            if field.committed != spec.value {
                let state = field.state.clone();
                let typed = state.read(cx).value().to_string();
                if typed == field.committed && spec.kind != FieldKind::Secret {
                    state.update(cx, |s, cx| s.set_value(spec.value.clone(), window, cx));
                }
                field.committed = spec.value.clone();
            }
            return field.state.clone();
        }
        let secret = spec.kind == FieldKind::Secret;
        let placeholder = spec.placeholder.clone();
        let state = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder(placeholder);
            if secret { state.masked(true) } else { state }
        });
        if !spec.value.is_empty() {
            state.update(cx, |s, cx| s.set_value(spec.value.clone(), window, cx));
        }
        let key = id.to_string();
        let sub = cx.subscribe_in(&state, window, move |this, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.field_done(&key, window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        });
        self.fields.insert(
            id.to_string(),
            Field {
                state: state.clone(),
                committed: spec.value.clone(),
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
            .map(|f| f.state.read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// Types into field `id` (tests) without saving.
    pub fn type_into(&mut self, id: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(id) {
            field.state.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
            cx.notify();
        }
    }

    /// Whether field `id` holds text the core does not have.
    pub fn is_dirty(&self, id: &str, cx: &App) -> bool {
        self.fields
            .get(id)
            .is_some_and(|f| f.auto && f.state.read(cx).value() != f.committed.as_str())
    }

    /// Enter in a field, or leaving it: an auto field with new text is saved.
    pub fn field_done(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(id) else {
            return;
        };
        if !field.auto {
            return;
        }
        let text = field.state.read(cx).value().to_string();
        if text == field.committed {
            return;
        }
        self.press(id, Press::Text(text), window, cx);
    }

    /// Puts an auto field back to what the core has (Escape).
    pub fn revert_field(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(id) {
            let committed = field.committed.clone();
            field.state.update(cx, |s, cx| s.set_value(committed, window, cx));
        }
        self.rows.remove(id);
        cx.notify();
    }

    /// The id of the focused auto field that holds unsaved text.
    fn focused_dirty(&self, window: &Window, cx: &App) -> Option<String> {
        self.fields.iter().find_map(|(id, f)| {
            (f.auto
                && f.state.read(cx).value() != f.committed.as_str()
                && f.state.read(cx).focus_handle(cx).is_focused(window))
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
        } else if self.open_select.is_some() {
            self.open_select = None;
            cx.notify();
        } else if !self.hits.is_empty() || !self.query.read(cx).value().is_empty() {
            self.clear_search(window, cx);
        } else if self.nav_open {
            self.nav_open = false;
            cx.notify();
        } else {
            self.request_close(cx);
        }
    }

    /// Closes the screen (Escape, the back button), asking first when the endpoint form holds
    /// changes that would be lost. Other text fields save when they lose the focus.
    pub fn request_close(&mut self, cx: &mut Context<Self>) {
        if self.form_dirty(cx) {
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
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { api.apply(&op) }).await;
            // What the core says is shown masked (an error may quote a URL with credentials).
            let _ = this.update(cx, |this, cx| match done {
                Ok(done) => {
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
                        Then::ScanAgain => this.scan = ScanState::Idle,
                    }
                    this.reload(cx);
                }
                Err(why) => this.failed(&row, redact::shown(&why), cx),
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
        match (row, press) {
            ("native.notifications", Press::Toggle(on)) => {
                self.native.notifications = on;
                cx.emit(SettingsEvent::Notifications(on));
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
            ("aux.reset", Press::Button(_)) => self.write(row, Op::ResetAux, Then::Nothing, cx),
            ("fb.add", Press::Button(button)) => self.fallbacks(row, &button, cx),
            ("maint.schedule", Press::Toggle(on)) => {
                self.write(row, Op::CuratorPaused(!on), Then::Nothing, cx)
            }
            ("maint.run", Press::Button(_)) => self.write(row, Op::RunCurator, Then::Nothing, cx),
            ("data.open", Press::Button(button)) => match button.as_str() {
                "open" => self.open_folder(Folder::Data, cx),
                _ => {
                    let path = self.data.as_ref().map(|d| d.data_dir.clone()).unwrap_or_default();
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(path));
                    self.saved(row, "Copied.", cx);
                }
            },
            ("data.export", Press::Button(_)) => self.pick_export_folder(cx),
            ("data.import", Press::Button(button)) => match button.as_str() {
                "scan" => self.scan_import(cx),
                _ => {
                    let new = match &self.scan {
                        ScanState::Found(f) => f.new,
                        _ => 0,
                    };
                    self.confirm = Some(Confirm {
                        title: format!("Import {new} Hermes session(s)?"),
                        detail: "They are copied here as threads that use your default endpoint and model. Hermes itself is not changed.".into(),
                        accept: "Import".into(),
                        danger: false,
                        row: row.to_string(),
                        op: Some(Op::ImportAll),
                    });
                    cx.notify();
                }
            },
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
                let then = if op == Op::ImportAll { Then::ScanAgain } else { Then::Nothing };
                self.write(&c.row, op, then, cx);
            }
            None => {
                self.close_form();
                cx.emit(SettingsEvent::Close);
            }
        }
    }

    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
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

    fn scan_import(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.scan = ScanState::Scanning;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { api.scan_import() }).await;
            let _ = this.update(cx, |this, cx| {
                this.scan = match found {
                    Ok(found) => ScanState::Found(found),
                    Err(why) => ScanState::Failed(why),
                };
                cx.notify();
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
            Ok(form) => self.write("form.actions", Op::SaveEndpoint(form), Then::CloseForm, cx),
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
            f.state.update(cx, |s, cx| s.set_value("", window, cx));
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
