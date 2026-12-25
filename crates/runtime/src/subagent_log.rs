//! Writes down what a `delegate_task` child does (CP11.21): its text, thinking, tool calls with
//! their live output and results, and the user's messages to it become the steps of a
//! [`SubagentLog`], which the interface follows live and a side file keeps, so a thread opened
//! again shows its subagents as they were. The parent model never sees any of it: it gets the
//! summary (`delegate.rs`).
//!
//! - **Live:** a child's stream is not passed on token by token. The [`Recorder`] puts what came
//!   since the last [`FLUSH`] into one batch, newest output only, so three streaming children cost
//!   the parent's stream about thirty events a second, however fast they write.
//! - **Kept:** `<data>/subagents/<session>/<call>.<task>.json`, written when the child starts,
//!   every [`SAVE`] while it changes, and when it ends. Only a start makes the folder: a child that
//!   ends after its thread was deleted leaves nothing behind. A child cut off with its parent (the
//!   turn's Stop drops the call) is written down as stopped by the recorder's `Drop`.
//! - **Bounded:** the log keeps its newest steps (`athena_agent::subagent_log`), and what a tool
//!   took and gave is shortened here ([`PIECE`], [`WHOLE`]), inside the JSON the cards read, with
//!   the cut said where it is.
//!
//! The thread's folder also holds the lists of models and of agents its `delegate_task` names
//! ([`MODELS`], [`AGENTS`]), and says whether its tasks have a `title` ([`TITLES`]) and run in the
//! background by default ([`BACKGROUND`]).
//!
//! A child that goes on after its end goes on in its log too ([`Recorder::again`]). What its model
//! needs for that is in a file beside the log's (`kept_child.rs`).
//!
//! The files go with their thread ([`forget`]) and with the calls a cut removes ([`prune`]); a
//! branch gets the ones of the calls it keeps ([`copy`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use athena_agent::events::AgentEvent;
use athena_agent::operation::Emitter;
use athena_agent::retry::RetryEvent;
use athena_llm::conversation::message::{Message, MessageContent, ToolRequest, ToolResponse};
use parking_lot::Mutex;
use rmcp::model::Role;
use serde_json::Value;

use crate::kept_child::Hold;

pub use athena_agent::subagent_log::{
    Applied, Change, MAX_BYTES, MAX_STEPS, Step, SubagentLog, SubagentState, SubagentSteps,
    ToolStep,
};

/// How often a child's changes go out while it streams.
pub(crate) const FLUSH: Duration = Duration::from_millis(100);
/// How often a running child's log is written to its file.
pub(crate) const SAVE: Duration = Duration::from_secs(3);
/// The most characters kept of one string of a tool's arguments or result: its start and its end.
const PIECE: usize = 8_000;
/// The most characters kept of a tool's arguments, or of its result, in all.
const WHOLE: usize = 24_000;
/// What is kept of each string once [`WHOLE`] is used up.
const LEAST: usize = 200;
/// A text longer than this goes on in a new step at its next line, so that the front of a very
/// long one can be let go.
const STRETCH: usize = 32 * 1024;

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

// ---- the files -------------------------------------------------------------------------------

/// `id` as a file name: its letters and digits, and a hash of all of it (an id is the provider's
/// own text, and Windows does not tell `A` from `a` in a file name).
fn stem(id: &str) -> String {
    let plain: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .take(40)
        .collect();
    let hash = crate::context_pack::fnv(&[id.as_bytes()]);
    format!("{plain}-{:08x}", (hash ^ (hash >> 32)) as u32)
}

fn folder(data_dir: &Path, session: &str) -> PathBuf {
    let plain = !session.is_empty()
        && session.len() <= 80
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    let name = if plain { session.to_string() } else { stem(session) };
    data_dir.join("subagents").join(name)
}

/// The models the thread's `delegate_task` description names, as its requests carry them: written
/// once, so the description is the same after a restart (`child_models.rs`).
const MODELS: &str = "models.txt";

/// The list kept in [`MODELS`]. Blocking.
pub(crate) fn read_models(data_dir: &Path, session: &str) -> Option<String> {
    std::fs::read_to_string(folder(data_dir, session).join(MODELS)).ok()
}

/// Keeps the list; one that cannot be written is made again after a restart. Blocking.
pub(crate) fn write_models(data_dir: &Path, session: &str, names: &str) {
    let folder = folder(data_dir, session);
    let written =
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(MODELS), names));
    if let Err(error) = written {
        tracing::warn!("keeping the models of {session} failed: {error}");
    }
}

/// The agents it names (CP11.26), written when the thread starts (`agents.rs`).
const AGENTS: &str = "agents.txt";

/// The list kept in [`AGENTS`]; `None` for a thread that started without any. Blocking.
pub(crate) fn read_agents(data_dir: &Path, session: &str) -> Option<String> {
    std::fs::read_to_string(folder(data_dir, session).join(AGENTS)).ok()
}

/// Drops the list. Blocking.
pub(crate) fn forget_agents(data_dir: &Path, session: &str) {
    let _ = std::fs::remove_file(folder(data_dir, session).join(AGENTS));
}

/// Keeps the list. Blocking.
pub(crate) fn write_agents(data_dir: &Path, session: &str, listed: &str) {
    let folder = folder(data_dir, session);
    let written =
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(AGENTS), listed));
    if let Err(error) = written {
        tracing::warn!("keeping the agents of {session} failed: {error}");
    }
}

/// There in a thread whose `delegate_task` has the `title` of a task (CP12.1). One that started
/// before keeps the tool as its cached requests carry it.
const TITLES: &str = "titles.txt";

/// Blocking.
pub(crate) fn has_titles(data_dir: &Path, session: &str) -> bool {
    folder(data_dir, session).join(TITLES).exists()
}

/// Says that the thread's tasks have a title, or that they have none. Blocking.
pub(crate) fn set_titles(data_dir: &Path, session: &str, titles: bool) {
    mark(data_dir, session, TITLES, titles.then_some("delegate_task has `title`\n"));
}

/// There in a thread whose `delegate_task` sends its subagents to the background unless told not to
/// (CP12.5). In one that started before, a call without `background` waits, as its tool says.
const BACKGROUND: &str = "background.txt";

/// Blocking.
pub(crate) fn has_background(data_dir: &Path, session: &str) -> bool {
    folder(data_dir, session).join(BACKGROUND).exists()
}

/// Says that background is the default of the thread's subagents, or that it is not. Blocking.
pub(crate) fn set_background(data_dir: &Path, session: &str, background: bool) {
    let said = "delegate_task runs in the background by default\n";
    mark(data_dir, session, BACKGROUND, background.then_some(said));
}

/// Writes one of the notes on the thread's `delegate_task`, or takes it away.
fn mark(data_dir: &Path, session: &str, name: &str, said: Option<&str>) {
    let folder = folder(data_dir, session);
    let file = folder.join(name);
    let Some(said) = said else {
        let _ = std::fs::remove_file(file);
        return;
    };
    let written = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(file, said));
    if let Err(error) = written {
        tracing::warn!("writing {name} of {session} failed: {error}");
    }
}

fn file(data_dir: &Path, session: &str, call: &str, index: usize) -> PathBuf {
    beside(data_dir, session, call, index, "json")
}

/// A file of the child of task `index` of a call, by its extension (`json`: its log).
pub(crate) fn beside(
    data_dir: &Path,
    session: &str,
    call: &str,
    index: usize,
    extension: &str,
) -> PathBuf {
    folder(data_dir, session).join(format!("{}.{index}.{extension}", stem(call)))
}

/// Temp and rename, so a reader never sees half a file. A scanner may hold the old one open for
/// a moment: a few tries. `only_over`: it takes the place of the file that is there; one that was
/// removed while this was written (its call was cut) stays away.
pub(crate) fn save(
    path: &Path,
    content: &impl serde::Serialize,
    only_over: bool,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(content).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    let mut tries = 0;
    loop {
        if only_over && !path.exists() {
            return std::fs::remove_file(&temp);
        }
        match std::fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(_) if tries < 4 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                return Err(error);
            }
        }
    }
}

/// The kept log of task `index` of a call; `None` when there is none, or it does not read. One
/// that still says it runs was cut off with the app: it reads as stopped (the caller asks
/// `Subagents::log` for the running ones first). Blocking.
pub fn read(data_dir: &Path, session: &str, call: &str, index: usize) -> Option<SubagentLog> {
    let bytes = std::fs::read(file(data_dir, session, call, index)).ok()?;
    let mut log: SubagentLog = serde_json::from_slice(&bytes).ok()?;
    if log.call != call || log.index != index {
        return None;
    }
    let ended = log.started_ms;
    log.finish(SubagentState::Interrupted, String::new(), ended);
    Some(log)
}

/// Removes a deleted thread's logs. Blocking.
pub fn forget(data_dir: &Path, session: &str) {
    let folder = folder(data_dir, session);
    // A write on its way holds its file for a moment.
    for _ in 0..5 {
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    tracing::warn!("removing {} failed", folder.display());
}

/// The files of the thread's children. Blocking.
pub(crate) fn paths(data_dir: &Path, session: &str) -> Vec<PathBuf> {
    let files = files(&folder(data_dir, session));
    files.into_iter().map(|(path, _)| path).collect()
}

/// Every file of the thread's children, with the stem of the call it belongs to.
fn files(folder: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if [MODELS, AGENTS, TITLES, BACKGROUND].contains(&name.as_str()) {
                return None;
            }
            let stem = name.split('.').next()?.to_string();
            Some((entry.path(), stem))
        })
        .collect()
}

/// The calls of a conversation, by the ids their subagents' logs are kept under.
fn calls(messages: &[Message]) -> HashSet<String> {
    messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(MessageContent::as_tool_request)
        .map(|request| stem(&request.id))
        .collect()
}

/// Removes the logs of calls that `messages`, the thread's whole stored conversation, no longer
/// has: they were cut. Blocking.
pub fn prune(data_dir: &Path, session: &str, messages: &[Message]) {
    let files = files(&folder(data_dir, session));
    if files.is_empty() {
        return;
    }
    let kept = calls(messages);
    for (path, _) in files.iter().filter(|(_, stem)| !kept.contains(stem)) {
        if let Err(error) = std::fs::remove_file(path) {
            tracing::warn!("removing {} failed: {error}", path.display());
        }
    }
}

/// Gives a branch the logs of the calls it took over (`messages`: its conversation), and the
/// thread's list of models: its first request repeats the thread's, tools and all. Blocking.
pub fn copy(data_dir: &Path, from: &str, to: &str, messages: &[Message]) {
    if let Some(names) = read_models(data_dir, from) {
        write_models(data_dir, to, &names);
    }
    let kept = calls(messages);
    let files: Vec<_> = files(&folder(data_dir, from))
        .into_iter()
        .filter(|(path, stem)| {
            kept.contains(stem) && path.extension().is_some_and(|e| e == "json")
        })
        .collect();
    if files.is_empty() {
        return;
    }
    let folder = folder(data_dir, to);
    let copied = std::fs::create_dir_all(&folder).and_then(|()| {
        files.iter().try_for_each(|(path, _)| {
            let name = path.file_name().unwrap_or_default();
            std::fs::copy(path, folder.join(name)).map(|_| ())
        })
    });
    if let Err(error) = copied {
        tracing::warn!("copying the subagents' logs of {from} failed: {error}");
    }
}

// ---- shortening ------------------------------------------------------------------------------

/// `text` with its middle left out when it is longer than `keep` characters.
fn shorten_text(text: &str, keep: usize) -> String {
    let total = text.chars().count();
    if total <= keep {
        return text.to_string();
    }
    let at = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    let (head, tail) = (keep / 2, keep - keep / 2);
    format!(
        "{}\n[... {} characters left out ...]\n{}",
        &text[..at(head)],
        total - keep,
        &text[at(total - tail)..]
    )
}

/// `value` with its long strings and lists shortened; `left` is what may still be kept in all.
fn shorten(value: Value, left: &mut usize) -> Value {
    match value {
        Value::String(text) => {
            let text = shorten_text(&text, PIECE.min((*left).max(LEAST)));
            *left = left.saturating_sub(text.chars().count());
            Value::String(text)
        }
        Value::Array(items) => {
            let total = items.len();
            let mut kept = Vec::new();
            for item in items {
                if *left == 0 {
                    break;
                }
                *left = left.saturating_sub(1);
                kept.push(shorten(item, left));
            }
            if kept.len() < total {
                let more = total - kept.len();
                kept.push(Value::String(format!("[... {more} more left out ...]")));
            }
            Value::Array(kept)
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, shorten(value, left)))
                .collect(),
        ),
        other => other,
    }
}

/// A tool's result as the log keeps it: JSON stays JSON (the cards read it), with what follows it
/// (a warning of ours); anything else keeps its start and its end.
fn shorten_result(text: &str) -> String {
    if text.len() <= PIECE {
        return text.to_string();
    }
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    if let Some(Ok(value @ (Value::Object(_) | Value::Array(_)))) = values.next() {
        let rest = &text[values.byte_offset()..];
        let mut left = WHOLE;
        let value = shorten(value, &mut left);
        return format!("{value}{}", shorten_text(rest, PIECE));
    }
    shorten_text(text, PIECE)
}

/// The newest output of a running tool, bounded.
fn newest(text: &str) -> String {
    let over = text.chars().count().saturating_sub(PIECE);
    text.chars().skip(over).collect()
}

/// A tool result as text (as the transcript reads it).
fn result_text(response: &ToolResponse) -> (String, bool) {
    match &response.tool_result {
        Ok(result) => (
            result
                .content
                .iter()
                .filter_map(|c| c.as_text().map(|t| t.text.to_string()))
                .collect::<Vec<_>>()
                .join("\n"),
            result.is_error == Some(true),
        ),
        Err(error) => (error.message.to_string(), true),
    }
}

// ---- the recorder ----------------------------------------------------------------------------

/// The log's file, and the lock that keeps one write behind the other: each takes the log as it
/// is when its turn comes, so the last write is the newest. The lock holds whether the file was
/// written once.
#[derive(Clone)]
struct LogFile {
    path: PathBuf,
    turn: Arc<Mutex<bool>>,
    /// The child's files are this run's until the last write is made.
    _hold: Option<Hold>,
}

impl LogFile {
    fn write(&self, log: &Mutex<SubagentLog>, make_folder: bool) {
        let mut written = self.turn.lock();
        if make_folder
            && let Some(folder) = self.path.parent()
            && let Err(error) = std::fs::create_dir_all(folder)
        {
            tracing::warn!("creating {} failed: {error}", folder.display());
        }
        // Gone with its thread, or with its call (a stopped turn's last write can come after the
        // turn was undone): nothing to keep.
        if !self.path.parent().is_some_and(Path::is_dir) || (*written && !self.path.exists()) {
            return;
        }
        let now = log.lock().clone();
        match save(&self.path, &now, *written) {
            Ok(()) => *written = true,
            Err(error) => tracing::warn!("saving {} failed: {error}", self.path.display()),
        }
    }
}

/// The text or thinking step that is being written.
struct Stretch {
    number: u64,
    thinking: bool,
    bytes: usize,
    /// Its text so far ends a line.
    at_line: bool,
    started: Instant,
}

/// A tool call without its result.
struct Unanswered {
    number: u64,
    call: String,
    started: Instant,
}

/// A child's log as it is made. Fed by the child's event relay (`delegate.rs`).
pub(crate) struct Recorder {
    log: Arc<Mutex<SubagentLog>>,
    emit: Emitter,
    file: LogFile,
    /// What happened since the last batch.
    pending: Vec<(u64, Change)>,
    /// The next step's number.
    next: u64,
    open: Option<Stretch>,
    unanswered: Vec<Unanswered>,
    /// The call ids seen (`ops::ValidateToolCalls` renames one that comes twice).
    taken: HashSet<String>,
    /// The note of a compaction that runs.
    compacting: Option<u64>,
    /// The file is behind the log.
    dirty: bool,
    saving: Option<tokio::task::JoinHandle<()>>,
}

impl Recorder {
    /// The recorder of a child that starts now, its file written (in the background). `emit`:
    /// the parent's.
    pub fn start(
        data_dir: &Path,
        session: &str,
        log: Arc<Mutex<SubagentLog>>,
        emit: Emitter,
        hold: Option<Hold>,
    ) -> Self {
        let mut recorder = Self::of(data_dir, session, log, emit, hold);
        recorder.save(true);
        recorder
    }

    /// The recorder of a child that goes on after its end: `log` is open again and saved, and
    /// `opened`, the batch that opened it (`kept_child::reopen`), goes out. `taken`: the ids of the
    /// calls it made so far.
    pub fn again(
        data_dir: &Path,
        session: &str,
        log: Arc<Mutex<SubagentLog>>,
        emit: Emitter,
        hold: Option<Hold>,
        taken: HashSet<String>,
        opened: Arc<SubagentSteps>,
    ) -> Self {
        let mut recorder = Self::of(data_dir, session, log, emit, hold);
        recorder.next = recorder.log.lock().next();
        recorder.taken = taken;
        // The file is there: one that is gone was taken with its thread or its call.
        *recorder.file.turn.lock() = true;
        recorder.emit.emit(AgentEvent::SubagentSteps(opened));
        recorder
    }

    fn of(
        data_dir: &Path,
        session: &str,
        log: Arc<Mutex<SubagentLog>>,
        emit: Emitter,
        hold: Option<Hold>,
    ) -> Self {
        let path = {
            let log = log.lock();
            file(data_dir, session, &log.call, log.index)
        };
        Self {
            log,
            emit,
            file: LogFile {
                path,
                turn: Arc::default(),
                _hold: hold,
            },
            pending: Vec::new(),
            next: 0,
            open: None,
            unanswered: Vec::new(),
            taken: HashSet::new(),
            compacting: None,
            dirty: false,
            saving: None,
        }
    }

    fn save(&mut self, make_folder: bool) {
        let (file, log) = (self.file.clone(), self.log.clone());
        self.dirty = false;
        self.saving = Some(tokio::task::spawn_blocking(move || {
            file.write(&log, make_folder)
        }));
    }

    /// Writes the file when the log moved on, unless a write is still under way.
    pub fn save_if_behind(&mut self) {
        if self.dirty && self.saving.as_ref().is_none_or(|s| s.is_finished()) {
            self.save(false);
        }
    }

    pub fn has_news(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Sends what happened since the last batch.
    pub fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let changes = std::mem::take(&mut self.pending);
        let batch = {
            let mut log = self.log.lock();
            let batch = Arc::new(SubagentSteps {
                call: log.call.clone(),
                index: log.index,
                id: log.id.clone(),
                seq: log.seq + 1,
                changes,
            });
            log.apply(&batch);
            batch
        };
        self.dirty = true;
        self.emit.emit(AgentEvent::SubagentSteps(batch));
    }

    /// The child ended: the rest goes out, and the file is written for the last time.
    pub async fn finish(mut self, state: SubagentState, summary: String) {
        self.flush();
        self.log.lock().finish(state, summary, now_ms());
        self.save(false);
        if let Some(saving) = self.saving.take() {
            let _ = saving.await;
        }
    }

    /// A message of the user's that the child ended without reading.
    pub fn unread(&mut self, text: &str) {
        self.step(Step::Said {
            text: text.into(),
            starts: false,
        });
        self.step(Step::Note {
            text: "It ended before it read this message.".into(),
        });
    }

    pub fn event(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::Message(message) if message.role == Role::Assistant => {
                for content in &message.content {
                    match content {
                        MessageContent::Text(t) => self.stream(false, &t.text),
                        MessageContent::Thinking(t) => self.stream(true, &t.thinking),
                        MessageContent::ToolRequest(request) => self.called(request),
                        _ => {}
                    }
                }
            }
            AgentEvent::Message(message) => {
                for content in &message.content {
                    if let MessageContent::ToolResponse(response) = content {
                        self.answered(response);
                    }
                }
                // The user's own words; the model reads them in a second, marked message.
                if message.is_user_visible() && !message.is_agent_visible() {
                    let text = message.as_concat_text();
                    if !text.trim().is_empty() {
                        self.step(Step::Said {
                            text,
                            starts: false,
                        });
                    }
                }
            }
            AgentEvent::ToolProgress {
                tool_call_id,
                message,
                ..
            } => {
                if let Some(tool) = self.unanswered.iter().find(|t| t.call == *tool_call_id) {
                    let number = tool.number;
                    self.progress(number, newest(message));
                }
            }
            AgentEvent::Retry(retry) => {
                // Text goes on where it was cut off; thinking is over.
                if self.open.as_ref().is_some_and(|open| open.thinking) {
                    self.close();
                }
                if let RetryEvent::Waiting {
                    dropped_thinking: true,
                    ..
                } = retry
                {
                    self.drop_thinking();
                }
            }
            AgentEvent::Compacting => {
                let number = self.step(Step::Note {
                    text: "Compacting its context...".into(),
                });
                self.compacting = Some(number);
            }
            AgentEvent::Compacted { .. } => self.compacted("Context compacted."),
            AgentEvent::CompactionFailed(_) => {
                self.compacted("Its context could not be compacted; it goes on with all of it.")
            }
            _ => {}
        }
    }

    /// More text or thinking, as it streams.
    fn stream(&mut self, thinking: bool, text: &str) {
        // Bare tags a reasoning model leaves in its text (the thinking arrives separately).
        let cleaned = text.replace("<think>", "").replace("</think>", "");
        let mut text = cleaned.as_str();
        if text.is_empty() {
            return;
        }
        if let Some(open) = self.open.as_mut().filter(|open| open.thinking == thinking) {
            let cut = if open.bytes > 2 * STRETCH || (open.bytes > STRETCH && open.at_line) {
                Some(0)
            } else if open.bytes + text.len() > STRETCH {
                text.find('\n').map(|at| at + 1)
            } else {
                None
            };
            let (here, rest) = text.split_at(cut.unwrap_or(text.len()));
            let number = open.number;
            if !here.is_empty() {
                open.bytes += here.len();
                open.at_line = here.ends_with('\n');
                self.more(number, here);
            }
            if rest.is_empty() {
                return;
            }
            text = rest;
        } else {
            // Blank lines before the first word are no step of their own.
            text = text.trim_start_matches(['\n', '\r']);
            if text.trim().is_empty() {
                return;
            }
        }
        let step = if thinking {
            Step::Thinking {
                text: text.into(),
                ms: None,
            }
        } else {
            Step::Text { text: text.into() }
        };
        let number = self.step(step);
        self.open = Some(Stretch {
            number,
            thinking,
            bytes: text.len(),
            at_line: text.ends_with('\n'),
            started: Instant::now(),
        });
    }

    /// Adds to a step's text, in the batch's last change when that is the same step's.
    fn more(&mut self, number: u64, more: &str) {
        if let Some((last, change)) = self.pending.last_mut()
            && *last == number
            && let Change::Open(Step::Text { text } | Step::Thinking { text, .. })
            | Change::More(text) = change
        {
            text.push_str(more);
            return;
        }
        self.pending.push((number, Change::More(more.into())));
    }

    /// Only the newest output counts: it takes the place of one that did not go out yet.
    fn progress(&mut self, number: u64, tail: String) {
        let waiting = self.pending.iter_mut().find_map(|(n, change)| match change {
            Change::Progress(waiting) if *n == number => Some(waiting),
            _ => None,
        });
        match waiting {
            Some(waiting) => *waiting = tail,
            None => self.pending.push((number, Change::Progress(tail))),
        }
    }

    /// A new step; what was being written ends.
    fn step(&mut self, step: Step) -> u64 {
        self.close();
        let number = self.next;
        self.next += 1;
        self.pending.push((number, Change::Open(step)));
        number
    }

    fn close(&mut self) {
        if let Some(open) = self.open.take()
            && open.thinking
        {
            let took = open.started.elapsed().as_millis() as u64;
            self.pending.push((open.number, Change::Thought(took)));
        }
    }

    /// A request that failed in its thinking is made again from the start, and thinks again.
    fn drop_thinking(&mut self) {
        let Some(number) = self.next.checked_sub(1) else {
            return;
        };
        // Told already, or still in this batch.
        let thinking = self
            .pending
            .iter()
            .rev()
            .find_map(|(n, change)| match change {
                Change::Open(step) if *n == number => Some(matches!(step, Step::Thinking { .. })),
                _ => None,
            })
            .unwrap_or_else(|| {
                matches!(self.log.lock().step(number), Some(Step::Thinking { .. }))
            });
        if thinking {
            self.pending.push((number, Change::Drop));
            self.next = number;
        }
    }

    fn compacted(&mut self, text: &str) {
        match self.compacting.take() {
            Some(number) => self.pending.push((number, Change::Note(text.into()))),
            None => {
                self.step(Step::Note { text: text.into() });
            }
        }
    }

    fn called(&mut self, request: &ToolRequest) {
        // Some providers name every call `call_0`: the turn makes such ids unique before it runs
        // them (`ops::ValidateToolCalls`), after this event went out; its results and output name
        // the new id.
        let mut call = request.id.clone();
        if !self.taken.insert(call.clone()) {
            call = (2..)
                .map(|n| format!("{}_{n}", request.id))
                .find(|id| !self.taken.contains(id))
                .expect("an unused id");
            self.taken.insert(call.clone());
        }
        let (name, args) = match &request.tool_call {
            Ok(call) => (
                call.name.to_string(),
                Value::Object(call.arguments.clone().unwrap_or_default()),
            ),
            Err(_) => ("invalid tool call".to_string(), Value::Null),
        };
        let kept = shorten(args.clone(), &mut { WHOLE });
        let number = self.step(Step::Tool(ToolStep {
            call: call.clone(),
            name,
            cut: kept != args,
            args: kept,
            ..ToolStep::default()
        }));
        self.unanswered.push(Unanswered {
            number,
            call,
            started: Instant::now(),
        });
    }

    fn answered(&mut self, response: &ToolResponse) {
        // The oldest that waits, for an id no call had.
        let at = self
            .unanswered
            .iter()
            .position(|t| t.call == response.id)
            .or_else(|| (!self.unanswered.is_empty()).then_some(0));
        let Some(at) = at else {
            return;
        };
        let tool = self.unanswered.remove(at);
        let (text, is_error) = result_text(response);
        // Output that did not go out yet is part of the result.
        self.pending.retain(
            |(n, change)| !(*n == tool.number && matches!(change, Change::Progress(_))),
        );
        self.pending.push((
            tool.number,
            Change::Result {
                text: shorten_result(&text),
                is_error,
                ms: tool.started.elapsed().as_millis() as u64,
            },
        ));
    }
}

/// The child's run was dropped with its parent's call (the turn's Stop): the log says it was
/// stopped, and is written once more. [`Recorder::finish`] has nothing left for this to do.
impl Drop for Recorder {
    fn drop(&mut self) {
        self.flush();
        let stopped = self
            .log
            .lock()
            .finish(SubagentState::Interrupted, String::new(), now_ms());
        if !stopped {
            return;
        }
        let (file, log) = (self.file.clone(), self.log.clone());
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn_blocking(move || file.write(&log, false));
            }
            Err(_) => file.write(&log, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
    use serde_json::json;
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;

    struct Rig {
        recorder: Recorder,
        log: Arc<Mutex<SubagentLog>>,
        events: mpsc::UnboundedReceiver<AgentEvent>,
        dir: athena_testdir::TestDir,
    }

    fn rig() -> Rig {
        let dir = athena_testdir::tempdir().unwrap();
        let (tx, events) = mpsc::unbounded_channel();
        let log = Arc::new(Mutex::new(SubagentLog {
            call: "c1".into(),
            index: 1,
            id: "sa-1".into(),
            goal: "look".into(),
            started_ms: now_ms(),
            ..SubagentLog::default()
        }));
        let recorder = Recorder::start(
            dir.path(),
            "ses_1",
            log.clone(),
            Emitter::new(tx, CancellationToken::new()),
            None,
        );
        Rig {
            recorder,
            log,
            events,
            dir,
        }
    }

    impl Rig {
        fn said(&mut self, text: &str) {
            self.recorder
                .event(&AgentEvent::Message(Message::assistant().with_text(text)));
        }

        fn thought(&mut self, text: &str) {
            self.recorder.event(&AgentEvent::Message(
                Message::assistant().with_thinking(text, ""),
            ));
        }

        fn calls(&mut self, id: &str, name: &'static str, args: Value) {
            let call = CallToolRequestParams::new(name)
                .with_arguments(args.as_object().cloned().unwrap_or_default());
            self.recorder.event(&AgentEvent::Message(
                Message::assistant().with_tool_request(id, Ok(call)),
            ));
        }

        fn result(&mut self, id: &str, text: &str) {
            self.recorder
                .event(&AgentEvent::Message(Message::user().with_tool_response(
                    id,
                    Ok(CallToolResult::success(vec![ContentBlock::text(text)])),
                )));
        }

        fn output(&mut self, id: &str, text: &str) {
            self.recorder.event(&AgentEvent::ToolProgress {
                tool_call_id: id.into(),
                name: "terminal".into(),
                progress: 0.,
                message: text.into(),
            });
        }

        /// The batches that went out since the last look.
        fn batches(&mut self) -> Vec<Arc<SubagentSteps>> {
            std::iter::from_fn(|| self.events.try_recv().ok())
                .filter_map(|event| match event {
                    AgentEvent::SubagentSteps(batch) => Some(batch),
                    _ => None,
                })
                .collect()
        }
    }

    fn texts(log: &SubagentLog) -> Vec<String> {
        log.steps
            .iter()
            .map(|step| match step {
                Step::Text { text } => format!("text {text}"),
                Step::Thinking { text, ms } => format!("thinking {text} {}", ms.is_some()),
                Step::Tool(tool) => format!(
                    "tool {} {} {}",
                    tool.call,
                    tool.name,
                    tool.result.as_deref().unwrap_or("-")
                ),
                Step::Said { text, .. } => format!("said {text}"),
                Step::Note { text } => format!("note {text}"),
            })
            .collect()
    }

    /// A stream becomes one batch per flush, with one change per step it touched, and whoever
    /// folds the batches has the recorder's own log.
    #[tokio::test]
    async fn a_stream_goes_out_in_batches_and_reads_as_steps() {
        let mut rig = rig();
        rig.thought("\n");
        for word in ["Where ", "is ", "it?"] {
            rig.thought(word);
        }
        rig.said("<think>");
        rig.said("\n\nLet me");
        rig.said(" look.");
        rig.calls("call_0", "terminal", json!({"command": "ls"}));
        for n in 0..50 {
            rig.output("call_0", &format!("line {n}"));
        }
        assert!(rig.batches().is_empty(), "nothing before the flush");
        rig.recorder.flush();
        let first = rig.batches();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].seq, 1);
        let kinds: Vec<u64> = first[0].changes.iter().map(|(n, _)| *n).collect();
        assert_eq!(kinds, [0, 0, 1, 2, 2], "{:?}", first[0].changes);
        assert_eq!(
            first[0].changes.last().unwrap().1,
            Change::Progress("line 49".into())
        );
        rig.recorder.flush();
        assert!(rig.batches().is_empty(), "nothing new, nothing sent");

        // The same id again: the turn's own new name for it, which its result then has.
        rig.result("call_0", "a.rs");
        rig.calls("call_0", "terminal", json!({"command": "ls src"}));
        rig.output("call_0_2", "b");
        rig.result("call_0_2", "b.rs");
        rig.said("Found it.");
        rig.recorder.flush();
        let second = rig.batches();
        assert!(
            !second[0]
                .changes
                .iter()
                .any(|(_, c)| matches!(c, Change::Progress(_))),
            "the output is in the result"
        );
        let mut twin = SubagentLog {
            seq: 0,
            steps: Default::default(),
            tools: 0,
            ..rig.log.lock().clone()
        };
        for batch in first.iter().chain(&second) {
            assert_eq!(twin.apply(batch), Applied::Yes);
        }
        assert_eq!(twin, *rig.log.lock());
        assert_eq!(
            texts(&twin),
            [
                "thinking Where is it? true",
                "text Let me look.",
                "tool call_0 terminal a.rs",
                "tool call_0_2 terminal b.rs",
                "text Found it.",
            ]
        );
        assert_eq!(twin.tools, 2);
    }

    /// Results in any order find their calls; one with an id nobody had goes to the call that
    /// waits longest; one too many is let go.
    #[tokio::test]
    async fn results_find_their_calls() {
        let mut rig = rig();
        rig.calls("a", "read_file", json!({}));
        rig.calls("b", "read_file", json!({}));
        rig.calls("c", "read_file", json!({}));
        rig.result("c", "3");
        rig.result("odd", "1");
        rig.result("b", "2");
        rig.result("b", "again");
        rig.recorder.flush();
        assert_eq!(
            texts(&rig.log.lock()),
            [
                "tool a read_file 1",
                "tool b read_file 2",
                "tool c read_file 3"
            ]
        );
    }

    #[tokio::test]
    async fn the_users_messages_retries_and_compactions_are_steps() {
        let mut rig = rig();
        // The user's words are shown; the marked form is the model's.
        rig.recorder.event(&AgentEvent::Message(
            Message::user()
                .with_text("look in docs")
                .with_visibility(true, false),
        ));
        rig.recorder.event(&AgentEvent::Message(
            Message::user()
                .with_text("[marker] look in docs")
                .with_visibility(false, true),
        ));
        // Thinking that a broken request lost is thought again; text that came stays.
        rig.thought("half a thou");
        let waiting = |dropped_thinking| {
            AgentEvent::Retry(RetryEvent::Waiting {
                error: "gone".into(),
                attempt: 1,
                of: 3,
                wait: Duration::from_secs(1),
                dropped_thinking,
            })
        };
        rig.recorder.event(&waiting(true));
        rig.thought("a thought");
        rig.recorder.flush();
        rig.recorder.event(&waiting(true));
        rig.thought("another thought");
        rig.said("so");
        rig.recorder.event(&waiting(true));
        rig.said(" on");
        rig.recorder.event(&AgentEvent::Compacting);
        rig.recorder.flush();
        rig.recorder.event(&AgentEvent::Compacted { tokens: 9 });
        rig.recorder.event(&AgentEvent::CompactionFailed(None));
        rig.recorder.unread("and the tests");
        rig.recorder.flush();
        assert_eq!(
            texts(&rig.log.lock()),
            [
                "said look in docs",
                "thinking another thought true",
                "text so on",
                "note Context compacted.",
                "note Its context could not be compacted; it goes on with all of it.",
                "said and the tests",
                "note It ended before it read this message.",
            ]
        );
    }

    /// A reply of megabytes: steps end at a line, the newest are kept.
    #[tokio::test]
    async fn a_very_long_text_is_cut_into_steps() {
        let mut rig = rig();
        let line = format!("{}\n", "word ".repeat(200));
        for _ in 0..600 {
            rig.said(&line);
        }
        rig.recorder.flush();
        // And one without a single line break.
        for _ in 0..200 {
            rig.said(&"x".repeat(1_000));
        }
        rig.recorder.flush();
        let log = rig.log.lock();
        assert!(log.first > 0 && log.steps.len() > 1);
        let bytes: usize = log
            .steps
            .iter()
            .map(|s| match s {
                Step::Text { text } => {
                    assert!(text.len() <= 2 * STRETCH + 1_100, "{}", text.len());
                    text.len()
                }
                _ => 0,
            })
            .sum();
        assert!(bytes <= MAX_BYTES, "{bytes}");
        assert!(matches!(log.steps.back(), Some(Step::Text { text }) if text.ends_with('x')));
    }

    #[test]
    fn long_arguments_and_results_are_shortened_inside_their_json() {
        let short = r#"{"output":"ok"}"#;
        assert_eq!(shorten_result(short), short);
        let output = format!("start {} end", "é".repeat(50_000));
        let result = format!(
            "{}\n\nNote: untrusted.",
            json!({"output": output, "exit_code": 1})
        );
        let kept = shorten_result(&result);
        assert!(kept.ends_with("}\n\nNote: untrusted."), "{kept}");
        let json: Value = serde_json::from_str(kept.split("\n\nNote").next().unwrap()).unwrap();
        assert_eq!(json["exit_code"], 1);
        let text = json["output"].as_str().unwrap();
        assert!(text.starts_with("start é") && text.ends_with("é end"));
        assert!(text.contains("characters left out"), "{text}");
        assert!(text.chars().count() < PIECE + 100);

        // Many matches: a list says how many it lost, and no key is lost.
        let matches: Vec<Value> = (0..5_000)
            .map(|n| json!({"path": format!("src/{n}.rs"), "line": n, "text": "x".repeat(40)}))
            .collect();
        let kept = shorten_result(&json!({"matches": matches, "zcount": 5_000}).to_string());
        assert!(kept.len() < 8 * WHOLE, "{}", kept.len());
        let json: Value = serde_json::from_str(&kept).unwrap();
        assert_eq!(json["zcount"], 5_000);
        let list = json["matches"].as_array().unwrap();
        assert!(list.last().unwrap().as_str().unwrap().contains("more left out"));

        // Plain text, and a tail.
        let plain = shorten_result(&"a".repeat(20_000));
        assert!(plain.contains("[... 12000 characters left out ...]"));
        let tail = newest(&format!("{}end", "é".repeat(20_000)));
        assert!(tail.ends_with("end") && tail.chars().count() == PIECE);
    }

    /// A call says whether its arguments are whole: the user may be asked to allow what it writes.
    #[tokio::test]
    async fn a_call_says_when_its_arguments_were_cut() {
        let mut rig = rig();
        let lines = |n: usize| "a line of text\n".repeat(n);
        rig.calls("a", "write_file", json!({"path": "a.txt", "content": lines(20)}));
        rig.calls("b", "write_file", json!({"path": "b.txt", "content": lines(2_000)}));
        rig.recorder.flush();
        let log = rig.log.lock();
        let cuts: Vec<bool> = log
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Tool(tool) => Some(tool.cut),
                _ => None,
            })
            .collect();
        assert_eq!(cuts, [false, true]);
    }

    #[tokio::test]
    async fn the_file_follows_the_child_to_its_end() {
        let mut rig = rig();
        let data = rig.dir.path().to_path_buf();
        rig.recorder.saving.take().unwrap().await.unwrap();
        let read = |data: &Path| read(data, "ses_1", "c1", 1);
        // The app died here: what there is, as stopped.
        let kept = read(&data).unwrap();
        assert_eq!(kept.goal, "look");
        assert_eq!(kept.state, SubagentState::Interrupted);
        rig.said("hello");
        rig.recorder.save_if_behind();
        assert!(rig.recorder.saving.is_none(), "nothing told, nothing to save");
        rig.recorder.flush();
        rig.recorder.save_if_behind();
        rig.recorder.saving.take().unwrap().await.unwrap();
        assert_eq!(texts(&read(&data).unwrap()), ["text hello"]);
        rig.said(" world");
        rig.recorder
            .finish(SubagentState::Completed, "hello world".into())
            .await;
        let kept = read(&data).unwrap();
        assert_eq!(kept, *rig.log.lock());
        assert_eq!(texts(&kept), ["text hello world"]);
        assert_eq!(kept.state, SubagentState::Completed);
        assert!(kept.ended_ms.is_some());
        // Another task, another call and another thread have none.
        assert_eq!(super::read(&data, "ses_1", "c1", 0), None);
        assert_eq!(super::read(&data, "ses_1", "C1", 1), None);
        assert_eq!(super::read(&data, "ses_2", "c1", 1), None);
        // No half-written file stays.
        let names = files(&folder(&data, "ses_1"));
        assert_eq!(names.len(), 1, "{names:?}");
        // A file that does not read is no log.
        std::fs::write(&names[0].0, "{\"call\":").unwrap();
        assert_eq!(read(&data), None);
    }

    /// The parent's Stop drops the child's run: what it said last is in the file, as stopped.
    #[test]
    fn a_dropped_recorder_writes_its_child_down_as_stopped() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .build()
            .unwrap();
        let (data, log) = runtime.block_on(async {
            let mut rig = rig();
            rig.recorder.saving.take().unwrap().await.unwrap();
            rig.said("so far");
            let Rig {
                recorder, log, dir, ..
            } = rig;
            drop(recorder);
            (dir, log)
        });
        // The write is on a blocking thread; a file that has an end is the last one.
        let path = file(data.path(), "ses_1", "c1", 1);
        let written = (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            std::fs::read_to_string(&path).is_ok_and(|text| text.contains("ended_ms"))
        });
        assert!(written);
        drop(runtime);
        let kept = read(data.path(), "ses_1", "c1", 1).unwrap();
        assert_eq!(kept.state, SubagentState::Interrupted);
        assert_eq!(texts(&kept), ["text so far"]);
        assert_eq!(kept, *log.lock());
    }

    /// A thread deleted while its child ran: the child's end does not bring the folder back.
    #[tokio::test]
    async fn a_deleted_threads_child_leaves_no_file() {
        let mut rig = rig();
        let data = rig.dir.path().to_path_buf();
        rig.recorder.saving.take().unwrap().await.unwrap();
        forget(&data, "ses_1");
        forget(&data, "ses_1");
        rig.said("still here");
        rig.recorder
            .finish(SubagentState::Completed, "done".into())
            .await;
        assert!(!folder(&data, "ses_1").exists());
    }

    /// A cut while the child's last write is still to come: its file does not come back.
    #[tokio::test]
    async fn a_cut_calls_child_leaves_no_file() {
        let mut rig = rig();
        let data = rig.dir.path().to_path_buf();
        rig.recorder.saving.take().unwrap().await.unwrap();
        prune(&data, "ses_1", &[]);
        rig.said("still here");
        rig.recorder
            .finish(SubagentState::Interrupted, String::new())
            .await;
        assert!(files(&folder(&data, "ses_1")).is_empty());
    }

    /// Removed while a write was on its way: the write does not bring it back.
    #[test]
    fn a_file_that_a_cut_took_stays_away() {
        let dir = athena_testdir::tempdir().unwrap();
        let path = dir.path().join("c1.0.chat.json");
        save(&path, &"one", false).unwrap();
        save(&path, &"two", true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\"two\"");
        std::fs::remove_file(&path).unwrap();
        save(&path, &"three", true).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_cut_removes_its_calls_logs_and_a_branch_takes_the_ones_it_keeps() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = dir.path();
        let odd = "call:1/..\\x";
        for (call, index) in [("a", 0), ("a", 1), ("b", 0), (odd, 0)] {
            let path = file(data, "ses_1", call, index);
            assert_eq!(path.parent(), Some(folder(data, "ses_1").as_path()));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            save(
                &path,
                &SubagentLog {
                    call: call.into(),
                    index,
                    ..SubagentLog::default()
                },
                false,
            )
            .unwrap();
        }
        let conversation = |calls: &[&str]| -> Vec<Message> {
            calls
                .iter()
                .map(|call| {
                    Message::assistant()
                        .with_tool_request(*call, Ok(CallToolRequestParams::new("delegate_task")))
                })
                .collect()
        };
        copy(data, "ses_1", "ses_2", &conversation(&["a", "z"]));
        copy(data, "ses_1", "ses_3", &conversation(&["z"]));
        assert!(!folder(data, "ses_3").exists());
        let there = |session: &str| {
            [("a", 0), ("a", 1), ("b", 0), (odd, 0)]
                .map(|(call, index)| read(data, session, call, index).is_some())
        };
        assert_eq!(there("ses_2"), [true, true, false, false]);
        // The models the thread's tool names go along, and no cut removes them or its agents.
        write_models(data, "ses_1", "a/b");
        write_agents(data, "ses_1", "a (Does a)");
        set_titles(data, "ses_1", true);
        set_background(data, "ses_1", true);
        copy(data, "ses_1", "ses_4", &conversation(&["z"]));
        assert_eq!(read_models(data, "ses_4").as_deref(), Some("a/b"));
        prune(data, "ses_1", &conversation(&["b", odd]));
        assert_eq!(there("ses_1"), [false, false, true, true]);
        prune(data, "ses_1", &[]);
        assert_eq!(there("ses_1"), [false; 4]);
        assert_eq!(read_models(data, "ses_1").as_deref(), Some("a/b"));
        assert_eq!(read_agents(data, "ses_1").as_deref(), Some("a (Does a)"));
        assert!(has_titles(data, "ses_1") && !has_titles(data, "ses_4"));
        assert!(has_background(data, "ses_1") && !has_background(data, "ses_4"));
        set_titles(data, "ses_1", false);
        assert!(!has_titles(data, "ses_1"));
        prune(data, "never was", &[]);
        assert_eq!(there("ses_2"), [true, true, false, false]);
    }
}
