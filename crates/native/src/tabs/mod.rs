//! Session tabs (CP11.5): open threads as tabs in a bar over the thread, as Zed's pane tab bar,
//! when Settings ▸ General ▸ "Show threads as tabs" is on. Off by default; with it off nothing
//! here runs and the app is as it was (no bar, no tab keys, a double click in the sidebar
//! renames).
//!
//! | module | what |
//! |---|---|
//! | `model` | the tabs, the preview tab, pins, the most recent order, closed tabs, back and forward, with no GPUI |
//! | `bar` | the bar's elements: back and forward, the tabs scrolling sideways, `+`; the right-click menu |
//!
//! The workspace owns the [`Tabs`] (kept in `native-ui.json`), follows the app model's open thread
//! into them and does what the bar and the keys ask ([`crate::workspace::Workspace`]).
//!
//! **Keys** (Zed's `default-windows.json`): `Ctrl+Tab` and `Ctrl+Shift+Tab` walk the tabs in the
//! most recent order, `Ctrl+W` closes the tab, `Ctrl+Shift+T` reopens the last closed one (all
//! four in [`crate::keymap::COMMANDS`]), and `Alt+2` to `Alt+9` show the second to the ninth tab
//! (here, [`KEYS`]). `Alt+1` is not taken: it is "Show project files" (JetBrains' key, CP8.2), so
//! the first tab has no `Alt` key. In a terminal the four commands' keys and `Alt+2` to `Alt+9`
//! go to the shell, and `Ctrl+Shift+T` stays the terminal's "New terminal".
//!
//! t3code: none (t3code has no tabs; Zed's `workspace` `pane.rs` and `ui` `tab.rs` / `tab_bar.rs`
//! were read for the behaviour and the sizes, not copied: they are GPL).

pub mod bar;
pub mod model;
#[cfg(test)]
mod tests;

use gpui_kit::{Action, App, KeyBinding};
use serde::Deserialize;

pub use model::{Tab, Tabs};

/// `Alt+N`: show the tab at `index` (from 0).
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = tabs, no_json)]
pub struct ActivateTab {
    pub index: usize,
}

/// The `Alt` keys, with the tab each shows (`Alt+2` the second). `Alt+1` is the app's "Show
/// project files" and is not taken over.
pub const KEYS: [(&str, usize); 8] = [
    ("alt-2", 1),
    ("alt-3", 2),
    ("alt-4", 3),
    ("alt-5", 4),
    ("alt-6", 5),
    ("alt-7", 6),
    ("alt-8", 7),
    ("alt-9", 8),
];

/// Registers the `Alt` keys (global: they work wherever the focus is, as the commands' keys; the
/// workspace answers them only while tabs are on).
pub fn bind(cx: &mut App) {
    cx.bind_keys(
        KEYS.iter()
            .map(|(keys, index)| KeyBinding::new(keys, ActivateTab { index: *index }, None)),
    );
}
