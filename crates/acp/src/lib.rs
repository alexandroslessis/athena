//! The hermes-rs agent for an editor (Zed, t3code) over the Agent Client Protocol: `hermes-acp.exe`
//! (`src/bin/hermes-acp.rs`), on stdin and stdout. See `docs/acp/`.
//!
//! The ACP server (`acp/`) drives a [`gateway::Gateway`] in this process: the JSON-RPC methods and
//! events the Tauri page used to speak (Hermes's `tui_gateway` shapes), kept here as the agent's
//! engine when the Tauri app was retired (Phase 9 CP9.1) and trimmed to what the agent calls. The
//! other modules turn `hermes_core`'s typed answers into that JSON.

pub mod acp;
pub mod attachments;
pub mod commands;
pub mod gateway;
pub mod hub;
pub mod transcript;

// Moved to `hermes_core` (CP1.1); kept under their old paths for the modules that name them.
pub use hermes_core::{archive, providers};

/// The app's version, as the gateway reports it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whether Settings' config record asks for Git Bash (`terminal.shell: "bash"`).
pub fn wants_git_bash(data_dir: &std::path::Path) -> bool {
    std::fs::read(data_dir.join("desktop-config.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|config| config["terminal"]["shell"] == "bash")
}

/// Logs a call this agent doesn't serve, once per call: one line each is enough to know what's
/// missing.
pub fn log_missing(call: &str, detail: &str) {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let first = SEEN
        .lock()
        .map(|mut seen| {
            seen.get_or_insert_with(HashSet::new)
                .insert(call.to_string())
        })
        .unwrap_or(true);
    if first {
        tracing::info!(target: "hermes_acp::missing", "{call} {detail}");
    }
}
