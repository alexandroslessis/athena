//! The engine `hermes-acp` drives: Hermes's `tui_gateway` JSON-RPC methods over the hermes-rs
//! runtime, called in this process by the ACP server (`Gateway::call`), with agent progress as
//! `event` frames on the caller's outbox (`tui_gateway/server.py`). Result shapes follow the
//! contract Hermes's frontend was generated from (`apps/shared/src/gateway-contract.openrpc.json`),
//! because the Tauri page spoke them first; the page and its socket are gone (Phase 9 CP9.1) and
//! only the methods the ACP server calls are left. A method not served answers JSON-RPC's -32601.
//!
//! Hermes: `tui_gateway/server.py`, `tui_gateway/methods_prompt.py`, `tui_gateway/methods_session.py`.
//!
//! Layout (Phase 13 CP13f). This file holds `Gateway` itself, `call` and `dispatch`, one `match`
//! over `rpc::Request` whose arms call the handlers; the handlers and the helpers they share are
//! in one file per area, all `impl Gateway`:
//!
//! | file | what |
//! |---|---|
//! | `rpc.rs` | `Request` (every served method and its params), `RpcError`, `Reply` |
//! | `sessions.rs` | create, resume, delete, rewind, `session.info` |
//! | `turn.rs` | `prompt.submit` and the turn's frames, the queue, interrupt, approvals |
//! | `slash.rs` | `commands.catalog`, `slash.exec` |
//! | `settings.rs` | `config.set`, the model picker, Settings applied to the runtime |
//! | `attachments.rs` | `image.attach_bytes` |
//! | `usage.rs` | the token usage a turn's frames carry |
//! | `rows.rs` | the data folder, the session rows and list (`session/list`) |
//!
//! To add a method: a variant in `rpc::Request` (+ its name in `rpc::SERVED`), a handler in the
//! area's file, one arm in `dispatch`.

use std::path::PathBuf;
use std::sync::Arc;

use hermes_runtime::{Runtime, TurnOptions};
use serde_json::Value;

use crate::hub::{Hub, Outbox};
use crate::providers::Settings;
use crate::transcript;

mod attachments;
mod rows;
pub mod rpc;
mod sessions;
mod settings;
mod slash;
mod turn;
mod usage;

#[cfg(test)]
use rpc::INVALID_PARAMS;
use rpc::{P, Raw, Reply, Request, RpcError};

/// What `Gateway::call` answers a client in this process (the ACP server): the code and the
/// message of an `RpcError`.
type RpcResult = Result<Value, (i64, String)>;

/// Hermes fences turn control and prompt answers by an execution generation. This backend runs
/// one agent per session in-process, so a single generation serves every turn.
pub const EXECUTION_GENERATION: u64 = 0;

pub struct Gateway {
    /// The application layer (`hermes_core`): sessions, questions, events, the side files.
    pub core: Arc<hermes_core::Core>,
    /// `core`'s runtime.
    pub runtime: Arc<Runtime>,
    data_dir: PathBuf,
    /// Which outbox follows which session; the core's events as the gateway's frames.
    hub: Arc<Hub>,
    /// Admission id → the started turn waiting for its `prompt.submit` reply to go out first.
    starts: std::sync::Mutex<std::collections::HashMap<String, tokio::sync::oneshot::Sender<()>>>,
    /// Each caller's outbox and the session it shows now (its last `session.resume` or
    /// `session.create`): opening another one is "switched away from" the first (Phase 7).
    viewing: std::sync::Mutex<Vec<(Outbox, String)>>,
}

impl Gateway {
    /// The gateway the ACP agent talks to, without the background jobs (the curator, the
    /// auto-archive sweep): the app, which may run at the same time on the same data folder,
    /// owns those.
    pub fn new_for_acp(core: Arc<hermes_core::Core>) -> Self {
        let data_dir = core.data_dir().to_path_buf();
        // Every event the core publishes reaches the caller through the hub, in order with the
        // gateway's own frames.
        let hub = Arc::new(Hub::default());
        core.listen(hub.clone());
        let gateway = Self {
            runtime: core.runtime().clone(),
            core,
            data_dir,
            hub,
            starts: Default::default(),
            viewing: Default::default(),
        };
        // The runtime keeps Settings in memory (the approval policy, the switched-off skills...):
        // they apply from the start.
        gateway.core.start(false);
        gateway
    }

    /// How a session's background review reaches its model (Phase 7, `review_schedule.rs`): the
    /// session's provider and the options a turn of it would get now (its window, effort, the
    /// auxiliary review model). Holds the gateway weakly: the runtime it is installed in is the
    /// gateway's own.
    pub fn install_review_route(this: &Arc<Self>) {
        let weak = Arc::downgrade(this);
        this.runtime
            .set_review_route(Some(Arc::new(move |id: &str| {
                let gateway = weak.upgrade()?;
                let settings = Settings::load(&gateway.data_dir);
                let provider = gateway.provider_for(id, &settings).ok()?;
                Some((provider, gateway.core.turn_options(id)))
            })));
    }

    /// Lets a started turn's events flow: they wait for the receipt of the `prompt.submit` that
    /// started them to be sent.
    fn release_admission(&self, params: &Value) {
        let Some(admission) = admission_id(params) else {
            return;
        };
        let start = self
            .starts
            .lock()
            .ok()
            .and_then(|mut s| s.remove(&admission));
        if let Some(start) = start {
            let _ = start.send(());
        }
    }

    /// One call, as the page's socket made it, for the ACP server: the answer is returned instead
    /// of sent, and a started turn's events are released at once. Events follow on `outbox`.
    pub async fn call(self: Arc<Self>, method: &str, params: Value, outbox: &Outbox) -> RpcResult {
        let result = self.clone().dispatch(method, &params, outbox).await;
        if method == "prompt.submit" {
            self.release_admission(&params);
        }
        result.map_err(RpcError::into_parts)
    }

    /// Runs `work` on a blocking thread: SQLite, file and repository work must not hold an async
    /// worker (ground rule 7; a store read also waits for the writer's pending commit). A thread
    /// that panicked or was cancelled answers as a failed request, never a panic here.
    async fn blocking<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Arc<Gateway>) -> T + Send + 'static,
    ) -> Result<T, RpcError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || work(&this))
            .await
            .map_err(|e| RpcError::server(format!("The request stopped: {e}")))
    }

    /// Answers one request: `Request::parse` names the method (a name it doesn't know is
    /// -32601, "not here") and each arm calls its handler.
    async fn dispatch(self: Arc<Self>, method: &str, params: &Value, outbox: &Outbox) -> Reply {
        let settings = Settings::load(&self.data_dir);
        match Request::parse(method, params)? {
            Request::ModelOptions(P(p)) => {
                Ok(self.model_options(&settings, p.session_id.as_deref()).await)
            }
            Request::ConfigSet(P(p)) => self.config_set(p, &settings).await,
            Request::CommandsCatalog(_) => self.commands_catalog().await,
            Request::SlashExec(P(p)) => self.slash_exec(p, &settings).await,
            Request::SessionRewind(P(Raw(p))) => self.blocking(move |g| g.rewind_turn(&p)).await?,
            Request::ImageAttachBytes(P(p)) => self.image_attach_bytes(p).await,
            Request::SessionDelete(P(p)) => self.session_delete(p).await,
            Request::SessionCreate(P(Raw(p))) => self.session_create(p, &settings, outbox).await,
            Request::SessionResume(P(Raw(p))) => self.session_resume(p, outbox, true).await,
            Request::PromptSubmit(P(Raw(p))) => self.prompt_submit(p, &settings, outbox).await,
            Request::ApprovalRespond(P(p)) => self.respond(p, "approval"),
            Request::ClarifyRespond(P(p)) => self.respond(p, "clarify"),
            Request::SessionInterrupt(P(p)) => self.session_interrupt(p),
        }
    }
}

/// The page's id for a `prompt.submit` (its admission id).
fn admission_id(params: &Value) -> Option<String> {
    params["submission_id"]
        .as_str()
        .or(params["input_id"].as_str())
        .map(str::to_string)
}

fn session_id(params: &Value) -> Result<String, RpcError> {
    params["session_id"]
        .as_str()
        .map(str::to_string)
        .ok_or(RpcError::invalid("session_id is required"))
}

#[cfg(test)]
mod tests;
