//! The open thread's state: its timeline rows, the history pages loaded so far, the turn that is
//! streaming into it, and the virtual list's bookkeeping. One [`ThreadModel`] per open thread,
//! made by the app model ([`crate::model::AppModel::open`]); the view reads it and asks it to do
//! things, it alone talks to the backend (history pages, the dev-only send) and takes the core's
//! events for its session (the app model forwards them).
//!
//! How streaming stays cheap, whatever the length of the thread:
//! - **Deltas touch the last row only.** A text delta is pushed onto the streaming row's
//!   `TextViewState` (Kit parses only its last block again with the new text) and only that row is
//!   marked for measuring again; no other row is looked at.
//! - **No copy when a message finishes.** The rows are a plain `Vec` the model owns (no shared
//!   `Rc<Vec>` a renderer holds, which `make_mut` had to copy whole in the CP0.1 spike), and a
//!   finished streamed row keeps its `TextViewState`: the text is not moved, copied or parsed
//!   again when the turn ends.
//! - **One copy of the streamed text.** The row holds no `String` of its own beside the state's
//!   (the spike kept both); "copy message" reads the state's source ([`Body::text`]).
//! - **History rows are text only** (a `SharedString`); Kit parses them when they scroll into view.
//!
//! History loads newest first: the last [`PAGE`] items when the thread opens, an older page each
//! time the list's top comes near ([`ThreadModel::load_older`]); a page is put in front of the
//! rows and the list keeps its place (`MessageScrollerState::prepend`).
//!
//! The message navigator draws every message the user typed, not only the loaded ones (CP10.4):
//! the backend's light index of them ([`Backend::user_messages`], read in the background when the
//! thread opens and again after each turn) gives the marks older than the loaded rows
//! ([`ThreadModel::marks`]). A jump to one of those loads older pages until its row is in, then
//! scrolls to it ([`ThreadModel::jump_to`]); each page of a jump is twice the last, up to
//! [`JUMP_PAGES_MAX`] pages at once, so a jump to the first message of a long thread reads the
//! store a handful of times rather than once per page.
//!
//! A turn the model did not see whole (the thread was opened while it ran, or it started before
//! the history was read) is read back from the store when it ends: its streamed rows began in the
//! middle, or the history may hold part of it. A turn seen whole stays as it streamed.
//!
//! Background work goes on after its turn (CP11.25): its cards take the core's news with no turn
//! running, its questions stay when a turn ends, and where the agent is told what it came to there
//! is a row ([`RowKind::Background`]), at times as the start of a turn nobody typed.
//!
//! A sent message is edited in place ([`editing`], CP11.17): the rows from it on go when the turn
//! that replaces it starts.
//!
//! t3code: `apps/web/src/components/ChatView.tsx` (the open thread, its live turn),
//! `chat/MessagesTimeline.tsx` and `MessagesTimeline.logic.ts` (rows from items and the live
//! turn, the reasoning row, the older-history loading).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, ImageFormat, SharedString,
    component::text::TextViewState,
};

use super::composer::ask::Request;
use super::composer::mention::{Typed, clipboard_item};
use super::scroller::TimelineScroller;
use super::skill_chip::Drawn;
use athena_core::delegation::{BackgroundChild, ProcessSnapshot};
use athena_core::loaded::{LoadedBy, LoadedSkill, ThreadSkill};
use athena_core::wake::Rest;
use athena_core::{Asker, CoreEvent, Outcome, RetryEvent, RetryShown};
use athena_tools::background_results::FinishedJob;
use editing::Editing;
use serde_json::Value;
use tokio::sync::mpsc;

use super::delegations::Subagents;
use super::data::{Attachment, FileChip, HistoryItem, HistoryPage, PAGE};
use super::failure::{Did, Failure};
use super::find::{FindState, Painted};
use super::header_data::{Exported, GitState, HeaderInfo};
use super::retry::RequestRetry;
use super::tools::{ChangedFile, Status, ToolCard, changed_files};
use super::work::{Footer, ToolEntry, Usage, WorkGroup};
use crate::model::Backend;
use crate::model::backend::CompletionScope;
use crate::panel::data::{DiffRequest, Scope, TurnContext, merge_turn_files};

pub mod editing;
mod processes;
mod subagents;

pub use processes::JobCard;
pub use subagents::{PendingEdit, SUBAGENT_ROW};

/// A row's markdown: text from history, or the `TextViewState` a turn streamed into.
#[derive(Clone)]
pub enum Body {
    Text(SharedString),
    Live(Entity<TextViewState>),
}

impl Body {
    /// The markdown source.
    pub fn text(&self, cx: &App) -> SharedString {
        match self {
            Body::Text(text) => text.clone(),
            // Kit's own copy of the source: the only one (doc-hidden in Kit, public).
            Body::Live(state) => {
                gpui_kit::base::text::Text::from(gpui_kit::base::text::TextView::new(state))
                    .get_text(cx)
            }
        }
    }
}

/// An image attached to a user message, ready to draw.
#[derive(Clone)]
pub struct Thumb {
    pub name: SharedString,
    pub image: Arc<gpui_kit::Image>,
}

impl Thumb {
    fn from_attachment(attachment: &Attachment) -> Option<Self> {
        let format = match attachment.mime.as_str() {
            "image/png" => ImageFormat::Png,
            "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
            "image/gif" => ImageFormat::Gif,
            "image/webp" => ImageFormat::Webp,
            "image/bmp" => ImageFormat::Bmp,
            "image/svg+xml" => ImageFormat::Svg,
            _ => return None,
        };
        Some(Self {
            name: attachment.name.clone().into(),
            image: Arc::new(gpui_kit::Image::from_bytes(
                format,
                attachment.bytes.as_ref().clone(),
            )),
        })
    }
}

/// How many lines of a user's message show before it folds (the user's "fold e.g. if it exceeds
/// 10 lines", finding 33; t3code folds at `max-h-44`).
pub const FOLD_LINES: usize = 10;
/// The characters of a line of the widest bubble (80% of the 736 px lane, 14 px text): a longer
/// line wraps there at least, and wraps more in a narrower window.
pub const FOLD_COLUMNS: usize = 80;

/// Whether a user's message is long enough to fold: more than [`FOLD_LINES`] lines at the widest
/// bubble ([`FOLD_COLUMNS`] characters a line, long lines counted as they wrap). Decided from the
/// text alone, so the row's height does not depend on a measurement of its own (a fold that
/// appeared a frame after the row was measured would move the rows below it); the bubble is at
/// most that wide, so a folded message always has more lines than show.
pub fn folds(text: &str) -> bool {
    let mut lines = 0;
    for line in text.trim_end().lines() {
        lines += line.chars().count().div_ceil(FOLD_COLUMNS).max(1);
        if lines > FOLD_LINES {
            return true;
        }
    }
    false
}

/// `text` as one line of plain words, at most `max` characters (with an ellipsis): the markdown
/// marks a card does not draw (`#`, `*`, `` ` ``, `>`, list bullets) are left out. t3code's
/// `markdownMinimapPreview` parses the markdown; this is the cheap version of it.
pub fn plain_preview(text: &str, max: usize) -> String {
    let mut out = String::new();
    for word in text
        .split_whitespace()
        .map(|w| w.trim_matches(|c| matches!(c, '#' | '*' | '`' | '>' | '_' | '~')))
        .filter(|w| !w.is_empty() && *w != "-" && *w != "+")
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() > max {
            let cut: String = out.chars().take(max.saturating_sub(1)).collect();
            return format!("{}\u{2026}", cut.trim_end());
        }
    }
    out
}

/// The page's stored message ids, given to its prompts' rows and its footers (what Retry checks
/// against).
fn with_message_ids(mut rows: Vec<Row>, ids: &HashMap<usize, String>) -> Vec<Row> {
    for row in &mut rows {
        match &mut row.kind {
            RowKind::User {
                row: Some(at),
                message_id,
                ..
            } => *message_id = ids.get(at).map(|id| id.clone().into()),
            RowKind::Footer(footer) => {
                footer.user_message_id = footer.user_row.and_then(|at| ids.get(&at).cloned());
            }
            _ => {}
        }
    }
    rows
}

/// What a row shows.
pub enum RowKind {
    User {
        text: SharedString,
        /// The skills loaded for it: the `/name`s of the text that are chips.
        skills: Vec<String>,
        images: Vec<Thumb>,
        /// The files that went with it, shown as chips.
        files: Vec<FileChip>,
        /// The stored message (`transcript` row id): what Retry names. A prompt just sent has
        /// none until its turn ends.
        row: Option<usize>,
        /// That message's own id: what Retry checks the row against (`athena_core::RetryShown`),
        /// as a row id is a position and can come to hold another message. Known once the row is.
        message_id: Option<SharedString>,
        /// A long message ([`folds`]) the user opened with "Show more".
        expanded: bool,
    },
    Assistant {
        body: Body,
    },
    /// Collapsed unless `open`; `live` while it streams; `duration_ms` once measured.
    Reasoning {
        body: Body,
        duration_ms: Option<u64>,
        open: bool,
        live: bool,
    },
    /// A run of tool calls (one call is shown as its card, more fold under a header).
    Work(WorkGroup),
    /// The end of a turn: changed files, usage, Retry and Branch.
    Footer(Footer),
    /// A line about the turn: a failure (`error`) or a status (compacting, stopped).
    /// `compaction`: a compaction's status line (`compacting` / `compacted`), drawn with its icon.
    Notice {
        error: bool,
        text: SharedString,
        compaction: bool,
    },
    /// Yolo ran something after the agent read untrusted content (CP11.10): a short line, the
    /// whole with every source behind "Details" (`open`), and how often this turn reported the
    /// same sources.
    Taint {
        short: SharedString,
        full: Option<SharedString>,
        count: u32,
        open: bool,
    },
    /// A failed turn in plain words (CP12.12, [`super::failure`]), the provider's text behind
    /// "Details" (`open`).
    Failure {
        failure: Box<Failure>,
        open: bool,
    },
    /// Where a context compaction happened (CP10.4): a divider that stays in the history, with
    /// the sizes it went between and the row's time.
    Compaction {
        tokens_before: usize,
        tokens_after: usize,
    },
    /// What a `/command` answered (a report on the thread): the command and the text, shown on
    /// the screen only.
    Command {
        command: SharedString,
        text: SharedString,
    },
    /// The skills a message brought in, attached to it or named by it: "Skill loaded: name"
    /// (CP11.12). What `skill_view` reads is shown by its work group's line instead.
    Skills {
        names: Vec<SharedString>,
    },
    /// The agent was told that this background job ended (CP11.25): "Background task finished:
    /// name", which leads to the job's card.
    Background(Arc<FinishedJob>),
}

/// Who draws the actions of a reply ([`ThreadModel::reply_actions`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyActions {
    /// The footer with this key: the reply is its turn's last.
    Footer(u64),
    /// The reply's own row (no footer comes: a turn the store kept none for).
    Own,
    /// Nobody: a reply between tool calls, or one still being written.
    None,
}

/// One row of the timeline. `key` is stable for the row's life (element ids, toggles).
pub struct Row {
    pub key: u64,
    pub kind: RowKind,
    /// When it was written (user messages and replies), for the hover time.
    pub at_ms: Option<i64>,
    /// The parsed markdown of a stored message (user, reply, reasoning), made the first time the
    /// row is drawn and kept for the row's life (CP8.4). Kit's stateless text view kept its parse
    /// only while the row was drawn: a message over 4 KB was parsed again in the background each
    /// time it came back on screen, its first layout almost empty (finding 33).
    pub held: Option<Entity<TextViewState>>,
}

impl Row {
    fn new(key: u64, kind: RowKind, at_ms: Option<i64>) -> Self {
        Self {
            key,
            kind,
            at_ms,
            held: None,
        }
    }

    /// The markdown given to the view for [`Self::stored_text`]: the same, but for a user's
    /// message with skill chips.
    fn drawn_text(&self) -> Option<SharedString> {
        match &self.kind {
            RowKind::User { text, skills, .. } if !skills.is_empty() => {
                Some(Drawn::new(&Typed::new(text.to_string(), skills)).source)
            }
            _ => self.stored_text().cloned(),
        }
    }

    /// The stored markdown this row draws, when it draws one from a held state.
    fn stored_text(&self) -> Option<&SharedString> {
        match &self.kind {
            RowKind::User { text, .. } => Some(text),
            RowKind::Assistant {
                body: Body::Text(text),
            }
            | RowKind::Reasoning {
                body: Body::Text(text),
                ..
            } => Some(text),
            _ => None,
        }
    }
}

/// One mark of the message navigator: a user row that is loaded, or a message older than the
/// loaded rows known from the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A loaded user row: its key and index.
    Loaded { key: u64, ix: usize },
    /// A message not loaded yet: its stored row (its first words are in the index: the marks
    /// are made on every frame the navigator draws, so they copy no text).
    Unloaded { row: usize },
}

impl Mark {
    /// The row's index, for a loaded mark.
    pub fn ix(&self) -> Option<usize> {
        match self {
            Mark::Loaded { ix, .. } => Some(*ix),
            Mark::Unloaded { .. } => None,
        }
    }
}

/// A jump to a message not loaded yet: the stored row it waits for and how many pages it read.
#[derive(Clone, Copy, Debug)]
struct Jump {
    row: usize,
    pages: u32,
}

/// The largest page a jump reads at once, in normal pages (`PAGE << 4`).
pub const JUMP_PAGES_MAX: u32 = 4;

/// Where the thread is in loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadPhase {
    /// The first page is being read (local: no spinner is shown for it).
    Loading,
    Ready,
    /// The history could not be read: why.
    Failed(String),
}

/// What a compaction's line says when its turn ended before it was done.
const NOT_COMPACTED: &str = "The context was not compacted.";

/// The streaming turn's rows.
#[derive(Default)]
struct LiveTurn {
    /// The turn was not seen whole: it was running when the thread opened (its first events went
    /// by before this model existed), or it started before the history was read (the history may
    /// hold part of it). Its streamed rows are then replaced by the store's when it ends.
    partial: bool,
    /// A compaction rewrote the stored conversation during the turn (a `compacted` status): the
    /// stored rows were renumbered, so the rows shown are read again from the store when it ends
    /// (Retry names a stored row), though the turn was seen whole.
    rewritten: bool,
    /// A queued prompt joined the turn while the history was being read: its row may be missing,
    /// so "the last user row" is not the last stored one, and every row is read again at the end.
    missed_steer: bool,
    /// The line of the compaction under way: it says when it is done (CP12.8).
    compacting: Option<u64>,
    /// The reasoning row being streamed into and when it started.
    reasoning: Option<(u64, i64)>,
    /// The reply row being streamed into.
    text: Option<u64>,
    /// The user's rows shown during the turn (its prompt, steers), in order: their stored row
    /// ids arrive with its end.
    users: Vec<u64>,
    /// The first of `users` is the turn's prompt. Not so when the turn was not seen to start, or
    /// its prompt was queued by a view of the thread that is gone: a steer would then be given the
    /// prompt's stored row.
    prompt_shown: bool,
    /// Tool call ids to their rows.
    tools: HashMap<String, u64>,
    /// The work group the next tool call joins: the last row, while nothing came between.
    work: Option<u64>,
    /// Every work group row of the turn, in order (its changed files, its running label).
    work_rows: Vec<u64>,
    /// The turn's notices about untrusted content, by the sources they name: a repeat counts on
    /// the row there is.
    taint: HashMap<Vec<String>, u64>,
    /// Background work started it, not a prompt (`athena_core::wake`).
    woken: bool,
    started_ms: i64,
    usage: Option<Usage>,
    /// The tries after the first of the request that is out, and whether the turn moved to the
    /// fallback model: what a failure says Athena did (CP12.12).
    retries: usize,
    fell_back: bool,
}

impl LiveTurn {
    /// A turn whose events start in the middle (no `TurnStarted` was seen).
    fn partial() -> Self {
        Self {
            partial: true,
            ..Self::default()
        }
    }
}

/// Which history read a page answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Load {
    /// The newest page, when the thread opens.
    First,
    /// The page before the loaded rows.
    Older,
    /// The newest page again, replacing the rows before index `keep_from` (a partial turn ended:
    /// the store has it whole). `whole`: in place of all of them, not only the turn's
    /// ([`LiveTurn::missed_steer`]).
    Reload { keep_from: usize, whole: bool },
}

/// The open thread.
pub struct ThreadModel {
    session: String,
    backend: Arc<dyn Backend>,
    rows: Vec<Row>,
    scroller: Entity<TimelineScroller>,
    phase: ThreadPhase,
    /// Long messages the user opened, by stored row: they stay open when the thread is read
    /// again (a retry, a turn read back from the store).
    expanded_rows: std::collections::HashSet<usize>,
    /// The user row whose Retry waits for "Retry anyway" (it would drop later turns).
    retry_ask: Option<u64>,
    /// A retry was sent and the core has not answered yet: no other Retry meanwhile.
    retrying: bool,
    /// The sent message being edited in place (CP11.17, `model/editing.rs`), and how many were.
    editing: Option<Editing>,
    edits: u64,
    /// An edit to open again once its message is read ([`Self::go_on_editing`]).
    unsent: Option<editing::UnsentEdit>,
    /// The core cut the thread for a prompt this model did not send, and its turn has yet to
    /// start.
    cut_elsewhere: bool,
    /// Where a selection in a card puts the focus (the view's), so that Ctrl+C is not a text
    /// field's.
    selection_home: Option<gpui_kit::FocusHandle>,
    /// The user row a retry re-sent: the new turn's prompt (its stored row comes with the turn's
    /// end), taken by the next `TurnStarted`.
    retried: Option<u64>,
    /// Where the loaded history starts in the whole history (0: all of it is loaded).
    start: usize,
    loading_older: bool,
    page_size: usize,
    live: Option<LiveTurn>,
    /// The approvals and questions the running turn waits on, each with the subagent that asks (its
    /// composer draws them from here, `model/subagents.rs`): meanwhile it produces nothing, so no activity sign is shown and the work clock
    /// stands (CP8.5). A background subagent's hold up no turn and stay when one ends
    /// ([`asks_alone`]).
    waiting: Vec<Request>,
    /// A turn's start or end arrived since the thread was (re)read: what the backend said before
    /// it about a running turn is old, and a turn whose start was seen is this model's own (the
    /// unfinished calls of the history are an older, stopped turn's; the review found them
    /// spinning when a prompt was sent before the history was read).
    ended_seen: bool,
    /// The running turn's failed request that is being tried again (CP11.14, `retry.rs`).
    retry: Option<RequestRetry>,
    next_key: u64,
    clock: fn() -> i64,
    /// History's reasoning rows start open (the gallery's "reasoning open" state).
    open_reasoning: bool,
    /// Bumped by a reload: a page read before it is dropped when it arrives.
    generation: u64,
    /// A replayed turn (the gallery) is in no store: its end reconciles nothing.
    replaying: bool,
    /// What the header shows about the thread (folder, model, git), read in the background.
    header: HeaderRead,
    /// The watch on the repository's `HEAD` ([`super::head`]), and the folder it was made for.
    head_watch: Option<HeadWatch>,
    /// A save is being prepared (the menu's export entries wait).
    exporting: bool,
    /// Prompts the composer sent, by the core's admission id: the user's row is shown when the
    /// turn with that id starts (a queued prompt appears when its turn begins).
    expected: Vec<ExpectedPrompt>,
    /// Those of prompts the user took out of the queue, with their pictures and files, for
    /// "Undo" (CP12.13).
    withdrawn: Vec<ExpectedPrompt>,
    /// The messages the user typed, from the backend's index (the navigator's marks older than
    /// the loaded rows); `index_generation` drops a read that arrives after a newer one began.
    index: Vec<athena_core::transcript::UserMessage>,
    index_generation: u64,
    /// The skills whose text the model of this thread has (CP11.12, the details card's "Skills"):
    /// read from the store when the thread opens and after each turn, and added to as they
    /// arrive. `skills_arrived`: what came since the last read began, put back on top of it.
    skills: Vec<ThreadSkill>,
    skills_arrived: Vec<LoadedSkill>,
    skills_generation: u64,
    /// The agent's to-do list (CP12.12): as the newest successful `todo_list` call left it.
    todos: Vec<athena_tools::TodoItem>,
    todos_generation: u64,
    /// Rows whose long code blocks the reader asked to see whole (CP12.12).
    unfolded_code: std::collections::HashSet<u64>,
    /// A jump to a message not loaded yet: older pages are read until it is.
    jump: Option<Jump>,
    /// The thread's background commands, oldest first (CP11.24, `model/processes.rs`).
    processes: Vec<Arc<ProcessSnapshot>>,
    /// The first address of this machine each background command printed, by its id (CP12.12):
    /// kept, since its output's tail moves on. `false`: the line it is in may not be whole yet.
    addresses: HashMap<String, (SharedString, bool)>,
    /// Those told to stop that have not ended yet.
    stopping: HashSet<String>,
    /// The thread's subagents that run in the background, oldest first (CP11.25), and the ids of
    /// those that ended meanwhile: a list read before that does not bring them back.
    children: Vec<BackgroundChild>,
    children_ended: HashMap<String, u64>,
    /// How the background work stands while the thread is idle (CP12.5), and whether an event has
    /// said it: what was read before that is older.
    rest: Rest,
    rest_heard: bool,
    /// All the thread's subagents, with what each did (CP12.1, `delegations.rs`);
    /// `delegations_generation` drops a list that arrives after a newer one was asked for.
    subagents: Subagents,
    delegations_generation: u64,
    /// The jump to a background job's card not loaded yet.
    seek: Option<processes::Seek>,
    placing: Option<processes::Placing>,
    /// Find in the thread (CP10.7, `find.rs`): the query, the core's matches, the one shown.
    find: FindState,
    /// The commit `HEAD` was at when the newest live turn started (what its diff is taken
    /// against), read in the background; `turn_generation` drops a read that arrives late.
    turn_base: Option<String>,
    turn_generation: u64,
    /// The footer of a turn that ended before its base commit was read (a short turn, a slow
    /// git): refined when the base arrives.
    refine_waiting: Option<u64>,
}

/// Whether a request is a background subagent's: no turn waits for its answer.
fn asks_alone(asker: &Option<Asker>) -> bool {
    asker.as_ref().is_some_and(|asker| asker.background)
}

/// A prompt the composer sent: what its row shows once its turn starts.
struct ExpectedPrompt {
    /// It takes the place of the message being edited: the rows from there on go.
    replaces: bool,
    files: Vec<FileChip>,
    id: String,
    typed: Typed,
    images: Vec<Attachment>,
}

/// How long after one header read the window coming back to the front does not read again.
const HEADER_STALE: Duration = Duration::from_secs(2);

/// How long a git read of the header may take before the folder's last state, shown meanwhile, is
/// dimmed (CP10.8 review): the read after every turn end and refocus is usually a few hundred
/// milliseconds or less, and dimming the rows for it each time reads as flicker. Push waits for
/// the new state either way.
pub const GIT_DIM_AFTER: Duration = Duration::from_millis(150);

/// The last git state read for each folder, kept for the app's run (CP10.8): a thread opened
/// again, or another thread in the same folder, shows it at once (marked as refreshing) while the
/// new one is read, instead of showing nothing for the 1 to 2 seconds `git` takes on Windows.
#[derive(Default)]
struct GitMemory(std::collections::HashMap<String, GitState>);

impl gpui_kit::Global for GitMemory {}

/// Remembers `git` as the last state read for `cwd` (the gallery's story of a state being read
/// again; the model does this itself when a read arrives).
pub fn remember_git(cx: &mut App, cwd: &str, git: GitState) {
    cx.default_global::<GitMemory>().0.insert(folder_key(cwd), git);
}

/// What the header read does after its first stage.
enum Next {
    /// Read the git state of this folder.
    Git(String),
    /// A request came in meanwhile: start again.
    Again,
    Stop,
}

/// The watch behind the branch in the header and the details card; dropping it ends both.
struct HeadWatch {
    cwd: String,
    /// `None` until the repository's git folder is known and watched.
    _watcher: Option<notify::RecommendedWatcher>,
    _told: Option<gpui_kit::Task<()>>,
}

/// How long the writes of one checkout are left to finish before the header is read.
const HEAD_SETTLE: Duration = Duration::from_millis(150);

/// The key of a folder in [`GitMemory`]: the path as the store has it, without edge spaces and
/// with no difference between `\` and `/` or between upper and lower case (Windows paths).
fn folder_key(cwd: &str) -> String {
    cwd.trim().replace('/', "\\").to_lowercase()
}

/// The header's data and the bookkeeping of reading it: one read at a time, a request made
/// meanwhile runs once more after it.
struct HeaderRead {
    stale_after: Duration,
    /// Git is being read (the second stage): what the git rows show is the last state of the
    /// folder, or nothing, until it arrives.
    git_refreshing: bool,
    /// The refresh has taken longer than [`HeaderRead::git_grace`]: the card dims the last state
    /// (a quick read, the usual one after a turn or a refocus, does not flicker the rows).
    git_dimmed: bool,
    /// How long a git read may take before the last state is dimmed ([`GIT_DIM_AFTER`]; the
    /// stories set zero).
    git_grace: Duration,
    /// Counts the git reads, so a grace timer of an earlier read dims nothing.
    git_read: u64,
    /// Tests: the git stage waits ([`ThreadModel::pause_header_git`]).
    git_paused: bool,
    info: Option<HeaderInfo>,
    /// Why the last read failed (the header then shows no chips).
    error: Option<String>,
    reading: bool,
    again: bool,
    last: Option<Instant>,
}

impl Default for HeaderRead {
    fn default() -> Self {
        Self {
            stale_after: HEADER_STALE,
            git_refreshing: false,
            git_dimmed: false,
            git_grace: GIT_DIM_AFTER,
            git_read: 0,
            git_paused: false,
            info: None,
            error: None,
            reading: false,
            again: false,
            last: None,
        }
    }
}

/// What the model tells its view besides "something changed".
#[derive(Clone, Debug, PartialEq)]
pub enum ThreadEvent {
    /// Sending a prompt failed (why); the view shows it.
    SendFailed(String),
    /// "Branch from here" made this thread (the app model lists it and opens it).
    Branched(String),
    /// The thread's export is ready for the save dialog (the header asks for the file's place).
    ExportReady(Exported),
    /// The export could not be made (why).
    ExportFailed(String),
    /// A live turn ended: the folder may have changed (the right panel's diff reads again).
    TurnEnded,
    /// Another branch was checked out from the thread details, or the files of a turn were put
    /// back: the folder's files changed (the right panel's diff and file tree read again).
    CheckoutChanged,
    /// Which subagents there are, what the line of one says or what the right panel shows of the
    /// one it is on changed (CP12.1).
    Subagents,
    /// The subagent whose timeline is on screen did something: only its timeline is drawn again
    /// (about ten times a second while it writes).
    SubagentSteps,
    /// The turn of an edited message ended before its prompt was stored, and the core put the
    /// thread back: the message's editor is open again (CP11.17).
    EditGivenBack,
}

impl EventEmitter<ThreadEvent> for ThreadModel {}

impl ThreadModel {
    /// The thread `session`, its newest page being read from `backend`.
    pub fn new(session: &str, backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        Self::with_page_size(session, backend, PAGE, cx)
    }

    /// Like [`Self::new`] with pages of `page_size` items (tests).
    pub fn with_page_size(
        session: &str,
        backend: Arc<dyn Backend>,
        page_size: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        let scroller = cx.new(TimelineScroller::new);
        // A row is measured for good once its markdown is parsed (see `scroller.rs`).
        let this = cx.weak_entity();
        scroller.read(cx).set_readiness(move |ix, cx| {
            this.upgrade()
                .is_none_or(|model| model.read(cx).row_ready(ix, cx))
        });
        let mut model = Self {
            session: session.to_string(),
            backend,
            rows: Vec::new(),
            scroller,
            phase: ThreadPhase::Loading,
            expanded_rows: Default::default(),
            retry_ask: None,
            retrying: false,
            editing: None,
            edits: 0,
            unsent: None,
            cut_elsewhere: false,
            selection_home: None,
            retried: None,
            start: 0,
            loading_older: false,
            page_size: page_size.max(1),
            live: None,
            waiting: Vec::new(),
            ended_seen: false,
            retry: None,
            next_key: 0,
            clock: crate::model::system_now_ms,
            open_reasoning: false,
            generation: 0,
            replaying: false,
            header: HeaderRead::default(),
            head_watch: None,
            exporting: false,
            expected: Vec::new(),
            withdrawn: Vec::new(),
            turn_base: None,
            turn_generation: 0,
            refine_waiting: None,
            index: Vec::new(),
            index_generation: 0,
            skills: Vec::new(),
            skills_arrived: Vec::new(),
            skills_generation: 0,
            todos: Vec::new(),
            todos_generation: 0,
            unfolded_code: Default::default(),
            jump: None,
            find: FindState::default(),
            processes: Vec::new(),
            addresses: Default::default(),
            stopping: Default::default(),
            children: Vec::new(),
            children_ended: Default::default(),
            rest: Rest::default(),
            rest_heard: false,
            subagents: Subagents::default(),
            delegations_generation: 0,
            seek: None,
            placing: None,
        };
        model.load_page(None, Load::First, cx);
        model.read_index(cx);
        model.read_skills(cx);
        model.read_todos(false, cx);
        model.refresh_header(cx);
        // Wrapping long lines changes the height of every row with a block.
        cx.observe_global::<super::blocks::BlockPrefs>(|this, cx| {
            this.scroller.update(cx, |list, cx| list.remeasure(cx));
            cx.notify();
        })
        .detach();
        model
    }

    // --- the to-do list (CP12.12) -------------------------------------------------------------

    /// The agent's to-do list.
    pub fn todos(&self) -> &[athena_tools::TodoItem] {
        &self.todos
    }

    /// The step the running turn is at, as the list has it.
    pub fn step_at_work(&self) -> Option<&str> {
        self.live.as_ref()?;
        super::todo::at_work(&self.todos).map(|step| step.content.trim())
    }

    /// The row whose "Working for" header names [`Self::step_at_work`]: the newest one, when it is
    /// a run of calls with a header. Else the step stands beside the dots.
    pub fn step_in_header(&self) -> Option<u64> {
        let row = self.rows.last()?;
        let RowKind::Work(group) = &row.kind else {
            return None;
        };
        (group.calls().count() > 1 && group.running()).then_some(row.key)
    }

    fn set_todos(&mut self, todos: Vec<athena_tools::TodoItem>, cx: &mut Context<Self>) {
        // A read that is on its way is older than this.
        self.todos_generation += 1;
        if self.todos != todos {
            self.todos = todos;
            self.remeasure_last(cx);
            cx.notify();
        }
    }

    /// Reads the list from the store: when the thread opens, and when its history was cut or not
    /// seen whole. `keep` leaves the list as it is when the store has none (a compaction summarised
    /// the calls away, the agent still has its list).
    fn read_todos(&mut self, keep: bool, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        self.todos_generation += 1;
        let generation = self.todos_generation;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move { backend.todos(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.todos_generation != generation {
                    return;
                }
                if let Ok(todos) = read
                    && (!keep || !todos.is_empty())
                {
                    this.set_todos(todos, cx);
                }
            });
        })
        .detach();
    }

    // --- long code blocks (CP12.12) -----------------------------------------------------------

    /// Whether the long code blocks of row `key` are shown whole.
    pub fn code_unfolded(&self, key: u64) -> bool {
        self.unfolded_code.contains(&key)
    }

    /// Shows the long code blocks of row `key` whole, or folds them again.
    pub fn toggle_code_fold(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(key) else {
            return;
        };
        if !self.unfolded_code.remove(&key) {
            self.unfolded_code.insert(key);
        }
        self.toggled(ix, cx);
        cx.notify();
    }

    // --- the header's data --------------------------------------------------------------------

    /// What the header shows: `None` until the first read lands (or when it failed: see
    /// [`Self::header_error`]).
    pub fn header(&self) -> Option<&HeaderInfo> {
        self.header.info.as_ref()
    }

    /// Why the header's data could not be read.
    pub fn header_error(&self) -> Option<&str> {
        self.header.error.as_deref()
    }

    /// Reads the thread's folder, model and git state again, in the background (a git probe is a
    /// process: never from a handler or `render`). Reads do not pile up: one runs at a time and a
    /// request made meanwhile runs once more after it. Called when the thread opens and when a
    /// turn ends; the header calls [`Self::refresh_header_if_stale`] when the window comes forward.
    ///
    /// **Two stages (CP10.8).** The record (folder, model, endpoint, archived) is one store read:
    /// it is shown at once, and the details card draws its "Open in" row from it. Git follows (it
    /// starts several processes, 1 to 2 seconds on Windows): until it arrives the git rows show
    /// the last state read for the folder this run ([`GitMemory`]), marked as refreshing
    /// ([`Self::git_refreshing`]), or nothing for a folder not seen yet ([`GitState::Pending`]).
    pub fn refresh_header(&mut self, cx: &mut Context<Self>) {
        if self.header.reading {
            self.header.again = true;
            return;
        }
        self.header.reading = true;
        self.header.last = Some(Instant::now());
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            loop {
                let (reader, id) = (backend.clone(), session.clone());
                let record = cx
                    .background_spawn(async move { reader.header_record(&id) })
                    .await;
                // Stage one: the record is shown; the folder whose git state is still to be read.
                let wanted = this.update(cx, |this, cx| {
                    let mut wanted = None;
                    match record {
                        Ok(mut info) => {
                            let key = folder_key(&info.cwd);
                            if info.git == GitState::Pending {
                                let known = cx
                                    .try_global::<GitMemory>()
                                    .and_then(|memory| memory.0.get(&key).cloned());
                                info.git = known.unwrap_or(GitState::Pending);
                                wanted = Some(info.cwd.clone());
                            } else {
                                cx.default_global::<GitMemory>().0.insert(key, info.git.clone());
                                this.follow_head(&info.cwd, &info.git, cx);
                            }
                            this.header.git_refreshing = wanted.is_some();
                            this.header.info = Some(info);
                            this.header.error = None;
                        }
                        Err(why) => {
                            this.header.git_refreshing = false;
                            this.header.error = Some(why);
                        }
                    }
                    this.watch_git_grace(cx);
                    let next = match wanted {
                        // Tests hold the git stage: it runs when resumed.
                        Some(_) if this.header.git_paused => {
                            this.header.reading = false;
                            this.header.again = false;
                            Next::Stop
                        }
                        Some(cwd) => Next::Git(cwd),
                        None if std::mem::take(&mut this.header.again) => Next::Again,
                        None => {
                            this.header.reading = false;
                            Next::Stop
                        }
                    };
                    cx.notify();
                    next
                });
                let cwd = match wanted {
                    Ok(Next::Git(cwd)) => cwd,
                    // A request came in meanwhile: read once more.
                    Ok(Next::Again) => continue,
                    _ => break,
                };
                // Stage two: git.
                let (reader, folder) = (backend.clone(), cwd.clone());
                let git = cx
                    .background_spawn(async move { reader.header_git(&folder) })
                    .await;
                let again = this.update(cx, |this, cx| {
                    cx.default_global::<GitMemory>()
                        .0
                        .insert(folder_key(&cwd), git.clone());
                    this.follow_head(&cwd, &git, cx);
                    if let Some(info) = this.header.info.as_mut().filter(|i| i.cwd == cwd) {
                        info.git = git;
                    }
                    this.header.git_refreshing = false;
                    this.header.git_dimmed = false;
                    let again = std::mem::take(&mut this.header.again);
                    if !again {
                        this.header.reading = false;
                    }
                    cx.notify();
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

    /// The thread's folder was checked out on another branch here: the header reads it again,
    /// and whoever shows the folder's files is told ([`ThreadEvent::CheckoutChanged`]).
    pub fn checkout_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_header(cx);
        cx.emit(ThreadEvent::CheckoutChanged);
    }

    /// Keeps a watch on the `HEAD` of the repository `cwd` is in, so a checkout made elsewhere
    /// shows without a turn or a refocus. A folder that is no repository has none; the git folder
    /// is asked once per folder, off the UI thread.
    fn follow_head(&mut self, cwd: &str, git: &GitState, cx: &mut Context<Self>) {
        if !matches!(git, GitState::Repo(_)) {
            self.head_watch = None;
            return;
        }
        if self.head_watch.as_ref().is_some_and(|w| w.cwd == cwd) {
            return;
        }
        // Marked at once: a second read meanwhile asks nothing more.
        self.head_watch = Some(HeadWatch {
            cwd: cwd.to_string(),
            _watcher: None,
            _told: None,
        });
        let (backend, scope) = (
            self.backend.clone(),
            CompletionScope::Thread(self.session.clone()),
        );
        let folder = cwd.to_string();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { backend.checkout(&scope) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(git_dir) = found.map(|c| c.git_dir) else {
                    return;
                };
                if this.head_watch.as_ref().is_none_or(|w| w.cwd != folder) {
                    return;
                }
                let (send, mut told) = mpsc::unbounded_channel::<()>();
                let watcher = super::head::watch(&git_dir, move || {
                    let _ = send.send(());
                });
                if watcher.is_none() {
                    return;
                }
                let task = cx.spawn(async move |this, cx| {
                    while told.recv().await.is_some() {
                        cx.background_executor().timer(HEAD_SETTLE).await;
                        while told.try_recv().is_ok() {}
                        if this.update(cx, |this, cx| this.refresh_header(cx)).is_err() {
                            break;
                        }
                    }
                });
                this.head_watch = Some(HeadWatch {
                    cwd: folder,
                    _watcher: watcher,
                    _told: Some(task),
                });
            });
        })
        .detach();
    }

    /// Whether the git rows show a state that is being read again (the last one read for the
    /// folder, or nothing yet): the details card dims them and does not push from them.
    pub fn git_refreshing(&self) -> bool {
        self.header.git_refreshing
    }

    /// Whether the card dims the git rows: a refresh that has taken longer than
    /// [`GIT_DIM_AFTER`] (Push already waits from its start, [`Self::git_refreshing`]).
    pub fn git_dimmed(&self) -> bool {
        self.header.git_refreshing && self.header.git_dimmed
    }

    /// After stage one: a git read under way dims the rows once its grace has passed (at once
    /// with no grace); one that already dims stays dimmed (a read run again meanwhile does not
    /// blink); no read, no dimming.
    fn watch_git_grace(&mut self, cx: &mut Context<Self>) {
        if !self.header.git_refreshing {
            self.header.git_dimmed = false;
            return;
        }
        if self.header.git_dimmed {
            return;
        }
        self.header.git_read += 1;
        let (read, grace) = (self.header.git_read, self.header.git_grace);
        if grace.is_zero() {
            self.header.git_dimmed = true;
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(grace).await;
            let _ = this.update(cx, |this, cx| {
                if this.header.git_refreshing && this.header.git_read == read {
                    this.header.git_dimmed = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// How long a git read may take before the last state shown is dimmed (the stories set zero,
    /// to draw the dimmed card at once).
    pub fn set_git_grace(&mut self, grace: Duration) {
        self.header.git_grace = grace;
    }

    /// Tests: holds the git stage of the next reads (the record is shown, git does not arrive)
    /// until [`Self::resume_header_git`].
    pub fn pause_header_git(&mut self) {
        self.header.git_paused = true;
    }

    /// Tests: lets git be read again after [`Self::pause_header_git`].
    pub fn resume_header_git(&mut self, cx: &mut Context<Self>) {
        self.header.git_paused = false;
        self.refresh_header(cx);
    }

    /// [`Self::refresh_header`] unless a read is running or one finished just now (the window
    /// coming forward in quick succession reads once).
    pub fn refresh_header_if_stale(&mut self, cx: &mut Context<Self>) {
        let fresh = self
            .header
            .last
            .is_some_and(|last| last.elapsed() < self.header.stale_after);
        if !self.header.reading && !fresh {
            self.refresh_header(cx);
        }
    }

    /// How old the last header read must be for [`Self::refresh_header_if_stale`] to read again
    /// (tests lower it).
    pub fn set_header_stale(&mut self, after: Duration) {
        self.header.stale_after = after;
    }

    /// Whether the thread has a message of the user's or a reply (what "export" saves).
    pub fn has_messages(&self) -> bool {
        self.phase == ThreadPhase::Ready
            && self
                .rows
                .iter()
                .any(|r| matches!(r.kind, RowKind::User { .. } | RowKind::Assistant { .. }))
    }

    /// The footer "branch from latest reply" uses: the newest turn's, when it is stored and
    /// nothing is running or being branched.
    fn branch_target(&self) -> Option<u64> {
        if self.live.is_some() {
            return None;
        }
        self.rows.iter().rev().find_map(|r| match &r.kind {
            RowKind::Footer(f) if f.last_row.is_some() && !f.busy => Some(r.key),
            _ => None,
        })
    }

    /// Whether the thread has a finished reply to branch from now.
    pub fn can_branch(&self) -> bool {
        self.branch_target().is_some()
    }

    /// Branch from the latest reply (the header's menu): the same operation as the turn footer's
    /// button on the newest turn.
    pub fn branch_latest(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.branch_target() {
            self.branch(key, cx);
        }
    }

    /// Whether a save is being prepared.
    pub fn exporting(&self) -> bool {
        self.exporting
    }

    /// Makes the thread's file in the background (`Backend::export`: the core's export over the
    /// stored messages) and tells the header ([`ThreadEvent::ExportReady`]), which asks where to
    /// save it.
    pub fn export(&mut self, format: athena_core::export::Format, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        self.exporting = true;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { backend.export(&session, format) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.exporting = false;
                cx.emit(match made {
                    Ok(file) => ThreadEvent::ExportReady(file),
                    Err(why) => ThreadEvent::ExportFailed(why),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The clock the durations use.
    pub fn with_clock(mut self, clock: fn() -> i64) -> Self {
        self.clock = clock;
        self
    }

    /// History's reasoning rows start open (the gallery).
    pub fn with_reasoning_open(mut self) -> Self {
        self.open_reasoning = true;
        self
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn phase(&self) -> &ThreadPhase {
        &self.phase
    }

    /// The virtual list's state.
    pub fn scroller(&self) -> &Entity<TimelineScroller> {
        &self.scroller
    }

    /// Whether row `ix`'s measured height may be kept: a row that draws stored markdown is ready
    /// once that markdown is parsed (a closed reasoning row draws none of it). See `scroller.rs`.
    pub fn row_ready(&self, ix: usize, cx: &App) -> bool {
        let Some(row) = self.rows.get(ix) else {
            return true;
        };
        if matches!(row.kind, RowKind::Reasoning { open: false, .. }) {
            return true;
        }
        if row.stored_text().is_none_or(|t| t.trim().is_empty()) {
            return true;
        }
        match &row.held {
            Some(state) => !Body::Live(state.clone()).text(cx).is_empty(),
            None => false,
        }
    }

    /// The held markdown of row `ix` (made the first time it is asked for: when the row is first
    /// drawn). `None` for a row that draws no stored markdown.
    pub fn held(&mut self, ix: usize, cx: &mut Context<Self>) -> Option<Entity<TextViewState>> {
        let row = self.rows.get_mut(ix)?;
        if let Some(state) = &row.held {
            return Some(state.clone());
        }
        let text = row.drawn_text()?;
        let state = cx.new(|cx| TextViewState::markdown(&text, cx).selectable(true));
        row.held = Some(state.clone());
        Some(state)
    }

    /// Whether older history can still be loaded.
    pub fn has_older(&self) -> bool {
        self.phase == ThreadPhase::Ready && self.start > 0
    }

    /// Whether an older page is being read.
    pub fn loading_older(&self) -> bool {
        self.loading_older
    }

    /// Whether the running turn's rows are to be read again at its end (tests).
    #[cfg(test)]
    pub(crate) fn live_is_partial(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.partial)
    }

    /// Whether a turn is streaming into the thread.
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// The edit call (`write_file`, `patch`) of the live turn that is still running on `path`: an
    /// approval of that edit shows its diff from this card. `path` is matched as the call gave it.
    pub fn pending_edit(&self, tool: &str, path: &str) -> Option<&ToolCard> {
        self.rows.iter().rev().find_map(|row| match &row.kind {
            RowKind::Work(group) => group.entries.iter().rev().find_map(|entry| {
                let card = &entry.card;
                (card.status == Status::Running
                    && card.name == tool
                    && card.args.get("path").and_then(|p| p.as_str()) == Some(path))
                .then_some(card)
            }),
            _ => None,
        })
    }

    fn key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    /// The row with `key`, looked for from the end (the rows a turn touches are the last ones).
    pub fn index_of(&self, key: u64) -> Option<usize> {
        self.rows.iter().rposition(|row| row.key == key)
    }

    // --- history ------------------------------------------------------------------------------

    /// Reads the thread again after its first page failed: with the page, all that is read when a
    /// thread opens, as the same trouble will have failed those reads too.
    pub fn reload_failed(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.phase, ThreadPhase::Failed(_)) {
            return;
        }
        self.phase = ThreadPhase::Loading;
        self.generation += 1;
        self.load_page(None, Load::First, cx);
        self.read_index(cx);
        self.read_skills(cx);
        self.read_todos(false, cx);
        self.refresh_header(cx);
        cx.notify();
    }

    fn load_page(&mut self, before: Option<usize>, load: Load, cx: &mut Context<Self>) {
        self.load_page_of(before, load, self.page_size, cx);
    }

    /// [`Self::load_page`] with pages of `limit` items (a jump reads larger ones).
    fn load_page_of(
        &mut self,
        before: Option<usize>,
        load: Load,
        limit: usize,
        cx: &mut Context<Self>,
    ) {
        let (backend, session) = (self.backend.clone(), self.session.clone());
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let page = cx
                .background_spawn(async move { backend.history(&session, before, limit) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match page {
                    Ok(page) => this.install(page, load, cx),
                    Err(why) => {
                        this.loading_older = false;
                        // A jump that cannot read its page stops there.
                        this.jump = None;
                        this.seek = None;
                        this.find.pending = false;
                        if load == Load::First {
                            this.phase = ThreadPhase::Failed(why);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Puts a page in front of the rows (the first page goes before any row a turn streamed
    /// meanwhile), or, for a reload, in place of the rows before `keep_from`.
    fn install(&mut self, page: HistoryPage, load: Load, cx: &mut Context<Self>) {
        self.loading_older = false;
        match load {
            Load::First | Load::Older => {
                let mut rows = with_message_ids(self.rows_of(&page.items), &page.message_ids);
                self.start = page.start;
                // A run of tool calls cut by the page's edge is one group: the page's last group
                // joins the first group of the rows already here.
                let merged = matches!(rows.last().map(|r| &r.kind), Some(RowKind::Work(_)))
                    && matches!(self.rows.first().map(|r| &r.kind), Some(RowKind::Work(_)));
                if merged
                    && let Some(Row {
                        kind: RowKind::Work(earlier),
                        ..
                    }) = rows.pop()
                    && let Some(Row {
                        kind: RowKind::Work(later),
                        ..
                    }) = self.rows.first_mut()
                {
                    let mut entries = earlier.entries;
                    entries.append(&mut later.entries);
                    later.entries = entries;
                }
                let count = rows.len();
                self.rows.splice(0..0, rows);
                self.scroller.update(cx, |list, cx| {
                    list.prepend(count, cx);
                    if merged {
                        list.remeasure_items(count..count + 1, cx);
                    }
                    if load == Load::First {
                        list.scroll_to_end(cx);
                    }
                });
            }
            Load::Reload { keep_from, whole } => {
                let keep_from = keep_from.min(self.rows.len());
                let in_place = (!whole)
                    .then(|| self.turn_in_place(&page.items, keep_from))
                    .flatten();
                match in_place {
                    // Only the turn is read back: the rows before it, and the reader's place in
                    // them, stay (finding 33: the whole list used to be replaced and scrolled to
                    // the end, under a reader who was reading above).
                    Some((from, at)) => {
                        let mut turn =
                            with_message_ids(self.rows_of(&page.items[at..]), &page.message_ids);
                        let to = keep_from + usize::from(self.same_failure(&mut turn, keep_from));
                        let count = turn.len();
                        self.rows.splice(from..to, turn);
                        self.scroller
                            .update(cx, |list, cx| list.splice(from..to, count, cx));
                    }
                    None => {
                        let mut rows =
                            with_message_ids(self.rows_of(&page.items), &page.message_ids);
                        self.start = page.start;
                        let to = keep_from + usize::from(self.same_failure(&mut rows, keep_from));
                        let kept = self.rows.split_off(to);
                        self.rows = rows;
                        self.rows.extend(kept);
                        let total = self.rows.len();
                        self.scroller.update(cx, |list, cx| {
                            list.reset(total, cx);
                            list.scroll_to_end(cx);
                        });
                    }
                }
                self.loading_older = false;
                self.phase = ThreadPhase::Ready;
                // The store changed under the turn (a compaction renumbers rows): the index too.
                self.read_index(cx);
                self.read_skills(cx);
                self.take_in_runs(cx);
                self.read_delegations(cx);
                self.bind_processes(cx);
                self.read_processes(cx);
                self.refresh_find(cx);
                self.continue_jump(cx);
                self.land_wanted(cx);
                cx.notify();
                return;
            }
        }
        self.retrying = false;
        self.phase = ThreadPhase::Ready;
        if load == Load::First && !self.ended_seen && self.backend.is_running(&self.session) {
            self.resume_running(cx);
        }
        // After `resume_running`, which builds its cards again.
        self.take_in_runs(cx);
        self.bind_processes(cx);
        if load == Load::First {
            self.read_delegations(cx);
            self.read_processes(cx);
            self.read_children(cx);
        }
        self.continue_jump(cx);
        self.land_wanted(cx);
        self.open_unsent(cx);
        cx.notify();
    }

    /// Whether the row at `at`, pushed as the turn ended, is the failure that `stored`, the turn
    /// read back, ends with. That one then says what this one does (it also knows what Athena
    /// did), and this one is not to be kept: the turn failed once.
    fn same_failure(&self, stored: &mut [Row], at: usize) -> bool {
        let Some(RowKind::Failure { failure, open }) = self.rows.get(at).map(|r| &r.kind) else {
            return false;
        };
        let same = stored
            .iter_mut()
            .rev()
            .take_while(|r| !matches!(r.kind, RowKind::User { .. }))
            .find(|r| matches!(r.kind, RowKind::Failure { .. }));
        let Some(row) = same else {
            return false;
        };
        row.kind = RowKind::Failure {
            failure: failure.clone(),
            open: *open,
        };
        true
    }

    /// Where a turn read back from the store goes: the last user row before `keep_from` (the
    /// turn's prompt) and the last user item of the newest page (the same prompt, stored). `None`
    /// when either is missing (a turn longer than a page): the page then replaces every row.
    ///
    /// A compaction during the turn stored its divider just above the turn's prompt: it comes in
    /// with the turn (before the prompt), unless the rows already show one there.
    fn turn_in_place(&self, items: &[HistoryItem], keep_from: usize) -> Option<(usize, usize)> {
        let from = self.rows[..keep_from]
            .iter()
            .rposition(|r| matches!(r.kind, RowKind::User { .. }))?;
        let mut at = items
            .iter()
            .rposition(|i| matches!(i, HistoryItem::User { .. }))?;
        let divider_above = at > 0 && matches!(items[at - 1], HistoryItem::Compaction { .. });
        let shown = from > 0 && matches!(self.rows[from - 1].kind, RowKind::Compaction { .. });
        if divider_above && !shown {
            at -= 1;
        }
        Some((from, at))
    }

    /// Reads the newest page again and puts it in place of the rows before `keep_from` (those
    /// after it stay: rows added since). A page of older history still being read is dropped, and
    /// none is asked for until the reload lands (it would move `keep_from`).
    fn reload(&mut self, keep_from: usize, whole: bool, cx: &mut Context<Self>) {
        self.generation += 1;
        self.loading_older = true;
        self.load_page(None, Load::Reload { keep_from, whole }, cx);
    }

    /// The rows of a page of items: tool calls with nothing between them are one group row.
    fn rows_of(&mut self, items: &[HistoryItem]) -> Vec<Row> {
        let mut rows = Vec::with_capacity(items.len());
        let mut run: Vec<&HistoryItem> = Vec::new();
        for item in items {
            if matches!(item, HistoryItem::Tool { .. }) {
                run.push(item);
                continue;
            }
            if !run.is_empty() {
                let row = self.stored_work(&std::mem::take(&mut run));
                rows.push(row);
            }
            rows.push(self.row_of(item));
        }
        if !run.is_empty() {
            let row = self.stored_work(&run);
            rows.push(row);
        }
        rows
    }

    /// A group row of stored tool calls (all `HistoryItem::Tool`).
    fn stored_work(&mut self, calls: &[&HistoryItem]) -> Row {
        let mut group = WorkGroup::default();
        for call in calls {
            let HistoryItem::Tool {
                id,
                name,
                args,
                result,
                is_error,
                at_ms,
            } = call
            else {
                continue;
            };
            let card = ToolCard::from_stored(name, args, result.as_deref(), *is_error);
            let key = self.key();
            // What the store knows of the times: the message's, and a command's own duration.
            let mut entry = ToolEntry::new(key, id, card);
            entry.started_ms = Some(*at_ms);
            entry.ended_ms = Some(*at_ms + entry.card.duration_ms.unwrap_or(0) as i64);
            group.entries.push(entry);
        }
        Row::new(self.key(), RowKind::Work(group), None)
    }

    fn row_of(&mut self, item: &HistoryItem) -> Row {
        let key = self.key();
        let (kind, at_ms) = match item {
            HistoryItem::User {
                text,
                images,
                files,
                at_ms,
                row,
                skills,
            } => (
                RowKind::User {
                    text: text.clone().into(),
                    skills: skills.clone(),
                    images: images.iter().filter_map(Thumb::from_attachment).collect(),
                    files: files.clone(),
                    row: *row,
                    // Given by `with_message_ids` (the page knows them, the item doesn't).
                    message_id: None,
                    expanded: row.is_some_and(|r| self.expanded_rows.contains(&r)),
                },
                Some(*at_ms),
            ),
            HistoryItem::Assistant { text, at_ms } => (
                RowKind::Assistant {
                    body: Body::Text(text.clone().into()),
                },
                Some(*at_ms),
            ),
            HistoryItem::Reasoning { text, duration_ms } => (
                RowKind::Reasoning {
                    body: Body::Text(text.clone().into()),
                    duration_ms: *duration_ms,
                    open: self.open_reasoning,
                    live: false,
                },
                None,
            ),
            // Runs of calls are grouped by `rows_of`; one on its own is a group of one.
            HistoryItem::Tool { .. } => return self.stored_work(&[item]),
            HistoryItem::TurnFooter {
                files,
                user_row,
                last_row,
                broken,
            } => {
                let mut footer = Footer::new(files.clone(), None, None, *user_row, *last_row);
                footer.woken = user_row.is_none();
                footer.broken = *broken;
                (RowKind::Footer(footer), None)
            }
            HistoryItem::Background { job } => (RowKind::Background(job.clone()), None),
            HistoryItem::Skills { names } => (
                RowKind::Skills {
                    names: names.iter().map(|name| name.clone().into()).collect(),
                },
                None,
            ),
            HistoryItem::Failed { text, kind, error } => {
                let mut failure = Failure::of(Some(*kind), error, Did::default());
                // What the store says of the turn: whether anything may have run.
                failure.did = Some(text.clone().into());
                (
                    RowKind::Failure {
                        failure: Box::new(failure),
                        open: false,
                    },
                    None,
                )
            }
            HistoryItem::Compaction {
                tokens_before,
                tokens_after,
                at_ms,
            } => (
                RowKind::Compaction {
                    tokens_before: *tokens_before,
                    tokens_after: *tokens_after,
                },
                Some(*at_ms),
            ),
        };
        Row::new(key, kind, at_ms)
    }

    /// Reads the page before the loaded history, if there is one and none is being read.
    pub fn load_older(&mut self, cx: &mut Context<Self>) {
        if self.loading_older || !self.has_older() {
            return;
        }
        self.loading_older = true;
        self.load_page(Some(self.start), Load::Older, cx);
    }

    // --- rows ---------------------------------------------------------------------------------

    fn push(&mut self, kind: RowKind, at_ms: Option<i64>, cx: &mut Context<Self>) -> u64 {
        // Anything but a tool call between two calls ends the run.
        if !matches!(kind, RowKind::Work(_))
            && let Some(live) = &mut self.live
        {
            live.work = None;
        }
        // The dots (or the retry) move from the old newest row to this one: both are measured.
        let sign = self.activity_row().or_else(|| self.retry_row());
        if let Some(ix) = sign.and_then(|key| self.index_of(key)) {
            self.remeasure(ix, cx);
        }
        // A prompt that joined the turn ends the reply above it, which then has its own actions.
        if matches!(kind, RowKind::User { .. })
            && let Some(ix) = self
                .rows
                .iter()
                .rposition(|r| matches!(r.kind, RowKind::Assistant { .. } | RowKind::Footer(_)))
        {
            self.remeasure(ix, cx);
        }
        let key = self.key();
        self.rows.push(Row::new(key, kind, at_ms));
        self.scroller.update(cx, |list, cx| {
            list.append(1, cx);
        });
        cx.notify();
        key
    }

    /// Measures the newest row again: what stands under it changed its height (`now.rs`).
    pub(super) fn remeasure_last(&self, cx: &mut Context<Self>) {
        if let Some(ix) = self.rows.len().checked_sub(1) {
            self.remeasure(ix, cx);
        }
    }

    /// Says `text` on the line of the compaction under way; `false` when there is none.
    fn compaction_done(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.live.as_mut().and_then(|live| live.compacting.take()) else {
            return false;
        };
        let Some(ix) = self.index_of(key) else {
            return false;
        };
        if let RowKind::Notice { text: line, .. } = &mut self.rows[ix].kind {
            *line = text.to_string().into();
        }
        self.remeasure(ix, cx);
        cx.notify();
        true
    }

    /// Marks row `ix` for measuring again (its height may have changed).
    fn remeasure(&self, ix: usize, cx: &mut Context<Self>) {
        self.scroller.update(cx, |list, cx| {
            list.remeasure_items(ix..ix + 1, cx);
        });
    }

    /// Row `ix` was opened or closed by the user: it stays where it is on the screen (the list stops
    /// following the newest row, which would keep the bottom still and move the row; finding 33)
    /// and is measured again.
    fn toggled(&self, ix: usize, cx: &mut Context<Self>) {
        self.scroller.update(cx, |list, cx| list.pause_following(cx));
        self.remeasure(ix, cx);
    }

    pub fn set_selection_home(&mut self, home: gpui_kit::FocusHandle) {
        self.selection_home = Some(home);
    }

    pub fn selection_home(&self) -> Option<gpui_kit::FocusHandle> {
        self.selection_home.clone()
    }

    /// A selection started in the card `entry`. While a turn runs the list stops following the
    /// newest row, so that the text does not move away under the pointer; the timeline of a
    /// subagent does the same for a card of its own.
    pub fn selection_started(&mut self, entry: u64, cx: &mut Context<Self>) {
        if self.with_nested(entry, cx, |_| {}) {
            return;
        }
        self.hold_still(cx);
    }

    /// The list stops following the newest row while a turn runs (a selection started).
    pub(super) fn hold_still(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            self.scroller.update(cx, |list, cx| list.pause_following(cx));
        }
    }

    /// Opens or closes a reasoning row.
    pub fn toggle_reasoning(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(key) else {
            return;
        };
        if let RowKind::Reasoning { open, .. } = &mut self.rows[ix].kind {
            *open = !*open;
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Shows a long user message whole ("Show more"), or folds it again ("Show less"). The choice
    /// is kept by the message's stored row, so it survives the thread being read again.
    pub fn toggle_fold(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(key) else {
            return;
        };
        if let RowKind::User { expanded, row, .. } = &mut self.rows[ix].kind {
            *expanded = !*expanded;
            if let Some(row) = *row {
                if *expanded {
                    self.expanded_rows.insert(row);
                } else {
                    self.expanded_rows.remove(&row);
                }
            }
            let folding = !*expanded;
            self.toggled(ix, cx);
            // Folding a message whose top is above the screen: its top comes to the top of the
            // screen (else the list shows the part below the fold, and the button leaves the
            // pointer).
            let top = self.scroller.read(cx).logical_scroll_top();
            if folding && top.item_ix == ix && top.offset_in_item > gpui_kit::px(0.) {
                self.scroller.update(cx, |list, cx| list.scroll_to_item(ix, cx));
            }
            cx.notify();
        }
    }

    /// The turn footer that "Retry" on the failure row `key` re-runs: its own turn's, while it is
    /// the newest and can be run again.
    pub fn retry_footer_of(&self, key: u64) -> Option<u64> {
        let ix = self.index_of(key)?;
        let footer = self.rows[ix + 1..]
            .iter()
            .take_while(|r| !matches!(r.kind, RowKind::User { .. }))
            .find(|r| matches!(r.kind, RowKind::Footer(_)))?;
        let RowKind::Footer(turn) = &footer.kind else {
            return None;
        };
        (!turn.woken && !turn.busy && turn.user_row.is_some() && self.can_retry(footer.key))
            .then_some(footer.key)
    }

    /// Whether a failure row above the footer `footer` offers its "Retry" (the footer then does
    /// not keep its own in sight).
    pub fn failure_offers_retry(&self, footer: u64) -> bool {
        let Some(ix) = self.index_of(footer) else {
            return false;
        };
        self.rows[..ix]
            .iter()
            .rev()
            .take_while(|r| !matches!(r.kind, RowKind::User { .. } | RowKind::Footer(_)))
            .any(|r| {
                matches!(&r.kind, RowKind::Failure { failure, .. } if failure.retry)
                    && self.retry_footer_of(r.key) == Some(footer)
            })
    }

    /// Opens or closes a notice's or a failure's "Details".
    pub fn toggle_notice(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some((ix, row)) = self.row_mut(key)
            && let RowKind::Taint { open, .. } | RowKind::Failure { open, .. } = &mut row.kind
        {
            *open = !*open;
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Everything the call `entry` of the group row `key` shows when open, as plain text (what
    /// "Copy all" on its card copies, CP11.10).
    pub fn entry_text(&self, key: u64, entry: u64) -> Option<String> {
        if key == SUBAGENT_ROW {
            return Some(self.nested(entry)?.card.plain_text());
        }
        let RowKind::Work(group) = &self.rows[self.index_of(key)?].kind else {
            return None;
        };
        Some(group.entry(entry)?.card.plain_text())
    }

    /// The row `key` and its index, to change.
    fn row_mut(&mut self, key: u64) -> Option<(usize, &mut Row)> {
        let ix = self.index_of(key)?;
        Some((ix, &mut self.rows[ix]))
    }

    /// Opens or closes a group's list of calls.
    pub fn toggle_group(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some((ix, row)) = self.row_mut(key)
            && let RowKind::Work(group) = &mut row.kind
        {
            group.open = !group.open;
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Opens or closes one call's card (its output is parsed as it opens).
    pub fn toggle_entry(&mut self, key: u64, entry: u64, cx: &mut Context<Self>) {
        if key == SUBAGENT_ROW {
            self.with_nested(entry, cx, ToolEntry::toggle);
            return;
        }
        if let Some((ix, row)) = self.row_mut(key)
            && let RowKind::Work(group) = &mut row.kind
            && let Some(e) = group.entry_mut(entry)
        {
            e.toggle();
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Shows a finished card's long output whole, or folds it again (CP12.12).
    pub fn toggle_output_fold(&mut self, key: u64, entry: u64, cx: &mut Context<Self>) {
        let turn = |e: &mut ToolEntry| e.unfolded = !e.unfolded;
        if key == SUBAGENT_ROW {
            self.with_nested(entry, cx, turn);
            return;
        }
        if let Some((ix, row)) = self.row_mut(key)
            && let RowKind::Work(group) = &mut row.kind
            && let Some(e) = group.entry_mut(entry)
        {
            turn(e);
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Opens or closes a folder of the footer's changed files.
    pub fn toggle_dir(&mut self, key: u64, path: &str, cx: &mut Context<Self>) {
        if let Some((ix, row)) = self.row_mut(key)
            && let RowKind::Footer(footer) = &mut row.kind
        {
            if !footer.closed.remove(path) {
                footer.closed.insert(path.to_string());
            }
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Opens every folder of the footer's changed files, or closes them all.
    pub fn toggle_all_dirs(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some((ix, row)) = self.row_mut(key)
            && let RowKind::Footer(footer) = &mut row.kind
        {
            footer.toggle_all();
            self.toggled(ix, cx);
            cx.notify();
        }
    }

    /// Opens every group and card (stories, tests): what a person would see after clicking
    /// through.
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            if let RowKind::Work(group) = &mut row.kind {
                group.open = true;
                for entry in &mut group.entries {
                    entry.open = true;
                    entry.card.prepare_open();
                }
            }
        }
        self.scroller.update(cx, |list, cx| list.remeasure(cx));
        cx.notify();
    }

    /// Opens every group's list, the cards staying closed (stories, tests).
    pub fn open_groups(&mut self, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            if let RowKind::Work(group) = &mut row.kind {
                group.open = true;
            }
        }
        self.scroller.update(cx, |list, cx| list.remeasure(cx));
        cx.notify();
    }

    /// Closes every folder of the footers' changed files (stories, tests).
    pub fn close_all_dirs(&mut self, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            if let RowKind::Footer(footer) = &mut row.kind
                && !footer.all_closed()
            {
                footer.toggle_all();
            }
        }
        self.scroller.update(cx, |list, cx| list.remeasure(cx));
        cx.notify();
    }

    /// Marks the newest footer as waiting for a Retry or Branch (stories, tests).
    pub fn mark_footer_busy(&mut self, cx: &mut Context<Self>) {
        if let Some(RowKind::Footer(footer)) = self
            .rows
            .iter_mut()
            .rev()
            .map(|r| &mut r.kind)
            .find(|k| matches!(k, RowKind::Footer(_)))
        {
            footer.busy = true;
        }
        self.scroller.update(cx, |list, cx| list.remeasure(cx));
        cx.notify();
    }

    /// The time the durations on screen are counted to.
    pub fn now_ms(&self) -> i64 {
        (self.clock)()
    }

    /// Whether a clock on screen counts: a work group of the running turn runs a call (its header
    /// counts seconds), a failed request waits for its next try (the seconds left), or a
    /// background command or subagent runs (its time, CP11.24).
    pub fn counting(&self) -> bool {
        if self.retry.as_ref().is_some_and(|retry| retry.until_ms.is_some())
            || self.running_processes().next().is_some()
            || !self.children.is_empty()
        {
            return true;
        }
        let Some(key) = self.live.as_ref().and_then(|l| l.work_rows.last().copied()) else {
            return false;
        };
        self.index_of(key)
            .is_some_and(|ix| matches!(&self.rows[ix].kind, RowKind::Work(g) if g.running()))
    }

    /// The row the "still producing" dots sit under: the newest one, while a turn runs and does
    /// not wait for the user. A reasoning row being streamed into says so itself (its shine).
    pub fn activity_row(&self) -> Option<u64> {
        if self.live.is_none() || self.turn_waits() || self.retry.is_some() {
            return None;
        }
        let row = self.rows.last()?;
        (!matches!(row.kind, RowKind::Reasoning { live: true, .. })).then_some(row.key)
    }

    /// The failed request that is being tried again.
    pub fn request_retry(&self) -> Option<&RequestRetry> {
        self.retry.as_ref()
    }

    /// The row [`super::retry::retry_row`] is drawn under: the newest one, in place of the dots.
    pub fn retry_row(&self) -> Option<u64> {
        self.retry.as_ref()?;
        self.rows.last().map(|row| row.key)
    }

    /// The turn's request failed and is tried again, or that is over.
    fn request_retried(&mut self, event: &RetryEvent, now_ms: i64, cx: &mut Context<Self>) {
        if self.live.is_none() && *event != RetryEvent::Over {
            self.live = Some(LiveTurn::partial());
        }
        self.end_reasoning(now_ms, cx);
        if let RetryEvent::Waiting {
            dropped_thinking: true,
            ..
        } = event
        {
            self.drop_last_try(cx);
        }
        self.retry = RequestRetry::after(self.retry.take(), event, now_ms);
        if let RetryEvent::Trying { attempt, .. } = event
            && let Some(live) = &mut self.live
        {
            live.retries = *attempt;
        }
        // Its height can differ from what was there (the buttons of the wait).
        if let Some(ix) = self.rows.len().checked_sub(1) {
            self.remeasure(ix, cx);
        }
        cx.notify();
    }

    /// The request that was out has been answered: its tries are over.
    fn request_answered(&mut self) {
        if let Some(live) = &mut self.live {
            live.retries = 0;
        }
    }

    /// Takes the thinking of a failed try off the screen: the next one thinks again, and showing
    /// both would read as one thought said twice. Whitespace the try had begun a reply with goes
    /// too.
    fn drop_last_try(&mut self, cx: &mut Context<Self>) {
        let reply = self.live.as_ref().and_then(|live| live.text);
        let mut from = self.rows.len();
        if reply.is_some() && self.rows.last().map(|row| row.key) == reply {
            from -= 1;
        }
        if from > 0
            && matches!(self.rows[from - 1].kind, RowKind::Reasoning { body: Body::Live(_), .. })
        {
            from -= 1;
        }
        let count = self.rows.len() - from;
        if count == 0 {
            return;
        }
        self.rows.truncate(from);
        // The try was to go on with the reply above: the next one does, in that row.
        let cut_off = self.rows.last().filter(|row| {
            matches!(row.kind, RowKind::Assistant { body: Body::Live(_) })
        });
        let cut_off = cut_off.map(|row| row.key);
        if let Some(live) = &mut self.live {
            live.text = cut_off;
        }
        self.scroller
            .update(cx, |list, cx| list.splice(from..from + count, 0, cx));
    }

    /// Retry now: the wait ends and the request goes out (the core's event moves the row on).
    pub fn retry_request_now(&mut self, cx: &mut Context<Self>) {
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.background_spawn(async move { backend.retry_now(&session) })
            .detach();
    }

    /// The retry row's Stop: ends the turn, as the composer's does.
    pub fn stop_turn(&mut self, cx: &mut Context<Self>) {
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let stopped = cx
                .background_spawn(async move { backend.stop(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = stopped {
                    this.push(
                        RowKind::Notice {
                            error: true,
                            text: format!("Could not stop the turn: {why}").into(),
                            compaction: false,
                        },
                        None,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// The approvals and questions already open when the model was made (the thread was opened
    /// while its turn waited).
    pub fn wait_on(&mut self, requests: Vec<Request>, cx: &mut Context<Self>) {
        let before = self.activity_row();
        for request in requests {
            self.wait_for(request);
        }
        self.sync_wait((self.clock)());
        self.activity_moved(before, cx);
    }

    /// Whether the running turn waits for the user.
    fn turn_waits(&self) -> bool {
        self.waiting.iter().any(|request| !asks_alone(&request.asker))
    }

    /// A turn that is over waits for nobody; its background subagents may.
    fn turn_waited(&mut self) {
        self.waiting.retain(|request| asks_alone(&request.asker));
    }

    fn wait_for(&mut self, request: Request) {
        if !self.waiting.iter().any(|r| r.prompt_id == request.prompt_id) {
            self.waiting.push(request);
        }
    }

    /// Stops or restarts the clocks of the running turn's work groups, as it waits or not.
    fn sync_wait(&mut self, now_ms: i64) {
        let waiting = self.turn_waits();
        let keys = self
            .live
            .as_ref()
            .map(|live| live.work_rows.clone())
            .unwrap_or_default();
        for key in keys {
            if let Some(ix) = self.index_of(key)
                && let RowKind::Work(group) = &mut self.rows[ix].kind
            {
                group.set_waiting(waiting, now_ms);
            }
        }
    }

    /// Measures again the rows that gained or lost the dots.
    fn activity_moved(&self, before: Option<u64>, cx: &mut Context<Self>) {
        let after = self.activity_row();
        if before == after {
            return;
        }
        for ix in [before, after]
            .into_iter()
            .flatten()
            .filter_map(|key| self.index_of(key))
        {
            self.remeasure(ix, cx);
        }
        cx.notify();
    }

    /// The thread was opened while its turn runs: the turn is live (its end reads it back from
    /// the store), and the calls stored without a result are the ones running.
    fn resume_running(&mut self, cx: &mut Context<Self>) {
        let from = self
            .rows
            .iter()
            .rposition(|row| matches!(row.kind, RowKind::User { .. }))
            .map_or(0, |ix| ix + 1);
        let live = self.live.get_or_insert_with(LiveTurn::partial);
        for row in &mut self.rows[from..] {
            let RowKind::Work(group) = &mut row.kind else {
                continue;
            };
            for entry in &mut group.entries {
                entry.card.resume();
                if entry.card.status == Status::Running {
                    live.tools.entry(entry.call_id.clone()).or_insert(row.key);
                    if !live.work_rows.contains(&row.key) {
                        live.work_rows.push(row.key);
                    }
                }
            }
        }
        // Opened while a failed request waits: the row, with the time that is left.
        if self.retry.is_none()
            && let Some(event) = self.backend.retrying(&self.session)
        {
            self.retry = RequestRetry::after(None, &event, (self.clock)());
        }
        self.sync_wait((self.clock)());
        self.scroller.update(cx, |list, cx| list.remeasure(cx));
    }

    // --- retry and branch ---------------------------------------------------------------------

    /// Retry: the footer's turn is dropped and its prompt sent again (`Backend::retry`:
    /// `Core::rewind_to_row`, then `submit`); the thread is read again from the store, which no
    /// longer has the turn, and the new turn streams in.
    pub fn retry(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(row) = self.footer_rows(key, true) else {
            return;
        };
        // The footer's own: a compaction leaves the rows above with the numbers they had.
        let message_id = self.row_mut(key).and_then(|(_, row)| match &row.kind {
            RowKind::Footer(footer) => footer.user_message_id.clone(),
            _ => None,
        });
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    let shown = RetryShown {
                        message_id: message_id.as_deref(),
                        text: None,
                    };
                    backend.retry(&session, row, shown)
                })
                .await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.restart(cx),
                Err(why) => this.action_failed(key, "Could not retry", &why, cx),
            });
        })
        .detach();
    }

    /// Whether the user message `key` offers Retry: it is stored (its row id is known), no turn
    /// runs (nor waits for an approval or an answer: those are a running turn's) and no retry is
    /// on its way.
    pub fn can_retry_prompt(&self, key: u64) -> bool {
        self.live.is_none()
            && !self.retrying
            && self.editing_ix().is_none()
            && self.phase == ThreadPhase::Ready
            && self
                .index_of(key)
                .is_some_and(|ix| matches!(self.rows[ix].kind, RowKind::User { row: Some(_), .. }))
    }

    /// The turns a retry of the user message `key` drops besides its own: the prompts after it, and
    /// the turns background work started (their footers; they have no prompt).
    pub fn later_prompts(&self, key: u64) -> usize {
        self.index_of(key).map_or(0, |ix| {
            self.rows[ix + 1..]
                .iter()
                .filter(|r| match &r.kind {
                    RowKind::User { .. } => true,
                    RowKind::Footer(footer) => footer.woken,
                    _ => false,
                })
                .count()
        })
    }

    /// The files the turns from the user message `key` on changed (their footers' files, each
    /// counted once): a retry forgets those turns but leaves the files as they are.
    pub fn changed_files_after(&self, key: u64) -> usize {
        self.index_of(key).map_or(0, |ix| {
            let mut paths = std::collections::HashSet::new();
            for row in &self.rows[ix + 1..] {
                if let RowKind::Footer(footer) = &row.kind {
                    paths.extend(footer.files.iter().map(|f| f.path.as_str()));
                }
            }
            paths.len()
        })
    }

    /// The user message whose Retry waits for a confirmation.
    pub fn retry_asked(&self) -> Option<u64> {
        self.retry_ask
    }

    /// Retry from the user message `key` (CP8.4, finding 37): every row after it goes (replies,
    /// tool cards, footers, later prompts; in the store too) and it is sent again as a new turn,
    /// with its images (`Backend::retry`: `Core::retry_prompt`). The message stays on screen and
    /// the new turn streams under it. When later turns would be dropped too, or the dropped turns
    /// changed files (which stay changed: no file is reverted, and the new turn starts from them),
    /// nothing happens until [`Self::confirm_retry`] ("Retry anyway").
    pub fn retry_prompt(&mut self, key: u64, cx: &mut Context<Self>) {
        if !self.can_retry_prompt(key) {
            return;
        }
        if self.later_prompts(key) > 0 || self.changed_files_after(key) > 0 {
            self.retry_ask = Some(key);
            cx.notify();
            return;
        }
        self.send_retry(key, cx);
    }

    /// "Retry anyway": the asked retry goes ahead.
    pub fn confirm_retry(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.retry_ask.take()
            && self.can_retry_prompt(key)
        {
            self.send_retry(key, cx);
        }
        cx.notify();
    }

    /// "Cancel": the asked retry is dropped.
    pub fn cancel_retry(&mut self, cx: &mut Context<Self>) {
        self.retry_ask = None;
        cx.notify();
    }

    fn send_retry(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(key) else {
            return;
        };
        let RowKind::User {
            row: Some(row),
            ref message_id,
            ref text,
            ..
        } = self.rows[ix].kind
        else {
            return;
        };
        let (message_id, text) = (message_id.clone(), text.to_string());
        self.retry_ask = None;
        self.retrying = true;
        // The rows after the message go now; they come back if the core refuses.
        let removed: Vec<Row> = self.rows.split_off(ix + 1);
        let count = removed.len();
        self.scroller.update(cx, |list, cx| {
            list.splice(ix + 1..ix + 1 + count, 0, cx);
            list.scroll_to_end(cx);
        });
        self.retried = Some(key);
        cx.notify();
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    let shown = RetryShown {
                        message_id: message_id.as_deref(),
                        text: Some(&text),
                    };
                    backend.retry(&session, row, shown)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The dropped turn's skills and subagents went with it.
                if done.is_ok() {
                    this.read_todos(false, cx);
                    this.read_skills(cx);
                    this.read_delegations(cx);
                }
                // On success `retrying` ends when the new turn starts (`TurnStarted`).
                if let Err(why) = done {
                    this.retrying = false;
                    this.retried = None;
                    // Nothing changed in the store: the rows come back where they were.
                    if let Some(ix) = this.index_of(key) {
                        let count = removed.len();
                        this.rows.splice(ix + 1..ix + 1, removed);
                        this.scroller
                            .update(cx, |list, cx| list.splice(ix + 1..ix + 1, count, cx));
                        // What became of their subagents and background commands meanwhile.
                        this.take_in_runs(cx);
                        this.bind_processes(cx);
                    }
                    this.push(
                        RowKind::Notice {
                            error: true,
                            text: format!("Could not retry: {why}").into(),
                            compaction: false,
                        },
                        None,
                        cx,
                    );
                    this.scroll_to_end(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The user messages, oldest first, for the message navigator: each row's key and index.
    pub fn user_rows(&self) -> Vec<(u64, usize)> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r.kind, RowKind::User { .. }))
            .map(|(ix, r)| (r.key, ix))
            .collect()
    }

    /// What the navigator's card says about the user message `key`: its first words and the
    /// start of the turn's last reply (t3code's `timelineMinimapItems.ts`), as plain text.
    pub fn mark_preview(&self, key: u64, cx: &App) -> Option<(String, Option<String>)> {
        let ix = self.index_of(key)?;
        let RowKind::User { text, files, .. } = &self.rows[ix].kind else {
            return None;
        };
        // A message of files alone is known by their names.
        let text = if text.trim().is_empty() && !files.is_empty() {
            let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
            names.join(", ")
        } else {
            text.to_string()
        };
        let reply = self.rows[ix + 1..]
            .iter()
            .take_while(|r| !matches!(r.kind, RowKind::User { .. }))
            .filter_map(|r| match &r.kind {
                RowKind::Assistant { body } => Some(body.text(cx)),
                _ => None,
            })
            .last()
            .map(|t| plain_preview(&t, 240))
            .filter(|t| !t.is_empty());
        Some((plain_preview(&text, 120), reply))
    }

    /// Brings the row `key` to the top of the timeline (the navigator's click on a loaded mark).
    pub fn scroll_to_row(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some(ix) = self.index_of(key) {
            self.scroller.update(cx, |list, cx| list.scroll_to_item(ix, cx));
            cx.notify();
        }
    }

    /// The message navigator's marks, oldest first: the messages older than the loaded rows
    /// (from the index), then the loaded user rows. The loaded rows are the newest part of the
    /// history (and the live turn's), so the index gives only what comes before the first loaded
    /// row that has a stored row; with the whole history loaded it gives nothing.
    pub fn marks(&self) -> Vec<Mark> {
        let loaded: Vec<(u64, usize, Option<usize>)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(ix, r)| match r.kind {
                RowKind::User { row, .. } => Some((r.key, ix, row)),
                _ => None,
            })
            .collect();
        let mut marks = Vec::with_capacity(self.index.len().max(loaded.len()));
        if self.start > 0 {
            let first = loaded
                .iter()
                .find_map(|(_, _, row)| *row)
                .unwrap_or(usize::MAX);
            marks.extend(
                self.index
                    .iter()
                    .filter(|m| m.row < first)
                    .map(|m| Mark::Unloaded { row: m.row }),
            );
        }
        marks.extend(
            loaded
                .into_iter()
                .map(|(key, ix, _)| Mark::Loaded { key, ix }),
        );
        marks
    }

    /// What the navigator's card says about `mark`: [`Self::mark_preview`] for a loaded row; the
    /// index's first words (and no reply: it is not read yet) for one that is not.
    pub fn mark_card(&self, mark: &Mark, cx: &App) -> Option<(String, Option<String>)> {
        match mark {
            Mark::Loaded { key, .. } => self.mark_preview(*key, cx),
            Mark::Unloaded { row } => {
                let at = self.index.binary_search_by_key(row, |m| m.row).ok()?;
                Some((plain_preview(&self.index[at].text, 120), None))
            }
        }
    }

    /// Goes to `mark`: a loaded row is brought to the top; a message not loaded yet is loaded
    /// first ([`Self::jump_to_message`]).
    pub fn jump_to(&mut self, mark: &Mark, cx: &mut Context<Self>) {
        // The navigator's jump replaces one find was waiting for.
        self.find.pending = false;
        match mark {
            Mark::Loaded { key, .. } => {
                self.jump = None;
                self.seek = None;
                self.scroll_to_row(*key, cx);
            }
            Mark::Unloaded { row } => self.jump_to_message(*row, cx),
        }
    }

    /// Brings the user message stored as `row` to the top, loading older pages until it is in
    /// (CP10.4; find in the thread, CP10.7, uses it too). Nothing happens when the history has no
    /// such message.
    pub fn jump_to_message(&mut self, row: usize, cx: &mut Context<Self>) {
        self.jump = Some(Jump { row, pages: 0 });
        self.seek = None;
        if self.loading_older {
            // The page being read continues the jump when it lands.
            return;
        }
        self.continue_jump(cx);
    }

    /// Whether a jump is waiting for older pages (tests).
    pub fn jumping(&self) -> bool {
        self.jump.is_some()
    }

    /// The loaded user row stored as `row`.
    fn user_key(&self, row: usize) -> Option<u64> {
        self.rows.iter().find_map(|r| match r.kind {
            RowKind::User { row: Some(at), .. } if at == row => Some(r.key),
            _ => None,
        })
    }

    /// One step of a jump: scrolls there when its row is loaded, else reads the next older page
    /// (each twice the last, up to `page_size << JUMP_PAGES_MAX` items), else gives up: at the
    /// start of the history, or when the row is not older than the loaded rows. Each page moves
    /// `start` back, so a jump ends.
    fn continue_jump(&mut self, cx: &mut Context<Self>) {
        let Some(jump) = self.jump else {
            // The jump to a background job's card loads pages the same way.
            self.seek_job(cx);
            return;
        };
        if let Some(key) = self.user_key(jump.row) {
            self.jump = None;
            self.scroll_to_row(key, cx);
            // Find was going to a match in this turn: now its message is in.
            if self.find.pending {
                self.land_find(cx);
            }
            return;
        }
        if self.loading_older {
            return;
        }
        // Older pages hold only rows before the first loaded one: a row at or after it that is
        // not loaded is in no older page (no such message), so nothing is read for it.
        let first_loaded = self.rows.iter().find_map(|r| match r.kind {
            RowKind::User { row: Some(at), .. } => Some(at),
            _ => None,
        });
        if !self.has_older() || first_loaded.is_some_and(|first| jump.row >= first) {
            self.jump = None;
            self.find.pending = false;
            return;
        }
        let limit = self.page_size << jump.pages.min(JUMP_PAGES_MAX);
        self.jump = Some(Jump {
            pages: jump.pages + 1,
            ..jump
        });
        self.loading_older = true;
        self.load_page_of(Some(self.start), Load::Older, limit, cx);
    }

    /// Reads the index of the user's messages in the background (the navigator's marks older than
    /// the loaded rows). A read that started before a newer one is dropped.
    fn read_index(&mut self, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        self.index_generation += 1;
        let generation = self.index_generation;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let index = cx
                .background_spawn(async move { backend.user_messages(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.index_generation != generation {
                    return;
                }
                // A failed read keeps the last index: the loaded rows' marks show regardless.
                if let Ok(index) = index {
                    this.index = index;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // --- the thread's skills (CP11.12) --------------------------------------------------------

    /// The skills whose text the thread's model has, with how each came in.
    pub fn skills(&self) -> &[ThreadSkill] {
        &self.skills
    }

    /// Reads them from the store in the background (a compaction may have taken some out). A read
    /// that started before a newer one is dropped; a failed one keeps the list as it is.
    fn read_skills(&mut self, cx: &mut Context<Self>) {
        if self.replaying {
            return;
        }
        self.skills_generation += 1;
        self.skills_arrived.clear();
        let generation = self.skills_generation;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move { backend.loaded_skills(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.skills_generation != generation {
                    return;
                }
                if let Ok(mut skills) = read {
                    for arrived in &this.skills_arrived {
                        athena_core::loaded::add(&mut skills, arrived);
                    }
                    this.skills = skills;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Skills' text entered the conversation: the thread's list takes them, and a message's (the
    /// ones attached to it or named by it) get a "Skill loaded" line. What `skill_view` read is
    /// shown by its work group.
    fn skills_loaded(&mut self, loaded: &[LoadedSkill], cx: &mut Context<Self>) {
        for skill in loaded {
            athena_core::loaded::add(&mut self.skills, skill);
            self.skills_arrived.push(skill.clone());
        }
        cx.notify();
        let mut names: Vec<SharedString> = Vec::new();
        for skill in loaded.iter().filter(|s| s.by != LoadedBy::Agent) {
            let name = SharedString::from(skill.name.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        // Before the history is read the store has the message: the line comes with its page.
        if names.is_empty() || (self.phase != ThreadPhase::Ready && !self.replaying) {
            return;
        }
        let message = self
            .rows
            .iter()
            .rposition(|row| matches!(row.kind, RowKind::User { .. }));
        let below = message.map_or(0, |ix| ix + 1);
        // A page read while the turn ran may show this line already.
        let shown = self.rows[below..]
            .iter()
            .any(|row| matches!(&row.kind, RowKind::Skills { names: n } if *n == names));
        if shown {
            return;
        }
        // A steer is on screen from when it was sent and reaches the model after the next tool
        // result: the line goes under its message, above what was streamed meanwhile, where the
        // stored thread has it too.
        if message.is_some() && below < self.rows.len() {
            let key = self.key();
            self.rows
                .insert(below, Row::new(key, RowKind::Skills { names }, None));
            self.scroller
                .update(cx, |list, cx| list.splice(below..below, 1, cx));
        } else {
            self.push(RowKind::Skills { names }, None, cx);
        }
    }

    // --- find in the thread (CP10.7, `find.rs`) -----------------------------------------------

    /// The find bar's state.
    pub fn find_state(&self) -> &FindState {
        &self.find
    }

    /// Opens the find bar (`Ctrl+F`); a query kept from before is searched again (the thread
    /// may have grown since).
    pub fn open_find(&mut self, cx: &mut Context<Self>) {
        if self.find.open {
            return;
        }
        self.find.open = true;
        self.find.placing = true;
        self.find.generation += 1;
        if !self.find.query.trim().is_empty() {
            self.find.current = None;
            self.find.landed = false;
            self.run_find(cx);
        }
        cx.notify();
    }

    /// Opens the find at a place found from outside (the command palette's "In threads",
    /// CP12.13): the same words, at that message.
    pub fn find_at(&mut self, found: &athena_core::find::ThreadMatch, cx: &mut Context<Self>) {
        self.find.open = true;
        self.find.placing = true;
        self.find.query = found.query.clone();
        self.find.case_sensitive = false;
        self.find.generation += 1;
        self.find.answered = None;
        self.find.current = None;
        self.find.landed = false;
        self.find.pending = false;
        self.find.target = None;
        self.find.keep_place = false;
        self.find.wanted = Some((found.turn_row, found.reply));
        self.run_find(cx);
        cx.notify();
    }

    /// Goes to the message asked for from outside, once the search has answered for the query
    /// and the thread is loaded.
    fn land_wanted(&mut self, cx: &mut Context<Self>) {
        if self.phase != ThreadPhase::Ready || !self.find.open || self.find.answered.is_none() {
            return;
        }
        let Some(wanted) = self.find.wanted.take() else {
            return;
        };
        let at = self
            .find
            .found
            .hits
            .iter()
            .position(|hit| (hit.turn_row, hit.reply) == wanted);
        self.find.current = at.or_else(|| self.nearest_hit(cx));
        self.find.landed = false;
        self.land_find(cx);
        cx.notify();
    }

    /// The conversation was laid out below the bar that opened: a match gone to before that was
    /// brought into view in a taller list, and may be cut now.
    pub(super) fn find_placed(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.find.placing) || !self.find.open {
            return;
        }
        if let Some(ix) = self.find.target.and_then(|key| self.index_of(key)) {
            self.find.reveal = true;
            self.scroller
                .update(cx, |list, cx| list.scroll_into_view(ix, cx));
            cx.notify();
        }
    }

    /// Closes the find bar: the highlights go, the view stays where it is. The query is kept for
    /// the next `Ctrl+F`.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        self.find.open = false;
        self.find.wanted = None;
        self.find.pending = false;
        self.find.target = None;
        self.find.reveal = false;
        self.find.generation += 1;
        let painted: Vec<u64> = self.find.painted.drain().map(|(key, _)| key).collect();
        for key in painted {
            if let Some(state) = self.index_of(key).and_then(|ix| self.text_state(ix)) {
                state.update(cx, |state, cx| {
                    let _ = state.set_range_highlights(Vec::new(), cx);
                });
            }
        }
        cx.notify();
    }

    /// The query (or the case) changed: searched again; the matches shown so far stay until
    /// the answer, which is dropped if the query has moved on by then.
    pub fn set_find_query(&mut self, query: &str, case_sensitive: bool, cx: &mut Context<Self>) {
        if self.find.query == query && self.find.case_sensitive == case_sensitive {
            return;
        }
        self.find.query = query.to_string();
        self.find.case_sensitive = case_sensitive;
        self.find.wanted = None;
        self.find.generation += 1;
        self.find.current = None;
        self.find.landed = false;
        self.find.pending = false;
        self.find.target = None;
        self.find.keep_place = false;
        self.run_find(cx);
        cx.notify();
    }

    /// The next match (`forward`) or the previous one, round past the ends; the first press
    /// after an answer goes to the match it chose without moving on.
    pub fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let n = self.find.found.hits.len();
        if n == 0 || !self.find.open {
            return;
        }
        if !(self.find.current.is_some() && !self.find.landed) {
            self.find.current = Some(match self.find.current {
                None if forward => 0,
                None => n - 1,
                Some(i) if forward => (i + 1) % n,
                Some(i) => (i + n - 1) % n,
            });
        }
        self.land_find(cx);
        cx.notify();
    }

    /// A turn ended or the thread was read again while the bar is open: the same query over the
    /// grown text, keeping the match the view is on.
    fn refresh_find(&mut self, cx: &mut Context<Self>) {
        if !self.find.active() {
            return;
        }
        self.find.keep_place = true;
        self.run_find(cx);
    }

    /// Asks the backend for the matches on the background executor, one search at a time: a
    /// change meanwhile asks again when it ends, and an answer for an older query is dropped.
    fn run_find(&mut self, cx: &mut Context<Self>) {
        if self.find.searching {
            self.find.dirty = true;
            return;
        }
        let (query, case) = (self.find.query.clone(), self.find.case_sensitive);
        if query.trim().is_empty() {
            self.find.found = Default::default();
            self.find.error = None;
            self.find.answered = Some((query, case));
            return;
        }
        self.find.searching = true;
        self.find.dirty = false;
        self.find.searches += 1;
        let (backend, session, asked) = (self.backend.clone(), self.session.clone(), query.clone());
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { backend.find_in_thread(&session, &asked, case) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.find.searching = false;
                let stale = this.find.dirty
                    || this.find.query != query
                    || this.find.case_sensitive != case;
                if stale {
                    this.run_find(cx);
                    return;
                }
                this.take_find_answer(query, case, answer, cx);
            });
        })
        .detach();
    }

    /// The core's answer for what is typed now: the match nearest the reading place is chosen
    /// (and gone to when it is loaded), or, after a turn, the one the view was on kept.
    fn take_find_answer(
        &mut self,
        query: String,
        case: bool,
        answer: Result<athena_core::find::Found, String>,
        cx: &mut Context<Self>,
    ) {
        let before = self.find.current_hit().cloned();
        match answer {
            Ok(found) => {
                self.find.found = found;
                self.find.error = None;
            }
            Err(why) => {
                tracing::warn!("find in thread {}: {why}", self.session);
                self.find.found = Default::default();
                self.find.error = Some(why);
            }
        }
        self.find.answered = Some((query, case));
        // A message was asked for: that one, now or when the thread is in.
        if self.find.wanted.is_some() && self.find.open {
            self.find.keep_place = false;
            self.land_wanted(cx);
            cx.notify();
            return;
        }
        // The bar was closed while it searched: the answer is kept for the count, but the
        // thread stays where the reader left it.
        if !self.find.open {
            self.find.current = None;
            self.find.keep_place = false;
            cx.notify();
            return;
        }
        let hits = &self.find.found.hits;
        if std::mem::take(&mut self.find.keep_place) {
            // The same match again if it is still there (a turn only adds text after it).
            self.find.current = before.and_then(|b| {
                hits.iter().position(|h| {
                    (h.turn_row, h.reply, h.occurrence) == (b.turn_row, b.reply, b.occurrence)
                })
            });
            cx.notify();
            return;
        }
        self.find.current = self.nearest_hit(cx);
        self.find.landed = false;
        // Gone to at once when it is loaded (typing shows the match, as in an editor); one not
        // loaded waits for Enter, so typing never starts reading older pages.
        if let Some(hit) = self.find.current_hit()
            && self.locate().contains_key(&(hit.turn_row, hit.reply))
        {
            self.land_find(cx);
        }
        cx.notify();
    }

    /// The match to start from: the first in a loaded row at or below the top of the screen,
    /// else the last one above it (loaded or not: the loaded rows are the newest).
    fn nearest_hit(&self, cx: &App) -> Option<usize> {
        let hits = &self.find.found.hits;
        if hits.is_empty() {
            return None;
        }
        let located = self.locate();
        let top = self.scroller.read(cx).logical_scroll_top().item_ix;
        let place = |hit: &athena_core::find::Hit| located.get(&(hit.turn_row, hit.reply)).copied();
        hits.iter()
            .position(|hit| place(hit).is_some_and(|ix| ix >= top))
            .or(Some(hits.len() - 1))
    }

    /// The loaded rows a match can name, by `(turn_row, reply)` (as `athena_core::find::Hit`
    /// places it): a typed message by its stored row, a reply by its turn's typed message and its
    /// place among the turn's replies. Rows of a turn whose start is not loaded, or whose prompt
    /// has no stored row yet (a turn running), are not named.
    fn locate(&self) -> HashMap<(Option<usize>, Option<usize>), usize> {
        let mut found = HashMap::new();
        // The turn of the rows being read: known (`Some`, its prompt's row or `None` before the
        // first prompt of the whole history) or not.
        let mut turn: Option<Option<usize>> = (self.start == 0).then_some(None);
        let mut reply = 0;
        for (ix, row) in self.rows.iter().enumerate() {
            match &row.kind {
                RowKind::User { row: stored, .. } => {
                    turn = stored.map(Some);
                    reply = 0;
                    if let Some(stored) = stored {
                        found.insert((Some(*stored), None), ix);
                    }
                }
                RowKind::Assistant { .. } => {
                    if let Some(turn) = turn {
                        found.insert((turn, Some(reply)), ix);
                    }
                    reply += 1;
                }
                _ => {}
            }
        }
        found
    }

    /// Goes to the current match: brings its row into view (opening a folded prompt) and asks
    /// its text to scroll the match into view when drawn; a match not loaded is loaded first
    /// with the navigator's jump, and gone to when its turn is in.
    fn land_find(&mut self, cx: &mut Context<Self>) {
        let Some(hit) = self.find.current_hit().cloned() else {
            return;
        };
        self.find.landed = true;
        if let Some(&ix) = self.locate().get(&(hit.turn_row, hit.reply)) {
            self.find.pending = false;
            self.find.target = Some(self.rows[ix].key);
            self.find.reveal = true;
            self.unfold_for_find(ix, cx);
            // The match's own line is then scrolled into view too (`paint_find`'s reveal).
            self.scroller
                .update(cx, |list, cx| list.scroll_into_view(ix, cx));
            cx.notify();
            return;
        }
        self.find.target = None;
        let Some(turn_row) = hit.turn_row else {
            self.find.pending = false;
            return;
        };
        // Its turn is in but the reply is not where the core counted it (a turn that streamed
        // differently from the store): its prompt is as near as it gets.
        if let Some(ix) = self.user_key(turn_row).and_then(|key| self.index_of(key)) {
            self.find.pending = false;
            self.scroller
                .update(cx, |list, cx| list.scroll_into_view(ix, cx));
            return;
        }
        self.find.pending = true;
        self.jump_to_message(turn_row, cx);
    }

    /// A folded prompt holding the current match opens, so the match can be seen.
    fn unfold_for_find(&mut self, ix: usize, cx: &mut Context<Self>) {
        // Its long code blocks too: the match may be in the lines a fold hides (CP12.12).
        let (key, source) = match &self.rows[ix].kind {
            RowKind::User { text, .. } => (self.rows[ix].key, text.to_string()),
            RowKind::Assistant { body } => (self.rows[ix].key, body.text(cx).to_string()),
            _ => return,
        };
        if super::blocks::has_long_code(&source) && self.unfolded_code.insert(key) {
            self.remeasure(ix, cx);
        }
        if let RowKind::User {
            text,
            expanded,
            row,
            ..
        } = &mut self.rows[ix].kind
            && !*expanded
            && folds(text)
        {
            *expanded = true;
            if let Some(row) = *row {
                self.expanded_rows.insert(row);
            }
            self.remeasure(ix, cx);
        }
    }

    /// The markdown state row `ix` draws its message with, when it is a message (a prompt or a
    /// reply) and has one yet.
    fn text_state(&self, ix: usize) -> Option<Entity<TextViewState>> {
        let row = self.rows.get(ix)?;
        match &row.kind {
            RowKind::Assistant {
                body: Body::Live(state),
            } => Some(state.clone()),
            RowKind::User { .. } | RowKind::Assistant { .. } => row.held.clone(),
            _ => None,
        }
    }

    /// The find highlights of row `ix`, set on its markdown when the query, the current match or
    /// the text it renders changed since they were last set (the view calls it as it draws the
    /// row): every match in `soft`, the current one in `strong`, scrolled into view once.
    pub fn paint_find(
        &mut self,
        ix: usize,
        soft: gpui_kit::Hsla,
        strong: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.text_state(ix) else {
            return;
        };
        let key = self.rows[ix].key;
        if !self.find.active() {
            // The query was emptied: the highlights set for the last one go.
            if self.find.painted.remove(&key).is_some() {
                state.update(cx, |state, cx| {
                    let _ = state.set_range_highlights(Vec::new(), cx);
                });
            }
            return;
        }
        let current = (self.find.target == Some(key))
            .then(|| self.find.current_hit().map(|hit| hit.occurrence))
            .flatten();
        let stamp = (self.find.generation, current);
        let rendered = state.read(cx).rendered_text();
        let reveal = self.find.reveal && current.is_some();
        if !reveal
            && self
                .find
                .painted
                .get(&key)
                .is_some_and(|p| p.stamp == stamp && p.text == rendered)
        {
            return;
        }
        let find = |text: &str| {
            athena_core::find::matches(text, &self.find.query, self.find.case_sensitive)
        };
        // A message with skill chips draws a text of its own: the matches are those of the typed
        // one, as the core counts them, at their places in the drawn one.
        let matches: Vec<_> = match &self.rows[ix].kind {
            RowKind::User { text, skills, .. } if !skills.is_empty() => {
                let drawn = Drawn::new(&Typed::new(text.to_string(), skills));
                if rendered.source() == drawn.source.as_ref() {
                    find(text).into_iter().map(|m| drawn.place(m)).collect()
                } else {
                    Vec::new()
                }
            }
            _ => find(rendered.source()),
        };
        let mut current_range = None;
        let highlights: Vec<_> = matches
            .into_iter()
            .enumerate()
            .filter_map(|(i, source)| {
                let range = rendered.range_for_source(source)?;
                let mine = current == Some(i);
                if mine {
                    current_range = Some(range.clone());
                }
                Some(gpui_kit::base::text::RangeHighlight::new(
                    range,
                    if mine { strong } else { soft },
                ))
            })
            .collect();
        let revealed = reveal && current_range.is_some();
        let count = highlights.len();
        let shown = state.update(cx, |state, cx| {
            let shown = match state.set_range_highlights(highlights, cx) {
                Ok(()) => count,
                Err(why) => {
                    tracing::debug!("find highlights not set: {why:?}");
                    0
                }
            };
            if let Some(range) = current_range.filter(|_| revealed) {
                let _ = state.reveal_range(range, cx);
            }
            shown
        });
        // Revealed, or the parsed text has no such match (it differs from the stored text the
        // core searched): either way, no more asking on every frame.
        if reveal && (revealed || !rendered.source().is_empty()) {
            self.find.reveal = false;
        }
        self.find.painted.insert(
            key,
            Painted {
                stamp,
                text: rendered,
                shown,
            },
        );
    }

    /// Branch from here: a new thread with the conversation up to the footer's last reply
    /// (`Backend::branch`: `Core::branch`). The app model opens it.
    pub fn branch(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(row) = self.footer_rows(key, false) else {
            return;
        };
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { backend.branch(&session, row) })
                .await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(id) => {
                    this.set_busy(key, false, cx);
                    cx.emit(ThreadEvent::Branched(id));
                }
                Err(why) => this.action_failed(key, "Could not branch", &why, cx),
            });
        })
        .detach();
    }

    /// The stored row a footer action names, marking the footer busy; `None` when there is
    /// nothing to do (no row, already busy, a turn is running, `retry` of a stored prompt only).
    fn footer_rows(&mut self, key: u64, retry: bool) -> Option<usize> {
        if retry && !self.can_retry(key) {
            return None;
        }
        let (_, row) = self.row_mut(key)?;
        let RowKind::Footer(footer) = &mut row.kind else {
            return None;
        };
        let target = if retry {
            footer.user_row
        } else {
            footer.last_row
        }?;
        if footer.busy {
            return None;
        }
        footer.busy = true;
        Some(target)
    }

    /// Whether the footer `key` may Retry: it is the newest turn's (a retry re-runs the last
    /// prompt; an older turn is branched from instead) and no turn runs.
    pub fn can_retry(&self, key: u64) -> bool {
        self.live.is_none()
            && self.editing_ix().is_none()
            && self
                .rows
                .iter()
                .rev()
                .find(|r| matches!(r.kind, RowKind::Footer(_)))
                .is_some_and(|r| r.key == key)
    }

    /// The footer of the newest turn that has one.
    pub fn newest_footer(&self) -> Option<u64> {
        self.rows
            .iter()
            .rev()
            .find(|r| matches!(r.kind, RowKind::Footer(_)))
            .map(|r| r.key)
    }

    /// The reply the footer `footer` is about: the last one of its turn, if the turn said
    /// anything.
    pub fn answer_of(&self, footer: u64) -> Option<u64> {
        let ix = self.index_of(footer)?;
        self.rows[..ix]
            .iter()
            .rev()
            .take_while(|r| !matches!(r.kind, RowKind::User { .. } | RowKind::Footer(_)))
            .find(|r| matches!(r.kind, RowKind::Assistant { .. }))
            .map(|r| r.key)
    }

    /// Who draws the actions of the reply in row `ix` (see [`super::turn_actions`]).
    pub fn reply_actions(&self, ix: usize) -> ReplyActions {
        // One a tool call follows is not its turn's last word, whatever comes of the turn.
        let said = |goes_on: bool| match goes_on {
            true => ReplyActions::None,
            false => ReplyActions::Own,
        };
        let mut worked = false;
        for row in self.rows.iter().skip(ix + 1) {
            match row.kind {
                RowKind::Footer(_) => return ReplyActions::Footer(row.key),
                RowKind::Assistant { .. } => return ReplyActions::None,
                // A turn that runs is the newest one's, not this reply's.
                RowKind::User { .. } => return said(worked),
                RowKind::Work(_) => worked = true,
                _ => {}
            }
        }
        said(self.live.is_some() || worked)
    }

    fn set_busy(&mut self, key: u64, busy: bool, cx: &mut Context<Self>) {
        if let Some((_, row)) = self.row_mut(key)
            && let RowKind::Footer(footer) = &mut row.kind
        {
            footer.busy = busy;
            cx.notify();
        }
    }

    fn action_failed(&mut self, key: u64, what: &str, why: &str, cx: &mut Context<Self>) {
        self.set_busy(key, false, cx);
        self.push(
            RowKind::Notice {
                error: true,
                text: format!("{what}: {why}").into(),
                compaction: false,
            },
            None,
            cx,
        );
        self.scroll_to_end(cx);
    }

    /// Reads the thread from the store again, from its newest page: after a retry dropped rows (and
    /// `--dev-send`, to read a finished turn back).
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.rows.clear();
        self.live = None;
        self.turn_waited();
        self.ended_seen = false;
        // What waits may have gone with rows that were cut (`/undo`), or waits again.
        self.rest_heard = false;
        self.retry_ask = None;
        self.retried = None;
        self.start = 0;
        self.phase = ThreadPhase::Loading;
        self.loading_older = false;
        self.scroller.update(cx, |list, cx| list.reset(0, cx));
        self.load_page(None, Load::First, cx);
        self.read_skills(cx);
        self.read_todos(false, cx);
        cx.notify();
    }

    /// [`Self::copy_text`] as a clipboard item, a user's message with its skill chips beside it
    /// (pasted into the composer, they are chips again).
    pub fn copy_item(&self, key: u64, cx: &App) -> Option<gpui_kit::ClipboardItem> {
        let text = self.copy_text(key, cx)?;
        let skills = match &self.rows[self.index_of(key)?].kind {
            RowKind::User { skills, .. } => skills.as_slice(),
            _ => &[],
        };
        Some(clipboard_item(&Typed::new(text, skills)))
    }

    /// The text "copy message" puts on the clipboard: the message's markdown.
    pub fn copy_text(&self, key: u64, cx: &App) -> Option<String> {
        let row = &self.rows[self.index_of(key)?];
        match &row.kind {
            RowKind::User { text, .. } => Some(text.to_string()),
            RowKind::Assistant { body } | RowKind::Reasoning { body, .. } => {
                Some(body.text(cx).to_string())
            }
            RowKind::Notice { text, .. } | RowKind::Command { text, .. } => Some(text.to_string()),
            RowKind::Skills { names } => Some(super::skill_chip::loaded_text(names)),
            RowKind::Background(job) => Some(athena_core::transcript::background_line(job)),
            RowKind::Taint { short, full, .. } => Some(match full {
                Some(full) => format!("{short}\n{full}"),
                None => short.to_string(),
            }),
            RowKind::Compaction {
                tokens_before,
                tokens_after,
            } => Some(super::data::compaction_label(*tokens_before, *tokens_after)),
            RowKind::Failure { failure, .. } => Some(failure.plain()),
            RowKind::Work(_) | RowKind::Footer(_) => None,
        }
    }

    /// Back to the newest row, following it again.
    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.scroller.update(cx, |list, cx| list.scroll_to_end(cx));
    }

    // --- sending (dev only until Phase 5) -----------------------------------------------------

    /// Sends `text` as a prompt: its row shows at once, the backend sends it in the background
    /// and the turn's events stream in; a failure is a notice row and [`ThreadEvent::SendFailed`].
    pub fn submit(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let now = (self.clock)();
        self.push(
            RowKind::User {
                text: text.clone().into(),
                skills: Vec::new(),
                images: Vec::new(),
                files: Vec::new(),
                row: None,
                message_id: None,
                expanded: false,
            },
            Some(now),
            cx,
        );
        self.scroll_to_end(cx);
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let sent = cx
                .background_spawn(async move { backend.submit(&session, &text) })
                .await;
            if let Err(why) = sent {
                let _ = this.update(cx, |this, cx| {
                    this.push(
                        RowKind::Notice {
                            error: true,
                            text: format!("Could not send: {why}").into(),
                            compaction: false,
                        },
                        None,
                        cx,
                    );
                    cx.emit(ThreadEvent::SendFailed(why));
                });
            }
        })
        .detach();
    }

    // --- prompts from the composer -------------------------------------------------------------

    /// The composer is sending `text` as admission `id`: its row appears when that turn starts.
    pub fn expect_prompt(&mut self, id: &str, typed: impl Into<Typed>) {
        self.expect_prompt_with(id, typed, Vec::new(), Vec::new());
    }

    /// [`Self::expect_prompt`] with what is attached to the prompt (thumbnails and file chips in
    /// its row).
    pub fn expect_prompt_with(
        &mut self,
        id: &str,
        typed: impl Into<Typed>,
        images: Vec<Attachment>,
        files: Vec<FileChip>,
    ) {
        self.expected.push(ExpectedPrompt {
            replaces: false,
            files,
            id: id.to_string(),
            typed: typed.into(),
            images,
        });
    }

    /// Whether the row of admission `id` is waited for.
    pub fn expects(&self, id: &str) -> bool {
        self.expected.iter().any(|expected| expected.id == id)
    }

    /// The send of admission `id` failed or was withdrawn: no row will come for it.
    pub fn forget_prompt(&mut self, id: &str) {
        self.expected.retain(|expected| expected.id != id);
    }

    /// The user took the queued prompt `id` out: its row is not waited for unless it comes back
    /// ([`Self::expect_queued`]).
    pub fn withdraw_prompt(&mut self, id: &str) {
        if let Some(at) = self.expected.iter().position(|expected| expected.id == id) {
            let prompt = self.expected.remove(at);
            self.withdrawn.push(prompt);
        }
    }

    /// The queue holds prompt `id`: its row is waited for, as it was sent here when it was taken
    /// out and put back.
    pub fn expect_queued(&mut self, id: &str, typed: impl FnOnce() -> Typed) {
        if self.expects(id) {
            return;
        }
        match self.withdrawn.iter().position(|prompt| prompt.id == id) {
            Some(at) => {
                let prompt = self.withdrawn.remove(at);
                self.expected.push(prompt);
            }
            None => self.expect_prompt(id, typed()),
        }
    }

    /// The prompts the thread waits to show (the composer's tests read it).
    pub fn expected_prompts(&self) -> usize {
        self.expected.len()
    }

    /// Shows `typed` as the user's message now (a steer into the running turn has no turn of its
    /// own to start).
    pub fn show_user(&mut self, typed: impl Into<Typed>, now_ms: i64, cx: &mut Context<Self>) {
        self.show_user_with(typed, Vec::new(), Vec::new(), now_ms, cx);
    }

    /// [`Self::show_user`] with the images and files that went with the message.
    pub fn show_user_with(
        &mut self,
        typed: impl Into<Typed>,
        images: Vec<Attachment>,
        files: Vec<FileChip>,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        let typed: Typed = typed.into();
        let key = self.push(
            RowKind::User {
                text: typed.text.into(),
                skills: typed.skills,
                images: images.iter().filter_map(Thumb::from_attachment).collect(),
                files,
                row: None,
                message_id: None,
                expanded: false,
            },
            Some(now_ms),
            cx,
        );
        // Its stored row comes with the turn's end.
        if let Some(live) = &mut self.live {
            live.users.push(key);
        }
        self.scroll_to_end(cx);
    }

    /// [`Self::show_user`] at the model's clock.
    pub fn show_user_now(&mut self, typed: impl Into<Typed>, cx: &mut Context<Self>) {
        let now = (self.clock)();
        self.show_user(typed, now, cx);
    }

    /// What a command answered, shown in the timeline as a note: the `/command` typed and its
    /// text. It belongs to the screen only (the core does not store it, as the page's note is not
    /// stored): reading the thread again does not bring it back, and the model never sees it.
    pub fn show_command_note(&mut self, command: &str, text: &str, cx: &mut Context<Self>) {
        let now = (self.clock)();
        self.push(
            RowKind::Command {
                command: command.to_string().into(),
                text: text.to_string().into(),
            },
            Some(now),
            cx,
        );
        self.scroll_to_end(cx);
    }

    // --- the live turn ------------------------------------------------------------------------

    /// Takes in one of the core's events for this thread (others are ignored).
    pub fn on_event(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        let now = (self.clock)();
        self.on_event_at(event, now, cx);
    }

    /// [`Self::on_event`] at `now_ms` (a replay gives its own times).
    pub fn on_event_at(&mut self, event: &CoreEvent, now_ms: i64, cx: &mut Context<Self>) {
        if event.session_id() != self.session {
            return;
        }
        let before = self.activity_row();
        let waiting = self.waiting.len();
        self.apply_event(event, now_ms, cx);
        self.sync_wait(now_ms);
        self.activity_moved(before, cx);
        if self.waiting.len() != waiting {
            // One of them may wait for the user now, or no more.
            cx.emit(ThreadEvent::Subagents);
        }
    }

    fn apply_event(&mut self, event: &CoreEvent, now_ms: i64, cx: &mut Context<Self>) {
        match event {
            CoreEvent::ApprovalRequested { .. }
            | CoreEvent::ClarifyRequested { .. }
            | CoreEvent::ModelsRequested { .. } => {
                if let Some(request) = Request::from_event(event) {
                    self.wait_for(request);
                }
                cx.notify();
            }
            CoreEvent::Settled { prompt_id, .. } => {
                self.waiting.retain(|request| request.prompt_id != *prompt_id);
                cx.notify();
            }
            // Everything is done; a turn still shown as running missed its end.
            CoreEvent::Idle { .. } => {
                self.turn_waited();
                self.edit_done();
                if self.retry.is_some() {
                    self.request_retried(&RetryEvent::Over, now_ms, cx);
                }
                if self.live.is_some() && self.phase == ThreadPhase::Ready && !self.replaying {
                    let keep_from = self.rows.len();
                    let whole = self.live.take().is_some_and(|live| live.missed_steer);
                    self.reload(keep_from, whole, cx);
                    cx.notify();
                }
            }
            // A queued prompt joined the running turn: its row goes here, as its own.
            CoreEvent::SteerDelivered {
                admission_id,
                text,
                skills,
                message_id: stored,
                ..
            } => {
                let prompt = self
                    .expected
                    .iter()
                    .position(|expected| expected.id == *admission_id)
                    .map(|at| self.expected.remove(at));
                let shown = stored.is_some()
                    && self.rows.iter().any(|row| {
                        matches!(&row.kind, RowKind::User { message_id: Some(id), .. }
                            if stored.as_deref() == Some(id.as_ref()))
                    });
                if self.phase != ThreadPhase::Ready {
                    // The read on its way may hold it or not: the end reconciles.
                    self.live
                        .get_or_insert_with(LiveTurn::partial)
                        .missed_steer = true;
                } else if !shown {
                    let (typed, images, files) = match prompt {
                        Some(prompt) => (prompt.typed, prompt.images, prompt.files),
                        None => (Typed::new(text.clone(), skills), Vec::new(), Vec::new()),
                    };
                    self.show_user_with(typed, images, files, now_ms, cx);
                }
            }
            CoreEvent::BackgroundDelivered {
                jobs, starts_turn, ..
            } => self.background_told(jobs, *starts_turn, now_ms, cx),
            CoreEvent::BackgroundRest { rest, .. } => {
                (self.rest, self.rest_heard) = (*rest, true);
                cx.notify();
            }
            CoreEvent::ThreadCut { .. } => self.thread_cut(cx),
            CoreEvent::TurnStarted { admission_id, .. } => {
                self.ended_seen = true;
                // What waited goes with this turn.
                (self.rest, self.rest_heard) = (Rest::default(), true);
                // The composer's prompt: its row is shown now that its turn has begun (unless
                // the history is not read yet: the store has the prompt and the end reconciles).
                let prompt = self
                    .expected
                    .iter()
                    .position(|expected| expected.id == *admission_id)
                    .map(|at| self.expected.remove(at));
                if !self.replaying {
                    self.read_turn_base(cx);
                }
                // An edited message's: the core cut the thread before that message.
                let cut = prompt.as_ref().is_some_and(|prompt| prompt.replaces);
                let uncut =
                    std::mem::take(&mut self.cut_elsewhere) || (cut && !self.cut_edited(cx));
                // Before the history is read, the store may already hold part of this turn
                // (its prompt): the end reconciles.
                self.live = Some(LiveTurn {
                    // A replay is whole by definition (the gallery's thread is never "read").
                    partial: (self.phase != ThreadPhase::Ready && !self.replaying) || uncut,
                    missed_steer: uncut,
                    started_ms: now_ms,
                    ..LiveTurn::default()
                });
                if let Some(prompt) = prompt
                    && self.phase == ThreadPhase::Ready
                {
                    self.show_user_with(prompt.typed, prompt.images, prompt.files, now_ms, cx);
                    if let Some(live) = &mut self.live {
                        live.prompt_shown = true;
                    }
                }
                // A retried message is this turn's prompt: it is on screen already.
                if let Some(key) = self.retried.take() {
                    self.retrying = false;
                    // The turn stores it again, as a new message: the old id goes.
                    if let Some(ix) = self.index_of(key)
                        && let RowKind::User { message_id, .. } = &mut self.rows[ix].kind
                    {
                        *message_id = None;
                    }
                    if let Some(live) = &mut self.live {
                        live.users.push(key);
                        live.prompt_shown = true;
                    }
                }
            }
            CoreEvent::ReasoningDelta { text, .. } => {
                self.request_answered();
                self.reasoning_delta(text, now_ms, cx);
            }
            CoreEvent::TextDelta { text, .. } => {
                self.request_answered();
                self.end_reasoning(now_ms, cx);
                self.text_delta(text, now_ms, cx);
            }
            CoreEvent::ToolStarted {
                tool_id,
                name,
                args,
                ..
            } => {
                self.request_answered();
                self.end_reasoning(now_ms, cx);
                self.tool_started(tool_id, name, args, now_ms, cx);
            }
            CoreEvent::ToolProgress {
                tool_id, message, ..
            } => {
                if let Some((ix, entry)) = self.entry_of(tool_id) {
                    // A row is measured again only when the live card's height changed: at most
                    // twelve lines show, so a command that has printed more only moves the
                    // list inside the card (CP10.3).
                    let taller = self
                        .with_entry(ix, entry, |e| {
                            let changed = e.card.progress(message);
                            changed && e.shown_open()
                        })
                        .unwrap_or(false);
                    if taller {
                        self.remeasure(ix, cx);
                    }
                    cx.notify();
                }
            }
            CoreEvent::ToolCompleted {
                tool_id,
                name,
                text,
                is_error,
                ..
            } => {
                // A call that sent its subagents to the background ends before they start, and may
                // have been given another id.
                if name == "delegate_task" && self.entry_of(tool_id).is_none() {
                    self.renamed_call(tool_id, subagents::has_none_yet);
                }
                if let Some((ix, entry)) = self.entry_of(tool_id) {
                    let mut unbound = false;
                    let mut todos = None;
                    self.with_entry(ix, entry, |e| {
                        e.card.finish(text, *is_error);
                        unbound = e.card.is_background() && e.card.process.is_none();
                        e.ended_ms = Some(now_ms);
                        if e.open {
                            e.card.prepare_open();
                        }
                        if name == "todo_list"
                            && let super::tools::Detail::Todo { steps } = &e.card.detail
                        {
                            todos = Some(steps.clone());
                        }
                    });
                    if let Some(todos) = todos {
                        self.set_todos(todos, cx);
                    }
                    self.end_runs(entry, now_ms, cx);
                    // News of its process that came before the call did.
                    if unbound {
                        self.bind_processes(cx);
                    }
                    self.remeasure(ix, cx);
                    cx.notify();
                }
            }
            CoreEvent::ProcessChanged { process, .. } => self.process_changed(process, cx),
            CoreEvent::Subagent { kind, payload, .. } => self.subagent(kind, payload, now_ms, cx),
            CoreEvent::SubagentSteps { steps, .. } => self.subagent_steps(steps, cx),
            CoreEvent::Retry { retry, .. } => self.request_retried(retry, now_ms, cx),
            CoreEvent::SkillsLoaded { skills, .. } => self.skills_loaded(skills, cx),
            CoreEvent::Usage {
                input_tokens,
                output_tokens,
                seconds,
                ..
            } => {
                if let Some(live) = &mut self.live {
                    live.usage.get_or_insert_with(Usage::default).add(
                        *input_tokens,
                        *output_tokens,
                        *seconds,
                    );
                }
            }
            CoreEvent::Status { kind, text, .. } => {
                self.end_reasoning(now_ms, cx);
                if kind == "fallback"
                    && let Some(live) = &mut self.live
                {
                    live.fell_back = true;
                }
                if kind == athena_tools::taint::STATUS_KIND {
                    self.taint_notice(text, cx);
                } else {
                    if kind == "compacted"
                        && let Some(live) = &mut self.live
                    {
                        live.rewritten = true;
                    }
                    // What was summarized away is no longer the model's.
                    if kind == "compacted" {
                        self.read_skills(cx);
                    }
                    // One line for a compaction: it changes when it is done.
                    if !(kind == "compacted" && self.compaction_done(text, cx)) {
                        let key = self.push(
                            RowKind::Notice {
                                error: false,
                                text: text.clone().into(),
                                compaction: kind == "compacting" || kind == "compacted",
                            },
                            None,
                            cx,
                        );
                        if kind == "compacting"
                            && let Some(live) = &mut self.live
                        {
                            live.compacting = Some(key);
                        }
                    }
                }
                if let Some(live) = &mut self.live {
                    live.text = None;
                }
            }
            CoreEvent::TurnEnded { end, .. } if end.restored => {
                self.turn_given_back(end, now_ms, cx);
            }
            CoreEvent::TurnEnded { end, .. } => {
                self.ended_seen = true;
                self.edit_done();
                self.turn_waited();
                if self.retry.is_some() {
                    self.request_retried(&RetryEvent::Over, now_ms, cx);
                }
                self.sync_wait(now_ms);
                self.end_reasoning(now_ms, cx);
                // A turn stopped in the middle of a compaction leaves no line saying it goes on.
                self.compaction_done(NOT_COMPACTED, cx);
                let streamed = self.live.as_ref().is_some_and(|live| live.text.is_some());
                // A turn not seen whole (or not seen at all: its end alone) is read back from
                // the store; the notice pushed below stays after it.
                let partial = self.live.as_ref().is_none_or(|live| live.partial);
                let rewritten = self.live.as_ref().is_some_and(|live| live.rewritten);
                let whole = self.live.as_ref().is_some_and(|live| live.missed_steer);
                let keep_from = self.rows.len();
                let broken = !matches!(end.outcome, Outcome::Complete);
                match end.outcome {
                    Outcome::Error => {
                        // The account of the error: the provider's, else the runtime's text,
                        // else the turn's text when nothing streamed (it carries it then).
                        let text = end
                            .failure
                            .as_ref()
                            .map(|(_, detail)| detail.clone())
                            .filter(|e| !e.is_empty())
                            .or_else(|| end.error.clone().filter(|e| !e.is_empty()))
                            .or_else(|| (!streamed).then(|| end.text.clone()))
                            .unwrap_or_default();
                        let did = self.live.as_ref().map_or(Did::default(), |live| Did {
                            retries: live.retries,
                            fell_back: live.fell_back,
                        });
                        let kind = end.failure.as_ref().map(|(kind, _)| *kind);
                        let failure = Box::new(Failure::of(kind, &text, did));
                        let failed = RowKind::Failure {
                            failure,
                            open: false,
                        };
                        self.push(failed, None, cx);
                    }
                    Outcome::Interrupted => {
                        self.push(
                            RowKind::Notice {
                                error: false,
                                text: "Stopped.".into(),
                                compaction: false,
                            },
                            None,
                            cx,
                        );
                    }
                    Outcome::Complete => {}
                }
                // A tool call the turn never finished stops spinning with it.
                let tools: Vec<(String, u64)> = self
                    .live
                    .as_ref()
                    .map(|live| live.tools.iter().map(|(c, k)| (c.clone(), *k)).collect())
                    .unwrap_or_default();
                for (call, key) in tools {
                    if let Some(ix) = self.index_of(key)
                        && let RowKind::Work(group) = &mut self.rows[ix].kind
                        && let Some(entry) = group.entries.iter_mut().rfind(|e| e.call_id == call)
                    {
                        entry.card.interrupt();
                        let entry = entry.key;
                        // Its subagents went with it.
                        self.end_runs(entry, now_ms, cx);
                        self.remeasure(ix, cx);
                    }
                }
                // The turn's footer (a turn read back from the store has its own; a `/compact`
                // has nothing to report: no reply, no files).
                if !partial && !end.compaction {
                    let mut footer = self.footer_of(end, now_ms);
                    footer.broken = broken;
                    let key = self.push(RowKind::Footer(footer), Some(now_ms), cx);
                    if !self.replaying {
                        self.refine_footer(key, cx);
                    }
                }
                // The user's rows of the turn now have their stored rows (what Retry names).
                let users = self
                    .live
                    .as_ref()
                    .filter(|live| live.prompt_shown)
                    .map(|live| live.users.clone())
                    .unwrap_or_default();
                let stored = users.into_iter().zip(&end.persisted.user_row_ids);
                for (at, (key, stored)) in stored.enumerate() {
                    if let Some(ix) = self.index_of(key)
                        && let RowKind::User {
                            row, message_id, ..
                        } = &mut self.rows[ix].kind
                    {
                        *row = Some(*stored);
                        let id = end.persisted.user_message_ids.get(at).cloned().flatten();
                        *message_id = id.map(Into::into);
                    }
                }
                // The streamed rows stay as they are: no copy, no parse.
                self.live = None;
                if (partial || rewritten) && !self.replaying {
                    self.reload(keep_from, whole, cx);
                }
                // The turn may have changed files and commits: the header's git state is read
                // again (a replay is in no folder).
                if !self.replaying {
                    self.refresh_header(cx);
                    self.read_index(cx);
                    self.read_skills(cx);
                    // Calls of a turn not seen whole changed the list unheard.
                    if partial {
                        self.read_todos(true, cx);
                    }
                    self.refresh_find(cx);
                    cx.emit(ThreadEvent::TurnEnded);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The agent was told what background work came to: a row for each job.
    fn background_told(
        &mut self,
        jobs: &[FinishedJob],
        starts_turn: bool,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        self.end_reasoning(now_ms, cx);
        let read = self.phase == ThreadPhase::Ready || self.replaying;
        let live = self.live.get_or_insert_with(LiveTurn::partial);
        live.text = None;
        if starts_turn {
            live.woken = true;
            // It has no prompt: what the user steers into it are its first rows of theirs.
            live.prompt_shown = live.users.is_empty();
        }
        if !read {
            // The read on its way may hold it or not: the end reconciles.
            live.missed_steer = true;
            return;
        }
        for job in jobs {
            let shown = self
                .rows
                .iter()
                .any(|row| matches!(&row.kind, RowKind::Background(had) if had.id == job.id));
            if !shown {
                self.push(RowKind::Background(Arc::new(job.clone())), None, cx);
            }
        }
    }

    fn reasoning_delta(&mut self, text: &str, now_ms: i64, cx: &mut Context<Self>) {
        let current = self
            .live
            .as_ref()
            .and_then(|live| live.reasoning)
            .and_then(|(key, _)| self.index_of(key))
            .filter(|ix| ix + 1 == self.rows.len());
        if let Some(ix) = current {
            if let RowKind::Reasoning {
                body: Body::Live(state),
                ..
            } = &self.rows[ix].kind
            {
                state.update(cx, |state, cx| state.push_str(text, cx));
                self.remeasure(ix, cx);
            }
            return;
        }
        let state = cx.new(|cx| TextViewState::markdown(text, cx).selectable(true));
        let key = self.push(
            RowKind::Reasoning {
                body: Body::Live(state),
                duration_ms: None,
                open: false,
                live: true,
            },
            None,
            cx,
        );
        let live = self.live.get_or_insert_with(LiveTurn::partial);
        live.reasoning = Some((key, now_ms));
        live.text = None;
    }

    /// The reasoning row stops streaming: its duration is measured.
    fn end_reasoning(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        let Some((key, started)) = self.live.as_mut().and_then(|live| live.reasoning.take()) else {
            return;
        };
        if let Some(ix) = self.index_of(key)
            && let RowKind::Reasoning {
                duration_ms, live, ..
            } = &mut self.rows[ix].kind
        {
            *duration_ms = Some(now_ms.saturating_sub(started).max(0) as u64);
            *live = false;
            cx.notify();
        }
    }

    fn text_delta(&mut self, text: &str, now_ms: i64, cx: &mut Context<Self>) {
        let current = self
            .live
            .as_ref()
            .and_then(|live| live.text)
            .and_then(|key| self.index_of(key))
            .filter(|ix| ix + 1 == self.rows.len());
        if let Some(ix) = current {
            if let RowKind::Assistant {
                body: Body::Live(state),
            } = &self.rows[ix].kind
            {
                state.update(cx, |state, cx| state.push_str(text, cx));
                self.remeasure(ix, cx);
            }
            return;
        }
        let state = cx.new(|cx| TextViewState::markdown(text, cx).selectable(true));
        let key = self.push(
            RowKind::Assistant {
                body: Body::Live(state),
            },
            Some(now_ms),
            cx,
        );
        self.live.get_or_insert_with(LiveTurn::partial).text = Some(key);
    }

    // --- tool calls ---------------------------------------------------------------------------

    /// A notice about untrusted content (`athena_tools::taint::Taint::notice`). A repeat of the
    /// same sources in the turn counts on its row; a first one goes after the calls so far without
    /// ending their run, so that one run stays one group.
    fn taint_notice(&mut self, text: &str, cx: &mut Context<Self>) {
        let (short, full) = athena_tools::taint::split_notice(text);
        // The same sources, in whatever order they were read.
        let mut sources: Vec<String> = full.unwrap_or(short).lines().map(str::to_string).collect();
        sources.sort_unstable();
        let shown = self.live.as_ref().and_then(|live| live.taint.get(&sources).copied());
        if let Some((ix, row)) = shown.and_then(|key| self.row_mut(key))
            && let RowKind::Taint { count, .. } = &mut row.kind
        {
            *count += 1;
            self.remeasure(ix, cx);
            cx.notify();
            return;
        }
        let run = self.live.as_ref().and_then(|live| live.work);
        let key = self.push(
            RowKind::Taint {
                short: short.to_string().into(),
                full: full.map(|full| full.to_string().into()),
                count: 1,
                open: false,
            },
            None,
            cx,
        );
        if let Some(live) = &mut self.live {
            live.work = run;
            live.taint.insert(sources, key);
        }
    }

    /// A call started: it joins the group at the end of the rows when nothing came between, else
    /// it starts a group row. Only that row is touched.
    fn tool_started(
        &mut self,
        call_id: &str,
        name: &str,
        args: &Value,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        let mut entry = ToolEntry::new(self.key(), call_id, ToolCard::started(name, args));
        entry.started_ms = Some(now_ms);
        let entry_key = entry.key;
        let live = self.live.get_or_insert_with(LiveTurn::partial);
        let extend = live.work;
        // Notices about untrusted content after the group do not end its run.
        let joined = extend.and_then(|key| self.index_of(key)).filter(|&ix| {
            self.rows[ix + 1..]
                .iter()
                .all(|row| matches!(row.kind, RowKind::Taint { .. }))
        });
        let row_key = match joined {
            Some(ix) => {
                let RowKind::Work(group) = &mut self.rows[ix].kind else {
                    unreachable!("the live group row is a work row");
                };
                group.entries.push(entry);
                self.remeasure(ix, cx);
                cx.notify();
                self.rows[ix].key
            }
            None => {
                let mut group = WorkGroup::default();
                group.entries.push(entry);
                let key = self.push(RowKind::Work(group), None, cx);
                let live = self.live.get_or_insert_with(LiveTurn::partial);
                live.work = Some(key);
                live.work_rows.push(key);
                key
            }
        };
        let live = self.live.get_or_insert_with(LiveTurn::partial);
        live.text = None;
        live.tools.insert(call_id.to_string(), row_key);
        self.delegated(entry_key, cx);
    }

    /// The row index and the entry key of the live call `call_id`.
    fn entry_of(&self, call_id: &str) -> Option<(usize, u64)> {
        let key = *self.live.as_ref()?.tools.get(call_id)?;
        let ix = self.index_of(key)?;
        let RowKind::Work(group) = &self.rows[ix].kind else {
            return None;
        };
        let entry = group.entries.iter().rfind(|e| e.call_id == call_id)?;
        Some((ix, entry.key))
    }

    fn with_entry<R>(
        &mut self,
        ix: usize,
        entry: u64,
        f: impl FnOnce(&mut ToolEntry) -> R,
    ) -> Option<R> {
        let RowKind::Work(group) = &mut self.rows.get_mut(ix)?.kind else {
            return None;
        };
        group.entries.iter_mut().find(|e| e.key == entry).map(f)
    }

    /// What the right panel's "this turn" needs: the commit the newest live turn started from (when
    /// this run saw it start) and the files the newest turn's footer names.
    pub fn turn_context(&self) -> TurnContext {
        let files = self
            .rows
            .iter()
            .rev()
            .find_map(|r| match &r.kind {
                RowKind::Footer(f) => Some(f.files.iter().map(|c| c.path.clone()).collect()),
                _ => None,
            })
            .unwrap_or_default();
        TurnContext {
            base: self.turn_base.clone(),
            files,
        }
    }

    /// Reads, in the background, the commit `HEAD` is at as a turn starts.
    fn read_turn_base(&mut self, cx: &mut Context<Self>) {
        self.turn_base = None;
        self.refine_waiting = None;
        self.turn_generation += 1;
        let generation = self.turn_generation;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let base = cx
                .background_spawn(async move { backend.turn_base(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.turn_generation == generation {
                    this.turn_base = base;
                    if let Some(key) = this.refine_waiting.take() {
                        this.refine_footer(key, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Replaces the files a live turn's footer names (what its edit cards said) with what the
    /// folder's git says changed since the turn started, when the turn's base commit is known
    /// ([`merge_turn_files`]). Where git cannot say (no repository, no base, a failed read) the
    /// cards' list stays.
    fn refine_footer(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(base) = self.turn_base.clone() else {
            // Not read yet: done when it arrives (`read_turn_base`). Without this a turn that
            // ended first kept the cards' list for good (the flaky CP6.1 real test, under load).
            self.refine_waiting = Some(key);
            return;
        };
        let Some(ix) = self.index_of(key) else {
            return;
        };
        let RowKind::Footer(footer) = &self.rows[ix].kind else {
            return;
        };
        let edited: Vec<ChangedFile> = footer.files.as_ref().clone();
        let request = DiffRequest {
            session: self.session.clone(),
            folder: None,
            scope: Scope::Turn,
            turn: TurnContext {
                base: Some(base),
                files: edited.iter().map(|f| f.path.clone()).collect(),
            },
        };
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let merged = cx
                .background_spawn(async move {
                    // The counts only (CP8.8): no hunk is written for a footer.
                    let list = backend.diff_list(&request).ok()?;
                    Some(merge_turn_files(&edited, &list.entries))
                })
                .await;
            let Some(files) = merged else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(ix) = this.index_of(key)
                    && let RowKind::Footer(footer) = &mut this.rows[ix].kind
                {
                    footer.replace_files(files);
                    this.remeasure(ix, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The footer a live turn ends with: the files its edit cards changed, its usage and
    /// duration, and the stored rows its actions name.
    fn footer_of(&self, end: &athena_core::TurnEnd, now_ms: i64) -> Footer {
        let live = self.live.as_ref();
        let mut cards: Vec<&ToolCard> = Vec::new();
        for key in live.map(|l| l.work_rows.as_slice()).unwrap_or_default() {
            if let Some(ix) = self.index_of(*key)
                && let RowKind::Work(group) = &self.rows[ix].kind
            {
                cards.extend(group.entries.iter().map(|e| &e.card));
            }
        }
        let mut footer = Footer::new(
            changed_files(cards),
            live.and_then(|l| l.usage),
            live.map(|l| now_ms.saturating_sub(l.started_ms).max(0) as u64),
            end.persisted.user_row_ids.first().copied(),
            end.persisted.final_assistant_row_id,
        );
        footer.user_message_id = end.persisted.user_message_ids.first().cloned().flatten();
        footer.woken = live.is_some_and(|live| live.woken);
        footer
    }

    /// Replays a recorded turn as if it arrived now, one event every
    /// [`super::recording::REPLAY_STEP`] (the gallery and the tests): the prompt's row, then
    /// every event.
    pub fn replay(&mut self, recording: &super::recording::Recording, cx: &mut Context<Self>) {
        let now = (self.clock)();
        self.push(
            RowKind::User {
                text: recording.prompt.clone().into(),
                skills: Vec::new(),
                images: Vec::new(),
                files: Vec::new(),
                row: None,
                message_id: None,
                expanded: false,
            },
            Some(now),
            cx,
        );
        self.replay_turn(recording, cx);
    }

    /// [`Self::replay`] without the prompt's row: the events alone (stories of one card).
    pub fn replay_turn(&mut self, recording: &super::recording::Recording, cx: &mut Context<Self>) {
        let step = super::recording::REPLAY_STEP.as_millis() as i64;
        let mut now = (self.clock)();
        self.replaying = true;
        for event in recording.events_for(&self.session) {
            now += step;
            self.on_event_at(&event, now, cx);
        }
        self.replaying = false;
    }
}
