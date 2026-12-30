//! The app-level model: the one GPUI entity the views read the projects and threads from, and the
//! only thing that talks to the backend ([`Backend`]: `athena_core::Core`, or a fixture). Views
//! never call the runtime or the core (docs/native-ui/README.md, "Architecture"): they read this
//! model, and ask it to do things.
//!
//! What it holds: the last [`Snapshot`] (projects and threads), which thread is open
//! ([`Selection`]), and the marks the core's list does not have (a thread that finished while the
//! user was in another is *unread*, one whose last turn failed is *failed*; both for this run, as
//! t3code's `lastVisitedAt` is per browser). Both say "not looked at yet": opening the thread
//! takes them away, and a turn that ends in the thread on screen in the window in front leaves
//! none ([`AppModel::on_screen`]). With the threads that wait they are the number on the taskbar
//! icon ([`AppModel::need_you`], CP11.16).
//!
//! How it works, and why the list never waits:
//! - **Edits are optimistic.** [`AppModel::apply`] changes the snapshot at once
//!   ([`Snapshot::apply`]), then runs the [`Op`] on GPUI's background executor, then re-reads the
//!   list so the core's answer wins; a failure shows a toast and the re-read puts the old state
//!   back. Edits reach the backend **one at a time, in the order the user made them** (a queue):
//!   two quick renames of one thread must not land in the store the other way round. No handler or `render` ever blocks (ground rule 5: the core's store, file and git work
//!   happens on the background thread inside [`Backend`]).
//! - **One re-read at a time**, coalesced: events that change the list (a turn started or ended, a
//!   title) set a dirty flag while a read is in flight; a read that arrives while an edit is still
//!   running is dropped (the edit's own re-read follows).
//! - **Core events** arrive on a channel a GPUI task drains ([`AppModel::on_event`]): turn
//!   start and end set the working, unread and failed marks, and a few become toasts
//!   ([`ModelEvent::Toast`]): a failed turn, a queued prompt that could not start, the curator's
//!   result, a background review's changes. The workspace subscribes and shows them.
//!
//! Start-up: [`AppModel::starting`] is an empty model that shows nothing yet;
//! [`AppModel::connect`] gives it its backend (the app builds the `Core` on a background thread
//! and calls it when ready, so the window opens at once).
//!
//! The open thread (Phase 4): opening a thread makes its [`ThreadModel`] (its history is read a
//! page at a time from the backend), and the core's events for that thread are handed to it
//! before the model looks at them itself. One thread model at a time: a thread that is not open
//! keeps streaming in the core and shows what it stored when it is opened.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, Subscription, Task};
use athena_core::CoreEvent;
use athena_core::wake::Rest;
use athena_runtime::TurnStatus;

use crate::design::toast::{Kind, ToastSpec};
use crate::settings::editor::{Editor, EditorChoice};
use crate::sidebar::data::{self, Marks, Op, Snapshot};
use crate::thread::composer::ask::{Asks, Request};
use crate::thread::composer::data::{Picks, SendRequest};
use crate::thread::composer::{ComposerEvent, ComposerModel, Target};
use crate::thread::{ThreadEvent, ThreadModel};

pub mod backend;
pub mod fixture;
pub mod import;
pub mod models;
pub mod replay;
pub mod update;

pub use backend::{Backend, CoreBackend, FixtureBackend};

/// What is open in the main area.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    /// Nothing (the "pick a thread" state).
    #[default]
    None,
    /// A stored thread.
    Thread(String),
    /// A new thread not yet sent (nothing is stored until the first message, Phase 5), in the
    /// project with this id.
    Draft(String),
}

/// Where the model is in starting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The backend is being opened; nothing to show yet.
    Starting,
    Ready,
    /// The backend could not be opened (why).
    Failed(String),
}

/// What the model tells the views beyond "something changed".
#[derive(Clone, Debug, PartialEq)]
pub enum ModelEvent {
    /// A notice to show; `open` is a thread its action opens.
    Toast {
        spec: ToastSpec,
        open: Option<ToastLink>,
    },
    /// A thread began to wait for the user (an approval or a question): the frame decides whether
    /// to flash the taskbar and show a notification (`crate::notify`). Said once per request.
    Waiting { session: String },
    /// A thread waits no more (its last request was answered or settled).
    Resumed { session: String },
    /// A thread's work ended, done or (`failed`: any of its turns failed) not: sent once the
    /// thread goes idle, so prompts queued behind a turn give one notice, not one each; a last
    /// turn the user stopped says nothing. One whose subagents run on is not finished (CP12.5): it
    /// is sent after the turn that reports their results, or, where none does, when the last of
    /// them has ended. The frame decides whether to show a notification
    /// (`crate::notify`).
    TurnFinished { session: String, failed: bool },
    /// The editors found on this machine changed (an open Settings screen lists them again).
    EditorsFound,
    /// The installer of an update was started: the frame closes the app so it can replace the
    /// files (CP10.6).
    InstallStarted { version: String },
}

/// What a toast's action opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastLink {
    Thread(String),
    /// A page of the settings (`crate::thread::OpenScreen`'s `screen` and `target`).
    Screen { screen: String, target: String },
    /// "Undo" (CP12.13): brings back what the toast says was taken.
    Undo(Undo),
}

/// How long a toast offers "Undo".
pub const UNDO_TTL: std::time::Duration = std::time::Duration::from_secs(8);

/// A toast that offers to take back what it reports (CP12.13).
pub fn undo_toast(title: impl Into<String>, description: impl Into<String>) -> ToastSpec {
    ToastSpec::new(Kind::Success, title.into())
        .description(description.into())
        .action("Undo")
        .ttl(UNDO_TTL)
}

/// What one "Undo" brings back. Nothing destructive waits for the toast to go: the thing is
/// taken at once, so closing the app loses nothing half-done, and each toast undoes its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undo {
    /// An archived thread. `reopen`: it was on screen, and this is what was shown instead right
    /// after: it is opened again only if the user has not gone elsewhere since.
    Thread {
        id: String,
        pinned: bool,
        reopen: Option<Selection>,
    },
    /// A removed project (`reopen` as above, for its open thread or new-thread screen).
    Project { id: String, reopen: Selection },
    /// An archived skill, and its folder in the archive.
    Skill { name: String, folder: String },
    /// A prompt taken out of a thread's queue.
    Queued { session: String, admission_id: String },
}

/// An edit waiting for the backend, with what to offer once it is done.
#[derive(Clone)]
struct QueuedOp {
    op: Op,
    offer: Option<Offer>,
}

/// The "Undo" toast an edit offers when it has gone through.
#[derive(Clone)]
struct Offer {
    title: &'static str,
    description: String,
    undo: Undo,
    /// It took what was on screen.
    was_open: bool,
}

impl ToastLink {
    fn screen(screen: &str) -> Self {
        Self::Screen {
            screen: screen.to_string(),
            target: String::new(),
        }
    }
}

/// A background review that finished while the app ran (the core keeps no list of them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewNote {
    pub session_id: String,
    /// The thread's title when the review ended.
    pub title: String,
    /// One line per change, as the core says it.
    pub actions: Vec<String>,
    /// Asked for with `/refine`.
    pub requested: bool,
    pub at_ms: i64,
}

impl ReviewNote {
    /// Something it made waits for the user's approval.
    pub fn waiting(&self) -> bool {
        self.actions
            .iter()
            .any(|a| a.contains("waiting for your approval"))
    }
}

/// The reviews kept for the Review results page.
const REVIEWS_KEPT: usize = 50;

/// The projects and threads, the selection and the marks.
pub struct AppModel {
    backend: Option<Arc<dyn Backend>>,
    snapshot: Snapshot,
    selected: Selection,
    unread: HashSet<String>,
    failed: HashSet<String>,
    /// The window is the one in front (the frame says so): what is open in it is looked at.
    in_front: bool,
    /// Threads whose turn ended and that have not gone idle yet (prompts queued), and whether
    /// any of those turns failed: announced once, on `Idle`.
    ended: HashMap<String, bool>,
    /// Threads the events say are working or waiting: they stay so across a re-read that ran
    /// before the core caught up, until their end event.
    working: HashSet<String>,
    waiting: HashSet<String>,
    /// Each thread's subagents that run, open or not (the sidebar's count, CP12.4): by their id,
    /// which run it is and whether it goes on in the background.
    running: HashMap<String, HashMap<String, (u64, bool)>>,
    /// How each idle thread's background work stands, as the core said it last (CP12.5).
    rests: HashMap<String, Rest>,
    /// The idle threads that are not finished, because their subagents run on ([`Rest::goes_on`]),
    /// and whether the user was told of their end already (a failure is told at once).
    unsettled: HashMap<String, bool>,
    /// The approvals and questions of every thread, open or not (CP5.3): what the sidebar marks
    /// and what a thread shows when it is opened.
    asks: Asks,
    phase: Phase,
    clock: fn() -> i64,
    reading: bool,
    dirty: bool,
    /// Edits made and not answered by the backend yet (the first one is running).
    queue: VecDeque<QueuedOp>,
    /// Threads and projects archived or removed in this run (CP12.13): they are not in the list,
    /// and what the app holds about them (their marks, their drafts) is kept for "Undo".
    taken_away: HashSet<String>,
    /// A list was read (or given) at least once.
    loaded: bool,
    events_task: Option<Task<()>>,
    /// The open thread's model.
    thread: Option<Entity<ThreadModel>>,
    /// The clock the open thread's durations use.
    thread_clock: Option<fn() -> i64>,
    /// What the open thread tells (a branch was made).
    thread_subscription: Option<Subscription>,
    /// A thread made by "Branch from here", opened as soon as the list has it.
    open_when_listed: Option<String>,
    /// The open thread's (or the new-thread screen's) composer.
    composer: Option<Entity<ComposerModel>>,
    composer_subscription: Option<Subscription>,
    /// The first prompt of a thread just made from the new-thread screen: sent from the new
    /// thread's composer once the list has the thread and it is open.
    first_prompt: Option<FirstPrompt>,
    /// The editor "open in editor" starts (Settings ▸ General), handed to every backend.
    editor: Editor,
    /// The editors found on this machine (read when the backend is attached, again when the
    /// "Open in" menu or Settings opens): the details card's "Open in" button and its menu, and
    /// Settings' editor list.
    editors: Vec<EditorChoice>,
    /// A look for the editors is under way.
    editors_reading: bool,
    /// The skills curator's run, from the core's `CuratorStarted` and `CuratorFinished` events
    /// (Settings ▸ Maintenance shows it).
    curator: CuratorRun,
    /// The reviews that finished in this run, newest first.
    reviews: Vec<ReviewNote>,
    /// Counts what changed memory or skills behind the screens' back (a review, a curator run).
    learning_revision: u64,
    /// Finding, downloading and installing a newer Athena (Settings, About; CP10.6).
    update: update::UpdateState,
    /// The import of another app's threads (Settings, General; CP11.19).
    import: import::ImportRun,
}

/// What the app knows of the curator's latest run in this session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CuratorRun {
    /// A run is going.
    pub running: bool,
    /// How the last run in this session ended: `(ok, its lines)`.
    pub last: Option<(bool, Vec<String>)>,
}

/// A prompt waiting for its new thread to be opened.
struct FirstPrompt {
    session: String,
    request: SendRequest,
    picks: Picks,
}

impl EventEmitter<ModelEvent> for AppModel {}

/// Milliseconds since the epoch.
pub fn system_now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl AppModel {
    /// A model whose backend is still being opened.
    pub fn starting() -> Self {
        Self {
            backend: None,
            snapshot: Snapshot::default(),
            selected: Selection::None,
            unread: HashSet::new(),
            failed: HashSet::new(),
            in_front: true,
            ended: HashMap::new(),
            working: HashSet::new(),
            waiting: HashSet::new(),
            running: HashMap::new(),
            rests: HashMap::new(),
            unsettled: HashMap::new(),
            asks: Asks::default(),
            phase: Phase::Starting,
            clock: system_now_ms,
            reading: false,
            dirty: false,
            queue: VecDeque::new(),
            taken_away: HashSet::new(),
            loaded: false,
            events_task: None,
            thread: None,
            thread_clock: None,
            thread_subscription: None,
            composer: None,
            composer_subscription: None,
            first_prompt: None,
            open_when_listed: None,
            editor: Editor::default(),
            editors: Vec::new(),
            editors_reading: false,
            curator: CuratorRun::default(),
            reviews: Vec::new(),
            learning_revision: 0,
            update: update::UpdateState::default(),
            import: import::ImportRun::default(),
        }
    }

    /// A model over `backend`, read at once (a fixture answers on the spot; the real core on its
    /// background read).
    pub fn with_backend(backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let mut model = Self::starting();
        model.connect(backend, cx);
        model
    }

    /// A model over `backend` that already shows `snapshot` (what the backend holds): nothing
    /// waits for the first read. For fixtures, the gallery and tests.
    pub fn with_snapshot(
        backend: Arc<dyn Backend>,
        snapshot: Snapshot,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut model = Self::starting();
        model.snapshot = snapshot;
        model.loaded = true;
        model.attach(backend, cx);
        model.phase = Phase::Ready;
        model
    }

    /// The fixture model (fake projects and threads, the fixed clock).
    pub fn fixture(cx: &mut Context<Self>) -> Self {
        let snapshot = fixture::snapshot();
        let backend = FixtureBackend::new(snapshot.clone());
        Self::with_snapshot(backend, snapshot, cx).with_clock(|| fixture::NOW_MS)
    }

    /// Starts with this thread open (the stories build their state this way: a story is rebuilt
    /// on every frame, so it must not notify anyone).
    pub fn with_open(mut self, id: &str) -> Self {
        self.selected = Selection::Thread(id.to_string());
        self
    }

    /// Starts with these threads marked finished-and-unseen.
    pub fn with_unread(mut self, ids: &[&str]) -> Self {
        self.unread = ids.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Starts with these threads marked failed.
    pub fn with_failed(mut self, ids: &[&str]) -> Self {
        self.failed = ids.iter().map(|s| s.to_string()).collect();
        self
    }

    /// The clock the relative times use.
    pub fn with_clock(mut self, clock: fn() -> i64) -> Self {
        self.clock = clock;
        self
    }

    /// Gives a starting model its backend: reads the list and follows the core's events.
    pub fn connect(&mut self, backend: Arc<dyn Backend>, cx: &mut Context<Self>) {
        self.phase = Phase::Ready;
        // The endpoints' models, read once now in the background and kept for every picker
        // (CP8.10, [`models`]).
        let list = models::ModelList::shared(&backend, cx);
        list.update(cx, |list, cx| list.ensure(cx));
        self.attach(backend, cx);
        self.refresh(cx);
        cx.notify();
    }

    /// Follows the backend's events and uses it for edits, without reading the list.
    fn attach(&mut self, backend: Arc<dyn Backend>, cx: &mut Context<Self>) {
        if let Some(events) = backend.events() {
            self.events_task = Some(cx.spawn(async move |this, cx| {
                let mut events = events;
                while let Some(event) = events.recv().await {
                    if this
                        .update(cx, |this, cx| this.on_event(event, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        backend.set_editor(self.editor.clone());
        let known = backend.editors_known();
        self.backend = Some(backend);
        // What was found already shows at once; the logos are read (cache files) either way.
        if let Some(editors) = known {
            self.editors = editors;
        }
        self.read_editors(false, cx);
    }

    /// Looks for the editors on this machine again, in the background (the "Open in" menu
    /// opening, Settings opening): one installed meanwhile shows up, one removed goes.
    pub fn refresh_editors(&mut self, cx: &mut Context<Self>) {
        self.read_editors(true, cx);
    }

    fn read_editors(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if self.editors_reading {
            return;
        }
        self.editors_reading = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { backend.editors(refresh) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.editors_reading = false;
                if this.editors != found {
                    this.editors = found;
                    cx.emit(ModelEvent::EditorsFound);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The editor "open in editor" starts; given to the backend now and to any later one.
    pub fn set_editor(&mut self, editor: Editor) {
        if let Some(backend) = &self.backend {
            backend.set_editor(editor.clone());
        }
        self.editor = editor;
    }

    /// The editor in use.
    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    /// The editors found on this machine, in the order Automatic picks them.
    pub fn editors(&self) -> &[EditorChoice] {
        &self.editors
    }

    /// The reviews that finished since the app started, newest first.
    pub fn reviews(&self) -> &[ReviewNote] {
        &self.reviews
    }

    /// Changes whenever a review or a curator run ends.
    pub fn learning_revision(&self) -> u64 {
        self.learning_revision
    }

    /// The curator's latest run (Settings ▸ Maintenance).
    pub fn curator(&self) -> &CuratorRun {
        &self.curator
    }

    /// The backend could not be opened.
    pub fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        self.phase = Phase::Failed(why);
        cx.notify();
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The list was read (or given) at least once: what it lacks is gone, not still to come (the
    /// session tabs drop the tabs of threads that are gone only then).
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn selected(&self) -> &Selection {
        &self.selected
    }

    /// Now, for relative times.
    pub fn now_ms(&self) -> i64 {
        (self.clock)()
    }

    /// The marks the status of a thread needs besides the core's list.
    pub fn marks(&self) -> Marks<'_> {
        Marks {
            unread: Some(&self.unread),
            failed: Some(&self.failed),
        }
    }

    /// The thread the user is looking at: the open one, while the window is in front.
    pub fn on_screen(&self) -> Option<&str> {
        self.open_thread().filter(|_| self.in_front)
    }

    /// How many threads need the user (the count on the taskbar icon): the sidebar's own marks,
    /// but for the thread on screen.
    pub fn need_you(&self) -> usize {
        data::need_you(&self.snapshot.threads, &self.marks(), self.on_screen())
    }

    /// The thread to go to next of those that need the user ([`data::next_needing`]).
    pub fn next_needing(&self) -> Option<String> {
        data::next_needing(&self.snapshot.threads, &self.marks(), self.open_thread())
    }

    /// The window came to the front, or went behind another. Coming to the front shows the open
    /// thread, whose marks go; the other threads keep theirs.
    pub fn set_in_front(&mut self, in_front: bool, cx: &mut Context<Self>) {
        if self.in_front == in_front {
            return;
        }
        self.in_front = in_front;
        if let Some(id) = self.on_screen().map(str::to_string)
            && self.looked_at(&id)
        {
            cx.notify();
        }
    }

    /// The user has seen the thread: it is neither unread nor failed any more. Says whether it was.
    fn looked_at(&mut self, id: &str) -> bool {
        let unread = self.unread.remove(id);
        self.failed.remove(id) || unread
    }

    /// Marks a thread finished-and-unseen, or not (fixtures and the stories; a core event does it
    /// in the app).
    pub fn set_unread(&mut self, id: &str, unread: bool, cx: &mut Context<Self>) {
        if unread {
            self.unread.insert(id.to_string());
        } else {
            self.unread.remove(id);
        }
        cx.notify();
    }

    /// Marks a thread whose last turn failed, or not.
    pub fn set_failed(&mut self, id: &str, failed: bool, cx: &mut Context<Self>) {
        if failed {
            self.failed.insert(id.to_string());
        } else {
            self.failed.remove(id);
        }
        cx.notify();
    }

    pub fn unread(&self) -> &HashSet<String> {
        &self.unread
    }

    pub fn failed(&self) -> &HashSet<String> {
        &self.failed
    }

    /// The id of the open thread, if one is open.
    pub fn open_thread(&self) -> Option<&str> {
        match &self.selected {
            Selection::Thread(id) => Some(id),
            _ => None,
        }
    }

    /// The approvals and questions of every thread.
    pub fn asks(&self) -> &Asks {
        &self.asks
    }

    /// The title of a listed thread (a notification's heading).
    pub fn thread_title(&self, session: &str) -> String {
        self.title_of(session)
    }

    /// The open thread's model (once [`Self::open`] made it).
    /// The backend the model reads and edits through (`None` while it is still starting).
    pub fn backend(&self) -> Option<Arc<dyn Backend>> {
        self.backend.clone()
    }

    pub fn thread(&self) -> Option<&Entity<ThreadModel>> {
        self.thread.as_ref()
    }

    /// The clock the open thread's durations use (fixtures: a fixed one).
    pub fn with_thread_clock(mut self, clock: fn() -> i64) -> Self {
        self.thread_clock = Some(clock);
        self
    }

    /// The composer of the open thread or of the new-thread screen.
    pub fn composer(&self) -> Option<&Entity<ComposerModel>> {
        self.composer.as_ref()
    }

    /// Makes the models of what is open (the thread's, and its composer) and drops the ones of
    /// what is not.
    fn sync_thread(&mut self, cx: &mut Context<Self>) {
        self.sync_thread_model(cx);
        self.sync_composer(cx);
    }

    /// The composer follows the selection: a thread's, or a new thread's in a project.
    fn sync_composer(&mut self, cx: &mut Context<Self>) {
        let wanted = match &self.selected {
            Selection::Thread(id) => Some(Target::Thread(id.clone())),
            Selection::Draft(project) => Some(Target::Draft(project.clone())),
            Selection::None => None,
        };
        let current = self.composer.as_ref().map(|c| c.read(cx).target().clone());
        if wanted == current {
            return;
        }
        self.composer = match (wanted, self.backend.clone()) {
            (Some(target), Some(backend)) => {
                let thread = self
                    .thread
                    .clone()
                    .filter(|_| matches!(target, Target::Thread(_)));
                // What the thread waits on arrived while it was not open: it is shown now.
                let waiting: Vec<Request> = match &target {
                    Target::Thread(id) => self.asks.of(id).cloned().collect(),
                    // (A sent message's editor is the thread view's, a subagent's composer the
                    // right panel's: not made here.)
                    Target::Draft(_) | Target::Edit(_) | Target::Subagent(_) => Vec::new(),
                };
                let composer = cx.new(|cx| ComposerModel::new(target, backend, thread, cx));
                if !waiting.is_empty() {
                    composer.update(cx, |c, cx| c.seed_asks(waiting, cx));
                }
                Some(composer)
            }
            _ => None,
        };
        self.composer_subscription = self.composer.as_ref().map(|composer| {
            cx.subscribe(composer, |this, _, event: &ComposerEvent, cx| {
                if let ComposerEvent::ModelsPicked { prompt_id, picks } = event {
                    this.asks.keep_picks(prompt_id, picks);
                }
                if let ComposerEvent::Created {
                    session,
                    request,
                    picks,
                } = event
                {
                    // The new thread opens once the list has it; its composer sends the prompt.
                    this.first_prompt = Some(FirstPrompt {
                        session: session.clone(),
                        request: request.clone(),
                        picks: picks.clone(),
                    });
                    this.open_when_listed = Some(session.clone());
                    this.refresh(cx);
                }
            })
        });
    }

    /// Makes the open thread's model if it is not the selection's yet, or drops it when nothing
    /// is open.
    fn sync_thread_model(&mut self, cx: &mut Context<Self>) {
        let wanted = self.open_thread().map(str::to_string);
        let current = self
            .thread
            .as_ref()
            .map(|t| t.read(cx).session().to_string());
        if wanted == current {
            return;
        }
        self.thread = match (wanted, self.backend.clone()) {
            (Some(id), Some(backend)) => {
                let clock = self.thread_clock;
                let waiting: Vec<Request> = self.asks.of(&id).cloned().collect();
                Some(cx.new(|cx| {
                    let model = ThreadModel::new(&id, backend, cx);
                    let mut model = match clock {
                        Some(clock) => model.with_clock(clock),
                        None => model,
                    };
                    model.wait_on(waiting, cx);
                    model
                }))
            }
            _ => None,
        };
        self.thread_subscription = self.thread.as_ref().map(|thread| {
            cx.subscribe(thread, |this, _, event: &ThreadEvent, cx| {
                if let ThreadEvent::Branched(id) = event {
                    this.open_when_listed = Some(id.clone());
                    this.refresh(cx);
                }
            })
        });
    }

    /// The project the main area is about: the open thread's, or the draft's.
    pub fn current_project(&self) -> Option<&str> {
        match &self.selected {
            Selection::Thread(id) => self.snapshot.thread(id).map(|t| t.project.as_str()),
            Selection::Draft(project) => Some(project),
            Selection::None => None,
        }
    }

    // --- choosing ---------------------------------------------------------------------------

    /// Opens a thread (it is seen: no longer unread or failed).
    pub fn open(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.snapshot.thread(id).is_none() {
            return;
        }
        self.looked_at(id);
        self.selected = Selection::Thread(id.to_string());
        self.sync_thread(cx);
        cx.notify();
    }

    /// Starts a new thread in a project (a draft: nothing is stored until it is sent).
    pub fn new_thread(&mut self, project: &str, cx: &mut Context<Self>) {
        self.selected = Selection::Draft(project.to_string());
        self.sync_thread(cx);
        cx.notify();
    }

    /// Closes whatever is open.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selected = Selection::None;
        self.sync_thread(cx);
        cx.notify();
    }

    // --- reading ----------------------------------------------------------------------------

    /// Re-reads the list from the backend, in the background. Reads do not pile up: one runs at a
    /// time and a request made meanwhile runs once more after it.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if self.reading {
            self.dirty = true;
            return;
        }
        self.reading = true;
        cx.spawn(async move |this, cx| {
            loop {
                let reader = backend.clone();
                let result = cx.background_spawn(async move { reader.snapshot() }).await;
                let again = this.update(cx, |this, cx| {
                    match result {
                        Ok(snapshot) if this.queue.is_empty() => this.install(snapshot, cx),
                        // An edit is still running: its own re-read follows.
                        Ok(_) => {}
                        // Nothing was ever read: the main area says why instead of
                        // showing a first-run hero over a list it could not read.
                        Err(why) if !this.loaded => this.fail(why, cx),
                        Err(why) => this.toast(
                            ToastSpec::new(Kind::Error, "Could not read your threads")
                                .description(why),
                            None,
                            cx,
                        ),
                    }
                    let again = std::mem::take(&mut this.dirty);
                    if !again {
                        this.reading = false;
                    }
                    again
                });
                match again {
                    Ok(true) => continue,
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Keeps count of each thread's running subagents from their starts and ends. A turn that is
    /// over has none left but those in the background: one that was stopped may not say its end.
    fn count_subagents(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        let session = match event {
            CoreEvent::Subagent {
                session_id,
                kind,
                payload,
            } => {
                // A `/bg` run names no call: it is in no list of the thread's.
                let id = payload.get("subagent_id").and_then(|id| id.as_str());
                let called = payload.get("tool_call_id").is_some_and(|call| call.is_string());
                let Some(id) = id.filter(|_| called) else {
                    return;
                };
                let run = payload.get("run").and_then(|run| run.as_u64()).unwrap_or(1);
                let running = self.running.entry(session_id.clone()).or_default();
                match *kind {
                    "subagent.start" => {
                        let background = payload.get("background").and_then(|b| b.as_bool());
                        running.insert(id.to_string(), (run, background == Some(true)));
                    }
                    "subagent.complete" => {
                        // The end of an earlier run does not end a later one.
                        if running.get(id).is_some_and(|(at, _)| *at <= run) {
                            running.remove(id);
                        }
                    }
                    _ => return,
                }
                session_id
            }
            CoreEvent::TurnEnded { session_id, .. } | CoreEvent::Idle { session_id } => {
                let Some(running) = self.running.get_mut(session_id) else {
                    return;
                };
                running.retain(|_, (_, background)| *background);
                session_id
            }
            _ => return,
        };
        let count = self.running.get(session).map_or(0, HashMap::len);
        if let Some(thread) = self.snapshot.threads.iter_mut().find(|t| t.id == *session)
            && thread.subagents != count
        {
            thread.subagents = count;
            cx.notify();
        }
    }

    /// The thread's turn is over and it is not finished yet.
    fn goes_on(&self, session: &str) -> bool {
        self.rests.get(session).is_some_and(|rest| rest.goes_on())
    }

    /// `rest` is how the thread's background work stands from now on; nothing of it while a turn
    /// runs.
    fn set_rest(&mut self, session: &str, rest: Rest) {
        match rest == Rest::default() {
            true => self.rests.remove(session),
            false => self.rests.insert(session.to_string(), rest),
        };
        if let Some(thread) = self.snapshot.threads.iter_mut().find(|t| t.id == session) {
            thread.awaits = rest.goes_on();
        }
    }

    /// The thread's background work moved. When the last of it has ended and no turn follows, this
    /// is the end of the thread's work.
    fn rested(&mut self, session: String, rest: Rest, cx: &mut Context<Self>) {
        self.set_rest(&session, rest);
        cx.notify();
        // Said before the turn's `Idle`, which goes by it.
        if self.working.contains(&session) {
            return;
        }
        if rest.goes_on() {
            // Also without a turn: the user made a subagent go on.
            self.unsettled.entry(session).or_insert(false);
        } else if self.unsettled.remove(&session) == Some(false)
            // One that was archived or deleted meanwhile says nothing.
            && self.snapshot.thread(&session).is_some()
        {
            if self.on_screen() != Some(session.as_str()) {
                self.unread.insert(session.clone());
            }
            cx.emit(ModelEvent::TurnFinished { session, failed: false });
        }
    }

    fn install(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.loaded = true;
        if self.phase != Phase::Ready {
            self.phase = Phase::Ready;
            cx.notify();
        }
        // What the user has open may have been removed from another place (an archive, another
        // window): the main area must not show a thread that is gone.
        if let Selection::Thread(id) = &self.selected
            && snapshot.thread(id).is_none()
        {
            self.selected = Selection::None;
            self.sync_thread(cx);
        }
        let ids: HashSet<&str> = snapshot.threads.iter().map(|t| t.id.as_str()).collect();
        // One archived keeps its mark: "Undo" brings both back.
        let taken = &self.taken_away;
        self.unread.retain(|id| ids.contains(id.as_str()) || taken.contains(id));
        self.failed.retain(|id| ids.contains(id.as_str()) || taken.contains(id));
        self.working.retain(|id| ids.contains(id.as_str()));
        self.waiting.retain(|id| ids.contains(id.as_str()));
        // An archived thread is in no list, and its subagents run on: it comes back with them.
        self.running.retain(|id, run| !run.is_empty() || ids.contains(id.as_str()));
        // A broken `projects.json` is read as empty (never written over): the threads it put in a
        // project with no folder show elsewhere meanwhile. Said once each time it breaks.
        if let Some(problem) = snapshot.problem.clone()
            && self.snapshot.problem.as_deref() != Some(problem.as_str())
        {
            self.toast(
                ToastSpec::new(Kind::Warning, "Projects with no folder can't be read")
                    .description(problem),
                None,
                cx,
            );
        }
        let mut snapshot = snapshot;
        for thread in &mut snapshot.threads {
            thread.working |= self.working.contains(&thread.id);
            thread.waiting |= self.waiting.contains(&thread.id);
            thread.asking = self.asks.only_questions(&thread.id);
            thread.subagents = self.running.get(&thread.id).map_or(thread.subagents, HashMap::len);
            thread.awaits |= self.goes_on(&thread.id);
        }
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            cx.notify();
        }
        // A branch just made: open it once the list has it.
        if let Some(id) = self.open_when_listed.take() {
            if self.snapshot.thread(&id).is_some() {
                self.open(&id, cx);
                // The first prompt of a thread made from the new-thread screen.
                if self.first_prompt.as_ref().is_some_and(|f| f.session == id)
                    && let (Some(first), Some(composer)) =
                        (self.first_prompt.take(), self.composer.clone())
                {
                    composer.update(cx, |c, cx| c.send_first(first.request, first.picks, cx));
                }
            } else {
                self.open_when_listed = Some(id);
            }
        }
    }

    // --- editing ----------------------------------------------------------------------------

    /// Does an edit: the list changes now, the backend does it in the background, the list is read
    /// again when it has. A failure is a toast and the list goes back to what the backend says.
    pub fn apply(&mut self, op: Op, cx: &mut Context<Self>) {
        // What is open may go with the edit: an archived or deleted thread, a removed project
        // (its threads and its new-thread screen).
        let gone = match (&op, &self.selected) {
            (Op::Archive { id } | Op::Delete { id }, Selection::Thread(open)) => open == id,
            (Op::RemoveProject { id }, Selection::Draft(project)) => project == id,
            (Op::RemoveProject { id }, Selection::Thread(open)) => self
                .snapshot
                .thread(open)
                .is_some_and(|thread| thread.project == *id),
            _ => false,
        };
        let offer = self.offer(&op, gone);
        self.take_away(&op);
        self.snapshot.apply(&op);
        if gone {
            self.selected = Selection::None;
            self.sync_thread(cx);
        }
        cx.notify();
        if self.backend.is_none() {
            return;
        }
        self.queue.push_back(QueuedOp { op, offer });
        if self.queue.len() == 1 {
            self.run_queue(cx);
        }
    }

    /// Runs the queued edits, oldest first, each after the last has answered; re-reads the list
    /// when the queue is empty.
    fn run_queue(&mut self, cx: &mut Context<Self>) {
        let (Some(backend), Some(QueuedOp { op, offer })) =
            (self.backend.clone(), self.queue.front().cloned())
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = op.clone();
            let result = cx.background_spawn(async move { backend.run(&done) }).await;
            let _ = this.update(cx, |this, cx| {
                this.queue.pop_front();
                match result {
                    Err(why) => this.toast(
                        ToastSpec::new(Kind::Error, failure_title(&op)).description(why),
                        None,
                        cx,
                    ),
                    Ok(()) => {
                        if let Some(offer) = offer {
                            this.offer_undo(offer, cx);
                        }
                    }
                }
                if this.queue.is_empty() {
                    this.refresh(cx);
                    // The re-read may find the list as the edit already showed it: what waited for
                    // the edit to be done (the Files tab's folders) is told here.
                    cx.notify();
                } else {
                    this.run_queue(cx);
                }
            });
        })
        .detach();
    }

    /// What "Undo" would say and bring back for `op`, read before the list changes.
    fn offer(&self, op: &Op, was_open: bool) -> Option<Offer> {
        match op {
            Op::Archive { id } => {
                let thread = self.snapshot.thread(id)?;
                Some(Offer {
                    title: "Thread archived",
                    description: thread.display_title().to_string(),
                    undo: Undo::Thread {
                        id: id.clone(),
                        pinned: thread.pinned,
                        reopen: None,
                    },
                    was_open,
                })
            }
            Op::RemoveProject { id } => {
                let project = self.snapshot.project(id)?;
                let threads = self.snapshot.threads.iter().any(|t| t.project == *id);
                let archived = if threads {
                    "Its threads are archived. "
                } else {
                    ""
                };
                Some(Offer {
                    title: "Project removed",
                    description: format!(
                        "\"{}\": {archived}Nothing on disk is touched.",
                        project.name
                    ),
                    undo: Undo::Project {
                        id: id.clone(),
                        reopen: Selection::None,
                    },
                    was_open,
                })
            }
            _ => None,
        }
    }

    /// Keeps track of what `op` takes from the list, and of what it brings back.
    fn take_away(&mut self, op: &Op) {
        match op {
            Op::Archive { id } => {
                self.taken_away.insert(id.clone());
            }
            Op::RemoveProject { id } => {
                let threads: Vec<String> = self
                    .snapshot
                    .threads
                    .iter()
                    .filter(|t| t.project == *id)
                    .map(|t| t.id.clone())
                    .collect();
                self.taken_away.extend(threads);
                self.taken_away.insert(id.clone());
            }
            _ => {}
        }
    }

    /// Whether the thread or project `id` was archived or removed in this run.
    pub fn taken_away(&self, id: &str) -> bool {
        self.taken_away.contains(id)
    }

    fn offer_undo(&mut self, offer: Offer, cx: &mut Context<Self>) {
        let undo = match offer.undo {
            Undo::Thread { id, pinned, .. } => Undo::Thread {
                id,
                pinned,
                reopen: offer.was_open.then(|| self.selected.clone()),
            },
            Undo::Project { id, .. } => Undo::Project {
                id,
                reopen: self.selected.clone(),
            },
            other => other,
        };
        self.toast(
            undo_toast(offer.title, offer.description),
            Some(ToastLink::Undo(undo)),
            cx,
        );
    }

    /// Undo of an archive: the thread comes back, and is shown again when it was on screen and
    /// the user has gone nowhere since (`reopen`).
    pub fn restore_thread(
        &mut self,
        id: &str,
        pinned: bool,
        reopen: Option<Selection>,
        cx: &mut Context<Self>,
    ) {
        if reopen.is_some_and(|shown| shown == self.selected) {
            self.open_when_listed = Some(id.to_string());
        }
        self.apply(
            Op::Restore {
                id: id.to_string(),
                pinned,
            },
            cx,
        );
    }

    /// Edits the list shows and the backend has not answered yet.
    pub fn pending_edits(&self) -> usize {
        self.queue.len()
    }

    // --- events -----------------------------------------------------------------------------

    fn toast(&mut self, spec: ToastSpec, open: Option<ToastLink>, cx: &mut Context<Self>) {
        cx.emit(ModelEvent::Toast { spec, open });
    }

    fn title_of(&self, session: &str) -> String {
        self.snapshot
            .thread(session)
            .map_or_else(|| "A thread".to_string(), |t| t.display_title().to_string())
    }

    /// A thread that waits on questions only shows "Input"; one that waits on an approval
    /// "Approval".
    fn mark_asking(&mut self) {
        for thread in &mut self.snapshot.threads {
            thread.asking = self.asks.only_questions(&thread.id);
        }
    }

    fn set_flags(&mut self, session: &str, working: Option<bool>, waiting: Option<bool>) {
        let mark = |set: &mut HashSet<String>, on: bool| {
            if on {
                set.insert(session.to_string());
            } else {
                set.remove(session);
            }
        };
        if let Some(on) = working {
            mark(&mut self.working, on);
        }
        if let Some(on) = waiting {
            mark(&mut self.waiting, on);
        }
        if let Some(thread) = self.snapshot.threads.iter_mut().find(|t| t.id == session) {
            if let Some(working) = working {
                thread.working = working;
            }
            if let Some(waiting) = waiting {
                thread.waiting = waiting;
            }
        }
    }

    /// Takes in one core event (the channel's task calls it; tests call it directly). The open
    /// thread sees its own events first.
    pub fn on_event(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        if let Some(thread) = &self.thread
            && thread.read(cx).session() == event.session_id()
        {
            thread.update(cx, |thread, cx| thread.on_event(&event, cx));
        }
        // The composer follows the same turn (its queue, whether it runs).
        if let Some(composer) = &self.composer {
            composer.update(cx, |composer, cx| composer.on_event(&event, cx));
        }
        // The approvals and questions of every thread are kept here, open or not: a request for a
        // thread that is not open waits until it is, and the sidebar marks the thread meanwhile.
        let session = event.session_id().to_string();
        self.count_subagents(&event, cx);
        let was_waiting = self.asks.waiting(&session);
        if self.asks.on_event(&event) && !session.is_empty() {
            let waiting = self.asks.waiting(&session);
            self.set_flags(&session, None, Some(waiting));
            self.mark_asking();
            let is_request = matches!(
                event,
                CoreEvent::ApprovalRequested { .. }
                    | CoreEvent::ClarifyRequested { .. }
                    | CoreEvent::ModelsRequested { .. }
            );
            if is_request {
                cx.emit(ModelEvent::Waiting {
                    session: session.clone(),
                });
            } else if was_waiting && !waiting {
                cx.emit(ModelEvent::Resumed {
                    session: session.clone(),
                });
            }
            cx.notify();
        }
        match event {
            CoreEvent::TurnStarted { session_id, .. } => {
                self.failed.remove(&session_id);
                // This turn's end is the one to tell of now.
                self.unsettled.remove(&session_id);
                self.set_rest(&session_id, Rest::default());
                self.set_flags(&session_id, Some(true), None);
                self.refresh(cx);
                cx.notify();
            }
            CoreEvent::TurnEnded {
                session_id,
                status,
                end,
            } => {
                // Its row goes on saying Working until `Idle`: with prompts queued behind it the
                // next turn follows at once, and the row and the count on the taskbar would blink.
                let failed = match &status {
                    TurnStatus::Cancelled => false,
                    TurnStatus::Failed(_) => true,
                    TurnStatus::Completed => end.error.is_some(),
                };
                // In the thread on screen the end is seen as it happens.
                let seen = self.on_screen() == Some(session_id.as_str());
                if failed {
                    if !seen {
                        self.failed.insert(session_id.clone());
                    }
                    let why = match &status {
                        TurnStatus::Failed(why) => Some(why.clone()),
                        _ => end.error.clone(),
                    };
                    let title = self.title_of(&session_id);
                    let mut spec = ToastSpec::new(Kind::Error, "A turn failed")
                        .description(match why {
                            Some(why) => format!("{title}: {why}"),
                            None => title,
                        })
                        .action("Open thread");
                    spec.ttl = None;
                    self.toast(spec, Some(ToastLink::Thread(session_id.clone())), cx);
                } else if status == TurnStatus::Completed && !seen {
                    self.unread.insert(session_id.clone());
                }
                if status == TurnStatus::Cancelled {
                    self.ended.remove(&session_id);
                } else {
                    *self.ended.entry(session_id.clone()).or_default() |= failed;
                }
                self.refresh(cx);
                cx.notify();
            }
            CoreEvent::Idle { session_id } => {
                let ended = self.ended.remove(&session_id);
                let goes_on = self.goes_on(&session_id);
                if let Some(failed) = ended.filter(|failed| *failed || !goes_on) {
                    cx.emit(ModelEvent::TurnFinished {
                        session: session_id.clone(),
                        failed,
                    });
                }
                if goes_on {
                    self.unsettled.insert(session_id.clone(), ended == Some(true));
                }
                self.set_flags(&session_id, Some(false), None);
                self.refresh(cx);
                cx.notify();
            }
            CoreEvent::BackgroundRest { session_id, rest } => self.rested(session_id, rest, cx),
            CoreEvent::TitleChanged { session_id, title } => {
                if let Some(thread) = self
                    .snapshot
                    .threads
                    .iter_mut()
                    .find(|t| t.id == session_id)
                {
                    thread.title = title;
                    cx.notify();
                }
            }
            CoreEvent::QueuedFailed {
                session_id, error, ..
            } => {
                let title = self.title_of(&session_id);
                let spec = ToastSpec::new(Kind::Warning, "A queued message could not start")
                    .description(format!("{title}: {error}"))
                    .action("Open thread");
                self.toast(spec, Some(ToastLink::Thread(session_id)), cx);
            }
            CoreEvent::CuratorStarted => {
                self.curator.running = true;
                cx.notify();
            }
            CoreEvent::CuratorFinished { ok, lines } => {
                self.curator = CuratorRun {
                    running: false,
                    last: Some((ok, lines.clone())),
                };
                self.learning_revision += 1;
                cx.notify();
                let summary = lines.first().cloned().unwrap_or_default();
                let spec = if ok {
                    ToastSpec::new(Kind::Success, "The skills curator finished")
                } else {
                    ToastSpec::new(Kind::Error, "The skills curator failed")
                };
                // What it proposed waits in Staging; otherwise the skills are what changed.
                let proposed = lines
                    .iter()
                    .any(|l| l.contains("proposed") || l.contains("staged"));
                let (action, screen) = if proposed {
                    ("Review changes", "staging")
                } else {
                    ("Open skills", "skills")
                };
                let spec = if summary.is_empty() {
                    spec
                } else {
                    spec.description(summary)
                };
                self.toast(spec.action(action), Some(ToastLink::screen(screen)), cx);
            }
            CoreEvent::ReviewFinished {
                session_id,
                actions,
                requested,
            } => {
                if !actions.is_empty() || requested {
                    let title = self.title_of(&session_id);
                    let what = if actions.is_empty() {
                        "Nothing needed saving.".to_string()
                    } else {
                        actions.join("; ")
                    };
                    let note = ReviewNote {
                        session_id,
                        title: title.clone(),
                        actions,
                        requested,
                        at_ms: self.now_ms(),
                    };
                    let (action, screen) = if note.waiting() {
                        ("Review changes", "staging")
                    } else {
                        ("What was learned", "learned")
                    };
                    self.reviews.insert(0, note);
                    self.reviews.truncate(REVIEWS_KEPT);
                    self.learning_revision += 1;
                    let spec = ToastSpec::new(Kind::Success, "Review finished")
                        .description(format!("{title}: {what}"))
                        .action(action);
                    self.toast(spec, Some(ToastLink::screen(screen)), cx);
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}

/// The toast title when an edit fails.
fn failure_title(op: &Op) -> &'static str {
    match op {
        Op::Rename { .. } => "Could not rename the thread",
        Op::Pin { .. } => "Could not pin the thread",
        Op::Archive { .. } => "Could not archive the thread",
        Op::Delete { .. } => "Could not delete the thread",
        Op::Move { .. } => "Could not move the thread",
        Op::AddProject { .. } => "Could not add the project",
        Op::RenameProject { .. } => "Could not rename the project",
        Op::RemoveProject { .. } => "Could not remove the project",
        Op::Restore { .. } => "Could not bring the thread back",
        Op::RestoreProject { .. } => "Could not bring the project back",
        Op::NewProject { .. } => "Could not make the project",
        Op::EditProject { .. } => "Could not change the project",
    }
}
