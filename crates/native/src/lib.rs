//! `athena`: the native Windows UI on GPUI Kit (`docs/native-ui/`). The library
//! holds what the two binaries share: `athena` (CP0.1's spike window for now, the real app
//! from Phase 2 on) and `athena-gallery` (every component and screen as a story).
//!
//! The checking tools (CP0.2, `docs/TESTING.md` *Native UI*): [`dev`] (`.probe()` and the
//! element dump), `testing` (layout checks, in tests and with `--features dev`), and the gallery's
//! snapshot tests (`cargo test -p athena --features snapshots`).

#[cfg(test)]
mod a11y_tests;
pub mod app;
pub mod app_id;
pub mod design;
pub mod dev;
pub mod dev_send;
pub mod fake;
pub mod gallery;
#[cfg(test)]
mod keyboard_tests;
pub mod keymap;
pub mod menu;
pub mod model;
pub mod notify;
#[cfg(test)]
mod notify_tests;
#[cfg(test)]
mod new_thread_tests;
pub mod onboarding;
pub mod palette;
pub mod panel;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod scale_tests;
pub mod select;
pub mod settings;
pub mod sidebar;
pub mod spike;
pub mod tabs;
pub mod taskbar;
#[cfg(any(test, feature = "dev"))]
pub mod testing;
pub mod theme;
pub mod thread;
pub mod titlebar;
pub mod ui_state;
#[cfg(test)]
mod wording_tests;
pub mod workspace;

/// Sends `tracing` warnings and errors (a theme file skipped, fonts that failed to load) to
/// stderr. Both binaries call it first; without a subscriber those messages are lost.
pub fn log_to_stderr() {
    // Fails only when a subscriber is already set, which is fine.
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing::Level::WARN)
        .try_init();
}
