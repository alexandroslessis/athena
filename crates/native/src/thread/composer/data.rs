//! The composer's data, with no GPUI in it: what a send is ([`SendRequest`], [`Sent`]; for an
//! edited message [`SentMessage`], [`Resent`]), the queue behind a running turn ([`QueuedItem`]),
//! the controls' state ([`Controls`], [`Mode`], the reasoning efforts, the model list and its
//! filter) and the drafts kept in `native-ui.json` ([`Drafts`]: one per thread, bounded, an empty
//! one removed).
//!
//! t3code: `apps/web/src/components/chat/ComposerFooterControls.tsx` (`ComposerPermissionsSection`:
//! the permission modes, their names and descriptions), `ComposerModelEffort.tsx` (the effort
//! names), `QueuedRunsControl.tsx` (a queue shows its first messages and "Show all N queued"),
//! `lib/contextWindow.ts` (`formatContextWindowTokens`: `18k`, `1.2M`). Our modes are the runtime's
//! `ApprovalMode` (the editor menu of `crates/acp/src/acp/controls.rs`: Auto, Manual, Accept
//! edits, Plan, YOLO); the efforts are the own list as that file has it.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::mention::Typed;

/// An agent a new thread can have (CP11.26, `athena_core::agents`).
pub use athena_core::AgentChoice;

// --- sending -------------------------------------------------------------------------------------

/// What the composer sends: the text, and how to treat it when a turn is already running.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendRequest {
    /// What the user typed.
    pub text: String,
    /// The id this send goes by (the core's admission id): the thread's row for the prompt is
    /// shown when the turn with this id starts, so a queued prompt appears when it runs.
    pub admission_id: String,
    /// While a turn runs: put this into the running turn now (Ctrl+Enter, t3code's "steer")
    /// instead of queueing it behind the turn (Enter).
    pub steer: bool,
    /// What the user's row shows when it is not `text`: a skill's loaded message is sent, the
    /// `/name instruction` typed is shown (`CommandOutcome::Skill::display`).
    pub display: Option<String>,
    /// The skills that are chips in what the row shows (loaded into `text` already).
    pub skills: Vec<String>,
    /// Images and files that go with the prompt.
    pub attachments: Vec<super::attach::Attachment>,
    /// How far the copy of its files is, and the way to stop it.
    pub copy: Copy,
}

/// A send's copy of its files, shared between the composer and the thread that makes it. It is
/// no part of what is sent: any two compare equal.
#[derive(Clone, Debug, Default)]
pub struct Copy(pub std::sync::Arc<athena_core::attachments::CopyProgress>);

impl PartialEq for Copy {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Copy {}

/// The copies sends are making, by thread, kept by the [`crate::model::Backend`]: a send outlives
/// its composer (another thread opened meanwhile), so the composer made when the user comes back
/// shows the copy, can stop it, and keeps Send off until it ends (a prompt sent meanwhile would
/// otherwise start before the one still copying).
#[derive(Debug, Default)]
pub struct RunningCopies(std::sync::Mutex<HashMap<String, RunningCopy>>);

/// One send's copy: its watch, how many files and how many bytes.
#[derive(Clone, Debug)]
pub struct RunningCopy {
    pub copy: Copy,
    pub files: usize,
    pub total: u64,
}

impl RunningCopies {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, RunningCopy>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A send in `session` starts copying.
    pub fn start(&self, session: &str, running: RunningCopy) {
        self.map().insert(session.to_string(), running);
    }

    /// That send's copy ended (done, refused or stopped); another send's is left.
    pub fn end(&self, session: &str, copy: &Copy) {
        let mut map = self.map();
        if map
            .get(session)
            .is_some_and(|r| std::sync::Arc::ptr_eq(&r.copy.0, &copy.0))
        {
            map.remove(session);
        }
    }

    /// The copy running in `session`, if any.
    pub fn get(&self, session: &str) -> Option<RunningCopy> {
        self.map().get(session).cloned()
    }
}

impl SendRequest {
    /// What the timeline shows as the user's message.
    pub fn shown_text(&self) -> &str {
        self.display.as_deref().unwrap_or(&self.text)
    }

    /// [`Self::shown_text`] with its skill chips.
    pub fn shown(&self) -> Typed {
        Typed::new(self.shown_text(), &self.skills)
    }
}

/// What the core did with a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    /// The turn started.
    Started,
    /// A turn was running: the prompt waits behind it.
    Queued,
    /// The text went into the running turn.
    Steered,
}

/// A sent message that is edited in the thread (CP11.17): where it is, and what the thread shows
/// there. A row is a position, so the core refuses when it holds another message by now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentMessage {
    pub session: String,
    /// The stored message's row id.
    pub row: usize,
    pub message_id: Option<String>,
    /// Its text as the thread shows it.
    pub text: String,
    /// How many images and files the thread shows with it.
    pub attached: usize,
}

impl SentMessage {
    /// What the core compares the row with.
    pub fn shown(&self) -> athena_core::RetryShown<'_> {
        athena_core::RetryShown {
            message_id: self.message_id.as_deref(),
            text: Some(&self.text),
        }
    }
}

/// What the core did with an edited message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resent {
    /// The thread was cut before it and the new text sent; the files that were put back.
    Sent { put_back: Vec<String> },
    /// Nothing was changed: this stays as it is, and the user is asked first.
    Ask(Box<athena_core::EditEffects>),
}

/// One prompt waiting behind the running turn, as the core's queue lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedItem {
    /// The core's admission id.
    pub id: String,
    /// What was typed.
    pub text: String,
    /// The skills that are chips in it.
    pub skills: Vec<String>,
    /// Already on screen as a message (a redirect, a steer the turn missed): the queue lists
    /// no card for it.
    pub shown: bool,
    /// Its Steer switch: on, it goes in at the agent's next step; off, it waits for the turn to
    /// end. Only the front of the queue goes in early.
    pub steer: bool,
    /// Whether it may go in early at all (a `/review` is a turn of its own: no switch).
    pub can_steer: bool,
}

impl QueuedItem {
    /// Its text with its skill chips.
    pub fn typed(&self) -> Typed {
        Typed::new(self.text.clone(), &self.skills)
    }
}

/// A change to the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueOp {
    /// Take a prompt out. The backend keeps it for [`QueueOp::Restore`].
    Remove(String),
    /// Put a taken-out prompt back at its place ("Undo", CP12.13).
    Restore(String),
    /// Stop the running turn and run it now ("Send now").
    SendNow(String),
    /// Turn its Steer switch on or off.
    SetSteer {
        id: String,
        on: bool,
    },
    /// Replace its text: the edit goes to the back of the queue as a new admission, `new_id`
    /// (the composer names it, so the thread shows its row when its turn starts). `text` is what
    /// is sent: the skills it names are loaded into it already.
    Replace {
        id: String,
        text: String,
        new_id: String,
    },
}

/// Picks made in the footer that the next send applies (a new thread has no session to apply
/// them to until it is created; a stored thread applies them at once and this stays empty).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    /// `Some(None)`: back to Settings' effort.
    pub effort: Option<Option<String>>,
    pub mode: Option<Mode>,
}

impl Picks {
    /// Whether nothing was picked.
    pub fn is_empty(&self) -> bool {
        self.effort.is_none() && self.mode.is_none()
    }
}

/// One change made in the footer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The model of the next turn (`provider`, `model`).
    Model {
        provider: String,
        model: String,
    },
    /// The reasoning effort (`None`: Settings').
    Effort(Option<String>),
    Mode(Mode),
}

/// t3code lists the first two of a longer queue and "Show all N queued" (`QUEUE_VISIBLE_ROWS`).
pub const QUEUE_VISIBLE_ROWS: usize = 3;

/// The queue items shown: all of them, or the first `QUEUE_VISIBLE_ROWS - 1` of a long queue that
/// is not expanded.
pub fn visible_queue(queue: &[QueuedItem], expanded: bool) -> &[QueuedItem] {
    if queue.len() > QUEUE_VISIBLE_ROWS && !expanded {
        &queue[..QUEUE_VISIBLE_ROWS - 1]
    } else {
        queue
    }
}

/// Whether a text can be sent: not empty, not only white space.
pub fn sendable(text: &str) -> bool {
    !text.trim().is_empty()
}

// --- the permission modes ---------------------------------------------------------------------

/// How the session handles permission decisions (`athena_tools::ApprovalMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Every file edit and every command asks first.
    Manual,
    /// File edits go through; flagged commands ask.
    AcceptEdits,
    /// A reviewer model judges risky commands; only an uncertain verdict asks (the default since
    /// v0.5.2: Settings' `approvals.mode` "auto").
    Auto,
    /// Edits are refused; the model presents a plan.
    Plan,
    /// Nothing asks.
    Yolo,
}

impl Mode {
    /// The modes in the order the picker lists them: t3code's from the most to the least careful
    /// (supervised, auto-accept edits, auto, full access), with Plan after Manual.
    pub const ALL: [Mode; 5] = [
        Mode::Manual,
        Mode::Plan,
        Mode::AcceptEdits,
        Mode::Auto,
        Mode::Yolo,
    ];

    /// The name the chip and the menu show.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Manual => "Manual",
            Mode::AcceptEdits => "Accept edits",
            Mode::Auto => "Auto",
            Mode::Plan => "Plan",
            Mode::Yolo => "YOLO",
        }
    }

    /// What it does (the wording of the editor menu).
    pub fn description(self) -> &'static str {
        match self {
            Mode::Manual => "Always ask before making changes.",
            Mode::AcceptEdits => "Auto-approve edits, ask before risky commands.",
            Mode::Auto => "A reviewer model judges risky commands.",
            Mode::Plan => "Create a plan before making changes.",
            Mode::Yolo => "Never ask (commands that must never run still don't).",
        }
    }

    /// The mode a stored `approvals.mode` means (it holds [`Mode::id`]; `smart` and `off` are
    /// the older words for Auto and YOLO); anything unknown or unset is Auto.
    pub fn from_setting(value: &str) -> Mode {
        match value {
            "off" => Mode::Yolo,
            _ => Mode::ALL
                .into_iter()
                .find(|mode| mode.id() == value)
                .unwrap_or(Mode::Auto),
        }
    }

    /// A stable name for ids and tests, and what Settings' `approvals.mode` holds.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Manual => "manual",
            Mode::AcceptEdits => "accept_edits",
            Mode::Auto => "auto",
            Mode::Plan => "plan",
            Mode::Yolo => "yolo",
        }
    }
}

// --- the reasoning effort ------------------------------------------------------------------------

/// The efforts, with "Thinking off" as `off`: the same list for every model, as in its own
/// frontend. A level a model does not know is the provider's to clamp or refuse.
pub const EFFORTS: [(&str, &str); 8] = [
    ("off", "Off"),
    ("minimal", "Minimal"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
    ("ultra", "Ultra"),
];

/// What the picker shows when nothing was picked and Settings has none.
pub const DEFAULT_EFFORT: &str = "medium";

/// The name of an effort id (the id itself for one the list does not have).
pub fn effort_label(id: &str) -> String {
    EFFORTS
        .iter()
        .find(|(effort, _)| *effort == id)
        .map_or_else(|| id.to_string(), |(_, label)| (*label).to_string())
}

// --- the controls' state -----------------------------------------------------------------------

/// What the composer's footer shows about a thread (or about a new one), read from the core.
#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    /// A turn is running (or its queue is not empty yet).
    pub running: bool,
    /// The prompts waiting behind it, in the order they will run.
    pub queue: Vec<QueuedItem>,
    /// The provider's id and the model the next turn runs on (a pick made mid-turn already shows).
    pub provider: String,
    pub model: String,
    /// The provider's display name.
    pub provider_name: String,
    /// The effort picked for the session or set in Settings; empty when neither.
    pub effort: String,
    pub mode: Mode,
    /// How full the context is: tokens used and the window. Used can be above the window (the
    /// card then says so); it is the last request's prompt, never cut to fit.
    pub context: Option<(usize, usize)>,
    /// The model requests this thread made so far (the store's usage rows; subagents and the
    /// background review included). `None` before the first one.
    pub requests: Option<u64>,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            running: false,
            queue: Vec::new(),
            provider: String::new(),
            model: String::new(),
            provider_name: String::new(),
            effort: String::new(),
            mode: Mode::Auto,
            context: None,
            requests: None,
        }
    }
}

impl Controls {
    /// The model's label: its id, or a hint when no model is chosen. (A button that knows the
    /// endpoint's readable name shows that.)
    pub fn model_label(&self) -> String {
        if self.model.is_empty() {
            "Choose a model".to_string()
        } else {
            self.model.clone()
        }
    }

    /// The effort chip's text.
    pub fn effort_text(&self) -> String {
        effort_label(if self.effort.is_empty() {
            DEFAULT_EFFORT
        } else {
            &self.effort
        })
    }

    /// The model chip's text: the model, a middle dot, then the effort (the way the app separates
    /// meta items, as in the thread header's `main · 2 changed files`). No dot when there is no
    /// effort to show.
    pub fn chip_label(&self) -> String {
        let effort = self.effort_text();
        if effort.trim().is_empty() {
            self.model_label()
        } else {
            format!("{} \u{b7} {effort}", self.model_label())
        }
    }

    /// The model chip's name for screen readers and its tooltip: a comma, not the dot, so it is
    /// read as a pause rather than as "middle dot".
    pub fn chip_name(&self) -> String {
        let effort = self.effort_text();
        if effort.trim().is_empty() {
            self.model_label()
        } else {
            format!("{}, {effort}", self.model_label())
        }
    }
}

/// `18k`, `200k`, `1.2M`: a token count as t3code's context meter writes it.
pub fn format_tokens(tokens: usize) -> String {
    let compact = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        format!("{}{unit}", text.strip_suffix(".0").unwrap_or(&text))
    };
    match tokens {
        0..=999 => tokens.to_string(),
        1_000..=999_999 => compact(tokens as f64 / 1_000., "k"),
        _ => compact(tokens as f64 / 1_000_000., "M"),
    }
}

/// `18k / 200k` and the percent, for the context row's name and tooltip. A prompt larger than
/// the window says so instead of a percent that would have to be cut at 100.
pub fn context_label(used: usize, max: usize) -> String {
    if max > 0 && used > max {
        return format!(
            "Context {} / {} (over the window)",
            format_tokens(used),
            format_tokens(max)
        );
    }
    let percent = (used * 100).checked_div(max).map_or(0, |p| p.min(100));
    format!(
        "Context {} / {} ({percent}%)",
        format_tokens(used),
        format_tokens(max)
    )
}

// --- the model list ----------------------------------------------------------------------------

/// One model of one provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEntry {
    pub provider: String,
    pub provider_name: String,
    /// The model's id: what a request is made with.
    pub model: String,
    /// The readable name the endpoint gives it, where it gives one.
    pub name: Option<String>,
}

impl ModelEntry {
    /// What a list calls it: the readable name, else the id.
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.model)
    }

    /// The title in a list that names the provider beside it: an id that begins with the
    /// provider's own name ("openrouter/auto") does not say it again (flaw 18).
    pub fn row_title(&self) -> &str {
        match self.title().split_once('/') {
            Some((first, rest))
                if !rest.is_empty()
                    && (first.eq_ignore_ascii_case(&self.provider)
                        || first.eq_ignore_ascii_case(&self.provider_name)) =>
            {
                rest
            }
            _ => self.title(),
        }
    }
}

/// [`ModelEntry::title`] without the provider's part, which a narrow button cuts first (flaw 51):
/// the "Vendor: " before a readable name, or the path before an id's last `/`.
pub fn short_model(title: &str) -> &str {
    let rest = match title.split_once(": ") {
        Some((_, rest)) => rest,
        None if title.contains(' ') => title,
        None => title.rsplit_once('/').map_or(title, |(_, rest)| rest),
    };
    if rest.trim().is_empty() { title } else { rest }
}

/// The models the configured endpoints list (read-only: adding endpoints is Settings, Phase 7).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelChoices {
    pub entries: Vec<ModelEntry>,
}

impl ModelChoices {
    /// The entry of `model` at `provider`.
    pub fn find(&self, provider: &str, model: &str) -> Option<&ModelEntry> {
        self.entries
            .iter()
            .find(|e| e.provider == provider && e.model == model)
    }

    /// The entries whose model, readable name or provider contains every word of `query` (any case), in the
    /// endpoints' order (the current model stays where it is, CP11.9: the picker scrolls to it).
    /// All of them for an empty query.
    pub fn filter(&self, query: &str) -> Vec<&ModelEntry> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.entries
            .iter()
            .filter(|entry| {
                let name = entry.name.as_deref().unwrap_or_default();
                let haystack =
                    format!("{} {} {name}", entry.provider_name, entry.model).to_lowercase();
                words.iter().all(|word| haystack.contains(word))
            })
            .collect()
    }
}

/// How many models the picker draws at once (a search narrows the rest).
pub const MODELS_SHOWN: usize = 200;

/// A model at a provider, as `native-ui.json` keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelKey {
    pub provider: String,
    pub model: String,
}

impl ModelKey {
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
        }
    }

    fn is(&self, entry: &ModelEntry) -> bool {
        self.provider == entry.provider && self.model == entry.model
    }
}

/// The favourite models (starred, in the order they were starred) and the recently picked ones
/// (the newest first), which every model list shows on top.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelMemory {
    pub favourites: Vec<ModelKey>,
    pub recent: Vec<ModelKey>,
}

/// The most favourites kept.
const FAVOURITES_KEPT: usize = 100;
/// The most recent picks kept, and shown (favourites among them are under Favourites).
const RECENT_KEPT: usize = 20;
pub const RECENT_SHOWN: usize = 5;

/// The headings of the two lists on top.
pub const FAVOURITES: &str = "Favourites";
pub const RECENT: &str = "Recent";

impl ModelMemory {
    pub fn is_favourite(&self, provider: &str, model: &str) -> bool {
        self.favourites
            .iter()
            .any(|k| k.provider == provider && k.model == model)
    }

    /// Stars the model, or takes its star off.
    pub fn toggle_favourite(&mut self, provider: &str, model: &str) {
        let key = ModelKey::new(provider, model);
        match self.favourites.iter().position(|k| *k == key) {
            Some(at) => {
                self.favourites.remove(at);
            }
            None => {
                self.favourites.push(key);
                let over = self.favourites.len().saturating_sub(FAVOURITES_KEPT);
                self.favourites.drain(..over);
            }
        }
    }

    /// The model was picked.
    pub fn used(&mut self, provider: &str, model: &str) {
        if provider.is_empty() || model.is_empty() {
            return;
        }
        let key = ModelKey::new(provider, model);
        self.recent.retain(|k| *k != key);
        self.recent.insert(0, key);
        self.recent.truncate(RECENT_KEPT);
    }

    /// Drops what a hand-edited file can hold: empty and repeated entries, too many.
    pub fn sanitized(mut self) -> Self {
        for (list, most) in [
            (&mut self.favourites, FAVOURITES_KEPT),
            (&mut self.recent, RECENT_KEPT),
        ] {
            let mut seen: Vec<ModelKey> = Vec::new();
            list.retain(|k| {
                let fresh = !k.provider.is_empty() && !k.model.is_empty() && !seen.contains(k);
                if fresh {
                    seen.push(k.clone());
                }
                fresh
            });
            list.truncate(most);
        }
        self
    }

    /// `entries` as a list shows them: the favourites, then up to [`RECENT_SHOWN`] of the recent
    /// picks that are not among them, then the others under their provider's name, in the
    /// endpoints' order. Each model once, with the heading it stands under. An open list is
    /// arranged by the memory it opened with: a star or a pick moves no row under the pointer.
    pub fn arrange<'a>(&self, entries: &[&'a ModelEntry]) -> Vec<(String, &'a ModelEntry)> {
        let listed = |key: &ModelKey| entries.iter().copied().find(|e| key.is(e));
        let mut shown: Vec<(String, &ModelEntry)> = self
            .favourites
            .iter()
            .filter_map(|key| Some((FAVOURITES.to_string(), listed(key)?)))
            .collect();
        let favourite = |e: &ModelEntry| self.is_favourite(&e.provider, &e.model);
        let recent: Vec<&ModelEntry> = self
            .recent
            .iter()
            .filter_map(listed)
            .filter(|e| !favourite(e))
            .take(RECENT_SHOWN)
            .collect();
        shown.extend(recent.iter().map(|e| (RECENT.to_string(), *e)));
        let mut providers: Vec<&str> = Vec::new();
        for entry in entries {
            if !providers.contains(&entry.provider.as_str()) {
                providers.push(&entry.provider);
            }
        }
        for provider in providers {
            shown.extend(
                entries
                    .iter()
                    .filter(|e| e.provider == provider)
                    .filter(|e| !favourite(e))
                    .filter(|e| !recent.iter().any(|r| std::ptr::eq(*r, **e)))
                    .map(|e| (e.provider_name.clone(), *e)),
            );
        }
        shown
    }
}

// --- drafts ---------------------------------------------------------------------------------------

/// One draft: the text, and when it was last typed (unix milliseconds).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftEntry {
    /// The text and its skill chips (`text`, and `skills` when it has any).
    #[serde(flatten)]
    pub typed: Typed,
    pub at_ms: i64,
}

/// Unsent text kept per thread (key: the thread's id) and per new thread (key: `new:<project>`),
/// in `native-ui.json`. Bounded: at most [`Drafts::MAX_DRAFTS`] of at most [`Drafts::MAX_CHARS`]
/// characters, an empty one is removed, and one whose thread is gone and untouched for
/// [`Drafts::STALE_MS`] is dropped by [`Drafts::prune`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Drafts {
    entries: BTreeMap<String, DraftEntry>,
}

impl Drafts {
    /// Most drafts kept; the oldest go first.
    pub const MAX_DRAFTS: usize = 100;
    /// Longest draft kept, in characters (a paste of a whole log is cut).
    pub const MAX_CHARS: usize = 100_000;
    /// All drafts together, in bytes of UTF-8 (what `native-ui.json` grows by at most, and what
    /// each debounced save copies and writes); the oldest go first.
    pub const MAX_TOTAL_BYTES: usize = 2_000_000;
    /// A draft of a thread the list no longer has is dropped after this long (a week: a thread
    /// archived and brought back keeps its draft meanwhile).
    pub const STALE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

    /// The draft of `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.typed(key).map(|d| d.text.as_str())
    }

    /// The draft of `key` with its skill chips.
    pub fn typed(&self, key: &str) -> Option<&Typed> {
        self.entries.get(key).map(|d| &d.typed)
    }

    /// How many drafts are kept.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether none is kept.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The keys, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// Keeps `draft` as the draft of `key` (an empty or white-space one removes it). Returns
    /// whether anything changed.
    pub fn set(&mut self, key: &str, draft: impl Into<Typed>, now_ms: i64) -> bool {
        let draft = draft.into();
        if !sendable(&draft.text) {
            return self.entries.remove(key).is_some();
        }
        let typed = cut_draft(draft);
        if self.entries.get(key).is_some_and(|d| d.typed == typed) {
            return false;
        }
        self.entries.insert(
            key.to_string(),
            DraftEntry {
                typed,
                at_ms: now_ms,
            },
        );
        self.cap();
        true
    }

    /// Forgets the draft of `key`.
    pub fn remove(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    /// Drops the drafts of threads and projects the list does not have (`listed(key)` false) that
    /// were last typed more than [`Self::STALE_MS`] ago. Returns whether anything went.
    pub fn prune(&mut self, listed: impl Fn(&str) -> bool, now_ms: i64) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|key, d| listed(key) || now_ms - d.at_ms <= Self::STALE_MS);
        self.entries.len() != before
    }

    /// Reads leniently: an entry of the wrong shape is skipped, the rest is kept.
    pub fn from_json(value: &serde_json::Value) -> Self {
        let mut drafts = Drafts::default();
        if let Some(object) = value.as_object() {
            for (key, entry) in object {
                if let Ok(mut entry) = serde_json::from_value::<DraftEntry>(entry.clone())
                    && sendable(&entry.typed.text)
                {
                    // A file edited by hand is held to the same bounds.
                    entry.typed = cut_draft(entry.typed);
                    drafts.entries.insert(key.clone(), entry);
                }
            }
        }
        drafts.cap();
        drafts
    }

    /// Keeps the newest [`Self::MAX_DRAFTS`], within [`Self::MAX_TOTAL_BYTES`].
    fn cap(&mut self) {
        let total = |entries: &BTreeMap<String, DraftEntry>| -> usize {
            entries.values().map(|d| d.typed.text.len()).sum()
        };
        while self.entries.len() > Self::MAX_DRAFTS
            || (self.entries.len() > 1 && total(&self.entries) > Self::MAX_TOTAL_BYTES)
        {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, d)| d.at_ms)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

/// `draft` within [`Drafts::MAX_CHARS`] (a cut may take a skill's name with it).
fn cut_draft(draft: Typed) -> Typed {
    // Bytes, so an ordinary draft is not counted.
    if draft.text.len() <= Drafts::MAX_CHARS {
        return draft;
    }
    let text: String = draft.text.chars().take(Drafts::MAX_CHARS).collect();
    Typed::new(text, &draft.skills)
}

/// The draft key of a new thread in `project`.
pub fn new_thread_key(project: &str) -> String {
    format!("new:{project}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> QueuedItem {
        QueuedItem {
            id: id.into(),
            text: id.into(),
            skills: Vec::new(),
            shown: false,
            steer: false,
            can_steer: true,
        }
    }

    #[test]
    fn a_stored_default_mode_is_the_mode_id() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_setting(mode.id()), mode);
        }
        assert_eq!(Mode::from_setting("smart"), Mode::Auto);
        assert_eq!(Mode::from_setting("off"), Mode::Yolo);
        assert_eq!(Mode::from_setting(""), Mode::Auto);
    }

    #[test]
    fn a_long_queue_shows_two_and_all_when_expanded() {
        let queue: Vec<_> = ["a", "b", "c", "d"].map(item).into();
        assert_eq!(visible_queue(&queue, false).len(), 2);
        assert_eq!(visible_queue(&queue, true).len(), 4);
        assert_eq!(visible_queue(&queue[..3], false).len(), 3);
        assert!(visible_queue(&[], false).is_empty());
    }

    #[test]
    fn only_text_with_something_in_it_is_sendable() {
        assert!(sendable("hi"));
        assert!(!sendable(""));
        assert!(!sendable(" \n\t  "));
    }

    #[test]
    fn tokens_read_like_t3codes_meter() {
        assert_eq!(format_tokens(950), "950");
        assert_eq!(format_tokens(1_000), "1k");
        assert_eq!(format_tokens(18_300), "18.3k");
        assert_eq!(format_tokens(200_000), "200k");
        assert_eq!(format_tokens(1_200_000), "1.2M");
        assert_eq!(context_label(18_000, 200_000), "Context 18k / 200k (9%)");
        assert_eq!(context_label(5, 0), "Context 5 / 0 (0%)");
        assert_eq!(
            context_label(750_000, 256_000),
            "Context 750k / 256k (over the window)"
        );
        assert_eq!(context_label(256_000, 256_000), "Context 256k / 256k (100%)");
    }

    #[test]
    fn every_mode_has_a_name_a_description_and_its_own_id() {
        let ids: std::collections::HashSet<_> = Mode::ALL.iter().map(|m| m.id()).collect();
        assert_eq!(ids.len(), Mode::ALL.len());
        assert!(
            Mode::ALL
                .iter()
                .all(|m| !m.label().is_empty() && !m.description().is_empty())
        );
    }

    #[test]
    fn efforts_have_names_and_an_unknown_one_keeps_its_id() {
        assert_eq!(effort_label("xhigh"), "Extra high");
        assert_eq!(effort_label("weird"), "weird");
        let controls = Controls::default();
        assert_eq!(controls.effort_text(), "Medium");
        let controls = Controls {
            effort: "minimal".into(),
            ..Controls::default()
        };
        assert_eq!(controls.effort_text(), "Minimal");
        assert_eq!(Controls::default().model_label(), "Choose a model");
    }

    #[test]
    fn the_model_chip_puts_a_dot_between_the_model_and_the_effort() {
        let controls = Controls {
            model: "gpt-oss:20b".into(),
            effort: "high".into(),
            ..Controls::default()
        };
        assert_eq!(controls.chip_label(), "gpt-oss:20b \u{b7} High");
        assert_eq!(controls.chip_name(), "gpt-oss:20b, High");
        // No effort chosen: the default one is shown, after the dot.
        let default = Controls {
            model: "m".into(),
            ..Controls::default()
        };
        assert_eq!(default.chip_label(), "m \u{b7} Medium");
        // An effort with nothing to show: no dot.
        let blank = Controls {
            model: "m".into(),
            effort: " ".into(),
            ..Controls::default()
        };
        assert_eq!(blank.chip_label(), "m");
        assert_eq!(blank.chip_name(), "m");
    }

    fn entry(provider: &str, model: &str) -> ModelEntry {
        ModelEntry {
            provider: provider.into(),
            provider_name: provider.to_uppercase(),
            model: model.into(),
            name: None,
        }
    }

    #[test]
    fn a_short_model_name_drops_the_providers_part() {
        for (title, short) in [
            ("openrouter/aion-labs/aion-rp-llama-3.1-8b", "aion-rp-llama-3.1-8b"),
            ("Anthropic: Claude Sonnet", "Claude Sonnet"),
            ("Llama 3 (Q4/K_M)", "Llama 3 (Q4/K_M)"),
            ("qwen3-coder", "qwen3-coder"),
            ("models/", "models/"),
        ] {
            assert_eq!(short_model(title), short, "{title}");
        }
    }

    #[test]
    fn a_row_does_not_repeat_its_providers_name() {
        let title = |model: &str| entry("openrouter", model).row_title().to_string();
        assert_eq!(title("openrouter/auto"), "auto");
        assert_eq!(title("anthropic/claude"), "anthropic/claude");
        assert_eq!(title("openrouter/"), "openrouter/");
    }

    #[test]
    fn favourites_and_recent_picks_stand_on_top_and_no_model_is_listed_twice() {
        let entries = vec![
            entry("or", "a"),
            entry("or", "b"),
            entry("or", "c"),
            entry("local", "d"),
        ];
        let all: Vec<&ModelEntry> = entries.iter().collect();
        let mut memory = ModelMemory::default();
        memory.used("or", "c");
        memory.used("local", "d");
        memory.used("gone", "x");
        memory.toggle_favourite("or", "b");
        memory.toggle_favourite("or", "c");
        let rows = |memory: &ModelMemory| -> Vec<String> {
            memory
                .arrange(&all)
                .iter()
                .map(|(heading, e)| format!("{heading}:{}", e.model))
                .collect()
        };
        assert_eq!(
            rows(&memory),
            ["Favourites:b", "Favourites:c", "Recent:d", "OR:a"]
        );
        memory.toggle_favourite("or", "b");
        assert_eq!(
            rows(&memory),
            ["Favourites:c", "Recent:d", "OR:a", "OR:b"]
        );
        // A picked model moves to the front, once.
        memory.used("or", "c");
        assert_eq!(memory.recent[0], ModelKey::new("or", "c"));
        assert_eq!(memory.recent.len(), 3);
        let tidy = ModelMemory {
            favourites: vec![
                ModelKey::new("", "x"),
                ModelKey::new("or", "a"),
                ModelKey::new("or", "a"),
            ],
            recent: (0..40).map(|n| ModelKey::new("or", format!("m{n}"))).collect(),
        }
        .sanitized();
        assert_eq!(tidy.favourites, [ModelKey::new("or", "a")]);
        assert_eq!(tidy.recent.len(), RECENT_KEPT);
    }

    #[test]
    fn the_model_filter_matches_words_in_any_order_and_keeps_the_endpoints_order() {
        let choices = ModelChoices {
            entries: vec![
                entry("or", "aion-labs/aion-2.0"),
                entry("or", "amazon/nova-lite-v1"),
                entry("local", "qwen3-coder"),
            ],
        };
        assert_eq!(choices.filter("NOVA lite").len(), 1);
        assert_eq!(choices.filter("local coder")[0].model, "qwen3-coder");
        assert!(choices.filter("zzz").is_empty());
        // Whatever the thread's model is, the list is in the endpoints' order (CP11.9).
        let shown: Vec<&str> = choices.filter("").iter().map(|e| e.model.as_str()).collect();
        assert_eq!(
            shown,
            ["aion-labs/aion-2.0", "amazon/nova-lite-v1", "qwen3-coder"]
        );
    }

    #[test]
    fn drafts_are_kept_per_key_and_an_empty_one_is_removed() {
        let mut drafts = Drafts::default();
        assert!(drafts.set("a", "hello", 10));
        assert!(
            !drafts.set("a", "hello", 20),
            "the same text changes nothing"
        );
        assert_eq!(drafts.get("a"), Some("hello"));
        assert!(drafts.set("a", "hello again", 30));
        assert!(drafts.set("a", "   \n", 40), "white space removes it");
        assert_eq!(drafts.get("a"), None);
        assert!(!drafts.set("a", "", 50), "nothing to remove");
        assert!(drafts.is_empty());
    }

    #[test]
    fn drafts_are_bounded_in_number_and_length() {
        let mut drafts = Drafts::default();
        for n in 0..Drafts::MAX_DRAFTS + 20 {
            drafts.set(&format!("t{n:03}"), "x", n as i64);
        }
        assert_eq!(drafts.len(), Drafts::MAX_DRAFTS);
        assert_eq!(drafts.get("t000"), None, "the oldest went first");
        assert!(
            drafts
                .get(&format!("t{:03}", Drafts::MAX_DRAFTS + 19))
                .is_some()
        );
        drafts.set("long", "y".repeat(Drafts::MAX_CHARS + 5000), 1_000_000);
        assert_eq!(
            drafts.get("long").unwrap().chars().count(),
            Drafts::MAX_CHARS
        );
    }

    #[test]
    fn all_drafts_together_stay_under_the_total_and_the_newest_survive() {
        let mut drafts = Drafts::default();
        // Twenty-five drafts of 100,000 three-byte characters: 7.5 MB if all were kept.
        let big = "\u{20ac}".repeat(Drafts::MAX_CHARS);
        for n in 0..25 {
            assert!(drafts.set(&format!("t{n:02}"), big.as_str(), n));
        }
        let total: usize = drafts.keys().map(|k| drafts.get(k).unwrap().len()).sum();
        assert!(total <= Drafts::MAX_TOTAL_BYTES, "{total}");
        assert!(drafts.get("t24").is_some(), "the one being typed is kept");
        assert!(drafts.get("t00").is_none(), "the oldest went");
        // A file edited by hand is held to the same bounds.
        let mut map = serde_json::Map::new();
        map.insert(
            "huge".into(),
            serde_json::json!({"text": "z".repeat(Drafts::MAX_CHARS * 3), "at_ms": 1}),
        );
        let read = Drafts::from_json(&serde_json::Value::Object(map));
        assert_eq!(read.get("huge").unwrap().len(), Drafts::MAX_CHARS);
    }

    #[test]
    fn drafts_keep_unicode_emoji_and_new_lines_through_the_file() {
        let text = "Grüße 日本語 \u{1f600}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\r\nline two\n\ttabbed";
        let mut drafts = Drafts::default();
        drafts.set("t1", text, 5);
        let json = serde_json::to_value(&drafts).unwrap();
        let back = Drafts::from_json(&serde_json::from_str(&json.to_string()).unwrap());
        assert_eq!(back.get("t1"), Some(text));
        // A cut long draft never splits a character.
        let long = "\u{1f600}".repeat(Drafts::MAX_CHARS + 3);
        drafts.set("t2", long.as_str(), 6);
        assert_eq!(drafts.get("t2").unwrap().chars().count(), Drafts::MAX_CHARS);
    }

    #[test]
    fn drafts_of_gone_threads_are_dropped_after_a_week_but_not_before() {
        let mut drafts = Drafts::default();
        drafts.set("gone-old", "a", 0);
        drafts.set("gone-new", "b", Drafts::STALE_MS);
        drafts.set("listed-old", "c", 0);
        let now = Drafts::STALE_MS + 1000;
        let listed = |key: &str| key == "listed-old";
        assert!(drafts.prune(listed, now));
        assert_eq!(drafts.get("gone-old"), None);
        assert_eq!(drafts.get("gone-new"), Some("b"), "a recent one stays");
        assert_eq!(
            drafts.get("listed-old"),
            Some("c"),
            "a listed thread keeps its draft"
        );
        assert!(!drafts.prune(listed, now), "nothing more to drop");
    }

    #[test]
    fn drafts_read_leniently() {
        let value = serde_json::json!({
            "ok": {"text": "hi", "at_ms": 5},
            "empty": {"text": "  ", "at_ms": 5},
            "bad": 7,
            "odd": {"text": 3},
        });
        let drafts = Drafts::from_json(&value);
        assert_eq!(drafts.keys().collect::<Vec<_>>(), ["ok"]);
        assert!(Drafts::from_json(&serde_json::json!([1, 2])).is_empty());
        let round: Drafts = serde_json::from_str(&serde_json::to_string(&drafts).unwrap()).unwrap();
        assert_eq!(round, drafts);
    }
}
