//! The composer's model: what the footer shows and what a send does, for the open thread or for a
//! new one. One [`ComposerModel`] per open thread (or new-thread screen), made by the app model
//! beside the thread's own; it asks the [`Backend`] and never the core.
//!
//! What it keeps: the thread's controls as the core last reported them ([`Controls`]: the model,
//! effort and mode, whether a turn runs, the queue of prompts waiting behind it, how full the
//! context is), read in the background and read again when the core says something changed
//! (`TurnStarted`, `TurnEnded`, `Idle`, `QueueChanged`, `QueuedFailed`, and a request's `Usage`, events, forwarded by the
//! app model); the model list the endpoints offer (the app's one [`ModelList`], read at start-up
//! and kept: opening the picker asks no endpoint, CP8.10); and, for a new thread, the picks that
//! have no session to apply to yet.
//!
//! A send is `Backend::send`: the core starts the turn, queues the prompt behind the running one,
//! or (Ctrl+Enter) steers it into the running turn. The user's row in the timeline is the thread
//! model's, shown when the turn with this prompt's admission id starts ([`ThreadModel::expect_prompt`]),
//! so a queued prompt appears when it runs and a refused send shows nothing. A refused send keeps
//! the text in the input (the view clears it only on [`ComposerEvent::Sent`]); a queued prompt the
//! core could not start comes back as [`ComposerEvent::Restore`]. `/compact` is ours too
//! (`Backend::compact`): the core runs it as a turn, so it shows like one and needs no row here.
//!
//! The same model is the editor of a sent message ([`Target::Edit`], CP11.17, `model/edit.rs`): the
//! text, the chips, the menus and the attachments are these, and a send goes to
//! `Backend::edit_prompt` instead.
//!
//! And it is the composer of a subagent that runs ([`Target::Subagent`], CP12.2,
//! `model/child.rs`), in the right panel: text only, sent to that subagent, with the requests of
//! its own.
//!
//! The newest read wins: events bump a generation and a read that started before the newest
//! event is read again, so a slow read cannot show a turn as idle after it started.
//!
//! t3code: `apps/web/src/components/chat/ChatComposer.tsx` (the send, the stop, the queue),
//! `QueuedRunsControl.tsx` (send now, edit, remove), `ComposerModelEffort.tsx`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, ImageFormat};
use athena_core::{CoreEvent, ModelPick};

use super::ask::{Answer, Asks, Request};
use super::attach::{self, Attachment, MAX_ATTACHMENTS};
use super::data::{
    AgentChoice, Controls, ModelChoices, ModelMemory, Pick, Picks, QueueOp, QueuedItem, SendRequest, Sent, SentMessage,
    sendable,
};
use super::mention::{self, AppCommand, CommandOrigin, CommandSpec, Suggestion, Typed};
use crate::model::Backend;
use crate::model::backend::{AttachmentSource, CommandAnswer, CompletionScope};
use crate::model::models::ModelList;
use crate::thread::ThreadModel;
use crate::thread::model::PendingEdit;

mod child;
mod edit;

pub use child::Subagent;
pub(crate) use edit::some_names;

/// What the composer is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A stored thread.
    Thread(String),
    /// A new thread in the project with this id (nothing is stored until the first send).
    Draft(String),
    /// A sent message, edited where it stands in the thread. It has no footer of its own: the
    /// model, the effort and the mode are the thread's.
    Edit(SentMessage),
    /// A subagent that runs, in the right panel. Its model and effort are shown, not changed.
    Subagent(Subagent),
}

/// The model picker's list.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Choices {
    /// Not asked yet.
    #[default]
    Idle,
    /// The endpoints are being asked.
    Loading,
    Ready(ModelChoices),
    /// Why they could not be listed.
    Failed(String),
}

/// The commands of the core's catalog.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Catalog {
    /// Not asked yet.
    #[default]
    Idle,
    Loading,
    Ready(Vec<CommandSpec>),
    Failed(String),
}

/// The `@` menu's entries for the word being typed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Mentions {
    /// The word the entries are for (`@src/ma`).
    pub word: String,
    pub items: Vec<Suggestion>,
    /// The core is being asked.
    pub loading: bool,
    /// Why it could not be asked.
    pub error: Option<String>,
}

/// What the composer tells its view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerEvent {
    /// The send went through: clear the input if it still holds `text`.
    Sent { text: String },
    /// The send was refused: the text stays (or comes back if the input was emptied).
    Failed { typed: Typed, why: String },
    /// A queued prompt could not start: put its text back.
    Restore { typed: Typed, why: String },
    /// A queued prompt was taken out to be edited in the input.
    Edit { typed: Typed },
    /// The user discarded a queued prompt and it is out: the frame offers "Undo" (CP12.13).
    Discarded {
        session: String,
        admission_id: String,
        text: String,
    },
    /// An edit ended (sent as a replacement, or cancelled).
    EditEnded,
    /// The user changed what the subagents of a request that still waits will run on (CP11.23).
    ModelsPicked { prompt_id: String, picks: Vec<ModelPick> },
    /// The queued prompt being edited was sent as it was, `typed`, before the edit was: what is in
    /// the input is a message of its own now.
    EditOvertaken { typed: Typed },
    /// Something the user asked for did not work (a toast).
    Problem { title: String, why: String },
    /// Something to tell that is not a failure (a toast).
    Notice { title: String, why: String },
    /// A command answered while there is no thread to show it in (the new-thread screen).
    Answer { command: String, text: String },
    /// The user ran a command of the app (`/new`, `/model`, ...): the view or the frame does it.
    App(AppCommand),
    /// A new thread was made for the first send: the app model opens it and sends there.
    Created {
        session: String,
        request: SendRequest,
        picks: Picks,
    },
}

/// What a new thread's composer hands to the one of another project ([`ComposerModel::hand_over`]).
/// The typed text is the draft's and goes its own way.
pub struct Carried {
    attachments: Vec<Attachment>,
    picks: Picks,
    model: Option<(String, String)>,
    agent: Option<String>,
    agent_model_wanted: bool,
}

/// The composer of a thread or of the new-thread screen.
pub struct ComposerModel {
    target: Target,
    backend: Arc<dyn Backend>,
    thread: Option<Entity<ThreadModel>>,
    controls: Controls,
    /// The first read of the controls landed.
    loaded: bool,
    /// Bumped by every event that changes what a read would say.
    generation: u64,
    /// The generation a read in flight started at.
    reading: Option<u64>,
    sending: bool,
    /// Send waits: the new-thread screen is checking out a branch.
    held: bool,
    /// Picks of a new thread, applied with its first send.
    picks: Picks,
    /// The model picked on the new-thread screen.
    draft_model: Option<(String, String)>,
    /// The agents a new thread can have (CP11.26; a draft's only), the one picked, the model it
    /// asks for, whether that is wanted (no model was picked after the agent), and the reads
    /// asked for.
    agents: Vec<AgentChoice>,
    agent: Option<String>,
    agent_model: Option<(String, String)>,
    agent_model_wanted: bool,
    agents_read: u64,
    choices: Choices,
    /// The app's model list this composer shows, once the picker asked for it (CP8.10).
    models: Option<(Entity<ModelList>, gpui_kit::Subscription)>,
    counter: u64,
    /// The queued prompt being edited in the input.
    editing: Option<String>,
    /// Its text as the edit began.
    edited: Typed,
    /// Queued prompts this composer sent, as typed: to give back if one cannot start.
    queued_texts: HashMap<String, Typed>,
    show_all_queued: bool,
    /// The queued prompts shown whole (clicked), by id; the others show two lines.
    unfolded_queue: HashSet<String>,
    /// The files and images that go with the next prompt.
    attachments: Vec<Attachment>,
    /// Their thumbnails, made once (an image is decoded once, whatever the frame count).
    thumbs: HashMap<u64, Arc<gpui_kit::Image>>,
    /// Attachments being read off the UI thread.
    preparing: usize,
    next_attachment: u64,
    catalog: Catalog,
    /// A list already read is being read again (the "/" menu opened), and the number of the last
    /// read asked for.
    refreshing: bool,
    catalog_read: u64,
    mentions: Option<Mentions>,
    /// Bumped by every `@` request: an answer for an older word is dropped.
    mention_seq: u64,
    /// The approvals and questions this thread's turn waits on, oldest first (CP5.3).
    asks: Asks,
    /// Requests whose answer is on its way to the core: a second answer is nothing.
    responding: HashSet<String>,
    /// The copy the send on its way is making, and how much it has to copy.
    copying: Option<Copying>,
    /// What only the editor of a sent message has.
    edit: edit::Edit,
    /// What only a subagent's composer has.
    child: child::Child,
}

/// The files a send is copying into the thread's folder.
#[derive(Clone, Debug)]
pub struct Copying {
    pub files: usize,
    pub total: u64,
    pub watch: super::data::Copy,
    /// It has lasted long enough to be shown (a small file's copy never is).
    pub shown: bool,
}

/// How often the composer looks at a running copy.
pub const COPY_TICK: Duration = Duration::from_millis(100);

impl EventEmitter<ComposerEvent> for ComposerModel {}

impl ComposerModel {
    /// The composer of `target`; `thread` is its timeline's model (to show the prompts). Reads
    /// the controls at once.
    pub fn new(
        target: Target,
        backend: Arc<dyn Backend>,
        thread: Option<Entity<ThreadModel>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut model = Self {
            target,
            backend,
            thread,
            controls: Controls::default(),
            loaded: false,
            generation: 0,
            reading: None,
            sending: false,
            held: false,
            picks: Picks::default(),
            draft_model: None,
            agents: Vec::new(),
            agent: None,
            agent_model: None,
            agent_model_wanted: false,
            agents_read: 0,
            choices: Choices::Idle,
            models: None,
            counter: 0,
            editing: None,
            edited: Typed::default(),
            queued_texts: HashMap::new(),
            show_all_queued: false,
            unfolded_queue: HashSet::new(),
            attachments: Vec::new(),
            thumbs: HashMap::new(),
            preparing: 0,
            next_attachment: 0,
            catalog: Catalog::Idle,
            refreshing: false,
            catalog_read: 0,
            mentions: None,
            mention_seq: 0,
            asks: Asks::default(),
            responding: HashSet::new(),
            copying: None,
            edit: Default::default(),
            child: Default::default(),
        };
        model.adopt_copy(cx);
        model.follow_models(cx);
        model.refresh_agents(cx);
        model.refresh(cx);
        model.begin_sent(cx);
        model.begin_child(cx);
        model
    }

    // --- reading ------------------------------------------------------------------------------

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// The thread's id, or `None` on the new-thread screen.
    pub fn session(&self) -> Option<&str> {
        match &self.target {
            Target::Thread(id) => Some(id),
            Target::Edit(sent) => Some(&sent.session),
            Target::Subagent(subagent) => Some(&subagent.session),
            Target::Draft(_) => None,
        }
    }

    /// The footer's state as last read (with the picks made since, on a new thread).
    pub fn controls(&self) -> &Controls {
        &self.controls
    }

    /// Whether the first read of the controls landed.
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// A turn runs in the thread (the button becomes Stop when there is nothing to send).
    pub fn running(&self) -> bool {
        self.controls.running
    }

    /// A send is on its way to the core.
    pub fn sending(&self) -> bool {
        self.sending
    }

    /// The prompts waiting behind the turn (the ones not already on screen).
    pub fn queue(&self) -> Vec<&QueuedItem> {
        self.controls.queue.iter().filter(|q| !q.shown).collect()
    }

    /// The queued prompt being edited, if any.
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_deref()
    }

    /// Whether a long queue is shown whole.
    pub fn show_all_queued(&self) -> bool {
        self.show_all_queued
    }

    pub fn toggle_show_all_queued(&mut self, cx: &mut Context<Self>) {
        self.show_all_queued = !self.show_all_queued;
        cx.notify();
    }

    /// Whether the long queued prompt `id` is shown whole (it was clicked).
    pub fn queued_expanded(&self, id: &str) -> bool {
        self.unfolded_queue.contains(id)
    }

    /// A click on a long queued prompt: whole, or two lines again.
    pub fn toggle_queued_fold(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.unfolded_queue.remove(id) {
            self.unfolded_queue.insert(id.to_string());
        }
        cx.notify();
    }

    /// The model picker's list.
    pub fn choices(&self) -> &Choices {
        &self.choices
    }

    /// The picks a new thread's first send will carry.
    pub fn picks(&self) -> &Picks {
        &self.picks
    }

    /// The copy a send is making, once it has lasted long enough to be worth showing.
    pub fn copying(&self) -> Option<&Copying> {
        self.copying.as_ref().filter(|c| c.shown)
    }

    /// Stops the copy: the send ends there and the composer keeps the prompt.
    pub fn cancel_copy(&mut self, cx: &mut Context<Self>) {
        if let Some(copying) = &self.copying {
            copying.watch.0.cancel();
            cx.notify();
        }
    }

    /// Shows a copy that far along (stories and tests: nothing is copied).
    pub fn seed_copying(&mut self, files: usize, done: u64, total: u64, cx: &mut Context<Self>) {
        let watch = super::data::Copy::default();
        watch.0.add(done);
        self.sending = true;
        self.copying = Some(Copying {
            files,
            total,
            watch,
            shown: true,
        });
        cx.notify();
    }

    /// Follows a send's copy while it runs: a look every [`COPY_TICK`], and none after.
    fn follow_copy(&mut self, session: &str, request: &SendRequest, cx: &mut Context<Self>) {
        let files: Vec<&Attachment> = request
            .attachments
            .iter()
            .filter(|a| a.kind == attach::Kind::File)
            .collect();
        let total: u64 = files.iter().map(|a| a.size as u64).sum();
        if total == 0 {
            return;
        }
        let watch = request.copy.clone();
        self.copying = Some(Copying {
            files: files.len(),
            total,
            watch: watch.clone(),
            shown: false,
        });
        // Known beyond this composer: the send goes on if another thread is opened.
        if let Some(copies) = self.backend.running_copies() {
            copies.start(
                session,
                super::data::RunningCopy {
                    copy: watch.clone(),
                    files: files.len(),
                    total,
                },
            );
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(COPY_TICK).await;
                let running = this.update(cx, |this, cx| {
                    let Some(copying) = this
                        .copying
                        .as_mut()
                        .filter(|c| std::sync::Arc::ptr_eq(&c.watch.0, &watch.0))
                    else {
                        return false;
                    };
                    copying.shown = true;
                    cx.notify();
                    copying.watch.0.done() < copying.total
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// A composer made while a send of its thread is still copying (the thread was left and
    /// opened again): it shows that copy, can stop it, and keeps Send off until the send is done.
    fn adopt_copy(&mut self, cx: &mut Context<Self>) {
        let Target::Thread(session) = self.target.clone() else {
            return;
        };
        let Some(running) = self
            .backend
            .running_copies()
            .and_then(|copies| copies.get(&session))
        else {
            return;
        };
        let watch = running.copy.clone();
        self.sending = true;
        self.copying = Some(Copying {
            files: running.files,
            total: running.total,
            watch: watch.clone(),
            shown: true,
        });
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(COPY_TICK).await;
                let still = backend
                    .running_copies()
                    .and_then(|copies| copies.get(&session))
                    .is_some_and(|r| Arc::ptr_eq(&r.copy.0, &watch.0));
                let follow = this.update(cx, |this, cx| {
                    let ours = this
                        .copying
                        .as_ref()
                        .is_some_and(|c| Arc::ptr_eq(&c.watch.0, &watch.0));
                    if !ours {
                        return false;
                    }
                    if !still {
                        // The send ended in the composer that started it: what it did shows
                        // in the thread's events.
                        this.copying = None;
                        this.sending = false;
                        this.invalidate(cx);
                    }
                    cx.notify();
                    still
                });
                if !follow.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads the controls again, in the background. One read at a time; an event during a read
    /// makes it read again when it lands.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() || matches!(self.target, Target::Edit(_) | Target::Subagent(_)) {
            return;
        }
        let started = self.generation;
        self.reading = Some(started);
        let (backend, target) = (self.backend.clone(), self.target.clone());
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    match target {
                        Target::Thread(session) => backend.controls(&session),
                        Target::Edit(sent) => backend.controls(&sent.session),
                        Target::Subagent(subagent) => backend.controls(&subagent.session),
                        Target::Draft(_) => backend.draft_controls(),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if this.generation != started {
                    // Something happened while the core was asked: ask again.
                    this.refresh(cx);
                    return;
                }
                match read {
                    Ok(controls) => this.take_controls(controls, cx),
                    Err(why) => tracing::warn!("reading the composer's controls: {why}"),
                }
            });
        })
        .detach();
    }

    fn take_controls(&mut self, mut controls: Controls, cx: &mut Context<Self>) {
        if matches!(self.target, Target::Draft(_)) {
            // What was picked on the new-thread screen shows over the defaults.
            if let Some((provider, model)) = self.chosen_model() {
                controls.provider = provider.clone();
                controls.model = model.clone();
                controls.provider_name = self.provider_name(provider).unwrap_or_default();
            }
            if let Some(effort) = &self.picks.effort {
                controls.effort = effort.clone().unwrap_or_default();
            }
            if let Some(mode) = self.picks.mode {
                controls.mode = mode;
            }
        }
        self.loaded = true;
        if self.controls != controls {
            self.controls = controls;
            // A prompt that left the queue (it ran, was removed or replaced) takes its fold with it.
            let queue = &self.controls.queue;
            self.unfolded_queue
                .retain(|id| queue.iter().any(|q| &q.id == id));
            cx.notify();
        }
        // It left the queue while it was edited (it ran, or a replacement came too late).
        if let Some(id) = self.editing.clone()
            && !self.controls.queue.iter().any(|q| q.id == id)
        {
            self.overtake_edit(&id, cx);
        }
        // Each queued prompt's row shows when it is sent, and its text comes back should it not
        // start, also of one that another view of the thread queued (this one was opened later).
        for item in self.controls.queue.iter().filter(|q| !q.shown) {
            self.queued_texts
                .entry(item.id.clone())
                .or_insert_with(|| item.typed());
        }
        if let Some(thread) = &self.thread {
            let queue = &self.controls.queue;
            thread.update(cx, |thread, _| {
                for item in queue.iter().filter(|q| !q.shown) {
                    thread.expect_queued(&item.id, || item.typed());
                }
            });
        }
    }

    /// The queued prompt `id` was sent. If it was being edited, the edit has nothing to replace.
    fn overtake_edit(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.editing.as_deref() == Some(id) {
            self.editing = None;
            let typed = std::mem::take(&mut self.edited);
            cx.emit(ComposerEvent::EditOvertaken { typed });
            cx.notify();
        }
    }

    /// Reads the controls again, also when a read is already under way (its answer is dropped).
    pub fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.refresh(cx);
    }

    pub(super) fn provider_name(&self, provider: &str) -> Option<String> {
        match &self.choices {
            Choices::Ready(choices) => choices
                .entries
                .iter()
                .find(|e| e.provider == provider)
                .map(|e| e.provider_name.clone()),
            _ => None,
        }
    }

    // --- approvals and questions --------------------------------------------------------------

    /// The requests the thread waits on, oldest first.
    pub fn asks(&self) -> Vec<&Request> {
        self.asks.all().iter().collect()
    }

    /// The thread this composer is under.
    pub fn thread(&self) -> Option<&Entity<ThreadModel>> {
        self.thread
            .as_ref()
            .filter(|_| matches!(self.target, Target::Thread(_)))
    }

    /// The thread whose requests this composer shows, all of them or a subagent's own.
    pub fn asked_in(&self) -> Option<&Entity<ThreadModel>> {
        self.thread
            .as_ref()
            .filter(|_| matches!(self.target, Target::Thread(_) | Target::Subagent(_)))
    }

    /// Shows the request `prompt_id` before the others. (No click does it since CP12.2, where a
    /// subagent's own pane has its request; the line that says how many wait leads to one, CP12.4.) The core is told: only the request on screen runs out of time.
    pub fn bring_ask(&mut self, prompt_id: &str, cx: &mut Context<Self>) {
        if self.asks.bring(prompt_id) {
            self.backend.bring_ask(prompt_id);
            cx.notify();
        }
    }

    /// What the user picked so far for the subagents of the request `prompt_id`; the app model
    /// keeps it too, for when the thread is opened again.
    pub fn keep_picks(&mut self, prompt_id: &str, picks: &[ModelPick], cx: &mut Context<Self>) {
        if self.asks.keep_picks(prompt_id, picks) {
            cx.emit(ComposerEvent::ModelsPicked {
                prompt_id: prompt_id.to_string(),
                picks: picks.to_vec(),
            });
        }
    }

    /// The request the panel shows: the oldest, unless the user went to another.
    pub fn current_ask(&self) -> Option<&Request> {
        self.asks.all().first()
    }

    /// How many requests wait (the panel says "1 of 2").
    pub fn ask_count(&self) -> usize {
        self.asks.all().len()
    }

    /// The running edit call an approval of `tool` on `path` is about: its diff, from the open
    /// thread's timeline (the core's request carries only `write_file <path>`). A subagent's edit is
    /// looked for in what that subagent did, and nowhere else: two may write the same file.
    pub fn pending_edit(
        &self,
        tool: &str,
        path: &str,
        asker: Option<&athena_core::Asker>,
        cx: &gpui_kit::App,
    ) -> Option<PendingEdit> {
        let thread = self.thread.as_ref()?.read(cx);
        match asker {
            None => thread.pending_edit(tool, path).cloned().map(|card| PendingEdit {
                card,
                cut: false,
            }),
            Some(asker) => thread.pending_child_edit(asker, tool, path),
        }
    }

    /// Whether the answer to `prompt_id` is on its way to the core.
    pub fn is_responding(&self, prompt_id: &str) -> bool {
        self.responding.contains(prompt_id)
    }

    /// Gives the composer the requests that arrived while its thread was not open (the app model
    /// kept them): they queue in the order they came. The core hears which one is on screen: the user
    /// may have gone to another one the last time ([`Self::bring_ask`]).
    pub fn seed_asks(&mut self, requests: Vec<Request>, cx: &mut Context<Self>) {
        let mut changed = false;
        for request in requests {
            if self.session() == Some(request.session.as_str()) {
                changed |= self.asks.push(request);
            }
        }
        if changed {
            if let [first, _, ..] = self.asks.all() {
                self.backend.bring_ask(&first.prompt_id);
            }
            cx.notify();
        }
    }

    /// The user's answer to a request. The panel closes when the core has taken it (the core's
    /// `Settled` closes it too, whoever answered); a second answer to the same request, while the
    /// first is on its way or after it was taken, is nothing. A refusal keeps the request, with a
    /// toast.
    pub fn answer(&mut self, prompt_id: &str, answer: Answer, cx: &mut Context<Self>) {
        if !self.asks.all().iter().any(|r| r.prompt_id == prompt_id)
            || !self.responding.insert(prompt_id.to_string())
        {
            return;
        }
        cx.notify();
        let (backend, id) = (self.backend.clone(), prompt_id.to_string());
        cx.spawn(async move |this, cx| {
            let sent = {
                let id = id.clone();
                cx.background_spawn(async move { backend.answer(&id, &answer) })
                    .await
            };
            let _ = this.update(cx, |this, cx| {
                this.responding.remove(&id);
                match sent {
                    // Taken, or no longer open (answered elsewhere): either way it is closed.
                    Ok(_) => this.close_request(&id),
                    Err(why) => cx.emit(ComposerEvent::Problem {
                        title: "Could not send the answer".into(),
                        why,
                    }),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- the core's events --------------------------------------------------------------------

    /// Takes in one of the core's events (the ones for another thread are ignored).
    pub fn on_event(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        let Target::Thread(session) = &self.target else {
            return;
        };
        if event.session_id() != session {
            return;
        }
        if self.asks.on_event(event) {
            let open: HashSet<&str> = self.asks.all().iter().map(|r| r.prompt_id.as_str()).collect();
            self.responding.retain(|id| open.contains(id.as_str()));
            cx.notify();
        }
        match event {
            // A queued prompt joined the running turn (its Steer switch): it left the queue.
            CoreEvent::SteerDelivered { admission_id, .. } => {
                self.queued_texts.remove(admission_id);
                self.controls.queue.retain(|q| &q.id != admission_id);
                self.overtake_edit(admission_id, cx);
                cx.notify();
                self.invalidate(cx);
            }
            CoreEvent::TurnStarted { admission_id, .. } => {
                self.queued_texts.remove(admission_id);
                self.controls.running = true;
                self.overtake_edit(admission_id, cx);
                cx.notify();
                self.invalidate(cx);
            }
            // A model picked during the turn is applied after this event, with no event of its
            // own: the backend's read shows the pick until it is stored (`CoreBackend::controls`),
            // so the read this starts is right either side of that moment.
            CoreEvent::Idle { .. } => {
                self.controls.running = false;
                cx.notify();
                self.invalidate(cx);
            }
            // Each request of a turn tells how big its prompt was: the context meter follows.
            CoreEvent::TurnEnded { .. }
            | CoreEvent::QueueChanged { .. }
            | CoreEvent::Usage { .. } => self.invalidate(cx),
            CoreEvent::QueuedFailed {
                admission_id,
                error,
                ..
            } => {
                if let Some(typed) = self.queued_texts.remove(admission_id) {
                    self.drop_expected(admission_id, cx);
                    cx.emit(ComposerEvent::Restore {
                        typed,
                        why: error.clone(),
                    });
                }
                self.invalidate(cx);
            }
            _ => {}
        }
    }

    fn drop_expected(&mut self, admission_id: &str, cx: &mut Context<Self>) {
        if let Some(thread) = &self.thread {
            thread.update(cx, |thread, _| thread.forget_prompt(admission_id));
        }
    }

    // --- sending ------------------------------------------------------------------------------

    /// Sends `typed` (the user pressed Enter, or Ctrl+Enter for `steer`) with the attachments.
    /// A text that is a command (`/usage`) runs it; the skills it names as chips, and one it
    /// starts with, are loaded into the prompt (any other `/name` in it is text). On a stored
    /// thread the core starts a turn, queues it behind the running one, or steers it into it; on
    /// the new-thread screen a thread is made first. Nothing happens for white space with nothing
    /// attached, while a send is on its way, or while an attachment is still being read.
    pub fn send(&mut self, typed: impl Into<Typed>, steer: bool, cx: &mut Context<Self>) {
        let original: Typed = typed.into();
        if self.subagent().is_some() {
            return self.send_to_child(original.text, cx);
        }
        if self.wait_for_sent(&original) {
            return;
        }
        self.edit.agreed = None;
        self.send_now(original, steer, cx);
    }

    fn send_now(&mut self, original: Typed, steer: bool, cx: &mut Context<Self>) {
        let empty = !sendable(&original.text) && self.attachments.is_empty();
        if self.sending || self.held || self.preparing > 0 || empty {
            return;
        }
        let mut typed = Typed::new(original.text.trim(), &original.skills);
        let text = typed.text.clone();
        let command = mention::parse_command(&text);
        let leading_skill = command.is_some_and(|(name, _)| self.is_skill(name));
        if let Some((name, _)) = command
            && leading_skill
            && !typed.skills.iter().any(|s| s == name)
        {
            typed.skills.insert(0, name.to_string());
        }
        if let Some(id) = self.editing.take() {
            self.replace_queued(&id, typed, original, cx);
            return;
        }
        if self.attachments.is_empty()
            && !leading_skill
            && let Some((name, argument)) = command
            && self.run_command(name, argument, &typed, steer, original.clone(), cx)
        {
            return;
        }
        self.send_typed(typed, steer, original, cx);
    }

    /// Whether the catalog lists `name` as a skill or bundle (a built-in of that name wins).
    fn is_skill(&self, name: &str) -> bool {
        matches!(self.catalog, Catalog::Ready(_))
            && self
                .commands()
                .iter()
                .any(|c| c.name == name && c.origin == CommandOrigin::Skill)
    }

    /// Sends `typed` as a prompt, its skills loaded by the core first. One that cannot be loaded
    /// refuses the send: the message would go without what it names.
    fn send_typed(
        &mut self,
        typed: Typed,
        steer: bool,
        original: Typed,
        cx: &mut Context<Self>,
    ) {
        if typed.skills.is_empty() {
            self.send_prompt(typed.text.clone(), typed, steer, original, cx);
            return;
        }
        self.sending = true;
        cx.notify();
        let (backend, asked) = (self.backend.clone(), typed.clone());
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { backend.skill_prompt(&asked.text, &asked.skills) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                match loaded {
                    Ok(message) => this.send_prompt(message, typed, steer, original, cx),
                    Err(why) => cx.emit(ComposerEvent::Failed {
                        typed: original,
                        why,
                    }),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends `text` as the prompt, shown as `shown`.
    fn send_prompt(
        &mut self,
        text: String,
        shown: Typed,
        steer: bool,
        original: Typed,
        cx: &mut Context<Self>,
    ) {
        let request = SendRequest {
            display: (text != shown.text).then_some(shown.text),
            text,
            skills: shown.skills,
            admission_id: self.next_admission(),
            steer: steer && self.controls.running,
            attachments: self.attachments.clone(),
            copy: Default::default(),
        };
        match self.target.clone() {
            Target::Thread(session) => {
                self.dispatch(&session, request, Picks::default(), original, cx)
            }
            Target::Edit(sent) => self.dispatch_edit(sent, request, original, cx),
            // It went another way ([`Self::send`]).
            Target::Subagent(_) => {}
            Target::Draft(project) => {
                self.sending = true;
                cx.notify();
                let (backend, picks, model, agent) = (
                    self.backend.clone(),
                    self.picks.clone(),
                    self.chosen_model().cloned(),
                    self.agent.clone(),
                );
                cx.spawn(async move |this, cx| {
                    let made = cx
                        .background_spawn(async move {
                            match agent {
                                Some(agent) => backend.create_agent_thread(&project, model, &agent),
                                None => backend.create_thread(&project, model),
                            }
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        match made {
                            Ok(session) => {
                                // Still "sending": this screen holds the text until the new
                                // thread opens (and replaces this composer), and a second Enter
                                // meanwhile must not make a second thread.
                                cx.emit(ComposerEvent::Created {
                                    session,
                                    request,
                                    picks,
                                });
                            }
                            Err(why) => {
                                this.sending = false;
                                // The agent's file may be what was wrong with it.
                                this.refresh_agents(cx);
                                cx.emit(ComposerEvent::Failed {
                                    typed: original,
                                    why,
                                })
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    // --- commands ---------------------------------------------------------------------------

    /// The command called `name` is ours to run (the app's) or the core's (a coding command, a
    /// report, a skill): runs it and returns true. False when the text is no command (the
    /// catalog is read and does not list the name): it is an ordinary prompt.
    fn run_command(
        &mut self,
        name: &str,
        argument: &str,
        typed: &Typed,
        steer: bool,
        original: Typed,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.refused_in_edit(name, cx) {
            return true;
        }
        if let Some(app) = AppCommand::named(name) {
            if app == AppCommand::Compact {
                self.compact(argument, Some(original.text), cx);
                return true;
            }
            cx.emit(ComposerEvent::App(app));
            cx.emit(ComposerEvent::Sent { text: original.text });
            return true;
        }
        // A list being read again may lack a skill added since the last look: the core decides.
        if !self.refreshing
            && let Catalog::Ready(listed) = &self.catalog
            && !mention::merged(listed.clone())
                .iter()
                .any(|c| c.name == name)
        {
            return false;
        }
        self.sending = true;
        cx.notify();
        let (backend, session) = (self.backend.clone(), self.session().map(str::to_string));
        let (name, argument, typed) = (name.to_string(), argument.to_string(), typed.clone());
        cx.spawn(async move |this, cx| {
            let (n, skills) = (name.clone(), typed.skills.clone());
            let answered = cx
                .background_spawn(async move {
                    backend.run_command(session.as_deref(), &n, &argument, &skills)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                match answered {
                    // A message is replaced by a message: an answer is no turn.
                    Ok(CommandAnswer::Output(text)) if this.sent_message().is_some() => {
                        cx.emit(ComposerEvent::Problem {
                            title: format!("/{name} sends no message"),
                            why: text,
                        });
                    }
                    Ok(CommandAnswer::Output(text)) => {
                        this.show_answer(&typed.text, &text, cx);
                        cx.emit(ComposerEvent::Sent { text: original.text });
                    }
                    Ok(CommandAnswer::Send { message, display }) => {
                        let shown = Typed::new(display, &typed.skills);
                        this.send_prompt(message, shown, steer, original, cx)
                    }
                    // A skill the catalog did not list yet.
                    Ok(CommandAnswer::Skill { message, display }) => {
                        let mut skills = typed.skills.clone();
                        skills.push(name.clone());
                        let shown = Typed::new(display, &skills);
                        this.send_prompt(message, shown, steer, original, cx)
                    }
                    Ok(CommandAnswer::NotACommand) => {
                        this.send_typed(typed.clone(), steer, original, cx)
                    }
                    Err(why) => cx.emit(ComposerEvent::Problem {
                        title: format!("/{name} did not run"),
                        why,
                    }),
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// `/compact [what to keep]`: the backend summarizes the thread's conversation as a turn of
    /// its own (`Core::compact_session`), so the timeline shows its status lines and the footer
    /// shows it running. On the new-thread screen there is nothing to compact yet; a refusal (a
    /// turn is running) is a toast and the text stays in the input. `original` is what was typed
    /// (`None`: it was not asked for in the input, which stays as it is, a queued prompt being
    /// edited there too).
    fn compact(&mut self, focus: &str, original: Option<String>, cx: &mut Context<Self>) {
        let Some(session) = self.session().map(str::to_string) else {
            cx.emit(ComposerEvent::Notice {
                title: "Nothing to compact yet".to_string(),
                why: "Send a message first: /compact summarises a thread's conversation."
                    .to_string(),
            });
            return;
        };
        self.sending = true;
        cx.notify();
        let (backend, focus) = (self.backend.clone(), focus.to_string());
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { backend.compact(&session, &focus) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                match done {
                    Ok(()) => {
                        if let Some(text) = original {
                            cx.emit(ComposerEvent::Sent { text });
                        }
                    }
                    Err(why) => cx.emit(ComposerEvent::Problem {
                        title: "/compact did not run".to_string(),
                        why,
                    }),
                }
                // The footer shows the thread running.
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// "Compact now" on the context ring (CP12.13): `/compact` with nothing to keep in mind.
    pub fn compact_now(&mut self, cx: &mut Context<Self>) {
        // A message on its way: its turn is about to run.
        if !self.sending {
            self.compact("", None, cx);
        }
    }

    /// Shows what a command answered: in the timeline of the thread, or, with no thread yet, as
    /// a notice.
    fn show_answer(&mut self, command: &str, text: &str, cx: &mut Context<Self>) {
        match &self.thread {
            Some(thread) => thread.update(cx, |t, cx| t.show_command_note(command, text, cx)),
            None => cx.emit(ComposerEvent::Answer {
                command: command.to_string(),
                text: text.to_string(),
            }),
        }
    }

    /// The catalog the `/` menu searches: the core's (once read), the reports and the app's.
    pub fn commands(&self) -> Vec<CommandSpec> {
        let mut all = match &self.catalog {
            Catalog::Ready(listed) => mention::merged(listed.clone()),
            _ => mention::merged(Vec::new()),
        };
        if self.sent_message().is_some() {
            all.retain(|c| c.origin == CommandOrigin::Skill || !edit::only_answers(&c.name));
        }
        all
    }

    /// Whether the core's commands are still being read.
    pub fn commands_loading(&self) -> bool {
        matches!(self.catalog, Catalog::Idle | Catalog::Loading)
    }

    /// Whether a list already read is being read again.
    pub fn commands_refreshing(&self) -> bool {
        self.refreshing
    }

    /// Reads the core's commands (once; again after a failure).
    pub fn load_commands(&mut self, cx: &mut Context<Self>) {
        if matches!(self.catalog, Catalog::Loading | Catalog::Ready(_)) {
            return;
        }
        self.catalog = Catalog::Loading;
        self.read_commands(cx);
    }

    /// Reads them again, for the "/" menu that just opened: another program may have added or
    /// removed a skill since (CP11.12). The list read before stays until the new one is there.
    pub fn refresh_commands(&mut self, cx: &mut Context<Self>) {
        match self.catalog {
            Catalog::Ready(_) => {
                self.refreshing = true;
                self.read_commands(cx);
                cx.notify();
            }
            // The first read is on its way.
            Catalog::Loading => {}
            Catalog::Idle | Catalog::Failed(_) => self.load_commands(cx),
        }
    }

    /// Asks the core for the list; only the answer to the last one asked counts.
    fn read_commands(&mut self, cx: &mut Context<Self>) {
        self.catalog_read += 1;
        let read = self.catalog_read;
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let listed = cx.background_spawn(async move { backend.commands() }).await;
            let _ = this.update(cx, |this, cx| {
                if this.catalog_read != read {
                    return;
                }
                this.refreshing = false;
                match listed {
                    Ok(commands) => this.catalog = Catalog::Ready(commands),
                    // A read that failed keeps the list read before.
                    Err(_) if matches!(this.catalog, Catalog::Ready(_)) => {}
                    Err(why) => this.catalog = Catalog::Failed(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- the `@` menu ---------------------------------------------------------------------------

    /// The entries of the `@` menu for the word being typed.
    pub fn mentions(&self) -> Option<&Mentions> {
        self.mentions.as_ref()
    }

    /// Asks the core for the entries of `word` (`@src/ma`). Newest wins: an answer for an older
    /// word is dropped when it lands. The old entries stay shown meanwhile, so the menu does not
    /// flicker as the word grows.
    pub fn request_mentions(&mut self, word: &str, cx: &mut Context<Self>) {
        if self.mentions.as_ref().is_some_and(|m| m.word == word) {
            return;
        }
        self.mention_seq += 1;
        let seq = self.mention_seq;
        let kept = self.mentions.take().map(|m| m.items).unwrap_or_default();
        self.mentions = Some(Mentions {
            word: word.to_string(),
            items: kept,
            loading: true,
            error: None,
        });
        cx.notify();
        let backend = self.backend.clone();
        let scope = match &self.target {
            Target::Thread(id) => CompletionScope::Thread(id.clone()),
            Target::Edit(sent) => CompletionScope::Thread(sent.session.clone()),
            Target::Subagent(subagent) => CompletionScope::Thread(subagent.session.clone()),
            Target::Draft(project) => CompletionScope::Project(project.clone()),
        };
        let asked = word.to_string();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { backend.complete_path(&scope, &asked) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.mention_seq != seq {
                    return;
                }
                let Some(mentions) = this.mentions.as_mut() else {
                    return;
                };
                mentions.loading = false;
                match found {
                    Ok(items) => {
                        mentions.items = items;
                        mentions.error = None;
                    }
                    Err(why) => {
                        mentions.items.clear();
                        mentions.error = Some(why);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The `@` menu is not needed now.
    pub fn clear_mentions(&mut self, cx: &mut Context<Self>) {
        if self.mentions.take().is_some() {
            // Its answer, if one is on its way, is for nobody.
            self.mention_seq += 1;
            cx.notify();
        }
    }

    // --- attachments ----------------------------------------------------------------------------

    /// The attachments waiting to go with the next prompt.
    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }

    /// How many are being read.
    pub fn preparing(&self) -> usize {
        self.preparing
    }

    /// The thumbnail of an image attachment, ready to draw.
    pub fn thumb(&self, id: u64) -> Option<Arc<gpui_kit::Image>> {
        self.thumbs.get(&id).cloned()
    }

    /// Adds files or images (dropped, picked or pasted). They are read off the UI thread; what
    /// the core refuses (too large, not readable) comes back as [`ComposerEvent::Problem`] with
    /// the core's sentence, a file already attached as a notice, and what goes over
    /// [`MAX_ATTACHMENTS`] is left out.
    pub fn add_attachments(&mut self, sources: Vec<AttachmentSource>, cx: &mut Context<Self>) {
        if sources.is_empty() {
            return;
        }
        let room = MAX_ATTACHMENTS.saturating_sub(self.attachments.len() + self.preparing);
        if sources.len() > room {
            cx.emit(ComposerEvent::Problem {
                title: "Too many attachments".into(),
                why: attach::too_many().0,
            });
        }
        let sources: Vec<AttachmentSource> = sources.into_iter().take(room).collect();
        if sources.is_empty() {
            return;
        }
        self.preparing += sources.len();
        cx.notify();
        let backend = self.backend.clone();
        let count = sources.len();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    sources
                        .iter()
                        .map(|source| backend.prepare_attachment(source))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.preparing = this.preparing.saturating_sub(count);
                for prepared in read {
                    match prepared {
                        Ok(prepared) => this.take_prepared(prepared, cx),
                        Err(refusal) => this.not_attached(refusal, cx),
                    }
                }
                this.send_waiting(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn take_prepared(&mut self, prepared: attach::Prepared, cx: &mut Context<Self>) {
        if self.attachments.iter().any(|a| a.key == prepared.key) {
            cx.emit(ComposerEvent::Notice {
                title: "Already attached".into(),
                why: prepared.name,
            });
            return;
        }
        if self.attachments.len() >= MAX_ATTACHMENTS {
            cx.emit(ComposerEvent::Problem {
                title: "Too many attachments".into(),
                why: attach::too_many().0,
            });
            return;
        }
        self.keep(prepared);
    }

    fn keep(&mut self, prepared: attach::Prepared) {
        self.next_attachment += 1;
        let attachment = prepared.into_attachment(self.next_attachment);
        self.keep_thumb(&attachment);
        self.attachments.push(attachment);
    }

    fn keep_thumb(&mut self, attachment: &Attachment) {
        if let Some(png) = &attachment.thumb {
            self.thumbs.insert(
                attachment.id,
                Arc::new(gpui_kit::Image::from_bytes(
                    ImageFormat::Png,
                    png.as_ref().clone(),
                )),
            );
        }
    }

    /// Puts attachments in the strip as they are (stories and tests: nothing is read).
    pub fn seed_attachments(&mut self, prepared: Vec<attach::Prepared>, cx: &mut Context<Self>) {
        for prepared in prepared {
            self.take_prepared(prepared, cx);
        }
        cx.notify();
    }

    /// Takes an attachment off the prompt.
    pub fn remove_attachment(&mut self, id: u64, cx: &mut Context<Self>) {
        let before = self.attachments.len();
        self.attachments.retain(|a| a.id != id);
        self.thumbs.remove(&id);
        if self.attachments.len() != before {
            cx.notify();
        }
    }

    /// The images of the attachments as the thread's row shows them.
    pub(crate) fn row_images(attachments: &[Attachment]) -> Vec<crate::thread::data::Attachment> {
        attachments
            .iter()
            .filter(|a| a.kind == attach::Kind::Image)
            .filter_map(|a| {
                a.thumb.as_ref().map(|png| crate::thread::data::Attachment {
                    name: a.name.clone(),
                    mime: "image/png".into(),
                    bytes: png.clone(),
                })
            })
            .collect()
    }

    /// The other files of the attachments as the thread's row shows them.
    pub(crate) fn row_files(attachments: &[Attachment]) -> Vec<crate::thread::data::FileChip> {
        attachments
            .iter()
            .filter(|a| a.kind == attach::Kind::File)
            .map(|a| crate::thread::data::FileChip {
                name: a.name.clone(),
                size: Some(a.size as u64),
            })
            .collect()
    }

    /// A new admission id for a prompt this composer hands the core.
    fn next_admission(&mut self) -> String {
        self.counter += 1;
        format!("native-{}-{}", crate::model::system_now_ms(), self.counter)
    }

    /// What was put on a new thread beside its text: taken along when its folder is picked on
    /// the new-thread screen (CP12.10), where the composer is made anew for the other project.
    pub fn hand_over(&self) -> Carried {
        Carried {
            attachments: self.attachments.clone(),
            picks: self.picks.clone(),
            model: self.draft_model.clone(),
            agent: self.agent.clone(),
            agent_model_wanted: self.agent_model_wanted,
        }
    }

    /// Takes over what [`Self::hand_over`] gave, in a composer just made. An agent the other
    /// project does not have is dropped when its agents are read.
    pub fn take_over(&mut self, carried: Carried, cx: &mut Context<Self>) {
        for attachment in &carried.attachments {
            self.keep_thumb(attachment);
            self.next_attachment = self.next_attachment.max(attachment.id);
        }
        self.attachments = carried.attachments;
        self.picks = carried.picks;
        self.draft_model = carried.model;
        self.agent = carried.agent;
        self.agent_model_wanted = carried.agent_model_wanted;
        // The controls are read again, with the picks over them.
        self.invalidate(cx);
        cx.notify();
    }

    /// Holds Send while the new-thread screen checks out a branch (CP12.10): the thread's first
    /// message must not run in a folder that is changing.
    pub fn hold_send(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.held != held {
            self.held = held;
            cx.notify();
        }
    }

    /// Whether Send is held.
    pub fn held(&self) -> bool {
        self.held
    }

    /// The first prompt of a thread made from the new-thread screen: sent once the app model has
    /// opened the thread, with the picks made there.
    pub fn send_first(&mut self, request: SendRequest, picks: Picks, cx: &mut Context<Self>) {
        let Target::Thread(session) = self.target.clone() else {
            return;
        };
        // A command's prompt gives back what was typed (`/plan x`), not what it loaded.
        let original = request.shown();
        self.dispatch(&session, request, picks, original, cx);
    }

    fn dispatch(
        &mut self,
        session: &str,
        request: SendRequest,
        picks: Picks,
        original: Typed,
        cx: &mut Context<Self>,
    ) {
        self.sending = true;
        if let Some(thread) = &self.thread {
            let id = request.admission_id.clone();
            let shown = request.shown();
            let images = Self::row_images(&request.attachments);
            let files = Self::row_files(&request.attachments);
            thread.update(cx, |thread, _| {
                thread.expect_prompt_with(&id, shown, images, files)
            });
        }
        self.follow_copy(session, &request, cx);
        cx.notify();
        let (backend, session) = (self.backend.clone(), session.to_string());
        let sent_request = request.clone();
        cx.spawn(async move |this, cx| {
            let sent = cx
                .background_spawn(async move {
                    let sent = backend.send(&session, &sent_request, &picks);
                    // Here, not in the composer: it may be gone (another thread opened).
                    if let Some(copies) = backend.running_copies() {
                        copies.end(&session, &sent_request.copy);
                    }
                    sent
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                this.copying = None;
                match sent {
                    Ok(how) => {
                        match how {
                            Sent::Started => {
                                this.controls.running = true;
                            }
                            Sent::Queued => {
                                this.controls.running = true;
                                this.queued_texts
                                    .insert(request.admission_id.clone(), request.shown());
                            }
                            Sent::Steered => {
                                // No turn starts for it: the row is shown now.
                                this.drop_expected(&request.admission_id, cx);
                                if let Some(thread) = &this.thread {
                                    thread.update(cx, |t, cx| {
                                        t.show_user_now(request.shown(), cx)
                                    });
                                }
                            }
                        }
                        // What went with the prompt is the thread's now; what was added while
                        // the send was on its way stays for the next one.
                        let sent: Vec<u64> = request.attachments.iter().map(|a| a.id).collect();
                        this.attachments.retain(|a| !sent.contains(&a.id));
                        this.thumbs.retain(|id, _| !sent.contains(id));
                        cx.emit(ComposerEvent::Sent { text: original.text });
                        this.invalidate(cx);
                    }
                    Err(why) => {
                        this.drop_expected(&request.admission_id, cx);
                        // The first send of a new thread fails in a composer that never held
                        // the attachments: they are given back.
                        if this.attachments.is_empty() && !request.attachments.is_empty() {
                            for attachment in &request.attachments {
                                this.keep_thumb(attachment);
                            }
                            this.attachments = request.attachments.clone();
                            // Their ids came from the other composer: the next one is past them.
                            let top = this.attachments.iter().map(|a| a.id).max().unwrap_or(0);
                            this.next_attachment = this.next_attachment.max(top);
                        }
                        cx.emit(ComposerEvent::Failed {
                            typed: original,
                            why,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the running turn.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.subagent().is_some() {
            return self.stop_child(cx);
        }
        let Target::Thread(session) = self.target.clone() else {
            return;
        };
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let stopped = cx
                .background_spawn(async move { backend.stop(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = stopped {
                    cx.emit(ComposerEvent::Problem {
                        title: "Could not stop the turn".into(),
                        why,
                    });
                }
                this.invalidate(cx);
            });
        })
        .detach();
    }

    // --- the queue ----------------------------------------------------------------------------

    /// Takes a queued prompt out of the queue.
    pub fn remove_queued(&mut self, id: &str, cx: &mut Context<Self>) {
        self.queued_texts.remove(id);
        if let Some(thread) = &self.thread {
            thread.update(cx, |thread, _| thread.withdraw_prompt(id));
        }
        if self.editing.as_deref() == Some(id) {
            self.editing = None;
            cx.emit(ComposerEvent::EditEnded);
        }
        self.queue_op(
            QueueOp::Remove(id.to_string()),
            "Could not remove the prompt",
            cx,
        );
    }

    /// "Send now": the running turn is stopped and the queued prompt runs next, at once.
    pub fn send_queued_now(&mut self, id: &str, cx: &mut Context<Self>) {
        self.queue_op(
            QueueOp::SendNow(id.to_string()),
            "Could not send the prompt now",
            cx,
        );
    }

    /// The queued prompt's Steer switch: on, it goes in at the agent's next step; off, it waits
    /// for the turn to end.
    pub fn set_queued_steer(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        self.queue_op(
            QueueOp::SetSteer {
                id: id.to_string(),
                on,
            },
            "Could not change the prompt",
            cx,
        );
    }

    /// Puts a queued prompt's text in the input to be changed; the next send replaces it.
    pub fn begin_edit(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(item) = self.controls.queue.iter().find(|q| q.id == id) else {
            return;
        };
        let typed = item.typed();
        self.editing = Some(id.to_string());
        self.edited = typed.clone();
        cx.emit(ComposerEvent::Edit { typed });
        cx.notify();
    }

    /// Gives up editing a queued prompt (it stays as it was).
    pub fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            cx.emit(ComposerEvent::EditEnded);
            cx.notify();
        }
    }

    fn replace_queued(&mut self, id: &str, typed: Typed, original: Typed, cx: &mut Context<Self>) {
        self.sending = true;
        cx.notify();
        let (backend, session) = (self.backend.clone(), self.session().map(str::to_string));
        // The edit is a new admission: its row shows when its turn starts, as any queued prompt's
        // (expected before the op, so a turn that starts it at once finds it).
        let new_id = self.next_admission();
        if let Some(thread) = &self.thread {
            let shown = typed.clone();
            thread.update(cx, |t, _| t.expect_prompt(&new_id, shown));
        }
        let old = id.to_string();
        let (asked, new) = ((old.clone(), typed.clone()), new_id.clone());
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    let session = session.ok_or("There is no thread to edit.")?;
                    let (id, typed) = asked;
                    // The queue holds what is sent: the skills are loaded again.
                    let text = if typed.skills.is_empty() {
                        typed.text
                    } else {
                        backend.skill_prompt(&typed.text, &typed.skills)?
                    };
                    let op = QueueOp::Replace {
                        id,
                        text,
                        new_id: new,
                    };
                    backend.queue_op(&session, &op)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                match done {
                    Ok(()) => {
                        // The old admission will never start; the new one is ours to give back
                        // should it fail to start.
                        this.queued_texts.remove(&old);
                        this.drop_expected(&old, cx);
                        this.queued_texts.insert(new_id, typed);
                        cx.emit(ComposerEvent::EditEnded);
                        cx.emit(ComposerEvent::Sent { text: original.text });
                    }
                    Err(why) => {
                        // Still being edited: the text stays where it is (the read below ends
                        // the edit when the prompt is no longer queued).
                        this.drop_expected(&new_id, cx);
                        this.editing = Some(old);
                        cx.emit(ComposerEvent::Failed {
                            typed: original,
                            why,
                        });
                    }
                }
                this.invalidate(cx);
            });
        })
        .detach();
    }

    fn queue_op(&mut self, op: QueueOp, title: &'static str, cx: &mut Context<Self>) {
        let (backend, session) = (self.backend.clone(), self.session().map(str::to_string));
        let Some(session) = session else {
            return;
        };
        // What "Undo" will name, read before it leaves the list.
        let discarded = match &op {
            QueueOp::Remove(id) => self.controls.queue.iter().find(|q| &q.id == id).map(|q| {
                ComposerEvent::Discarded {
                    session: session.clone(),
                    admission_id: id.clone(),
                    text: q.text.clone(),
                }
            }),
            _ => None,
        };
        // The list changes at once; the read that follows says what the core has.
        match &op {
            QueueOp::Remove(id) | QueueOp::SendNow(id) => {
                self.controls.queue.retain(|q| &q.id != id);
                cx.notify();
            }
            QueueOp::SetSteer { id, on } => {
                if let Some(item) = self.controls.queue.iter_mut().find(|q| &q.id == id) {
                    item.steer = *on;
                    cx.notify();
                }
            }
            // The read that follows shows it at its place.
            QueueOp::Restore(_) | QueueOp::Replace { .. } => {}
        }
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { backend.queue_op(&session, &op) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Err(why) => cx.emit(ComposerEvent::Problem {
                        title: title.into(),
                        why,
                    }),
                    Ok(()) => {
                        if let Some(discarded) = discarded {
                            cx.emit(discarded);
                        }
                    }
                }
                this.invalidate(cx);
            });
        })
        .detach();
    }

    // --- the footer's picks -------------------------------------------------------------------

    /// The models the endpoints offer, for the picker: the app's list ([`ModelList`], read at
    /// start-up and every ten minutes), shown at once and followed as it is read again. Asks the
    /// endpoints only when there is no list yet (the first read failed or is not made).
    pub fn load_choices(&mut self, cx: &mut Context<Self>) {
        self.follow_models(cx);
        let Some((list, _)) = &self.models else {
            return;
        };
        list.update(cx, |list, cx| list.ensure(cx));
        self.choices = list.read(cx).choices();
        cx.notify();
    }

    /// Follows the app's model list without asking for it: the chip names the model by the
    /// endpoint's readable name, and the picker has the favourites and recent picks.
    fn follow_models(&mut self, cx: &mut Context<Self>) {
        if self.models.is_some() {
            return;
        }
        let list = ModelList::shared(&self.backend, cx);
        let followed = cx.observe(&list, |this, list, cx| {
            this.choices = list.read(cx).choices();
            cx.notify();
        });
        self.choices = list.read(cx).choices();
        self.models = Some((list, followed));
    }

    /// The favourite and recently picked models.
    pub fn model_memory(&self, cx: &gpui_kit::App) -> ModelMemory {
        self.models
            .as_ref()
            .map(|(list, _)| list.read(cx).memory().clone())
            .unwrap_or_default()
    }

    /// Stars a model in the picker, or takes its star off.
    pub fn toggle_favourite(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        self.follow_models(cx);
        if let Some((list, _)) = &self.models {
            list.update(cx, |list, cx| list.toggle_favourite(provider, model, cx));
        }
    }

    /// A model was picked in one of this composer's pickers.
    pub fn used_model(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        self.follow_models(cx);
        if let Some((list, _)) = &self.models {
            list.update(cx, |list, cx| list.used(provider, model, cx));
        }
    }

    /// [`Self::model_title`] where only the id is known (a subagent's model).
    pub fn title_of(&self, model: &str, cx: &gpui_kit::App) -> String {
        ModelList::title_of(&self.backend, model, cx)
    }

    /// What a button calls `model` at `provider`: the endpoint's readable name, else the id.
    pub fn model_title(&self, provider: &str, model: &str) -> String {
        match &self.choices {
            Choices::Ready(choices) => choices
                .find(provider, model)
                .map_or_else(|| model.to_string(), |e| e.title().to_string()),
            _ => model.to_string(),
        }
    }

    /// Picks the model of the next turn (applied from the next turn, as the core defers a pick
    /// made while a turn runs). On the new-thread screen it also becomes the default for new
    /// threads.
    pub fn pick_model(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        self.used_model(provider, model, cx);
        // A read in flight started before the pick: it is read again, not shown.
        self.generation += 1;
        self.controls.provider = provider.to_string();
        self.controls.model = model.to_string();
        self.controls.provider_name = self
            .provider_name(provider)
            .unwrap_or_else(|| provider.to_string());
        cx.notify();
        let (backend, target) = (self.backend.clone(), self.target.clone());
        let (provider, model) = (provider.to_string(), model.to_string());
        if matches!(target, Target::Draft(_)) {
            self.draft_model = Some((provider.clone(), model.clone()));
            // A pick made after the agent's model wins over it.
            self.agent_model = None;
            self.agent_model_wanted = false;
        }
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    match target {
                        Target::Thread(session) => backend.pick(
                            &session,
                            &Pick::Model {
                                provider: provider.clone(),
                                model: model.clone(),
                            },
                        ),
                        Target::Draft(_) => backend.set_default_model(&provider, &model),
                        // Its editor has no footer to pick in.
                        Target::Edit(_) | Target::Subagent(_) => Ok(()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = done {
                    cx.emit(ComposerEvent::Problem {
                        title: "Could not change the model".into(),
                        why,
                    });
                    this.invalidate(cx);
                } else if this.session().is_some() {
                    // A pick made mid-turn is the core's to defer: read what it says.
                    this.invalidate(cx);
                }
            });
        })
        .detach();
    }

    /// The model a new thread was given: the picked agent's, else the one picked.
    fn chosen_model(&self) -> Option<&(String, String)> {
        self.agent_model.as_ref().or(self.draft_model.as_ref())
    }

    /// The agents a new thread can have; empty for any other composer.
    pub fn agents(&self) -> &[AgentChoice] {
        &self.agents
    }

    /// The agent picked for the new thread.
    pub fn agent(&self) -> Option<&AgentChoice> {
        let name = self.agent.as_deref()?;
        self.agents.iter().find(|a| a.name == name)
    }

    /// Picks the new thread's agent (`None`: no agent). Its model, when it names one that is set
    /// up here, becomes the thread's; without one, or without an agent, the model is the one
    /// picked before, or Settings'.
    pub fn pick_agent(&mut self, name: Option<&str>, cx: &mut Context<Self>) {
        let choice = name.and_then(|n| self.agents.iter().find(|a| a.name == n));
        self.agent = choice.map(|a| a.name.clone());
        let model = choice.and_then(|a| a.model.clone());
        self.agent_model_wanted = choice.is_some();
        self.use_agent_model(model, cx);
        cx.notify();
    }

    fn use_agent_model(&mut self, model: Option<(String, String)>, cx: &mut Context<Self>) {
        if model == self.agent_model {
            return;
        }
        self.agent_model = model;
        if let Some((provider, model)) = self.chosen_model().cloned() {
            self.controls.provider_name = self
                .provider_name(&provider)
                .unwrap_or_else(|| provider.clone());
            self.controls.provider = provider;
            self.controls.model = model;
        }
        // Settings' model is read again when nothing is chosen.
        self.invalidate(cx);
    }

    /// Reads the agents again (a new thread's composer only): at the start, when the menu opens
    /// and when Settings closes. The list read before stays until the new one is there.
    pub fn refresh_agents(&mut self, cx: &mut Context<Self>) {
        let Target::Draft(project) = &self.target else {
            return;
        };
        let (backend, project) = (self.backend.clone(), project.clone());
        self.agents_read += 1;
        let read = self.agents_read;
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_spawn(async move { backend.agent_choices(&project) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.agents_read != read {
                    return;
                }
                match listed {
                    Ok(agents) => this.take_agents(agents, cx),
                    Err(why) => tracing::warn!("reading the agents: {why}"),
                }
            });
        })
        .detach();
    }

    fn take_agents(&mut self, agents: Vec<AgentChoice>, cx: &mut Context<Self>) {
        // (An agent carried from another project may be missing from an equal, empty list.)
        if agents == self.agents && (self.agent.is_none() || self.agent().is_some()) {
            return;
        }
        self.agents = agents;
        // The picked one may be gone, or ask for another model now, or for one set up since.
        match (self.agent().map(|a| a.model.clone()), self.agent.is_some()) {
            (Some(model), _) if self.agent_model_wanted => self.use_agent_model(model, cx),
            (None, true) => self.pick_agent(None, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Picks the reasoning effort (`None`: Settings' again).
    pub fn pick_effort(&mut self, effort: Option<&str>, cx: &mut Context<Self>) {
        self.generation += 1;
        self.controls.effort = effort.unwrap_or_default().to_string();
        cx.notify();
        let effort = effort.map(str::to_string);
        match self.target.clone() {
            Target::Draft(_) => self.picks.effort = Some(effort),
            Target::Edit(_) | Target::Subagent(_) => {}
            Target::Thread(session) => self.apply_pick(session, Pick::Effort(effort), cx),
        }
    }

    /// Picks the permission mode.
    pub fn pick_mode(&mut self, mode: super::data::Mode, cx: &mut Context<Self>) {
        self.generation += 1;
        self.controls.mode = mode;
        cx.notify();
        match self.target.clone() {
            Target::Draft(_) => self.picks.mode = Some(mode),
            Target::Edit(_) | Target::Subagent(_) => {}
            Target::Thread(session) => self.apply_pick(session, Pick::Mode(mode), cx),
        }
    }

    fn apply_pick(&mut self, session: String, pick: Pick, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { backend.pick(&session, &pick) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = done {
                    cx.emit(ComposerEvent::Problem {
                        title: "Could not change that".into(),
                        why,
                    });
                }
                // What the core now says (a read that raced the pick is not the last word).
                this.invalidate(cx);
            });
        })
        .detach();
    }
}
