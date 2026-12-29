//! `native-ui.json`: the native app's remembered layout, in the data folder beside `sessions.db`
//! (AGENTS.md ground rule 4: a side file, never the store's schema). Window position and size,
//! whether it was maximised, the sidebar and right panel (open or not, and their
//! sizes), the height of the diff tab's file list, the theme, and (Phase 3) the sidebar list's
//! closed folders and project colours. Later phases add per-thread drafts here, and CP11.5 the
//! session tabs: `thread_tabs` (the Settings switch, off by default) and `tabs` (the open tabs in
//! their order, pins and the preview, and the active one; [`crate::tabs::Tabs`]).
//!
//! Reading never fails: a missing file, a file that is not JSON, or a value out of range gives the
//! defaults for what is wrong (a bad width does not reset the window position). Writing is atomic
//! (a temporary file renamed over the old one) so a crash cannot leave half a file. The app
//! writes it debounced ([`SAVE_AFTER`]) when something changed.
//!
//! t3code keeps the same things in the browser's local storage (`chat_thread_sidebar_width` in
//! `threadSidebarWidth.ts`, `rightPanelStore.ts`, `uiStateStore.ts`); the defaults and limits here
//! are its numbers (sidebar 256 px, 208 to 640 here; right panel 42vw capped 360 to 560).

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::design::tokens::scale::Kind;
use crate::thread::composer::data::{Drafts, ModelMemory};

/// How long after the last change the file is written.
pub const SAVE_AFTER: Duration = Duration::from_millis(500);

/// The file's name in the data folder.
pub const FILE: &str = "native-ui.json";

/// Sidebar width limits and default, in logical pixels.
pub mod sidebar {
    /// Default (`THREAD_SIDEBAR_DEFAULT_WIDTH`, 16 rem).
    pub const DEFAULT: f32 = 256.;
    /// Narrowest (13 rem).
    pub const MIN: f32 = 208.;
    /// Widest.
    pub const MAX: f32 = 640.;
}

/// Right panel width limits and default.
pub mod right_panel {
    /// Default.
    pub const DEFAULT: f32 = 420.;
    /// Narrowest.
    pub const MIN: f32 = 280.;
    /// Widest.
    pub const MAX: f32 = 720.;
}

/// The smallest window (logical pixels): the sidebar's minimum plus the middle's 320.
pub const MIN_WINDOW: (f32, f32) = (640., 480.);

/// The window as it was left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// Left edge, logical pixels, screen coordinates.
    pub x: Option<f32>,
    /// Top edge.
    pub y: Option<f32>,
    /// Width of the restored (not maximised) window.
    pub width: f32,
    /// Height of the restored window.
    pub height: f32,
    /// Whether it was maximised.
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: 1280.,
            height: 820.,
            maximized: false,
        }
    }
}

impl WindowState {
    /// Whether a position was saved (otherwise the window is centred).
    pub fn has_position(&self) -> bool {
        self.x.is_some() && self.y.is_some()
    }
}

/// A side region: whether it is open and its size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneState {
    /// Open or collapsed.
    pub open: bool,
    /// Width when open.
    pub size: f32,
}

/// Everything remembered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    /// The window.
    pub window: WindowState,
    /// The left sidebar (open by default).
    pub sidebar: PaneState,
    /// The right panel (closed by default).
    pub right_panel: PaneState,
    /// The first-run welcome page was passed (`onboarding.rs`).
    pub welcome_done: bool,
    /// The theme's name (`None`: follow the system's light or dark).
    pub theme: Option<String>,
    /// The sidebar's list: the folders the user closed and the projects' colours (Phase 3).
    pub sidebar_list: crate::sidebar::data::Prefs,
    /// The composer's unsent text per thread (Phase 5): bounded, see [`Drafts`].
    pub drafts: Drafts,
    /// The favourite and recently picked models, on top of every model list (CP12.9).
    pub models: ModelMemory,
    /// Flash the taskbar and show a Windows notification when a thread waits for an answer while
    /// the window is not where the user looks (CP5.3), and a notification when a turn finishes or
    /// fails while the window is not in front (0.5.2). Settings ▸ General ▸ Notifications.
    pub notifications: bool,
    /// The number of threads that need the user on the taskbar icon (Settings ▸ General ▸ "Show a
    /// count on the taskbar icon", CP11.16); on by default.
    pub taskbar_count: bool,
    /// The editor "open in editor" starts (Settings ▸ General, CP7.1).
    pub editor: crate::settings::editor::Editor,
    /// The thread details card (the box at the top right of the thread, CP8.2): `Some(false)`
    /// when the user hid it with the title bar's toggle; anything else leaves it to the width
    /// (shown when there is room beside the message lane, CP8.2.5; a card forced on over the
    /// text, which CP8.2 allowed, is gone, so an old `Some(true)` means the same as `None`).
    pub details: Option<bool>,
    /// The text sizes and density (Settings > Appearance, CP8.9; pixels since v0.5.1).
    pub text: TextPrefs,
    /// The settings section the user left open (its slug): the settings open there again.
    pub settings_section: Option<String>,
    /// The Files tab shows dot-files and ignored entries too (its "Show hidden and ignored
    /// files" button, CP10.11 and CP11.9); off by default.
    pub show_hidden: bool,
    /// The folder of its project each thread's Files tab was left on, where that is not the
    /// one it starts on (CP11.15).
    pub panel_folders: crate::panel::folders::Choices,
    /// The same for the Diff tab, where that is not the folder the agent works in (v0.5.16).
    pub diff_folders: crate::panel::folders::Choices,
    /// Open threads as tabs over the thread (Settings ▸ General ▸ "Show threads as tabs",
    /// CP11.5); off by default.
    pub thread_tabs: bool,
    /// The open tabs, their order, pins, the preview tab and the active one (kept while tabs are
    /// off too, so switching them on again brings them back).
    pub tabs: crate::tabs::Tabs,
    /// The wrap switch of a code block was turned off: its long lines are scrolled to sideways
    /// (CP12.12). Code wraps by default.
    pub code_unwrapped: bool,
    /// The wrap switch of a command's or a tool's output was turned on (CP12.12); by default a
    /// long line of output is cut.
    pub output_wrapped: bool,
}

/// The text sizes (pixels of each kind's body text, [`crate::design::tokens::scale`]) and the
/// density the user chose (Settings ▸ Appearance, `Ctrl+=` / `Ctrl+-` / `Ctrl+0`).
///
/// Stored as `{"ui_px": 14, "chat_px": 14, "code_px": 13, "density": "comfortable"}`. Until
/// v0.5.1 the file held two percentages (`{"ui": 125, "code": 90}`); such a file is read as the
/// sizes they gave ([`legacy_size`]): the interface's percentage of 14 px for the interface and the
/// conversation (which it scaled then), the code's of 13 px for code. The next write stores pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredText")]
pub struct TextPrefs {
    /// The interface's text.
    #[serde(rename = "ui_px")]
    pub ui: u32,
    /// The conversation: messages and the composer.
    #[serde(rename = "chat_px")]
    pub chat: u32,
    /// Code, paths and command output.
    #[serde(rename = "code_px")]
    pub code: u32,
    pub density: crate::design::tokens::scale::Density,
}

/// `text` as the file may hold it: the pixel sizes, or the percentages of the builds before
/// v0.5.1, or both (the sizes win).
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredText {
    ui_px: Option<u32>,
    chat_px: Option<u32>,
    code_px: Option<u32>,
    /// Before v0.5.1: the interface's percentage (90, 100, 110, 125 or 140).
    ui: Option<u32>,
    /// Before v0.5.1: code's percentage.
    code: Option<u32>,
    density: crate::design::tokens::scale::Density,
}

/// The percentages the settings offered before v0.5.1.
const LEGACY_STEPS: [u32; 5] = [90, 100, 110, 125, 140];

/// The size in pixels an old percentage of `kind` drew with: its nearest step (the old reading
/// did the same) of the kind's default, rounded, within the kind's bounds.
pub fn legacy_size(kind: Kind, percent: u32) -> u32 {
    let step = LEGACY_STEPS
        .iter()
        .copied()
        .min_by_key(|s| s.abs_diff(percent))
        .unwrap_or(100);
    kind.clamp((kind.bounds().default as f32 * step as f32 / 100.).round() as u32)
}

impl From<StoredText> for TextPrefs {
    fn from(stored: StoredText) -> Self {
        let defaults = Self::default();
        let legacy = |percent: Option<u32>, kind| percent.map(|p| legacy_size(kind, p));
        Self {
            ui: stored.ui_px.or(legacy(stored.ui, Kind::Ui)).unwrap_or(defaults.ui),
            chat: stored
                .chat_px
                .or(legacy(stored.ui, Kind::Chat))
                .unwrap_or(defaults.chat),
            code: stored
                .code_px
                .or(legacy(stored.code, Kind::Code))
                .unwrap_or(defaults.code),
            density: stored.density,
        }
        .sanitized()
    }
}

impl Default for TextPrefs {
    fn default() -> Self {
        Self {
            ui: Kind::Ui.bounds().default,
            chat: Kind::Chat.bounds().default,
            code: Kind::Code.bounds().default,
            density: Default::default(),
        }
    }
}

impl TextPrefs {
    /// Keeps each size within its bounds (a hand-edited file can hold anything).
    pub fn sanitized(mut self) -> Self {
        self.ui = Kind::Ui.clamp(self.ui);
        self.chat = Kind::Chat.clamp(self.chat);
        self.code = Kind::Code.clamp(self.code);
        self
    }

    /// The size of `kind`.
    pub fn get(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Ui => self.ui,
            Kind::Chat => self.chat,
            Kind::Code => self.code,
        }
    }

    /// These sizes with `kind` at `size` (kept within its bounds).
    pub fn with(mut self, kind: Kind, size: u32) -> Self {
        let size = kind.clamp(size);
        match kind {
            Kind::Ui => self.ui = size,
            Kind::Chat => self.chat = size,
            Kind::Code => self.code = size,
        }
        self
    }

    /// Every size `delta` pixels larger (or smaller), each held at its bounds (`Ctrl+=`,
    /// `Ctrl+-`): a size at its bound stays while the others go on moving, as in Zed.
    pub fn stepped(self, delta: i32) -> Self {
        Kind::ALL.into_iter().fold(self, |prefs, kind| {
            let size = (prefs.get(kind) as i32 + delta).max(0) as u32;
            prefs.with(kind, size)
        })
    }

    /// The default sizes, the density kept (`Ctrl+0`, the settings' Reset).
    pub fn reset_sizes(self) -> Self {
        Self {
            density: self.density,
            ..Self::default()
        }
    }

    /// Makes these the sizes the design layer draws with.
    pub fn apply(&self) {
        crate::design::tokens::scale::set(self.ui, self.chat, self.code, self.density);
    }
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            window: WindowState::default(),
            sidebar: PaneState {
                open: true,
                size: sidebar::DEFAULT,
            },
            right_panel: PaneState {
                open: false,
                size: right_panel::DEFAULT,
            },
            theme: None,
            sidebar_list: Default::default(),
            drafts: Drafts::default(),
            models: ModelMemory::default(),
            notifications: true,
            taskbar_count: true,
            editor: Default::default(),
            welcome_done: false,
            details: None,
            text: TextPrefs::default(),
            settings_section: None,
            show_hidden: false,
            panel_folders: Default::default(),
            diff_folders: Default::default(),
            thread_tabs: false,
            tabs: Default::default(),
            code_unwrapped: false,
            output_wrapped: false,
        }
    }
}

// A pane missing a field takes the field's default from the pane's own kind, so each pane has its
// own default through `UiState`; `PaneState::default` is only for `#[serde(default)]` itself.
impl Default for PaneState {
    fn default() -> Self {
        Self {
            open: false,
            size: 0.,
        }
    }
}

fn clamp_size(size: f32, min: f32, max: f32, default: f32) -> f32 {
    if size.is_finite() {
        size.clamp(min, max)
    } else {
        default
    }
}

impl UiState {
    /// Where the file is in `data_dir`.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(FILE)
    }

    /// Puts every value in its range (a hand-edited or old file can hold anything).
    pub fn sanitized(mut self) -> Self {
        let w = &mut self.window;
        w.width = clamp_size(w.width, MIN_WINDOW.0, 16_000., 1280.);
        w.height = clamp_size(w.height, MIN_WINDOW.1, 16_000., 820.);
        let sane = |v: Option<f32>| v.filter(|v| v.is_finite() && v.abs() < 64_000.);
        match (sane(w.x), sane(w.y)) {
            (Some(x), Some(y)) => (w.x, w.y) = (Some(x), Some(y)),
            _ => (w.x, w.y) = (None, None),
        }
        // A pane that is "missing" in the file has size 0: not a real size, so the default.
        let fix = |pane: &mut PaneState, min, max, default| {
            pane.size = if pane.size == 0. {
                default
            } else {
                clamp_size(pane.size, min, max, default)
            };
        };
        fix(
            &mut self.sidebar,
            sidebar::MIN,
            sidebar::MAX,
            sidebar::DEFAULT,
        );
        fix(
            &mut self.right_panel,
            right_panel::MIN,
            right_panel::MAX,
            right_panel::DEFAULT,
        );
        self
    }

    /// Reads `<data_dir>/native-ui.json`. Missing or unreadable gives the defaults; a file whose
    /// top level is not an object too; fields of the wrong type fall back one by one (each part of
    /// the file is read on its own, so a bad `sidebar` does not reset the `window`).
    pub fn load(data_dir: &Path) -> Self {
        let defaults = Self::default();
        let Ok(bytes) = std::fs::read(Self::path(data_dir)) else {
            return defaults;
        };
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!("{FILE} is not valid JSON, using defaults: {error}");
                return defaults;
            }
        };
        let Some(object) = value.as_object() else {
            tracing::warn!("{FILE} is not an object, using defaults");
            return defaults;
        };
        let part = |name: &str| object.get(name).cloned();
        let read = |name: &str, default: &PaneState| -> PaneState {
            let mut pane = *default;
            if let Some(Value::Object(fields)) = part(name) {
                if let Some(open) = fields.get("open").and_then(Value::as_bool) {
                    pane.open = open;
                }
                if let Some(size) = fields.get("size").and_then(Value::as_f64) {
                    pane.size = size as f32;
                }
            }
            pane
        };
        let window = part("window")
            .and_then(|v| serde_json::from_value::<WindowState>(v).ok())
            .unwrap_or(defaults.window);
        Self {
            window,
            sidebar: read("sidebar", &defaults.sidebar),
            right_panel: read("right_panel", &defaults.right_panel),
            theme: part("theme").and_then(|v| v.as_str().map(str::to_string)),
            sidebar_list: part("sidebar_list")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            drafts: part("drafts")
                .map(|v| Drafts::from_json(&v))
                .unwrap_or_default(),
            models: part("models")
                .and_then(|v| serde_json::from_value::<ModelMemory>(v).ok())
                .unwrap_or_default()
                .sanitized(),
            notifications: part("notifications")
                .and_then(|v| v.as_bool())
                .unwrap_or(defaults.notifications),
            taskbar_count: part("taskbar_count")
                .and_then(|v| v.as_bool())
                .unwrap_or(defaults.taskbar_count),
            editor: part("editor")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            welcome_done: part("welcome_done")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            details: part("details").and_then(|v| v.as_bool()),
            // `TextPrefs` reads the percentages of the builds before v0.5.1 too.
            text: part("text")
                .and_then(|v| serde_json::from_value::<TextPrefs>(v).ok())
                .unwrap_or_default(),
            settings_section: part("settings_section").and_then(|v| v.as_str().map(str::to_string)),
            show_hidden: part("show_hidden")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            panel_folders: part("panel_folders")
                .map(|v| crate::panel::folders::Choices::from_json(&v))
                .unwrap_or_default(),
            diff_folders: part("diff_folders")
                .map(|v| crate::panel::folders::Choices::from_json(&v))
                .unwrap_or_default(),
            thread_tabs: part("thread_tabs")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            tabs: part("tabs")
                .and_then(|v| serde_json::from_value::<crate::tabs::Tabs>(v).ok())
                .unwrap_or_default()
                .sanitized(),
            code_unwrapped: part("code_unwrapped")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            output_wrapped: part("output_wrapped")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        }
        .sanitized()
    }

    /// Writes the file (atomically).
    pub fn save(&self, data_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let path = Self::path(data_dir);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)
    }
}

#[cfg(test)]
mod tests {
    use athena_testdir::tempdir;

    use super::*;

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let dir = tempdir().unwrap();
        let state = UiState::load(dir.path());
        assert_eq!(state, UiState::default().sanitized());
        assert!(state.sidebar.open && !state.right_panel.open);
        assert!(!state.window.has_position());
    }

    #[test]
    fn favourite_and_recent_models_are_kept() {
        let dir = tempdir().unwrap();
        let mut state = UiState::default();
        state.models.toggle_favourite("or", "a/b");
        state.models.used("local", "c");
        state.save(dir.path()).unwrap();
        assert_eq!(UiState::load(dir.path()).models, state.models);
        // Not an object: none, and the rest of the file is read.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"models":[1],"show_hidden":true}"#,
        )
        .unwrap();
        let loaded = UiState::load(dir.path());
        assert!(loaded.show_hidden && loaded.models == Default::default());
    }

    #[test]
    fn the_panels_folder_per_thread_is_kept() {
        let dir = tempdir().unwrap();
        assert_eq!(UiState::load(dir.path()).panel_folders.get("t1"), None);
        let mut state = UiState::default();
        state.panel_folders.set("t1", Some(r"C:\work\web"));
        state.save(dir.path()).unwrap();
        let loaded = UiState::load(dir.path());
        assert_eq!(loaded.panel_folders.get("t1"), Some(r"C:\work\web"));
        // Not a list: none, and the rest of the file is read.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"panel_folders":7,"show_hidden":true}"#,
        )
        .unwrap();
        let loaded = UiState::load(dir.path());
        assert!(loaded.show_hidden && loaded.panel_folders.get("t1").is_none());
    }

    #[test]
    fn show_hidden_files_is_kept_and_off_by_default() {
        let dir = tempdir().unwrap();
        assert!(!UiState::load(dir.path()).show_hidden);
        let mut state = UiState::default();
        state.show_hidden = true;
        state.save(dir.path()).unwrap();
        assert!(UiState::load(dir.path()).show_hidden);
        // Not a boolean: off, and the rest of the file is read.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"show_hidden":"yes","sidebar":{"open":false,"size":300}}"#,
        )
        .unwrap();
        let loaded = UiState::load(dir.path());
        assert!(!loaded.show_hidden && !loaded.sidebar.open);
    }

    #[test]
    fn the_tabs_are_off_by_default_and_kept_with_their_order() {
        let dir = tempdir().unwrap();
        let state = UiState::load(dir.path());
        assert!(!state.thread_tabs && state.tabs.open().is_empty());
        let mut state = UiState::default();
        state.thread_tabs = true;
        state.tabs.show("t2", true);
        state.tabs.show("t1", true);
        state.tabs.set_pinned("t1", true);
        state.tabs.show("t4", false);
        state.save(dir.path()).unwrap();
        let loaded = UiState::load(dir.path());
        assert!(loaded.thread_tabs);
        assert_eq!(loaded.tabs.open(), state.tabs.open());
        assert_eq!(loaded.tabs.active(), Some("t4"));
        // Not what it should be: tabs off and none open, and the rest of the file is read.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"thread_tabs":1,"tabs":{"open":"t1"},"sidebar":{"open":false,"size":300}}"#,
        )
        .unwrap();
        let loaded = UiState::load(dir.path());
        assert!(!loaded.thread_tabs && loaded.tabs.open().is_empty() && !loaded.sidebar.open);
    }

    #[test]
    fn the_diff_tabs_folders_are_kept_apart_from_the_files_tabs() {
        let dir = tempdir().unwrap();
        let mut state = UiState::default();
        state.panel_folders.set("t1", Some("C:/w/web"));
        state.diff_folders.set("t1", Some("C:/w/api"));
        state.save(dir.path()).unwrap();
        let loaded = UiState::load(dir.path());
        assert_eq!(loaded.panel_folders.get("t1"), Some("C:/w/web"));
        assert_eq!(loaded.diff_folders.get("t1"), Some("C:/w/api"));
        // What a build before v0.5.16 kept (the list's height) is passed over.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"diff_list": 300, "show_hidden": true}"#,
        )
        .unwrap();
        let loaded = UiState::load(dir.path());
        assert!(loaded.show_hidden);
        assert_eq!(loaded.diff_folders, Default::default());
    }

    #[test]
    fn what_is_saved_is_what_is_loaded() {
        let dir = tempdir().unwrap();
        let mut state = UiState::default();
        state.window = WindowState {
            x: Some(120.),
            y: Some(80.),
            width: 1500.,
            height: 900.,
            maximized: true,
        };
        state.sidebar = PaneState {
            open: false,
            size: 300.,
        };
        state.right_panel = PaneState {
            open: true,
            size: 500.,
        };
        state.theme = Some("One Dark".into());
        state.save(dir.path()).unwrap();
        assert_eq!(UiState::load(dir.path()), state);
        // No temporary file is left behind.
        assert!(!dir.path().join("native-ui.json.tmp").exists());
    }

    /// CP11.6: a file written before the terminal pane was removed, with the drawer open, loads:
    /// the entry is dropped (here and at the next save) and every other setting is kept.
    #[test]
    fn an_old_file_with_the_terminal_drawer_open_keeps_everything_else() {
        let dir = tempdir().unwrap();
        let mut state = UiState::default();
        state.sidebar = PaneState {
            open: false,
            size: 300.,
        };
        state.right_panel = PaneState {
            open: true,
            size: 500.,
        };
        state.theme = Some("One Dark".into());
        state.welcome_done = true;
        state.notifications = false;
        state.taskbar_count = false;
        state.text.code = 15;
        state.settings_section = Some("usage".into());
        state.thread_tabs = true;
        state.tabs.show("t1", true);
        state.show_hidden = true;
        state.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(UiState::path(dir.path())).unwrap();
        let mut old: Value = serde_json::from_str(&text).unwrap();
        old["drawer"] = serde_json::json!({"open": true, "size": 300});
        std::fs::write(UiState::path(dir.path()), old.to_string()).unwrap();

        let loaded = UiState::load(dir.path());
        assert_eq!(loaded, state);
        loaded.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(UiState::path(dir.path())).unwrap();
        assert!(!text.contains("drawer"), "{text}");
        assert_eq!(UiState::load(dir.path()), state);
    }

    #[test]
    fn a_window_without_a_position_round_trips() {
        let dir = tempdir().unwrap();
        UiState::default().save(dir.path()).unwrap();
        assert!(!UiState::load(dir.path()).window.has_position());
    }

    #[test]
    fn a_malformed_file_gives_the_defaults() {
        let dir = tempdir().unwrap();
        for bad in ["", "not json", "[1,2]", "{\"window\": ", "\u{0}\u{1}"] {
            std::fs::write(UiState::path(dir.path()), bad).unwrap();
            assert_eq!(
                UiState::load(dir.path()),
                UiState::default().sanitized(),
                "{bad:?}"
            );
        }
        std::fs::write(UiState::path(dir.path()), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(UiState::load(dir.path()), UiState::default().sanitized());
    }

    #[test]
    fn one_bad_part_does_not_reset_the_rest() {
        let dir = tempdir().unwrap();
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"window":{"x":10,"y":20,"width":1000,"height":700,"maximized":false},
                "sidebar":{"open":false,"size":"wide"},
                "right_panel":7,
                "theme":42}"#,
        )
        .unwrap();
        let state = UiState::load(dir.path());
        assert_eq!(state.window.width, 1000.);
        assert!(state.window.has_position());
        // The sidebar's size was the wrong type: its default, but `open` was read.
        assert_eq!(
            state.sidebar,
            PaneState {
                open: false,
                size: sidebar::DEFAULT
            }
        );
        assert_eq!(state.right_panel, UiState::default().right_panel);
        assert_eq!(state.theme, None);
    }

    #[test]
    fn values_out_of_range_are_clamped() {
        let dir = tempdir().unwrap();
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"window":{"x":1e30,"y":0,"width":3,"height":99999999},
                "sidebar":{"open":true,"size":5},
                "right_panel":{"open":true,"size":99999}}"#,
        )
        .unwrap();
        let state = UiState::load(dir.path());
        assert!(
            !state.window.has_position(),
            "an absurd position is dropped"
        );
        assert_eq!(state.window.width, MIN_WINDOW.0);
        assert_eq!(state.window.height, 16_000.);
        assert_eq!(state.sidebar.size, sidebar::MIN);
        assert_eq!(state.right_panel.size, right_panel::MAX);
    }

    #[test]
    fn a_byte_order_mark_is_ignored() {
        let dir = tempdir().unwrap();
        std::fs::write(
            UiState::path(dir.path()),
            "\u{feff}{\"sidebar\":{\"open\":false,\"size\":300}}",
        )
        .unwrap();
        assert_eq!(
            UiState::load(dir.path()).sidebar,
            PaneState {
                open: false,
                size: 300.
            }
        );
    }

    /// v0.5.1: a file from before keeps the size the user saw. The old percentages become the
    /// pixels they drew with: the interface's for the interface and the conversation (which it
    /// scaled), code's for code; the density stays; the file is written back in pixels.
    #[test]
    fn old_percentages_become_the_sizes_they_drew_with() {
        use crate::design::tokens::scale::Density;
        let dir = tempdir().unwrap();
        let cases = [
            (r#"{"ui":100,"code":100,"density":"comfortable"}"#, (14, 14, 13), Density::Comfortable),
            (r#"{"ui":90,"code":90}"#, (13, 13, 12), Density::Comfortable),
            (r#"{"ui":110,"code":110,"density":"compact"}"#, (15, 15, 14), Density::Compact),
            (r#"{"ui":125,"code":90}"#, (18, 18, 12), Density::Comfortable),
            (r#"{"ui":140,"code":140}"#, (20, 20, 18), Density::Comfortable),
            // A hand-edited percentage goes to its nearest step first, as the old reading did.
            (r#"{"ui":131,"code":3}"#, (18, 18, 12), Density::Comfortable),
        ];
        for (text, (ui, chat, code), density) in cases {
            std::fs::write(UiState::path(dir.path()), format!(r#"{{"text":{text}}}"#)).unwrap();
            let loaded = UiState::load(dir.path());
            let want = TextPrefs { ui, chat, code, density };
            assert_eq!(loaded.text, want, "{text}");
            // Written back as pixels, and read back the same.
            loaded.save(dir.path()).unwrap();
            let saved: Value =
                serde_json::from_str(&std::fs::read_to_string(UiState::path(dir.path())).unwrap())
                    .unwrap();
            assert_eq!(saved["text"]["ui_px"], ui, "{text}");
            assert_eq!(saved["text"]["chat_px"], chat, "{text}");
            assert_eq!(saved["text"]["code_px"], code, "{text}");
            assert!(saved["text"].get("ui").is_none(), "no percentage is written: {text}");
            assert_eq!(UiState::load(dir.path()).text, want, "{text}");
        }
    }

    #[test]
    fn pixel_sizes_round_trip_and_are_kept_within_bounds() {
        let dir = tempdir().unwrap();
        let mut state = UiState::default();
        state.text = TextPrefs {
            ui: 16,
            chat: 19,
            code: 11,
            density: crate::design::tokens::scale::Density::Compact,
        };
        state.save(dir.path()).unwrap();
        assert_eq!(UiState::load(dir.path()).text, state.text);
        // Pixels win over a percentage left beside them; out of range is held at the bounds; a
        // missing size is its default.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"text":{"ui_px":15,"ui":140,"chat_px":400,"code_px":0}}"#,
        )
        .unwrap();
        let text = UiState::load(dir.path()).text;
        assert_eq!((text.ui, text.chat, text.code), (15, 24, 10));
        std::fs::write(UiState::path(dir.path()), r#"{"text":{"chat_px":17}}"#).unwrap();
        let text = UiState::load(dir.path()).text;
        assert_eq!((text.ui, text.chat, text.code), (14, 17, 13));
        // A text part of the wrong shape gives the defaults, the rest of the file is kept.
        std::fs::write(
            UiState::path(dir.path()),
            r#"{"text":{"ui_px":"big"},"sidebar":{"open":false,"size":300}}"#,
        )
        .unwrap();
        let loaded = UiState::load(dir.path());
        assert_eq!(loaded.text, TextPrefs::default());
        assert!(!loaded.sidebar.open);
    }

    /// `Ctrl+=` / `Ctrl+-` move every size by a pixel, each held at its own bounds; `Ctrl+0`
    /// puts the defaults back and keeps the density.
    #[test]
    fn stepping_moves_every_size_and_stops_at_each_bound() {
        use crate::design::tokens::scale::{Density, Kind};
        let start = TextPrefs::default();
        let up = start.stepped(1);
        assert_eq!((up.ui, up.chat, up.code), (15, 15, 14));
        assert_eq!(up.stepped(-1), start);
        let mut top = start;
        for _ in 0..40 {
            top = top.stepped(1);
        }
        assert_eq!(
            (top.ui, top.chat, top.code),
            (Kind::Ui.bounds().max, Kind::Chat.bounds().max, Kind::Code.bounds().max)
        );
        let mut bottom = start;
        for _ in 0..40 {
            bottom = bottom.stepped(-1);
        }
        assert_eq!(
            (bottom.ui, bottom.chat, bottom.code),
            (Kind::Ui.bounds().min, Kind::Chat.bounds().min, Kind::Code.bounds().min)
        );
        // At the code's maximum (20) the interface goes on growing.
        let near = TextPrefs { ui: 15, chat: 15, code: 20, density: Density::Compact };
        let grown = near.stepped(1);
        assert_eq!((grown.ui, grown.chat, grown.code), (16, 16, 20));
        let reset = grown.reset_sizes();
        assert_eq!((reset.ui, reset.chat, reset.code), (14, 14, 13));
        assert_eq!(reset.density, Density::Compact);
    }
}
