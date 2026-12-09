//! The session rows and list the ACP server's `session/list` reads (`/api/profiles/sessions`
//! when the Tauri page read it: `PaginatedSessions`), and the data folder. Hermes:
//! `hermes_cli/web_server.py`.

use serde_json::{Value, json};

use super::*;

/// A query parameter, percent-decoded (`+` is a space).
fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    query?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (key == name).then(|| hermes_core::files::percent_decode(value))
    })
}

impl Gateway {
    /// The app's data folder.
    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    /// One session as the sidebar lists it (`SessionInfo`). `message_count` must be true: the page
    /// treats a resume that returns no messages for a row it counted as a lost transcript.
    pub(super) fn session_row(&self, s: &hermes_core::SessionSummary) -> Value {
        let record = &s.record;
        json!({
            "id": record.id,
            "title": record.title,
            "cwd": record.cwd,
            "model": record.model,
            "source": "desktop",
            "preview": record.title,
            "started_at": record.created_at as f64 / 1000.,
            "last_active": record.updated_at as f64 / 1000.,
            "ended_at": null,
            "message_count": s.message_count,
            "input_tokens": 0,
            "output_tokens": 0,
            "is_active": s.running,
            "pinned": record.pinned,
            "archived": s.archived,
            "profile": "default",
            // The git identity a move recorded (the sidebar groups by the repo root); a session
            // that never moved carries none and groups by its cwd.
            "git_branch": s.git_branch,
            "git_repo_root": s.git_repo_root,
            // A branch is listed under the session it came from.
            "parent_session_id": s.parent,
        })
    }

    /// The session list (`PaginatedSessions`): `limit`, `offset` and `archived`
    /// (`exclude`, the default; `only`; `include`) from `query`.
    pub fn session_list(&self, query: Option<&str>) -> Value {
        let param = |name: &str| query_param(query, name).and_then(|v| v.parse::<usize>().ok());
        let limit = param("limit").unwrap_or(50);
        let offset = param("offset").unwrap_or(0);
        // `archived=exclude` (the sidebar, default), `only` (Settings ▸ Sessions), `include`.
        let filter = crate::archive::Filter::parse(query_param(query, "archived").as_deref());
        let all = self.core.sessions(filter);
        let sessions: Vec<Value> = all
            .iter()
            .skip(offset)
            .take(limit)
            .map(|s| self.session_row(s))
            .collect();
        json!({
            "sessions": sessions,
            "total": all.len(),
            "limit": limit,
            "offset": offset,
            "profile_totals": {"default": all.len()},
        })
    }
}
