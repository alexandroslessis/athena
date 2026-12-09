//! Session calls: create, resume, delete, rewind, and the session's `session.info`.
//! Hermes: `tui_gateway/methods_session.py`, `tui_gateway/server.py`.

use std::sync::Arc;

use serde_json::{Value, json};

use super::rpc::{Reply, RpcError, SessionRef};
use super::*;
use super::{Gateway, session_id};
use crate::hub::Outbox;
use crate::providers::Settings;

impl Gateway {
    pub(super) async fn session_delete(self: &Arc<Self>, p: SessionRef) -> Reply {
        let id = p.id()?;
        self.runtime
            .delete_session(&id)
            .await
            .map_err(RpcError::failed)?;
        self.core
            .forget_archived(&id)
            .await
            .map_err(|e| RpcError::server(format!("The request stopped: {e:#}")))?;
        Ok(json!({"deleted": id}))
    }

    /// Creating builds the system prompt (skills, memory, files) and writes the store.
    pub(super) async fn session_create(
        self: &Arc<Self>,
        params: Value,
        settings: &Settings,
        outbox: &Outbox,
    ) -> Reply {
        let (s, o) = (settings.clone(), outbox.clone());
        self.blocking(move |g| g.create_session(&params, &s, &o))
            .await?
    }

    /// Resuming loads the whole conversation. Only `session.resume` is the page showing the
    /// session (`session.history` reads it).
    pub(super) async fn session_resume(
        self: &Arc<Self>,
        params: Value,
        outbox: &Outbox,
        shown: bool,
    ) -> Reply {
        let (p, o) = (params.clone(), outbox.clone());
        let resumed = self.blocking(move |g| g.resume_session(&p, &o)).await?;
        if shown
            && resumed.is_ok()
            && let Ok(id) = session_id(&params)
        {
            self.viewing(&id, outbox);
        }
        resumed
    }
}

impl Gateway {
    /// The page on `outbox` now shows session `id`: the one it showed before was switched away
    /// from (under `idle_once` its review may run now), and `id` is active again (its review
    /// waits for the idle time). A page that only reconnects shows the same id: nothing is left.
    pub(super) fn viewing(&self, id: &str, outbox: &Outbox) {
        let left = {
            let Ok(mut viewing) = self.viewing.lock() else {
                return;
            };
            viewing.retain(|(page, _)| !page.is_closed());
            let left = match viewing
                .iter_mut()
                .find(|(page, _)| page.same_channel(outbox))
            {
                Some((_, shown)) if shown != id => Some(std::mem::replace(shown, id.to_string())),
                Some(_) => None,
                None => {
                    viewing.push((outbox.clone(), id.to_string()));
                    None
                }
            };
            // Another window that still shows it hasn't left it.
            left.filter(|left| !viewing.iter().any(|(_, shown)| shown == left))
        };
        if let Some(left) = left {
            self.runtime.note_session_left(&left);
        }
        self.runtime.note_session_viewed(id);
    }

    /// A model picked while the last turn ran, applied now that it has finished.
    pub(super) fn apply_pending_route(&self, id: &str) {
        if self.core.apply_pending_route(id) {
            self.emit(id, "session.info", self.session_info(id));
        }
    }

    /// `session.rewind` (Desktop's typed `/undo` and `/retry`, `slash-session-commands.ts`): drop
    /// the named user row and everything after it, answering with the dropped prompt, which `/undo`
    /// puts back in the composer and `/retry` sends again. `replay_only` asks for a rewind whose
    /// reply was lost; this backend answers every rewind, so there is none.
    pub(super) fn rewind_turn(&self, params: &Value) -> Reply {
        let id = session_id(params)?;
        let nothing = || json!({"session_id": id, "status": "nothing", "rewound_count": 0});
        if params["replay_only"] == true {
            return Ok(nothing());
        }
        let Some(row) = params["target_message_id"].as_u64() else {
            return Ok(nothing());
        };
        let rewound = match self.core.rewind_to_row(&id, row as usize) {
            Ok(Some(rewound)) => rewound,
            Ok(None) => return Ok(nothing()),
            Err(hermes_core::sessions::RewindError::Busy) => {
                return Err(RpcError::server("session busy"));
            }
            Err(hermes_core::sessions::RewindError::Failed(e)) => {
                return Err(RpcError::server(format!("{e:#}")));
            }
        };
        Ok(json!({
            "session_id": id,
            "status": "applied",
            "rewound_count": rewound.removed,
            "target_message": {"id": row, "content": rewound.typed},
            "revision": self.bump_revision(&id),
            "execution_generation": EXECUTION_GENERATION,
        }))
    }

    /// The session's edit counter (Hermes's CAS revision), which the page presents with each edit.
    /// (Kept by the session's actor: `PageState::revision`.)
    pub(super) fn revision(&self, id: &str) -> u64 {
        self.runtime
            .existing_session_handle(id)
            .map_or(1, |handle| handle.page().revision)
    }

    pub(super) fn bump_revision(&self, id: &str) -> u64 {
        self.runtime
            .session_handle(id)
            .ok()
            .and_then(|handle| handle.bump_revision().ok())
            .unwrap_or(1)
    }

    pub(super) fn session_info(&self, id: &str) -> Value {
        let record = self.runtime.store().session(id).ok().flatten();
        let running = self.is_live(id);
        match record {
            Some(record) => json!({
                // A pick made mid-reply shows at once; it takes effect from the next turn.
                "model": self.core.pending_route(id).map_or(record.model, |(_, model)| model),
                "provider": self.core.pending_route(id).map_or(record.provider, |(provider, _)| provider),
                "cwd": record.cwd,
                // The git identity a move recorded; the sidebar groups by the repo root.
                "git_branch": self.core.workspaces().identity(id).and_then(|(branch, _)| branch),
                "git_repo_root": self.core.workspaces().identity(id).and_then(|(_, root)| root),
                "title": record.title.unwrap_or_default(),
                "stored_session_id": record.id,
                "running": running,
                "version": crate::VERSION,
                // The protocol this backend speaks; the page warns "out of date" without it.
                "desktop_protocol": "hermes-gateway-v1",
                "profile_name": "default",
                "reasoning_effort": self.core.effort(id),
                "revision": self.revision(id),
                "execution_generation": EXECUTION_GENERATION,
                // The queue panel's rows: prompts waiting for the running turn.
                "pending": self.pending_rows(id),
                // The status bar's numbers for a session opened before any turn of this run.
                "usage": self.usage_snapshot(id, None),
                // The status bar's approval mode (applied from an event naming its profile).
                "approval_mode": self.core.config().value("approvals.mode"),
            }),
            None => json!({"stored_session_id": id, "running": running}),
        }
    }

    pub(super) fn create_session(
        &self,
        params: &Value,
        settings: &Settings,
        outbox: &Outbox,
    ) -> Reply {
        let provider_id = params["provider"]
            .as_str()
            .map(str::to_string)
            .or_else(|| settings.active().map(|p| p.id.clone()))
            .ok_or(RpcError::server("No provider is configured"))?;
        let provider = settings
            .provider(&provider_id)
            .ok_or(RpcError::server(format!("Unknown provider {provider_id}")))?;
        let model = params["model"]
            .as_str()
            .map(str::to_string)
            .or_else(|| settings.model.clone())
            .ok_or(RpcError::server("No model is chosen"))?;
        let cwd = params["cwd"]
            .as_str()
            .filter(|c| !c.is_empty())
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("C:/"));
        // A branch the page builds itself: the messages it starts with, and its parent.
        let seeded: Vec<hermes_llm::conversation::message::Message> = params["messages"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let text = row["content"].as_str().filter(|t| !t.trim().is_empty())?;
                        let message = match row["role"].as_str() {
                            Some("assistant") => {
                                hermes_llm::conversation::message::Message::assistant()
                                    .with_text(text)
                            }
                            _ => hermes_llm::conversation::message::Message::user().with_text(text),
                        };
                        Some(message.with_generated_id_if_missing())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (record, seeded) = self
            .core
            .create_session(hermes_core::NewSession {
                provider: provider.runtime(),
                model,
                cwd,
                title: params["title"].as_str().map(str::to_string),
                seeded,
                parent: params["parent_session_id"].as_str().map(str::to_string),
            })
            .map_err(|e| RpcError::server(format!("{e:#}")))?;
        self.viewing(&record.id, outbox);
        self.subscribe(&record.id, outbox);
        Ok(json!({
            "session_id": record.id,
            "stored_session_id": record.id,
            "message_count": seeded.len(),
            "messages": transcript::messages(&seeded, &record.provider, &record.model),
            "info": self.session_info(&record.id),
            "revision": self.revision(&record.id),
            "execution_generation": EXECUTION_GENERATION,
        }))
    }

    pub(super) fn resume_session(&self, params: &Value, outbox: &Outbox) -> Reply {
        let id = session_id(params)?;
        // Hermes's wording: the page drops an id it doesn't know to a fresh draft.
        let record = self
            .runtime
            .store()
            .session(&id)
            .ok()
            .flatten()
            .ok_or(RpcError::server(format!("Session not found: {id}")))?;
        let messages = self.runtime.messages(&id).map_err(|e| {
            tracing::warn!("resuming {id}: {e:#}");
            RpcError::server(format!("{e:#}"))
        })?;
        let transcript = transcript::messages(&messages, &record.provider, &record.model);
        self.subscribe(&id, outbox);
        Ok(json!({
            "session_id": id,
            "stored_session_id": id,
            "message_count": transcript.len(),
            "count": transcript.len(),
            "messages": transcript,
            "info": self.session_info(&id),
            "running": self.runtime.is_running(&id),
            // Questions still waiting: the page shows their cards again.
            "prompts": crate::hub::open_payloads(&self.core.open_questions(&id)),
            // The page's edit and turn-control fences.
            "revision": self.revision(&id),
            "execution_generation": EXECUTION_GENERATION,
            // Prompts still queued behind the running turn (the queue panel).
            "pending_submissions": self
                .pending_rows(&id)
                .into_iter()
                .map(|mut row| {
                    row["user"] = row["text"].clone();
                    row
                })
                .collect::<Vec<_>>(),
        }))
    }
}
