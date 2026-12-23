//! OpenCode (CP11.20), the third source of Import threads. Its storage format is internal and has
//! changed, so it is read tolerantly from what its published source says (read 2026-12-23,
//! `github.com/anomalyco/opencode`: tags `v2.6.7` and `v1.19.6`, and `v1.3.0` for the JSON
//! files). Nothing was tried on a database OpenCode itself wrote.
//!
//! Four forms are read:
//!
//! - `opencode.db` of OpenCode 1: the tables `session`, `message` and `part`, the last two with
//!   JSON bodies (`db.rs`, `v1.rs`).
//! - `opencode.db` of OpenCode 2: `session_v2`, `session_message` and `session_part`. Version 2
//!   writes into the same file and leaves version 1's tables there as they were, so its own are
//!   read when they hold threads, else version 1's (`db.rs`, `v2.rs`).
//! - The `storage` folder of JSON files that came before the database (`files.rs`).
//! - The file `opencode export` (`opencode session export` in 2) writes (`files.rs`): the way in
//!   when a later version keeps its threads some other way, which the messages here say.
//!
//! Decisions a reader would question:
//!
//! - What OpenCode had compacted stays in the thread for the reader and is kept from the model,
//!   which gets the summary as OpenCode's own next request would have. The other two sources
//!   leave such messages out altogether; OpenCode still shows them, so here they stay.
//! - What was reverted (undone, not yet cleared) is left out, as OpenCode hides it.
//! - The output of a tool call that OpenCode pruned from its own context is kept: it is part of
//!   the thread, and Athena compresses a long history itself.
//! - A thread with a parent is a subagent's. A forked thread has no parent.
//! - Pictures kept outside the database (OpenCode 2's blob store) are named, not read.
//! - A part or message of a kind that is not known is left out and counted; the ones that are
//!   only OpenCode's bookkeeping (steps, snapshots, patches, model switches) are not counted.
//!
//! Ours.

mod db;
mod files;
mod v1;
mod v2;

use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use athena_llm::conversation::message::{Message, MessageContent};
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use serde_json::{Map, Value, json};

use super::sources::Attachment;
use super::sqlite::number_ms;
use super::{Found, Importer, Places, Source, SourceInfo, Thread};

const INFO: SourceInfo = SourceInfo {
    id: "opencode",
    name: "OpenCode",
    wants: "its opencode.db, the folder that holds it, or a file written by opencode export",
};

/// What to do when a form cannot be read.
const EXPORT_HINT: &str = "Export the thread with `opencode export <id>` (`opencode session \
                           export <id>` in OpenCode 2), save what it prints to a .json file, and \
                           pick that file.";

/// A thread with more stored text than this (in bytes) is not read: it is held in memory whole.
const MAX_THREAD: u64 = 500_000_000;

/// Refuses a thread of `size` bytes when that is too much.
fn fits(size: u64) -> Result<()> {
    if size > MAX_THREAD {
        bail!("It is too large to import ({} MB).", size / 1_000_000);
    }
    Ok(())
}

/// How a database file starts (SQLite's file format).
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

pub(super) struct OpenCode;

impl Source for OpenCode {
    fn info(&self) -> SourceInfo {
        INFO
    }

    fn usual(&self, places: &Places) -> Vec<PathBuf> {
        let data = [
            places.data_home.clone(),
            places.home.as_ref().map(|h| h.join(".local").join("share")),
        ];
        let mut found: Vec<PathBuf> = Vec::new();
        for folder in data.into_iter().flatten().map(|d| d.join("opencode")) {
            let mut here = databases(&folder);
            // The JSON files stay behind once they are moved into the database: they are offered
            // only where there is none.
            if here.is_empty() && folder.join("storage").join("session").is_dir() {
                here.push(folder.join("storage"));
            }
            for path in here {
                if !found.contains(&path) {
                    found.push(path);
                }
            }
        }
        found
    }

    fn open(&self, picked: &Path, work: &Path) -> Result<Box<dyn Importer>> {
        if picked.is_dir() {
            if let Some(db) = databases(picked).first() {
                return db::open(db, work);
            }
            for storage in [picked.join("storage"), picked.to_path_buf()] {
                if storage.join("session").is_dir() {
                    return files::storage(&storage);
                }
            }
            bail!(
                "There is no opencode.db and no storage folder in {}.",
                picked.display()
            );
        }
        match start_of(picked)? {
            Start::Database => db::open(picked, work),
            Start::Json => files::export(picked),
            Start::Other => bail!(
                "{} is neither OpenCode's database nor a file written by its export. {EXPORT_HINT}",
                picked.display()
            ),
        }
    }
}

/// `opencode.db` and the databases of other release channels (`opencode-<channel>.db`) in
/// `folder`, `opencode.db` first.
fn databases(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(bool, String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ours =
                name == "opencode.db" || (name.starts_with("opencode-") && name.ends_with(".db"));
            (ours && e.path().is_file()).then(|| (name != "opencode.db", name, e.path()))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, _, path)| path).collect()
}

enum Start {
    Database,
    Json,
    Other,
}

/// What a picked file is, by how it starts.
fn start_of(path: &Path) -> Result<Start> {
    if !path.is_file() {
        bail!("{} is not a file.", path.display());
    }
    let mut start = [0; 64];
    let mut file =
        std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut read = 0;
    while read < start.len() {
        match file.read(&mut start[read..])? {
            0 => break,
            n => read += n,
        }
    }
    let start = &start[..read];
    if start.starts_with(SQLITE_MAGIC) {
        return Ok(Start::Database);
    }
    // A JSON object, after a byte order mark in any of the encodings a shell writes.
    let first = files::decoded(start)
        .chars()
        .find(|c| !c.is_whitespace() && *c != '\u{feff}');
    Ok(if first == Some('{') {
        Start::Json
    } else {
        Start::Other
    })
}

// --- What both versions share ---------------------------------------------------------------------

/// What is known of a thread besides its messages, from a row or a JSON body.
struct Facts {
    title: Option<String>,
    folder: Option<String>,
    created_ms: i64,
    updated_ms: i64,
    archived: bool,
    subagent: bool,
    provider: Option<String>,
    model: Option<String>,
    /// `{messageID, partID}` of what was undone, else null.
    revert: Value,
}

impl Facts {
    /// Of the `info` of an export or a thread's file (versions 1 and 2).
    fn of_info(info: &Value) -> Self {
        let directory = info["directory"]
            .as_str()
            .or_else(|| info["location"]["directory"].as_str());
        let (provider, model) = model_of(&info["model"]);
        Self {
            title: info["title"].as_str().map(str::to_string),
            folder: directory.and_then(folder),
            created_ms: value_ms(&info["time"]["created"]),
            updated_ms: value_ms(&info["time"]["updated"]),
            archived: value_ms(&info["time"]["archived"]) > 0,
            subagent: !string(&info["parentID"]).is_empty(),
            provider,
            model,
            revert: info["revert"].clone(),
        }
    }

    /// The thread as the list shows it. `last_ms`: the last message's time; `first`: the first
    /// thing typed, asked only of a thread without a title of its own.
    fn found(
        &self,
        id: &str,
        messages: usize,
        last_ms: i64,
        first: impl FnOnce() -> Option<String>,
    ) -> Found {
        Found {
            id: id.to_string(),
            title: named_title(self.title.clone())
                .or_else(first)
                .unwrap_or_default(),
            created_ms: self.created_ms,
            updated_ms: self.created_ms.max(self.updated_ms).max(last_ms),
            messages,
            folder: self.folder.clone(),
            archived: self.archived,
            subagent: self.subagent,
        }
    }

    /// The thread without its messages.
    fn thread(&self) -> Thread {
        Thread {
            title: named_title(self.title.clone()),
            created_ms: self.created_ms,
            updated_ms: self.created_ms.max(self.updated_ms),
            folder: self.folder.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            ..Default::default()
        }
    }
}

/// The first thing typed in a version 1 message's parts.
fn typed_words(parts: &[Value]) -> Option<String> {
    parts
        .iter()
        .filter(|p| p["type"] == "text" && p["synthetic"] != true && p["ignored"] != true)
        .map(|p| string(&p["text"]))
        .find(|t| !t.trim().is_empty())
        .map(|t| t.chars().take(200).collect())
}

/// A time in a JSON body as milliseconds: a number (seconds or milliseconds) or an RFC 3339
/// date; 0 when it says neither.
fn value_ms(value: &Value) -> i64 {
    match value {
        Value::Number(n) => number_ms(n.as_f64().unwrap_or(0.)),
        Value::String(text) => {
            chrono::DateTime::parse_from_rfc3339(text).map_or(0, |d| d.timestamp_millis())
        }
        _ => 0,
    }
}

/// A string of a JSON body; empty when it is not there.
fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The title, unless it is the one OpenCode gives a thread it has not named.
fn named_title(title: Option<String>) -> Option<String> {
    title.filter(|title| {
        let unnamed = ["New session - ", "Child session - "]
            .iter()
            .filter_map(|prefix| title.strip_prefix(prefix))
            .any(|rest| rest.len() > 10 && rest.chars().take(4).all(|c| c.is_ascii_digit()));
        !unnamed && !title.trim().is_empty()
    })
}

/// The folder a thread ran in, with Windows separators where it is a drive's path (version 2
/// stores forward slashes).
fn folder(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    let drive = path.as_bytes().get(1) == Some(&b':') && path.as_bytes()[0].is_ascii_alphabetic();
    Some(if drive {
        path.replace('/', "\\")
    } else {
        path.to_string()
    })
}

/// `{"id" | "modelID", "providerID"}` as `(provider, model)`.
fn model_of(value: &Value) -> (Option<String>, Option<String>) {
    let take = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    (
        take(&value["providerID"]),
        take(&value["id"]).or_else(|| take(&value["modelID"])),
    )
}

/// A file that went with a message: an image a provider takes (`data:`), else a line that refers
/// to it or names it.
enum Attached {
    Image(String, String),
    Line(String),
}

/// `url`: a `data:`, `file:` or web address. `images`: whether the message can hold one.
fn attached(url: &str, name: &str, mime: &str, folder: Option<&str>, images: bool) -> Attached {
    if mime == "application/x-directory" {
        let name = if name.is_empty() { url } else { name };
        return Attached::Line(format!("[Attached folder: {name}]"));
    }
    // Kept in OpenCode 2's blob store: named.
    let url = if url.starts_with("media:") { "" } else { url };
    // A file's address is percent-encoded and can carry a line range after `?`.
    let source = url
        .starts_with("file:")
        .then(|| url::Url::parse(url).ok())
        .flatten()
        .and_then(|mut address| {
            address.set_query(None);
            address.to_file_path().ok()
        })
        .map_or_else(|| url.to_string(), |path| path.display().to_string());
    let file = Attachment {
        source,
        name: name.to_string(),
        image: mime.starts_with("image/"),
    };
    match file.data_image() {
        Some((data, mime)) if images => Attached::Image(data, mime),
        _ => Attached::Line(file.named(folder)),
    }
}

/// What a user's message holds: what the reader sees, what the model gets, and pictures.
#[derive(Default)]
struct Said {
    shown: Vec<String>,
    sent: Vec<String>,
    images: Vec<(String, String)>,
}

impl Said {
    /// Both the reader and the model.
    fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.shown.push(text.clone());
        self.sent.push(text);
    }

    fn attach(&mut self, attached: Attached) {
        match attached {
            Attached::Image(data, mime) => self.images.push((data, mime)),
            Attached::Line(line) => self.say(line),
        }
    }

    /// The message: seen by both unless one of them gets nothing of it. Where they get different
    /// text, the reader's is kept beside it (as for an expanded `@` reference).
    fn message(self, created: i64) -> Option<Message> {
        let joined = |lines: &[String]| {
            let lines: Vec<&str> = lines
                .iter()
                .map(String::as_str)
                .filter(|l| !l.is_empty())
                .collect();
            lines.join("\n")
        };
        let (shown, sent) = (joined(&self.shown), joined(&self.sent));
        if shown.is_empty() && sent.is_empty() && self.images.is_empty() {
            return None;
        }
        let mut message = Message::user();
        message.created = created;
        let reader = !shown.is_empty() || !self.images.is_empty();
        let model = !sent.is_empty() || !self.images.is_empty();
        let text = if model { &sent } else { &shown };
        if !text.is_empty() {
            message = message.with_text(text.clone());
        }
        for (data, mime) in self.images {
            message = message.with_image(data, mime);
        }
        if reader && model && shown != sent {
            message.metadata.set_operation_note(
                athena_tools::references::NOTE,
                "typed",
                shown.into(),
            );
        }
        Some(message.with_visibility(reader, model))
    }
}

/// One reply of the assistant being put together: its words and calls, then their results. A new
/// step (or words after a result) starts another.
struct Reply {
    created: i64,
    said: Vec<MessageContent>,
    results: Vec<MessageContent>,
    done: Vec<Message>,
}

impl Reply {
    fn new(created: i64) -> Self {
        Self {
            created,
            said: Vec::new(),
            results: Vec::new(),
            done: Vec::new(),
        }
    }

    /// Ends the step so far.
    fn step(&mut self) {
        let parts = [
            (Message::assistant(), std::mem::take(&mut self.said)),
            (Message::user(), std::mem::take(&mut self.results)),
        ];
        for (mut message, content) in parts {
            if !content.is_empty() {
                message.content = content;
                message.created = self.created;
                self.done.push(message);
            }
        }
    }

    /// Words that come after a result belong to the next step.
    fn answered(&mut self) {
        if !self.results.is_empty() {
            self.step();
        }
    }

    fn text(&mut self, text: &str) {
        if !text.is_empty() {
            self.answered();
            self.said.push(MessageContent::text(text));
        }
    }

    fn thinking(&mut self, text: &str) {
        if !text.is_empty() {
            self.answered();
            self.said.push(MessageContent::thinking(text, ""));
        }
    }

    /// A tool call, and its result when one was recorded (`(text, failed)`).
    fn call(&mut self, id: &str, name: &str, input: &Value, result: Option<(String, bool)>) {
        let arguments: Map<String, Value> = match input {
            Value::Object(o) => o.clone(),
            Value::String(text) if text.trim().is_empty() => Map::new(),
            // A call stopped while it was being written.
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(Value::Object(o)) => o,
                _ => Map::from_iter([("arguments".to_string(), json!(text))]),
            },
            _ => Map::new(),
        };
        let call = CallToolRequestParams::new(name.to_string()).with_arguments(arguments);
        self.said.push(MessageContent::tool_request(id, Ok(call)));
        if let Some((text, failed)) = result {
            let content = vec![ContentBlock::text(text)];
            let result = if failed {
                CallToolResult::error(content)
            } else {
                CallToolResult::success(content)
            };
            self.results
                .push(MessageContent::tool_response(id, Ok(result)));
        }
    }

    /// The messages, in order. `model`: false for a reply OpenCode itself left out of its context.
    fn finish(mut self, model: bool) -> Vec<Message> {
        self.step();
        if !model {
            return self.done.into_iter().map(hidden).collect();
        }
        self.done
    }
}

/// The message kept from the model.
fn hidden(message: Message) -> Message {
    let reader = message.is_user_visible();
    message.with_visibility(reader, false)
}

/// Where OpenCode's context starts after a compaction: what takes its place in the thread. The
/// reader gets a line, the model the question and the summary OpenCode itself sends.
fn summary(text: &str, created: i64) -> [Message; 3] {
    let mut note = Message::assistant()
        .with_text(format!(
            "*{} had compressed the earlier part of this thread. The model gets its summary in \
             its place.*",
            INFO.name
        ))
        .with_visibility(true, false);
    let mut asked = Message::user()
        .with_text("What did we do so far?")
        .with_visibility(false, true);
    let mut answer = Message::assistant()
        .with_text(text)
        .with_visibility(false, true);
    for message in [&mut note, &mut asked, &mut answer] {
        message.created = created;
    }
    [note, asked, answer]
}

/// Adds a converted message's parts to the thread, all kept from the model when `before` the
/// compaction; a message neither would see is dropped.
fn push(thread: &mut Thread, messages: impl IntoIterator<Item = Message>, before: bool) {
    for mut message in messages {
        if before {
            message = hidden(message);
        }
        if message.is_user_visible() || message.is_agent_visible() {
            thread.messages.push(message);
        }
    }
}

/// A thread of which nothing could be read is of a version this cannot read.
fn readable(thread: Thread) -> Result<Thread> {
    if thread.messages.is_empty() && thread.unreadable > 0 {
        bail!("Nothing in it could be read. {EXPORT_HINT}");
    }
    Ok(thread)
}
