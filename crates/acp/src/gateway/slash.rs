//! Slash commands: `commands.catalog` and `slash.exec`. What the commands do is `hermes_core::commands`
//! (`Core::run_command`, over `CoreCommands`: the core's own Settings); the JSON is
//! `crate::commands`.
//! Hermes: `tui_gateway/server.py` (`slash.exec`, `command.dispatch`, `complete.*`),
//! `hermes_cli/commands.py`.

use std::sync::Arc;

use hermes_core::commands::{CommandError, CoreCommands, split_command};
use serde_json::json;

use super::Gateway;
use super::rpc::{Reply, RpcError, SlashExec};
use super::*;
use crate::commands;
use crate::providers::Settings;

impl Gateway {
    /// The skills are read from their folders: off the async workers.
    pub(super) async fn commands_catalog(self: &Arc<Self>) -> Reply {
        self.blocking(|g| commands::catalog(&g.core.commands(), |name| g.core.skill_usage(name).1))
            .await
    }

    /// One command, run by the core; a refusal keeps Hermes's wording (`command_error`).
    pub(super) async fn slash_exec(self: &Arc<Self>, p: SlashExec, settings: &Settings) -> Reply {
        // The page polls each session's goal; there are no goals here.
        if p.command
            .as_deref()
            .is_some_and(|c| c.trim_start_matches('/').starts_with("goal"))
        {
            return Ok(json!({"type": "exec", "output": ""}));
        }
        let (name, arg) = split_command(p.command.as_deref().unwrap_or_default());
        let session = session_id(&p.raw).ok();
        let env = CoreCommands::with_settings(&self.core, settings.clone());
        self.core
            .run_command(session.as_deref(), name, arg, &env)
            .await
            .map(commands::outcome)
            .map_err(command_error)
    }
}

/// A command's refusal as the page's error: Hermes's wording for "not a command here".
fn command_error(error: CommandError) -> RpcError {
    match error {
        CommandError::Invalid(text) => RpcError::invalid(text),
        CommandError::Failed(text) => RpcError::server(text),
        CommandError::NotACommand => RpcError::server("not a quick/plugin/bundle/skill command"),
    }
}
