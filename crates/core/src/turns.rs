//! A prompt and the turn it starts: [`Core::submit`] runs the prompt now, or queues it behind the
//! session's running turn; the turn's loop streams its events ([`CoreEvent`]s), its end, its title
//! and the next queued prompt. The queue panel's operations (list, remove, the Steer switch,
//! send now, replace, redirect) are here too, and `/compact` ([`Core::compact_session`]): the
//! runtime's compression run through the same loop, so a front end shows it as a turn without
//! knowing anything new. So is the turn that background work starts in an idle thread
//! ([`Core::start_woken`], `wake.rs`).
//!
//! How a front end takes part: the events (the reply, tool calls, `TurnStarted`, `TurnEnded`,
//! `QueueChanged`, `Idle`) reach every listener. What a front end needs beyond an event (the
//! Tauri page's `session.info` and `session.usage` frames, which read the store) is a
//! [`TurnHooks`] object given with the prompt: the loop calls it on a blocking thread, in order
//! with the events, at the points where the page's frames go out. Its settings methods name the
//! provider, the turn's options and the title model (Settings stay the front end's until CP1.3
//! moves them). The native UI passes [`NoHooks`] and a resolver of its own.
//!
//! The queue is the session actor's (`PageState::queue`, a list of JSON values in the runtime):
//! each item is a [`SubmitTurn`] written with serde under the page's field names
//! (`submission_id`, `text`, `shown`, `steer`), which is what the actor looks prompts up by.
//!
//! When a queued prompt runs (CP11.13, as Zed's queue):
//!
//! - **Steer** on, and at the front: at the running turn's next step, after a batch of tool
//!   results (the runtime's `queued_steer`). Off, or behind another: as the next turn.
//! - **Send now** ([`Core::send_now`]): the running turn is stopped and the prompt starts.
//! - **Stop** ([`Core::stop`]): the queue waits, until the user sends or queues a prompt or
//!   presses "Send now" on one.
//!
//! A prompt leaves the queue in one command of the session's actor, into one of these, so it is
//! never sent twice; until then it stays there, so a turn that ends or fails loses none.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use athena_agent::events::AgentEvent;
use athena_agent::retry::RetryEvent;
use athena_runtime::session_actor::Promoted;
use athena_llm::conversation::message::{Message, MessageErrorKind};
use athena_runtime::{ProviderConfig, RuntimeEvent, TurnOptions, TurnStatus};
use athena_store::SessionRecord;
use athena_tools::checkpoints::edits::PutBack;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::Core;
use crate::cuts::{Held, same_messages};
use crate::events::CoreEvent;
use crate::stream::TurnStream;
use crate::transcript::{self, PersistedTurn};

/// How often a running turn tells the front end it is still running.
const HEARTBEAT: Duration = Duration::from_secs(5);

/// How long a prompt waits for a cut of its session to be settled (files put back take a moment).
const CUT_WAIT: Duration = Duration::from_secs(60);

/// A prompt to run in a session. Queued, it is kept as JSON under these (the page's) names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmitTurn {
    /// The front end's id for this send; one is made when `None`.
    #[serde(
        rename = "submission_id",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub admission_id: Option<String>,
    /// What the user typed.
    #[serde(default)]
    pub text: String,
    /// Images attached in the composer (paths of files already saved): their bytes go with the
    /// prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// Images as raw bytes, sent like [`Self::images`] (a retried prompt's, read back from its
    /// stored message: [`Core::retry_prompt`]). Not kept when the prompt is queued: a prompt that
    /// carries them also cuts the conversation, and a cut never queues.
    #[serde(skip)]
    pub image_data: Vec<Vec<u8>>,
    /// Restore, edit or regenerate: the session's conversation is cut before the prompt runs
    /// (refused with [`SubmitError::Busy`] while a turn runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncate: Option<Truncate>,
    /// Already on screen as the user's bubble (a redirect, a steer the turn missed): the queue
    /// panel lists no card for it.
    #[serde(default)]
    pub shown: bool,
    /// Queued: goes in at the running turn's next step instead of waiting for it to end (the
    /// queue's "Steer" switch). `None` until it is queued, when the setting
    /// `queue.steer_by_default` decides. A `/review` never does: it is a turn of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steer: Option<bool>,
    /// The front end releases the turn's events itself, once it has answered the request
    /// ([`TurnHooks::gate`]; the page's admission receipt goes out first).
    #[serde(skip)]
    pub gated: bool,
}

/// A queued prompt the user discarded ([`Core::discard_queued`]).
#[derive(Clone)]
pub struct Discarded {
    pub turn: SubmitTurn,
    /// The admission ids queued before it and after it, in their order.
    ahead: Vec<String>,
    behind: Vec<String>,
    /// The turn that ran when it was discarded (`SessionHandle::run_number`).
    run: Option<u64>,
}

/// Where a restore, edit or regenerate cuts the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Truncate {
    /// Before a stored row (the transcript's `row_id`).
    BeforeRow(usize),
    /// Before the n-th message the user typed (0-based).
    BeforeUserMessage(usize),
    /// Nothing named: no cut (the busy check still applies).
    Nothing,
}

/// What [`Core::submit`] did with a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submitted {
    /// The turn started.
    Started { admission_id: String },
    /// A turn was running: the prompt waits behind it.
    Queued { admission_id: String },
}

/// Why a prompt didn't start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitError {
    /// A cut can't wait behind the running turn: stop it and send again.
    Busy,
    /// Something in the request is wrong (an unknown session, an image that can't be read).
    Invalid(String),
    /// The turn couldn't start (no provider, the store, the runtime).
    Failed(String),
}

impl SubmitError {
    /// The error's text.
    pub fn message(&self) -> &str {
        match self {
            SubmitError::Busy => "session busy",
            SubmitError::Invalid(text) | SubmitError::Failed(text) => text,
        }
    }
}

/// How a turn ended, as the user sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    /// Stopped by the user.
    Interrupted,
    /// The provider or the runtime failed.
    Error,
}

/// A finished turn: what it said, how it ended, the rows it stored.
#[derive(Debug, Clone)]
pub struct TurnEnd {
    pub session_id: String,
    pub admission_id: String,
    /// The runtime's status (a provider error is `Completed` here, with `failure` set).
    pub status: TurnStatus,
    pub outcome: Outcome,
    /// The error text (the runtime's, or the provider's from the last message).
    pub error: Option<String>,
    /// A provider error the turn ended on, and which provider and model it was.
    pub failure: Option<(MessageErrorKind, String)>,
    pub failed_provider: String,
    pub failed_model: String,
    /// The reply (or, when nothing streamed, the account of the error).
    pub text: String,
    /// An error after some output: the output is kept.
    pub partial: bool,
    /// The rows the turn wrote.
    pub persisted: PersistedTurn,
    /// The end of a `/compact` ([`Core::compact_session`]), not of a prompt's turn: it has no reply
    /// and names no rows, and the stored conversation was rewritten.
    pub compaction: bool,
    /// The turn cut the conversation (a retry, an edited message) and ended before its prompt was
    /// stored: the conversation, and the files an edit had put back, are as they were before the
    /// cut. It names no rows.
    pub restored: bool,
    /// With `restored`: the files that did not get the agent's changes back ([`files_left`]).
    pub files_left: Vec<PathBuf>,
}

/// The settings a turn of a session runs with (the front end's Settings).
pub struct TurnSettings {
    /// The session's provider (else the default); `None` when nothing is configured.
    pub provider: Option<ProviderConfig>,
    /// Settings ▸ Models ▸ Side jobs names a title model.
    pub titles_configured: bool,
    /// The model that names a new session: the auxiliary one, else the session's own; with an
    /// effort only for the auxiliary one.
    pub title_model: Option<(ProviderConfig, String, Option<String>)>,
}

/// What a front end does at a turn's milestones besides showing events (see the module doc).
/// Every method runs on a blocking thread (it may read the store), in order with the events.
pub trait TurnHooks: Send + Sync {
    /// The provider and title model for a turn of this session.
    fn settings(&self, record: &SessionRecord) -> TurnSettings;
    /// The options every turn of the session runs with (its window, effort, side models).
    fn options(&self, session_id: &str) -> TurnOptions;
    /// The front end follows the session's events from now on.
    fn follow(&self, _session_id: &str) {}
    /// For a gated prompt: what the turn's events wait for (`None`: they go at once).
    fn gate(&self, _admission_id: &str) -> Option<oneshot::Receiver<()>> {
        None
    }
    /// The turn is about to start: called before its first tool can run, on the submitting
    /// thread (a queued prompt: on the thread that starts it). The native UI takes the working
    /// tree's state here, so the changed-files card counts only what the turn changes.
    fn starting(&self, _record: &SessionRecord) {}
    /// The turn started (after `TurnStarted`).
    fn started(&self, _session_id: &str, _provider: &str, _model: &str) {}
    /// The session's queue, title or state changed.
    fn changed(&self, _session_id: &str) {}
    /// Every few seconds while the turn runs. `last_input`: the last call's input tokens.
    fn heartbeat(&self, _session_id: &str, _last_input: Option<usize>) {}
    /// A model call reported its usage: `output_tokens` over `seconds` of generation.
    fn generated(
        &self,
        _session_id: &str,
        _output_tokens: u64,
        _seconds: f64,
        _last_input: Option<usize>,
    ) {
    }
    /// The turn ended (after `TurnEnded`).
    fn ended(&self, _end: &TurnEnd, _last_input: Option<usize>) {}
    /// A queued prompt couldn't start.
    fn queued_failed(&self, _session_id: &str, _error: &str) {}
    /// The turn and the prompts queued behind it are done (after `Idle`).
    fn idle(&self, _session_id: &str) {}
    /// Between a turn and the next queued prompt (a model picked mid-turn applies here).
    fn between_turns(&self, _session_id: &str) {}
}

/// Hooks with nothing to add, over a fixed provider and options (tests, simple front ends).
pub struct NoHooks {
    pub provider: Option<ProviderConfig>,
    pub options: TurnOptions,
}

impl TurnHooks for NoHooks {
    fn settings(&self, _record: &SessionRecord) -> TurnSettings {
        TurnSettings {
            provider: self.provider.clone(),
            titles_configured: false,
            title_model: None,
        }
    }

    fn options(&self, _session_id: &str) -> TurnOptions {
        self.options.clone()
    }
}

/// A cut of a conversation before a prompt, from before anything is changed until the prompt is
/// stored: what puts it back when the prompt's turn never gets going.
pub(crate) struct Cut {
    before: Vec<Message>,
    /// How many of them stay.
    keep: usize,
    /// The messages the cut left, as they are stored after it (`None`: not cut yet). Not a prefix
    /// of `before` when the cut took a compaction with it: that brings back what it had
    /// summarized and drops its copies.
    kept: Option<Vec<Message>>,
    /// The files an edited message's sending put back ([`Core::edit_prompt`]).
    pub(crate) files: PutBack,
    /// The same on disk, should the app close meanwhile, and the hold on the session.
    held: Held,
}

impl Cut {
    /// Nothing was changed after all.
    pub(crate) fn drop_unused(self) {
        self.held.done();
    }
}

/// What became of a cut that was to be undone.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Undone {
    /// The conversation is as it was; the files that did not get the agent's changes back.
    Back(Vec<PathBuf>),
    /// Nothing was put back: nothing was dropped, or the session went on since.
    Not,
    /// The store could not be read or written. What the cut took is still set aside, and is put
    /// back when a core starts ([`Core::start`]).
    Later,
}

/// The files that did not get the agent's changes back when a cut was undone, as a sentence.
pub fn files_left(files: &[PathBuf]) -> Option<String> {
    let names: Vec<String> = files
        .iter()
        .map(|f| athena_tools::display_path(f))
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "Not given the agent's changes back (changed by something else, or not writable): {}.",
            names.join(", ")
        )
    })
}

/// What the loop needs to title a new session after its first turn.
struct Titling {
    model: Option<(ProviderConfig, String, Option<String>)>,
    opening: String,
}

impl Core {
    /// Runs a prompt: at once, or queued behind the running turn. Blocking (store reads, a cut,
    /// the attached images): call it off the async workers.
    pub fn submit(
        self: &Arc<Self>,
        session_id: &str,
        turn: SubmitTurn,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Submitted, SubmitError> {
        if !turn.shown {
            self.user_is_back(session_id);
        }
        self.submit_as_is(session_id, turn, hooks)
    }

    /// The user sends something: a queue that waited after a Stop runs again.
    pub(crate) fn user_is_back(&self, session_id: &str) {
        if let Some(handle) = self.runtime.existing_session_handle(session_id)
            && let Err(error) = handle.resume_queue()
        {
            tracing::warn!("resuming {session_id}'s queue: {error}");
        }
    }

    /// [`Self::submit`] for a prompt the user is not sending now (a queued one's turn has come).
    fn submit_as_is(
        self: &Arc<Self>,
        session_id: &str,
        turn: SubmitTurn,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Submitted, SubmitError> {
        self.submit_with(session_id, turn, None, hooks)
    }

    /// [`Self::submit_as_is`], with the cut it is to make when that is begun already
    /// ([`Self::begin_cut`], and files put back for it): a refusal writes the agent's work back
    /// into them, as it puts back the conversation.
    pub(crate) fn submit_with(
        self: &Arc<Self>,
        session_id: &str,
        turn: SubmitTurn,
        cut: Option<Cut>,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Submitted, SubmitError> {
        let id = session_id.to_string();
        let admission_id = turn
            .admission_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        // A session the idle sweep archived is back in use: back in the sidebar too.
        self.reopened(&id);
        let mut cut = cut;
        let until = Instant::now() + CUT_WAIT;
        // From the look that finds the thread free until the turn runs (or is refused, and its cut
        // undone), no turn is started by background work.
        let _starting = loop {
            let busy =
                || self.runtime.is_running(&id) || (cut.is_none() && self.cuts.is_held(&id));
            if !busy() {
                let starting = self.starts.begin(&id);
                // The start that was waited for may have made it busy.
                if !busy() {
                    break starting;
                }
            }
            // A cut can't wait behind the turn: the front end stops it and sends again.
            if turn.truncate.is_some() {
                return Err(self.refused(&id, cut, 0, SubmitError::Busy));
            }
            // Anything else waits its turn.
            hooks.follow(&id);
            if let Some(admission_id) = self.enqueue_as(&id, turn.clone(), false, true, &*hooks) {
                return Ok(Submitted::Queued { admission_id });
            }
            // The turn ended in between: this prompt starts now. Not while a cut is being made or
            // undone, though: started then, it would be on a conversation without the messages
            // the undoing brings back, and so lose them.
            if self.cuts.is_held(&id) {
                if Instant::now() > until {
                    return Err(SubmitError::Busy);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // A cut drops rows from the store before the turn can start; should the start then be
        // refused (the provider's daily quota, another window's turn, a provider that cannot be
        // built), the conversation is put back as it was, so a refusal changes nothing (CP8.4).
        if cut.is_none()
            && let Some(at) = turn.truncate
        {
            cut = self.begin_truncate(&id, at)?;
        }
        if let Some(begun) = &mut cut
            && let Err(error) = self.make_cut(&id, begun)
        {
            return Err(self.refused(&id, cut, 0, error));
        }
        self.start_submitted(&id, turn, admission_id, &mut cut, hooks)
            // The runtime may have stored the prompt before it refused.
            .map_err(|error| self.refused(&id, cut, 1, error))
    }

    /// The refusal of a prompt whose cut is undone with it; it says so when that could not be done
    /// whole.
    fn refused(&self, id: &str, cut: Option<Cut>, more: usize, error: SubmitError) -> SubmitError {
        let Some(cut) = cut else {
            return error;
        };
        let more = match self.undo_cut(id, cut, more) {
            Undone::Back(files) => files_left(&files),
            Undone::Not => None,
            Undone::Later => Some(
                "The thread's messages could not be put back now. They will be when Athena is \
                 started again."
                    .to_string(),
            ),
        };
        match more {
            Some(more) => {
                SubmitError::Failed(format!("{}. {more}", error.message().trim_end_matches('.')))
            }
            None => error,
        }
    }

    /// [`Self::submit`] after its cut: the turn starts (and takes `cut` with it, for a turn that
    /// ends before its prompt is stored), or is refused.
    fn start_submitted(
        self: &Arc<Self>,
        session_id: &str,
        turn: SubmitTurn,
        admission_id: String,
        cut: &mut Option<Cut>,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Submitted, SubmitError> {
        let id = session_id.to_string();
        let record = self
            .runtime
            .store()
            .session(&id)
            .ok()
            .flatten()
            .ok_or_else(|| SubmitError::Invalid(format!("Unknown session {id}")))?;
        let settings = hooks.settings(&record);
        let titling = self.provisional_title(&record, &turn.text, &settings);
        let provider = settings
            .provider
            .ok_or_else(|| SubmitError::Failed("No provider is configured".into()))?;
        // The turn's rows start after these (its end names them).
        let before = self.runtime.messages(&id).unwrap_or_default();
        let first_row = before.len();
        let last_before = before.last().and_then(|m| m.id.clone());
        drop(before);
        // What the endpoint says of the model, before the options that depend on it.
        self.ensure_model_facts(&record.provider, &record.model);
        let options = hooks.options(&id);
        // Images attached in the composer, and those held for this prompt (`image.attach`).
        let mut images = turn.images.clone();
        images.extend(
            self.runtime
                .existing_session_handle(&id)
                .and_then(|handle| handle.take_images().ok())
                .unwrap_or_default(),
        );
        let mut images = crate::attachments::image_bytes(&images).map_err(SubmitError::Invalid)?;
        images.extend(turn.image_data.iter().cloned());
        // The thread's Python environment in the agent's shell, before the turn's first command
        // (CP11.4; what is chosen only: no search on this path).
        self.apply_python(&record);
        hooks.starting(&record);
        let started = if let Some(instructions) = crate::commands::review_instructions(&turn.text) {
            // `/review`: the turn starts an independent reviewer subagent on the recent
            // conversation, then the model presents its findings.
            let (goal, context) = self.review_task(&id, instructions);
            // The next step says what the reviewer found: the call waits for it.
            let arguments =
                serde_json::json!({"goal": goal, "context": context, "background": false});
            self.runtime.start_turn_with_call(
                &id,
                &provider,
                options,
                &turn.text,
                "delegate_task",
                arguments.as_object().cloned().unwrap_or_default(),
            )
        } else if images.is_empty() {
            self.runtime.start_turn(&id, &provider, options, &turn.text)
        } else {
            self.runtime
                .start_turn_with_images(&id, &provider, options, &turn.text, images)
        };
        let running = started.map_err(|e| SubmitError::Failed(format!("{e:#}")))?;
        hooks.follow(&id);
        // Only a request that named its admission is released by name (a generated one is never
        // looked up, and its turn would wait forever).
        let gate = (turn.gated && turn.admission_id.is_some())
            .then(|| hooks.gate(&admission_id))
            .flatten();
        self.set_live(&id, true);
        // A Stop or a "Send now" as this queued prompt was starting stops it now.
        if let Some(handle) = self.runtime.existing_session_handle(&id)
            && let Err(error) = handle.started(&admission_id)
        {
            tracing::warn!("{id}'s turn has started: {error}");
        }
        let run = TurnRun {
            core: self.clone(),
            hooks,
            session_id: id,
            admission_id: admission_id.clone(),
            provider: record.provider,
            model: record.model,
            first_row,
            last_before,
            titling,
            compaction: false,
            woken: false,
            cut: cut.take(),
        };
        self.handle.spawn(run.run(running, gate));
        Ok(Submitted::Started { admission_id })
    }

    /// Starts the turn that tells an idle agent what its background work came to
    /// (`Runtime::wake`, `wake.rs`): a turn as any other, without a prompt. The user did not send
    /// it, so a queue that waits after a Stop goes on waiting. Refused with nothing changed while
    /// another turn holds the thread, and when there is nothing (more) to tell. The caller holds the
    /// thread's start (`starts.rs`). Blocking.
    pub(crate) fn start_woken(
        self: &Arc<Self>,
        session_id: &str,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<(), SubmitError> {
        let failed = |e: anyhow::Error| SubmitError::Failed(format!("{e:#}"));
        let id = session_id.to_string();
        let record = self
            .runtime
            .store()
            .session(&id)
            .map_err(failed)?
            .ok_or_else(|| SubmitError::Invalid(format!("Unknown session {id}")))?;
        let provider = hooks
            .settings(&record)
            .provider
            .ok_or_else(|| SubmitError::Failed("No provider is configured".into()))?;
        let before = self.runtime.messages(&id).map_err(failed)?;
        let (first_row, last_before) = (before.len(), before.last().and_then(|m| m.id.clone()));
        drop(before);
        self.ensure_model_facts(&record.provider, &record.model);
        let options = hooks.options(&id);
        self.apply_python(&record);
        hooks.starting(&record);
        let running = self
            .runtime
            .wake(&id, &provider, options)
            .map_err(failed)?;
        hooks.follow(&id);
        self.set_live(&id, true);
        let run = TurnRun {
            core: self.clone(),
            hooks,
            session_id: id,
            admission_id: uuid::Uuid::new_v4().to_string(),
            provider: record.provider,
            model: record.model,
            first_row,
            last_before,
            titling: None,
            compaction: false,
            woken: true,
            cut: None,
        };
        self.handle.spawn(run.run(running, None));
        Ok(())
    }

    /// `/compact [focus]`: summarizes the session's conversation now, between turns, to free up
    /// context (`Runtime::compress`; `focus` names what the summary should keep). It runs through
    /// the turn's own loop, so a front end sees it as a turn: `TurnStarted`, the `compacting` and
    /// `compacted` status lines, `TurnEnded`, `Idle`, and the session counts as running (a prompt
    /// sent meanwhile queues behind it, Stop cancels it). The summary goes to the model the
    /// runtime already picks for compression: Settings ▸ Models ▸ Side jobs ▸ Compression (the
    /// turn options' `aux`), else the session's own. Nothing to summarize ends it as failed with
    /// the runtime's "Nothing to compress yet.".
    ///
    /// Refused with [`SubmitError::Busy`] while a turn runs on the session (compressing under a
    /// running turn would replace the conversation it is writing), and with
    /// [`SubmitError::Failed`] when no provider is configured. Returns the admission id its
    /// `TurnStarted` and `TurnEnded` carry. Blocking (store reads): call it off the async workers.
    pub fn compact_session(
        self: &Arc<Self>,
        session_id: &str,
        focus: Option<String>,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<String, SubmitError> {
        let id = session_id.to_string();
        if self.runtime.is_running(&id) || self.cuts.is_held(&id) {
            return Err(SubmitError::Busy);
        }
        let record = self
            .runtime
            .store()
            .session(&id)
            .ok()
            .flatten()
            .ok_or_else(|| SubmitError::Invalid(format!("Unknown session {id}")))?;
        self.reopened(&id);
        let provider = hooks
            .settings(&record)
            .provider
            .ok_or_else(|| SubmitError::Failed("No provider is configured".into()))?;
        self.ensure_model_facts(&record.provider, &record.model);
        let options = hooks.options(&id);
        let focus = focus
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty());
        let running = self
            .runtime
            .compress(&id, &provider, options, focus)
            .map_err(|e| {
                // The run slot was taken between the check and the claim.
                if e.downcast_ref::<athena_runtime::TurnBusy>().is_some() {
                    SubmitError::Busy
                } else {
                    SubmitError::Failed(format!("{e:#}"))
                }
            })?;
        hooks.follow(&id);
        self.set_live(&id, true);
        let admission_id = uuid::Uuid::new_v4().to_string();
        let run = TurnRun {
            core: self.clone(),
            hooks,
            session_id: id,
            admission_id: admission_id.clone(),
            provider: record.provider,
            model: record.model,
            first_row: 0,
            last_before: None,
            titling: None,
            compaction: true,
            woken: false,
            cut: None,
        };
        self.handle.spawn(run.run(running, None));
        Ok(admission_id)
    }

    /// Retry from a prompt (the native app's Retry on a user message, CP8.4): every message after
    /// the typed prompt stored at `user_row` (replies, tool calls and their results, later
    /// prompts) and the prompt itself are deleted from the session, and the prompt is sent again
    /// as a new turn with the images it carried. One step, like [`Self::submit`] with a cut:
    /// everything that can refuse is checked first (the turn is running: [`SubmitError::Busy`];
    /// no typed prompt at that row: [`SubmitError::Invalid`]; no provider), and the cut is the
    /// submit's own, so a refusal changes nothing (a start refused after the cut, as by a used-up
    /// quota, puts the conversation back: `undo_cut`).
    ///
    /// What is deleted is rows of `messages` (and their search index) through the runtime's
    /// rewind, as the page's edit and regenerate do; the schema is untouched. Nothing else holds a
    /// message: usage rows are the calls that were made and paid for (kept, as after `/undo`), the
    /// learning signals keep copies of their evidence and record the rewind as a signal of its
    /// own, `branches.json` links sessions, not messages. Prompt caching: no message before the
    /// cut is rewritten; the new turn's first request is a new request whose prefix is the kept
    /// conversation, unchanged. Blocking: call it off the async workers.
    ///
    /// `shown`: what the front end shows at that row ([`RetryShown`]); when the row no longer
    /// holds it, the retry is refused rather than cutting the thread somewhere else.
    pub fn retry_prompt(
        self: &Arc<Self>,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Submitted, SubmitError> {
        let (messages, at) = self.sendable_again(session_id, user_row, shown, &*hooks)?;
        let prompt = &messages[at];
        // What was typed: its `@file:` references (attached files) are read again, and the
        // runtime's "[Attached image: ...]" lines are not doubled (the images go as images).
        let text = athena_tools::references::typed_text(prompt)
            .map(str::to_string)
            .unwrap_or_else(|| athena_runtime::preinject::user_text(prompt));
        let image_data = prompt_images(prompt);
        self.submit(
            session_id,
            SubmitTurn {
                text,
                image_data,
                truncate: Some(Truncate::BeforeRow(user_row)),
                ..SubmitTurn::default()
            },
            hooks,
        )
    }

    /// What can refuse a retry or an edited message, checked before anything is changed: the
    /// session's messages and the prompt's place in them. Blocking.
    pub(crate) fn sendable_again(
        &self,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
        hooks: &dyn TurnHooks,
    ) -> Result<(Vec<Message>, usize), SubmitError> {
        let found = self.prompt_at(session_id, user_row, shown)?;
        self.none_works_for(session_id, &found.0[found.1..])?;
        // The provider before the cut: `submit` resolves it only after cutting.
        let record = self
            .runtime
            .store()
            .session(session_id)
            .ok()
            .flatten()
            .ok_or_else(|| SubmitError::Invalid(format!("Unknown session {session_id}")))?;
        if hooks.settings(&record).provider.is_none() {
            return Err(SubmitError::Failed(
                "Nothing was changed: no provider is configured.".to_string(),
            ));
        }
        Ok(found)
    }

    /// Refuses a cut of `dropped` while a background subagent of one of its calls runs: it goes on
    /// working in the files, and would report to a call that is gone.
    fn none_works_for(&self, session_id: &str, dropped: &[Message]) -> Result<(), SubmitError> {
        let gone = athena_runtime::background::call_ids(dropped);
        let Some(running) = self.running_subagents(session_id, |call| gone.contains(call)) else {
            return Ok(());
        };
        let (was, works, them) = match running.one {
            true => ("was", "works", "it"),
            false => ("were", "work", "them"),
        };
        Err(SubmitError::Invalid(format!(
            "Nothing was changed: {}, which {was} started after this message, still {works} in the \
             background. Stop {them} first, or wait for {them}.",
            running.names
        )))
    }

    /// The session's messages and the place in them of the prompt shown at `user_row`, while no
    /// turn runs. Blocking.
    pub(crate) fn prompt_at(
        &self,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
    ) -> Result<(Vec<Message>, usize), SubmitError> {
        if self.runtime.is_running(session_id) {
            return Err(SubmitError::Busy);
        }
        let messages = self
            .runtime
            .messages(session_id)
            .map_err(|e| SubmitError::Failed(format!("{e:#}")))?;
        let at = transcript::kept_before_row(user_row);
        let Some(prompt) = messages.get(at).filter(|m| transcript::is_typed(m)) else {
            return Err(SubmitError::Invalid(
                "That message is no longer in the thread.".to_string(),
            ));
        };
        if !shown.is(prompt) {
            return Err(SubmitError::Invalid(
                "This thread changed since it was shown (compacted, or changed in another \
                 window): nothing was deleted. Open it again, then retry."
                    .to_string(),
            ));
        }
        Ok((messages, at))
    }

    /// Restore / edit / regenerate: that user turn and everything after it are to go. `None` when
    /// nothing is named.
    fn begin_truncate(&self, id: &str, at: Truncate) -> Result<Option<Cut>, SubmitError> {
        let messages = self
            .runtime
            .messages(id)
            .map_err(|e| SubmitError::Failed(format!("{e:#}")))?;
        let keep = match at {
            Truncate::BeforeRow(row) => transcript::kept_before_row(row).min(messages.len()),
            Truncate::BeforeUserMessage(ordinal) => {
                transcript::user_turn_index(&messages, ordinal).unwrap_or(messages.len())
            }
            Truncate::Nothing => return Ok(None),
        };
        self.begin_cut(id, messages, keep).map(Some)
    }

    /// Begins a cut of the session's `messages` to the first `keep`: they are set aside on disk,
    /// and no other prompt starts in the session until the cut is settled. Nothing is changed yet.
    pub(crate) fn begin_cut(
        &self,
        id: &str,
        messages: Vec<Message>,
        keep: usize,
    ) -> Result<Cut, SubmitError> {
        let log = self.runtime.checkpoints().log_place(id);
        let held = self.cuts.hold(id, keep, log, &messages)?;
        let cut = Cut {
            before: messages,
            keep,
            kept: None,
            files: PutBack::default(),
            held,
        };
        // Asked again now that the thread is held: a subagent may have gone on meanwhile, and one
        // that starts from here on sees the hold (`athena_runtime`'s `again.rs`).
        if let Err(busy) = self.none_works_for(id, cut.before.get(keep..).unwrap_or_default()) {
            cut.drop_unused();
            return Err(busy);
        }
        Ok(cut)
    }

    /// Makes the cut: only what was set aside is deleted.
    pub(crate) fn make_cut(&self, id: &str, cut: &mut Cut) -> Result<(), SubmitError> {
        let failed = |e: anyhow::Error| SubmitError::Failed(format!("{e:#}"));
        let now = self.runtime.messages(id).map_err(failed)?;
        if !same_messages(&now, &cut.before) {
            return Err(SubmitError::Invalid(
                "This thread changed in another window just now: nothing was deleted. Open it \
                 again, then send."
                    .to_string(),
            ));
        }
        cut.kept = Some(self.runtime.rewind(id, cut.keep).map_err(failed)?);
        Ok(())
    }

    /// Puts back the conversation a cut dropped, and the agent's work in the files, when the turn
    /// after it never got going. Only while nothing else wrote to the session since the cut (no
    /// turn runs, and it holds what the cut kept, and at most `more` messages after it: the
    /// refused prompt): another window's rows are never overwritten. When the conversation is not
    /// put back the files are left as well: they fit the cut one.
    pub(crate) fn undo_cut(&self, id: &str, cut: Cut, more: usize) -> Undone {
        let kept = match &cut.kept {
            Some(kept) if self.runtime.is_running(id) => {
                tracing::warn!("{id}: a turn runs; the cut to {} is not undone", kept.len());
                cut.held.done();
                return Undone::Not;
            }
            Some(kept) if kept.len() < cut.before.len() => kept,
            // Nothing was dropped: only files may have been put back.
            _ => {
                let left = self.undo_files(id, &cut.files);
                let undone = !cut.files.is_empty();
                cut.held.done();
                return match undone {
                    true => Undone::Back(left),
                    false => Undone::Not,
                };
            }
        };
        let later = |error: anyhow::Error| {
            tracing::warn!("{id}: the cut before a refused turn could not be undone: {error:#}");
            Undone::Later
        };
        let now = match self.runtime.messages(id) {
            Ok(now) => now,
            Err(error) => return later(error),
        };
        let as_cut = (kept.len()..=kept.len() + more).contains(&now.len())
            && same_messages(&now[..kept.len()], kept);
        if !as_cut {
            tracing::warn!("{id}: the conversation changed after the cut; it is not put back");
            cut.held.done();
            return Undone::Not;
        }
        if let Err(error) = self.runtime.store().replace_messages(id, &cut.before) {
            return later(error);
        }
        self.runtime.checkpoints().log_cut_undone(id);
        // The open conversation reloads from the store at its next read.
        drop(self.runtime.messages(id));
        let left = self.undo_files(id, &cut.files);
        cut.held.done();
        Undone::Back(left)
    }

    /// A turn ended whose prompt a cut was made for: undone when the prompt was never stored.
    /// Blocking.
    fn settle_cut(&self, id: &str, cut: Cut) -> Undone {
        match self.runtime.messages(id) {
            Ok(stored)
                if cut
                    .kept
                    .as_ref()
                    .is_some_and(|kept| stored.len() != kept.len()) =>
            {
                // What it dropped stays dropped, its subagents' logs too.
                self.runtime.prune_call_files(id, &stored);
                cut.held.done();
                Undone::Not
            }
            // As it was cut, or not to be read (which undoing finds out as well).
            _ => self.undo_cut(id, cut, 0),
        }
    }

    /// Writes the agent's work back into the files an edited message's sending had put back;
    /// returns the ones that did not take it.
    fn undo_files(&self, id: &str, files: &PutBack) -> Vec<PathBuf> {
        let left = self.runtime.checkpoints().undo_put_back(files);
        for path in &left {
            tracing::warn!("{id}: {} was left as it is", path.display());
        }
        left
    }

    /// An untitled session takes its first message's first line as its title until the title
    /// model's arrives (after this turn); a loaded skill counts as the command that loaded it.
    /// Under `requests` with no auxiliary title model the title comes from the message itself and
    /// no title request is made (Phase 4). Returns what the loop needs to ask the title model.
    fn provisional_title(
        &self,
        record: &SessionRecord,
        text: &str,
        settings: &TurnSettings,
    ) -> Option<Titling> {
        // Without the instructions an editor puts in front of the first prompt (`athena_store`'s
        // `titles.rs`): neither the first line nor the title model is to name the thread by them.
        let text = athena_store::user_request(text);
        let shown = crate::commands::typed_command(text).unwrap_or_else(|| text.to_string());
        let heuristic_titles = self.runtime.budget().titles
            == athena_runtime::budget::TitleMode::Heuristic
            && !settings.titles_configured;
        let titling = (record.title.is_none() && !heuristic_titles).then(|| Titling {
            model: settings.title_model.clone(),
            opening: shown.clone(),
        });
        if record.title.is_none() {
            let line = shown
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            let heuristic = if heuristic_titles {
                athena_runtime::titles::heuristic_title(&shown)
            } else {
                String::new()
            };
            let title: String = if heuristic.is_empty() {
                line.chars().take(60).collect()
            } else {
                heuristic
            };
            if !title.is_empty() {
                let _ = self.runtime.store().set_title(&record.id, &title);
                self.announce_title(&record.id, &title);
            }
        }
        titling
    }

    /// The session's queued prompts, in the order they'll run.
    pub fn queue(&self, session_id: &str) -> Vec<SubmitTurn> {
        let Some(handle) = self.runtime.existing_session_handle(session_id) else {
            return Vec::new();
        };
        handle.page().queue.iter().filter_map(from_queue).collect()
    }

    /// A turn ended: whether a queued prompt is to run (none while the queue waits after a
    /// Stop). When none is, the session is no longer live and says it is idle. Blocking.
    fn settle(&self, session_id: &str, hooks: &dyn TurnHooks) -> bool {
        let more = self
            .runtime
            .existing_session_handle(session_id)
            .is_some_and(|handle| handle.settle().unwrap_or(false));
        if !more {
            self.idle(session_id, hooks);
        }
        more
    }

    /// Queues a prompt behind the running turn (at the front for a redirect or a steer the turn
    /// missed); returns its admission id. Blocking.
    pub fn enqueue(
        &self,
        session_id: &str,
        turn: SubmitTurn,
        front: bool,
        hooks: &dyn TurnHooks,
    ) -> String {
        self.enqueue_as(session_id, turn, front, false, hooks)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    }

    /// [`Self::enqueue`], `only_if_running`: checked and queued in one step of the session's
    /// actor, so a turn ending in between can't leave the prompt queued with nobody to run it;
    /// `None` when no turn runs.
    fn enqueue_as(
        &self,
        id: &str,
        mut turn: SubmitTurn,
        front: bool,
        only_if_running: bool,
        hooks: &dyn TurnHooks,
    ) -> Option<String> {
        let admission = turn
            .admission_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        turn.admission_id = Some(admission.clone());
        // Read as the prompt is queued: the setting is the switch's starting position.
        turn.steer = Some(if can_steer(&turn.text) {
            turn.steer.unwrap_or_else(|| {
                !turn.shown && self.config.value("queue.steer_by_default") == true
            })
        } else {
            false
        });
        let item = serde_json::to_value(&turn).unwrap_or_default();
        let queued = self
            .runtime
            .session_handle(id)
            .map_err(|e| format!("{e:#}"))
            .and_then(|handle| {
                handle
                    .enqueue(item, front, only_if_running)
                    .map_err(|e| e.to_string())
            });
        match queued {
            Ok(true) => {}
            Ok(false) => return None,
            Err(error) => tracing::warn!("queueing a prompt in {id}: {error}"),
        }
        self.queue_changed(id, hooks);
        Some(admission)
    }

    /// Takes a queued prompt out by its admission id (`None` when it already ran or never was).
    /// Blocking.
    pub fn remove_queued(
        &self,
        session_id: &str,
        admission_id: &str,
        hooks: &dyn TurnHooks,
    ) -> Option<SubmitTurn> {
        let taken = self
            .runtime
            .existing_session_handle(session_id)
            .and_then(|handle| handle.dequeue(admission_id).ok().flatten());
        let taken = taken.as_ref().and_then(from_queue);
        if taken.is_some() {
            self.queue_changed(session_id, hooks);
        }
        taken
    }

    /// [`Self::remove_queued`] for a prompt the user discards: what was taken, and where it
    /// stood, so [`Self::restore_queued`] can put it back (CP12.13). Blocking.
    pub fn discard_queued(
        &self,
        session_id: &str,
        admission_id: &str,
        hooks: &dyn TurnHooks,
    ) -> Option<Discarded> {
        let ids: Vec<String> = self
            .queue(session_id)
            .into_iter()
            .filter_map(|turn| turn.admission_id)
            .collect();
        let run = self
            .runtime
            .existing_session_handle(session_id)
            .and_then(|handle| handle.run_number());
        let turn = self.remove_queued(session_id, admission_id, hooks)?;
        let ids = self.with_discarded(session_id, ids);
        let at = ids.iter().position(|id| id == admission_id).unwrap_or(0);
        Some(Discarded {
            turn,
            ahead: ids[..at].to_vec(),
            behind: ids.get(at + 1..).unwrap_or_default().to_vec(),
            run,
        })
    }

    /// The queue's order `now`, with the ids that were discarded before after the ones they
    /// stood behind: a prompt discarded second still knows the first was ahead of it or not.
    fn with_discarded(&self, session_id: &str, now: Vec<String>) -> Vec<String> {
        let mut held = self.queue_order.lock().unwrap_or_else(|e| e.into_inner());
        let before = held.remove(session_id).unwrap_or_default();
        let mut order = now;
        let mut after = 0;
        for id in before {
            match order.iter().position(|held| *held == id) {
                Some(at) => after = at + 1,
                None => {
                    order.insert(after, id);
                    after += 1;
                }
            }
        }
        held.insert(session_id.to_string(), order.clone());
        order
    }

    /// Puts a discarded prompt back in the queue at its place. When a turn runs now that is not
    /// the one that ran when it was discarded, its Steer switch comes back off: it waits for that
    /// turn to end instead of going into it. With no turn running it waits in the queue like any other, with
    /// "Send now". `false`: it is queued already, or the thread is gone. Blocking.
    pub fn restore_queued(
        &self,
        session_id: &str,
        discarded: &Discarded,
        hooks: &dyn TurnHooks,
    ) -> bool {
        if self.runtime.store().session(session_id).ok().flatten().is_none() {
            return false;
        }
        let item = serde_json::to_value(&discarded.turn).unwrap_or_default();
        let restored = self
            .runtime
            .session_handle(session_id)
            .ok()
            .is_some_and(|handle| {
                handle
                    .requeue(
                        item,
                        discarded.run,
                        discarded.ahead.clone(),
                        discarded.behind.clone(),
                    )
                    .unwrap_or(false)
            });
        if restored {
            self.queue_changed(session_id, hooks);
        }
        restored
    }

    /// Sets a queued prompt's Steer switch ([`SubmitTurn::steer`]); `false` when it is no longer
    /// queued, or can't go in early. Blocking.
    pub fn set_queued_steer(
        &self,
        session_id: &str,
        admission_id: &str,
        steer: bool,
        hooks: &dyn TurnHooks,
    ) -> bool {
        let allowed = !steer
            || self.queue(session_id).iter().any(|turn| {
                turn.admission_id.as_deref() == Some(admission_id) && can_steer(&turn.text)
            });
        let set = allowed
            && self
                .runtime
                .existing_session_handle(session_id)
                .is_some_and(|handle| {
                    handle.set_queued_steer(admission_id, steer).unwrap_or(false)
                });
        if set {
            self.queue_changed(session_id, hooks);
        }
        set
    }

    /// "Send now": the queued prompt runs as the next turn at once, ahead of the others; a
    /// running turn, or a queued prompt just starting one, is stopped (its open questions close;
    /// an approval is denied) and the rest of the queue keeps running. `Ok(false)` when the prompt is no longer queued. A prompt that
    /// can't start stays queued, at the front. Blocking.
    pub fn send_now(
        self: &Arc<Self>,
        session_id: &str,
        admission_id: &str,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<bool, SubmitError> {
        let Some(handle) = self.runtime.existing_session_handle(session_id) else {
            return Ok(false);
        };
        let promoted = handle
            .promote_queued(admission_id)
            .map_err(|e| SubmitError::Failed(e.to_string()))?;
        let Some(promoted) = promoted else {
            return Ok(false);
        };
        hooks.follow(session_id);
        if promoted == Promoted::Next {
            // The stopped turn's end starts the front of the queue: this prompt.
            self.questions.cancel_session(session_id);
            self.queue_changed(session_id, &*hooks);
            return Ok(true);
        }
        let Some(turn) = self.remove_queued(session_id, admission_id, &*hooks) else {
            return Ok(false);
        };
        if let Err(error) = self.submit_as_is(session_id, turn.clone(), hooks.clone()) {
            // Still not sent: it stays queued.
            self.enqueue(session_id, turn, true, &*hooks);
            return Err(error);
        }
        Ok(true)
    }

    /// Replaces a queued prompt's text: the edit goes to the back as a new admission (named
    /// `new_admission`, else a new id), with the old one's images and Steer switch. `None` when
    /// the prompt is no longer queued. Blocking.
    pub fn replace_queued(
        &self,
        session_id: &str,
        admission_id: &str,
        text: String,
        new_admission: Option<String>,
        hooks: &dyn TurnHooks,
    ) -> Option<String> {
        let admission = new_admission.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let edited = SubmitTurn {
            admission_id: Some(admission.clone()),
            steer: (!can_steer(&text)).then_some(false),
            text,
            ..SubmitTurn::default()
        };
        let item = serde_json::to_value(&edited).unwrap_or_default();
        let replaced = self
            .runtime
            .existing_session_handle(session_id)
            .is_some_and(|handle| handle.replace_queued(admission_id, item).unwrap_or(false));
        if !replaced {
            return None;
        }
        self.queue_changed(session_id, hooks);
        Some(admission)
    }

    /// Interrupt and send this instead: the text runs first once the turn has stopped (its open
    /// questions close; an approval is denied). `false` when no turn runs. Blocking.
    pub fn redirect(&self, session_id: &str, text: &str, hooks: &dyn TurnHooks) -> bool {
        if !self.runtime.is_running(session_id) {
            return false;
        }
        hooks.follow(session_id);
        let turn = SubmitTurn {
            text: text.to_string(),
            shown: true,
            ..SubmitTurn::default()
        };
        self.enqueue(session_id, turn, true, hooks);
        self.interrupt(session_id);
        true
    }

    /// A `/steer` message into the running turn; `false` when none runs.
    pub fn steer(&self, session_id: &str, text: &str) -> bool {
        self.runtime.steer(session_id, text)
    }

    fn queue_changed(&self, session_id: &str, hooks: &dyn TurnHooks) {
        self.publish(CoreEvent::QueueChanged {
            session_id: session_id.to_string(),
        });
        hooks.changed(session_id);
    }

    /// Starts the session's next queued prompt, once its turn has finished. Blocking.
    fn run_queued(self: &Arc<Self>, id: &str, hooks: Arc<dyn TurnHooks>) {
        // Another turn already started: its end runs the queue, in order.
        if self.runtime.is_running(id) {
            return;
        }
        let next = self
            .runtime
            .existing_session_handle(id)
            .and_then(|handle| handle.take_next().ok().flatten());
        let Some(item) = next else {
            // The session was held live for a prompt that is gone or now waits (the take ended
            // that).
            self.idle(id, &*hooks);
            return;
        };
        let Some(turn) = from_queue(&item) else {
            tracing::warn!("a queued prompt in {id} could not be read: {item}");
            self.publish(CoreEvent::QueueChanged {
                session_id: id.to_string(),
            });
            self.end_live(id, &*hooks);
            return;
        };
        let admission_id = turn.admission_id.clone().unwrap_or_default();
        if let Err(error) = self.submit_as_is(id, turn, hooks.clone()) {
            let error = error.message();
            tracing::warn!("queued prompt in {id}: {error}");
            // The front end that sent it learns why it never ran (the hooks are the page's).
            self.publish(CoreEvent::QueuedFailed {
                session_id: id.to_string(),
                admission_id,
                error: error.to_string(),
            });
            hooks.queued_failed(id, error);
            self.end_live(id, &*hooks);
        }
    }

    /// Marks the session as having a turn in flight: from the start of a turn through any queued
    /// prompts that follow it.
    fn set_live(&self, id: &str, live: bool) {
        // The session's actor holds it (`PageState::live`); clearing it never starts one.
        let handle = if live {
            self.runtime.session_handle(id).ok()
        } else {
            self.runtime.existing_session_handle(id)
        };
        if let Some(Err(error)) = handle.map(|handle| handle.set_live(live)) {
            tracing::warn!("marking {id}'s turn live={live}: {error}");
        }
        if live {
            self.wakes.turn_starts(id);
        }
    }

    /// The turn (and its queue) is over. Blocking.
    fn end_live(&self, id: &str, hooks: &dyn TurnHooks) {
        self.set_live(id, false);
        self.idle(id, hooks);
    }

    fn idle(&self, id: &str, hooks: &dyn TurnHooks) {
        // A job that ended with this turn found no step to be told at (`wake.rs`).
        self.wakes.soon(id);
        self.say_rest(id);
        self.publish(CoreEvent::Idle {
            session_id: id.to_string(),
        });
        hooks.idle(id);
    }

    /// The `/review` reviewer's goal and briefing: the session's last user and assistant messages
    /// (their text), and the skills it loaded (`snapshot_recent_messages`,
    /// `collect_parent_loaded_skills`). Blocking.
    pub fn review_task(&self, id: &str, instructions: &str) -> (String, String) {
        let messages = self.runtime.messages(id).unwrap_or_default();
        let (goal, briefing) = crate::commands::review_task(&messages, instructions);
        // Skills named in the instructions were loaded into them: the briefing has them, the
        // goal (a label on the screen) is what was typed.
        match crate::commands::typed_command(instructions) {
            Some(typed) => (crate::commands::review_task(&messages, &typed).0, briefing),
            None => (goal, briefing),
        }
    }
}

/// What a front end shows at the row [`Core::retry_prompt`] is asked to send again. A row id is a
/// position, and a compaction inserts rows (its agent-only copies and notice) and another window
/// may cut the thread, so the row can come to hold another message.
#[derive(Debug, Clone, Copy, Default)]
pub struct RetryShown<'a> {
    /// The stored message's id (from the loaded history, or the turn's end). Compared when given:
    /// exact, and it does not depend on how the message is drawn.
    pub message_id: Option<&'a str>,
    /// The prompt's text as shown ([`transcript::shown_prompt`]): compared only when there is no
    /// id. With neither, the row is taken as it is.
    pub text: Option<&'a str>,
}

impl RetryShown<'_> {
    /// Whether `prompt`, now at the row, is the message shown.
    fn is(self, prompt: &Message) -> bool {
        match (self.message_id, self.text) {
            (Some(id), _) => prompt.id.as_deref() == Some(id),
            (None, Some(text)) => transcript::shown_prompt(prompt, None).text.trim() == text.trim(),
            (None, None) => true,
        }
    }
}

/// Whether a queued prompt may join a running turn: `/review` is a turn of its own.
pub fn can_steer(text: &str) -> bool {
    crate::commands::review_instructions(text).is_none()
}

fn from_queue(item: &serde_json::Value) -> Option<SubmitTurn> {
    serde_json::from_value(item.clone()).ok()
}

/// The images a stored prompt carried, as the bytes the runtime takes (an image whose data does
/// not decode is left out).
pub(crate) fn prompt_images(message: &athena_llm::conversation::message::Message) -> Vec<Vec<u8>> {
    use base64::Engine as _;
    use athena_llm::conversation::message::MessageContent;
    message
        .content
        .iter()
        .filter_map(|content| match content {
            MessageContent::Image(image) => base64::engine::general_purpose::STANDARD
                .decode(image.data.as_bytes())
                .ok(),
            _ => None,
        })
        .collect()
}

/// One running turn's loop.
struct TurnRun {
    core: Arc<Core>,
    hooks: Arc<dyn TurnHooks>,
    session_id: String,
    admission_id: String,
    provider: String,
    model: String,
    /// How many messages were stored when the turn began, and the last one's id: where its rows
    /// start ([`transcript::turn_start`]).
    first_row: usize,
    last_before: Option<String>,
    titling: Option<Titling>,
    /// A `/compact` ([`Core::compact_session`]), not a prompt: its status lines say so, and it
    /// names no rows (the conversation it rewrote holds no prompt or reply of its own).
    compaction: bool,
    /// Started by background work ([`Core::start_woken`]): its rows start with that, not at a
    /// typed message.
    woken: bool,
    /// The cut made for this turn's prompt, until the prompt is stored.
    cut: Option<Cut>,
}

impl TurnRun {
    /// Runs `work` with the hooks on a blocking thread; `None` when the thread died.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Arc<Core>, &dyn TurnHooks) -> T + Send + 'static,
    ) -> Option<T> {
        let (core, hooks) = (self.core.clone(), self.hooks.clone());
        tokio::task::spawn_blocking(move || work(&core, &*hooks))
            .await
            .ok()
    }

    /// [`Core::settle`] from the loop. Should the thread die, the session is still settled.
    async fn settle(&self) -> bool {
        let id = self.session_id.clone();
        match self
            .blocking(move |core, hooks| core.settle(&id, hooks))
            .await
        {
            Some(more) => more,
            None => {
                self.core.set_live(&self.session_id, false);
                false
            }
        }
    }

    /// [`Core::settle_cut`] from the loop, before the session is settled: a prompt sent meanwhile
    /// waits for it.
    async fn settle_cut(&mut self) -> Undone {
        let Some(cut) = self.cut.take() else {
            return Undone::Not;
        };
        let id = self.session_id.clone();
        self.blocking(move |core, _| core.settle_cut(&id, cut))
            .await
            .unwrap_or(Undone::Later)
    }

    async fn run(mut self, mut turn: athena_runtime::Turn, gate: Option<oneshot::Receiver<()>>) {
        if let Some(gate) = gate {
            let _ = gate.await;
        }
        let id = self.session_id.clone();
        let mut stream = if self.compaction {
            TurnStream::for_compaction(&id)
        } else {
            TurnStream::new(&id)
        };
        if self.cut.is_some() {
            self.core.publish(CoreEvent::ThreadCut {
                session_id: id.clone(),
            });
        }
        // TurnStarted first: for a queued prompt it names the admission (the page turns that
        // queue card into the user's bubble), before the hook's session state (whose queue no
        // longer lists the prompt).
        self.core.publish(CoreEvent::TurnStarted {
            session_id: id.clone(),
            admission_id: self.admission_id.clone(),
        });
        let (session, provider, model) = (id.clone(), self.provider.clone(), self.model.clone());
        self.blocking(move |_, hooks| hooks.started(&session, &provider, &model))
            .await;
        // While the turn runs, a heartbeat keeps the front end holding the turn as live through
        // quiet stretches: a long think, a retry, a wait on the provider.
        let mut heartbeat = tokio::time::interval(HEARTBEAT);
        heartbeat.tick().await;
        // When the current model call began: the turn's start, then each tool result (tool time
        // isn't generation time). A call's output tokens over its time are its speed.
        let mut call_started = Instant::now();
        let mut last_input: Option<usize> = None;
        // Whether this turn's end leaves a queued prompt to start: decided once, here. After an
        // `Idle` the queue is no longer this turn's to run (a "Send now" may be starting one).
        let mut titling = None;
        let more = loop {
            let event = tokio::select! {
                event = turn.events.recv() => event,
                _ = heartbeat.tick() => {
                    let session = id.clone();
                    self.blocking(move |_, hooks| hooks.heartbeat(&session, last_input)).await;
                    continue;
                }
            };
            let Some(event) = event else {
                self.settle_cut().await;
                break self.settle().await;
            };
            match event {
                RuntimeEvent::Agent(AgentEvent::Usage(usage)) => {
                    let output = usage.usage.output_tokens.unwrap_or(0).max(0) as u64;
                    // The provider's own timing when it reports one, else the call's.
                    let seconds = usage
                        .stats
                        .as_ref()
                        .and_then(|stats| stats.elapsed_ms)
                        .map_or_else(
                            || call_started.elapsed().as_secs_f64(),
                            |ms| ms as f64 / 1000.0,
                        );
                    last_input = usage
                        .usage
                        .input_tokens
                        .map(|tokens| tokens.max(0) as usize);
                    call_started = Instant::now();
                    if let Some(tokens) = last_input {
                        self.core.note_context(&id, tokens);
                    }
                    let session = id.clone();
                    self.blocking(move |_, hooks| {
                        hooks.generated(&session, output, seconds, last_input)
                    })
                    .await;
                    self.core.publish(CoreEvent::Usage {
                        session_id: id.clone(),
                        input_tokens: usage.usage.input_tokens.map(i64::from),
                        output_tokens: usage.usage.output_tokens.map(i64::from),
                        seconds: (seconds > 0.0).then_some(seconds),
                    });
                }
                // A compaction the user asked for has no model call to report the new size: the
                // context meter reads the summary's size, not the conversation it replaced.
                RuntimeEvent::Agent(AgentEvent::Compacted { tokens }) if self.compaction => {
                    last_input = Some(tokens);
                    self.core.note_context(&id, tokens);
                    for event in stream.agent_event(AgentEvent::Compacted { tokens }) {
                        self.core.publish(event);
                    }
                }
                // A subagent's activity.
                RuntimeEvent::Agent(AgentEvent::Subagent { kind, payload }) => {
                    self.core.publish(CoreEvent::Subagent {
                        session_id: id.clone(),
                        kind,
                        payload,
                    });
                }
                RuntimeEvent::Agent(AgentEvent::SubagentSteps(steps)) => {
                    self.core.publish(CoreEvent::SubagentSteps {
                        session_id: id.clone(),
                        steps,
                    });
                }
                // The reply, reasoning, tool calls and status lines (a fallback, a taint warning,
                // compression, which can take minutes on a local model).
                RuntimeEvent::Agent(event) => {
                    if matches!(&event, AgentEvent::Message(m) if m.is_tool_response()) {
                        call_started = Instant::now();
                    }
                    if let AgentEvent::Retry(retry) = &event {
                        self.core.retries.note(&id, retry);
                        // The failed try and the wait are not the reply's time either.
                        if matches!(retry, RetryEvent::Trying { .. }) {
                            call_started = Instant::now();
                        }
                    }
                    let mut delivered = false;
                    for event in stream.agent_event(event) {
                        delivered |= matches!(event, CoreEvent::SteerDelivered { .. });
                        self.core.publish(event);
                    }
                    // A queued prompt joined the turn: the queue no longer lists it.
                    if delivered {
                        let session = id.clone();
                        self.blocking(move |core, hooks| core.queue_changed(&session, hooks))
                            .await;
                    }
                }
                // The provider's daily request quota is nearly used up.
                RuntimeEvent::Notice(text) => {
                    self.core.publish(stream.notice(text));
                }
                // A steer the turn ended before reading: it runs next.
                RuntimeEvent::SteerUndelivered(text) => {
                    let session = id.clone();
                    self.blocking(move |core, hooks| {
                        let turn = SubmitTurn {
                            text,
                            shown: true,
                            ..SubmitTurn::default()
                        };
                        core.enqueue(&session, turn, true, hooks)
                    })
                    .await;
                }
                RuntimeEvent::TurnFinished(status) => {
                    // A Stop during the wait drops it without a word.
                    self.core.retries.note(&id, &RetryEvent::Over);
                    // A prompt that needs preparing (images, a web page, the index) is stored by
                    // the turn itself: one that failed or was stopped before that has cut the
                    // conversation for nothing.
                    let undone = self.settle_cut().await;
                    let end = self.ending(status, &stream, undone).await;
                    self.core.publish(CoreEvent::TurnEnded {
                        session_id: id.clone(),
                        status: end.status.clone(),
                        end: Box::new(end.clone()),
                    });
                    let complete = end.outcome == Outcome::Complete;
                    let failed = end.outcome == Outcome::Error;
                    self.core.wakes.turn_ended(&id, failed);
                    self.blocking(move |_, hooks| hooks.ended(&end, last_input))
                        .await;
                    // With a prompt queued, the session stays live into its turn: an idle in
                    // between would end the turn on the page.
                    titling = self.titling.take().filter(|_| complete);
                    break self.settle().await;
                }
            }
        };
        // Both read the store (and the next prompt's submit writes it): off the async workers.
        let session = id.clone();
        let (core, hooks) = (self.core.clone(), self.hooks.clone());
        let _ = tokio::task::spawn_blocking(move || {
            hooks.between_turns(&session);
            if more {
                core.run_queued(&session, hooks);
            }
        })
        .await;
        // Last: a title whose provider is busy is tried again for minutes, and the queue and the
        // model picked meanwhile do not wait for it.
        if let Some(Titling {
            model: Some((provider, model, effort)),
            opening,
        }) = titling
        {
            self.title(&provider, &model, effort.as_deref(), &opening)
                .await;
        }
    }

    /// The finished turn as the user sees it: a provider error from the last message counts as
    /// a failure, with the provider and model that failed.
    async fn ending(&self, status: TurnStatus, stream: &TurnStream, undone: Undone) -> TurnEnd {
        let (restored, files_left) = match undone {
            Undone::Back(left) => (true, left),
            Undone::Not | Undone::Later => (false, Vec::new()),
        };
        let (mut outcome, mut error) = match &status {
            TurnStatus::Completed => (Outcome::Complete, None),
            TurnStatus::Cancelled => (Outcome::Interrupted, None),
            TurnStatus::Failed(error) => (Outcome::Error, Some(error.clone())),
        };
        // The stored conversation, and the failed session's provider: store reads.
        let session = self.session_id.clone();
        let completed = outcome == Outcome::Complete;
        // Of a prompt's own turn: whether it was stopped, and where it starts.
        let stopped = (!self.compaction && !self.woken && !restored).then(|| {
            let stopped = outcome == Outcome::Interrupted;
            (stopped, self.last_before.clone(), self.first_row)
        });
        let (stored, failed_route) = self
            .blocking(move |core, _| {
                let stored = core.runtime.messages(&session).unwrap_or_default();
                if let Some((stopped, last_before, first_row)) = stopped {
                    let start = transcript::turn_start(&stored, last_before.as_deref(), first_row);
                    core.stopped.ended(&session, &stored, start, stopped);
                }
                let route = (completed && transcript::message_error(&stored).is_some())
                    .then(|| core.runtime.store().session(&session).ok().flatten())
                    .flatten()
                    .map(|record| (record.provider, record.model));
                (stored, route)
            })
            .await
            .unwrap_or_default();
        // A turn that ended on a provider error carries it as the conversation's last message
        // (ops::ExitOnError yields it): the turn is reported
        let failure = completed
            .then(|| transcript::message_error(&stored))
            .flatten();
        if let Some((_kind, text)) = &failure {
            outcome = Outcome::Error;
            error = Some(text.clone());
        }
        let (failed_provider, failed_model) = failed_route.unwrap_or_default();
        // A turn that also streamed output keeps it: the text is the user's, not the error string
        //. One that streamed nothing carries the account.
        let text = match (&failure, stream.text().trim().is_empty()) {
            (Some((kind, detail)), true) => {
                transcript::turn_error_text(*kind, detail, &failed_provider)
            }
            _ => stream.text().to_string(),
        };
        let partial = outcome == Outcome::Error && !stream.text().trim().is_empty();
        TurnEnd {
            session_id: self.session_id.clone(),
            admission_id: self.admission_id.clone(),
            status,
            outcome,
            error,
            failure,
            failed_provider,
            failed_model,
            text,
            partial,
            compaction: self.compaction,
            restored,
            files_left,
            persisted: if self.compaction || restored {
                transcript::persisted_turn(&stored, stored.len())
            } else {
                let last_before = self.last_before.as_deref();
                let start = match self.woken {
                    true => transcript::rows_after(&stored, last_before, self.first_row),
                    false => transcript::turn_start(&stored, last_before, self.first_row),
                };
                transcript::persisted_turn(&stored, start)
            },
        }
    }

    /// The auto-title: the title model names the session from its opening message.
    async fn title(
        &self,
        provider: &ProviderConfig,
        model: &str,
        effort: Option<&str>,
        opening: &str,
    ) {
        let id = &self.session_id;
        let runtime = self.core.runtime();
        // A title is optional: skipped when the daily request quota is running low.
        if let athena_runtime::governor::Verdict::Deny(why) = runtime
            .governor()
            .check(&provider.id, athena_llm::observer::Purpose::Title)
        {
            tracing::info!("titling {id} skipped: {why}");
            return;
        }
        let titled = runtime.ledger().scoped(
            athena_llm::observer::Purpose::Title,
            Some(id),
            athena_runtime::generate_title_with_effort(
                provider,
                model,
                effort,
                opening,
                runtime.budget().http_retries,
            ),
        );
        match titled.await {
            Ok(Some(title)) => {
                let (session, new_title) = (id.clone(), title.clone());
                self.blocking(move |core, _| core.runtime.store().set_title(&session, &new_title))
                    .await;
                self.core.announce_title(id, &title);
                let session = id.clone();
                self.blocking(move |_, hooks| hooks.changed(&session)).await;
            }
            Ok(None) => {}
            Err(error) => tracing::warn!("titling {id}: {error:#}"),
        }
    }
}

#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod retry_tests;
#[cfg(test)]
mod tests;
