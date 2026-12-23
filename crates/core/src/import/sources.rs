//! The apps threads are imported from: Hermes Agent, and hermes-rs, the Rust port of it that
//! Athena grew out of. The one module that names them (`scripts/check-names.allow`): the screen
//! reads the names from [`SourceInfo`].
//!
//! Hermes Agent keeps its threads in `state.db` (tables `sessions` and `messages`) in its home
//! folder (`HERMES_HOME`, else `%LOCALAPPDATA%\hermes`, else `~/.hermes`), and another for each
//! profile under `profiles/<name>/`. hermes-rs keeps `sessions.db`, with the tables of Athena's
//! own store, in `%APPDATA%\hermes-rs` (`hermes-rs-dev` for its development runs), and the
//! archived ones in `archived-sessions.json` beside it.
//!
//! What is read of Hermes Agent's tables, each column only when the table has it (they differ by
//! version): `sessions.id/title/cwd/started_at/ended_at/last_activity_at/model/
//! billing_provider/archived/parent_session_id/end_reason/source`, `messages.id/session_id/role/
//! content/tool_call_id/tool_calls/timestamp/reasoning/reasoning_content/active/compacted/
//! _compressed_summary`. These names are those of its published table definitions (2026-12). From
//! an older version, not checked again: a message's content is text, or a list of parts as JSON
//! (with or without the `\0json:` mark); tool calls are the Chat Completions array; times are
//! seconds; how a summary starts. hermes-rs's tables are taken to be Athena's own. A fact a
//! database has no column for is named above the list ([`Importer::missing`]).
//!
//! Decisions a reader would question:
//!
//! - A thread with a parent is a subagent's, except one that carries its parent on: compression
//!   (older versions), a branch and a reset end the parent, then start a thread that names it.
//!   Those are the user's own, and after a compression the newest part of the conversation.
//! - Rows that compression or a rewind took out of the model's context (`active = 0`,
//!   `compacted = 1`) are left out. The compression's summary stays, for the model only, with one
//!   line for the reader in its place.
//! - An image kept as data inside the message stays an image; a file it only points to stays a
//!   reference when it is still on this computer, else it is named. A network path is never
//!   looked at.
//!
//! Ours.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use athena_llm::conversation::message::{Message, MessageContent};
use base64::Engine as _;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, Role};
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::sqlite::{columns, flag, open_copy, optional, text, time_ms};
use super::{Found, Importer, Places, Source, SourceInfo, Thread};
use crate::project_data::is_local_path;

const AGENT: SourceInfo = SourceInfo {
    id: "agent",
    name: "Hermes Agent",
    wants: "its state.db, or the folder that holds it",
};
const PORT: SourceInfo = SourceInfo {
    id: "port",
    name: "hermes-rs",
    wants: "its sessions.db, or the folder that holds it",
};

/// A data image larger than this (base64 characters) is named instead of kept.
const MAX_IMAGE_CHARS: usize = 14_000_000;
/// The kinds of image a provider takes. One of another kind, or whose data does not decode, would
/// have every later request of the thread refused.
const IMAGE_KINDS: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
/// Why a thread ended when another carries it on (`sessions.end_reason`).
const CARRIED_ON: [&str; 8] = [
    "compression",
    "branched",
    "session_reset",
    "session_switch",
    "idle",
    "daily",
    "suspended",
    "resume_pending_expired",
];
/// How much of a web address an image's line keeps.
const MAX_URL_CHARS: usize = 500;

/// The home the other app's own environment variable names.
pub(super) fn named_by_environment() -> Option<PathBuf> {
    std::env::var_os("HERMES_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// `picked`, or the `name` inside it when it is a folder.
fn database(picked: &Path, name: &str) -> Result<PathBuf> {
    if !picked.is_dir() {
        return Ok(picked.to_path_buf());
    }
    let inside = picked.join(name);
    if !inside.is_file() {
        bail!("There is no {name} in {}.", picked.display());
    }
    Ok(inside)
}

/// Of `facts` (what is lost, and the columns that hold it), those `have` has no column for.
fn lacking(
    have: &HashSet<String>,
    facts: &[(&'static str, &[&str])],
) -> impl Iterator<Item = &'static str> {
    facts
        .iter()
        .filter(|(_, columns)| !columns.iter().any(|c| have.contains(*c)))
        .map(|(fact, _)| *fact)
        .collect::<Vec<_>>()
        .into_iter()
}

/// The mark of the content column when it holds parts as JSON.
const JSON_MARK: &str = "\u{0}json:";

// --- Hermes Agent -----------------------------------------------------------------------------

pub(super) struct Agent;

impl Source for Agent {
    fn info(&self) -> SourceInfo {
        AGENT
    }

    fn usual(&self, places: &Places) -> Vec<PathBuf> {
        let homes = [
            places.named.clone(),
            places.local.as_ref().map(|l| l.join("hermes")),
            places.home.as_ref().map(|h| h.join(".hermes")),
        ];
        let mut found: Vec<PathBuf> = Vec::new();
        let mut add = |db: PathBuf| {
            if db.is_file() && !found.contains(&db) {
                found.push(db);
            }
        };
        for home in homes.into_iter().flatten() {
            add(home.join("state.db"));
            let Ok(profiles) = std::fs::read_dir(home.join("profiles")) else {
                continue;
            };
            let mut profiles: Vec<PathBuf> = profiles
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| e.path())
                .collect();
            profiles.sort();
            for profile in profiles {
                add(profile.join("state.db"));
            }
        }
        found
    }

    fn open(&self, picked: &Path, work: &Path) -> Result<Box<dyn Importer>> {
        let db = database(picked, "state.db")?;
        let conn = open_copy(&db, work)?;
        let sessions = columns(&conn, "sessions")?;
        let messages = columns(&conn, "messages")?;
        if messages.contains("json") && !messages.contains("content") {
            bail!(
                "This looks like {}'s database: pick it as {}.",
                PORT.name,
                PORT.name
            );
        }
        if !sessions.contains("id")
            || !["session_id", "role", "content"]
                .iter()
                .all(|c| messages.contains(*c))
        {
            bail!("{} is not a database of {}.", db.display(), AGENT.name);
        }
        Ok(Box::new(AgentThreads {
            conn,
            sessions,
            messages,
        }))
    }
}

struct AgentThreads {
    conn: Connection,
    sessions: HashSet<String>,
    messages: HashSet<String>,
}

impl AgentThreads {
    /// The rows still in the model's context, as a condition to add (older versions have neither
    /// column).
    fn live(&self) -> String {
        let mut condition = String::new();
        if self.messages.contains("active") {
            condition.push_str(" AND COALESCE(active, 1) != 0");
        }
        if self.messages.contains("compacted") {
            condition.push_str(" AND COALESCE(compacted, 0) = 0");
        }
        condition
    }

    /// The order of a session's messages.
    fn order(&self) -> &'static str {
        if self.messages.contains("id") {
            "id"
        } else {
            "rowid"
        }
    }

    /// Session id → when it ended (0: not said), of the threads another one carried on.
    fn carried_on(&self) -> Result<HashMap<String, i64>> {
        if !self.sessions.contains("end_reason") {
            return Ok(HashMap::new());
        }
        let sql = format!(
            "SELECT id, end_reason, {} FROM sessions WHERE end_reason IS NOT NULL",
            optional(&self.sessions, "ended_at")
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([], |row| {
            Ok((text(row, 0)?, text(row, 1)?, time_ms(row, 2)?))
        })?;
        let mut ended = HashMap::new();
        for row in rows {
            if let (Some(id), Some(why), at) = row?
                && CARRIED_ON.contains(&why.as_str())
            {
                ended.insert(id, at);
            }
        }
        Ok(ended)
    }

    /// Session id → the first thing the user typed.
    fn first_words(&self) -> Result<HashMap<String, String>> {
        let summary = if self.messages.contains("_compressed_summary") {
            " AND COALESCE(_compressed_summary, 0) = 0"
        } else {
            ""
        };
        let sql = format!(
            "SELECT session_id, content, MIN({order}) FROM messages
             WHERE role = 'user' AND content NOT LIKE '[CONTEXT %'{live}{summary}
             GROUP BY session_id",
            order = self.order(),
            live = self.live(),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([], |row| Ok((text(row, 0)?, text(row, 1)?)))?;
        let mut first = HashMap::new();
        for row in rows {
            if let (Some(session), Some(content)) = row? {
                let words = parts(&content)
                    .0
                    .into_iter()
                    .filter_map(|p| match p {
                        Part::Text(t) => Some(t),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                first.insert(session, words.chars().take(200).collect());
            }
        }
        Ok(first)
    }
}

impl Importer for AgentThreads {
    fn missing(&self) -> Vec<&'static str> {
        let threads: &[(&'static str, &[&str])] = &[
            ("titles", &["title"]),
            ("folders", &["cwd"]),
            ("dates", &["started_at"]),
            ("models", &["model"]),
            ("the marks of archived threads", &["archived"]),
            ("the marks of subagents", &["parent_session_id"]),
        ];
        let messages: &[(&'static str, &[&str])] = &[
            ("tool calls", &["tool_calls"]),
            ("tool results", &["tool_call_id"]),
            ("thinking", &["reasoning", "reasoning_content"]),
        ];
        lacking(&self.sessions, threads)
            .chain(lacking(&self.messages, messages))
            .collect()
    }

    fn list(&mut self) -> Result<Vec<Found>> {
        let time = optional(&self.messages, "timestamp");
        let mut counts: HashMap<String, (usize, i64)> = HashMap::new();
        {
            let sql = format!(
                "SELECT session_id, COUNT(*), MAX({time}) FROM messages
                 WHERE role IN ('user', 'assistant'){live} GROUP BY session_id",
                live = self.live(),
            );
            let mut statement = self.conn.prepare(&sql)?;
            let rows = statement.query_map([], |row| {
                Ok((text(row, 0)?, row.get::<_, i64>(1)?, time_ms(row, 2)?))
            })?;
            for row in rows {
                if let (Some(session), count, last) = row? {
                    counts.insert(session, (usize::try_from(count).unwrap_or(0), last));
                }
            }
        }
        let first = self.first_words()?;
        let carried_on = self.carried_on()?;
        let have = &self.sessions;
        let sql = format!(
            "SELECT id, {}, {}, {}, {}, {}, {}, {}, {} FROM sessions",
            optional(have, "title"),
            optional(have, "cwd"),
            optional(have, "started_at"),
            optional(have, "ended_at"),
            optional(have, "last_activity_at"),
            optional(have, "archived"),
            optional(have, "parent_session_id"),
            optional(have, "source"),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([], |row| {
            let id = text(row, 0)?.unwrap_or_default();
            let (messages, last) = counts.get(&id).copied().unwrap_or_default();
            let created_ms = time_ms(row, 3)?;
            let updated_ms = created_ms
                .max(time_ms(row, 4)?)
                .max(time_ms(row, 5)?)
                .max(last);
            let title = text(row, 1)?
                .filter(|t| !t.trim().is_empty())
                .or_else(|| first.get(&id).cloned())
                .unwrap_or_default();
            // A subagent of a thread that ended later so was started before that end.
            let subagent = text(row, 7)?.is_some_and(|parent| {
                !parent.is_empty() && carried_on.get(&parent).is_none_or(|end| created_ms < *end)
            }) || text(row, 8)?.as_deref() == Some("subagent");
            Ok(Found {
                title,
                created_ms,
                updated_ms,
                messages,
                folder: text(row, 2)?.filter(|f| !f.trim().is_empty()),
                archived: flag(row, 6)?,
                subagent,
                id,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn read(&mut self, id: &str) -> Result<Thread> {
        let have = &self.sessions;
        let sql = format!(
            "SELECT {}, {}, {}, {}, {}, {}, {} FROM sessions WHERE id = ?1",
            optional(have, "title"),
            optional(have, "cwd"),
            optional(have, "started_at"),
            optional(have, "ended_at"),
            optional(have, "last_activity_at"),
            optional(have, "model"),
            optional(have, "billing_provider"),
        );
        let mut thread = self
            .conn
            .query_row(&sql, [id], |row| {
                let created_ms = time_ms(row, 2)?;
                Ok(Thread {
                    title: text(row, 0)?,
                    folder: text(row, 1)?.filter(|f| !f.trim().is_empty()),
                    created_ms,
                    updated_ms: created_ms.max(time_ms(row, 3)?).max(time_ms(row, 4)?),
                    model: text(row, 5)?,
                    provider: text(row, 6)?,
                    ..Default::default()
                })
            })
            .with_context(|| format!("reading the thread {id}"))?;

        let have = &self.messages;
        let sql = format!(
            "SELECT role, content, {}, {}, {}, {}, {}, {} FROM messages
             WHERE session_id = ?1{live} ORDER BY {order}",
            optional(have, "tool_call_id"),
            optional(have, "tool_calls"),
            optional(have, "timestamp"),
            optional(have, "reasoning_content"),
            optional(have, "reasoning"),
            optional(have, "_compressed_summary"),
            live = self.live(),
            order = self.order(),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([id], |row| {
            Ok(Row {
                role: text(row, 0)?.unwrap_or_default(),
                content: text(row, 1)?.unwrap_or_default(),
                call: text(row, 2)?,
                calls: text(row, 3)?,
                time_ms: time_ms(row, 4)?,
                reasoning: text(row, 5)?
                    .filter(|r| !r.is_empty())
                    .or(text(row, 6)?.filter(|r| !r.is_empty())),
                summary: flag(row, 7)?,
            })
        })?;
        let folder = thread.folder.clone();
        let mut noted = false;
        for row in rows {
            let row = row?;
            thread.updated_ms = thread.updated_ms.max(row.time_ms);
            agent_row(row, folder.as_deref(), &mut noted, &mut thread);
        }
        Ok(thread)
    }
}

/// A row of Hermes Agent's `messages`.
struct Row {
    role: String,
    content: String,
    call: Option<String>,
    calls: Option<String>,
    time_ms: i64,
    reasoning: Option<String>,
    summary: bool,
}

/// Adds what `row` holds to the thread; `noted`: the line about a compression's summary is in.
fn agent_row(row: Row, folder: Option<&str>, noted: &mut bool, thread: &mut Thread) {
    let created = row.time_ms / 1000;
    let (parts, unreadable) = parts(&row.content);
    thread.unreadable += unreadable;
    let summary = row.summary
        || ["[CONTEXT COMPACTION", "[CONTEXT SUMMARY]"]
            .iter()
            .any(|mark| row.content.starts_with(mark));
    let mut message = match row.role.as_str() {
        "user" => Message::user(),
        "assistant" => Message::assistant(),
        "tool" => {
            let Some(call) = row.call.filter(|c| !c.is_empty()) else {
                thread.unreadable += 1;
                return;
            };
            let words: Vec<String> = parts
                .into_iter()
                .map(|p| match p {
                    Part::Text(t) => t,
                    Part::Attachment(a) => a.named(folder),
                })
                .collect();
            let mut result = Message::user().with_tool_response(
                call,
                Ok(CallToolResult::success(vec![ContentBlock::text(
                    words.join("\n"),
                )])),
            );
            result.created = created;
            thread.messages.push(result);
            return;
        }
        // Notes of the app's own about the thread.
        "system" | "session_meta" => return,
        _ => {
            thread.unreadable += 1;
            return;
        }
    };
    message.created = created;
    if message.role == Role::Assistant
        && let Some(reasoning) = row.reasoning
    {
        message = message.with_thinking(reasoning, "");
    }
    // The words as one text, what only names an attachment on lines of its own; then the images.
    let mut lines = Vec::new();
    let mut images = Vec::new();
    for part in parts {
        match part {
            Part::Text(t) if t.is_empty() => {}
            Part::Text(t) => lines.push(checked_references(&t, folder)),
            // Only the user's messages can hold an image in a request.
            Part::Attachment(a) => match a.data_image() {
                Some(image) if message.role == Role::User => images.push(image),
                _ => lines.push(a.named(folder)),
            },
        }
    }
    if !lines.is_empty() {
        message = message.with_text(lines.join("\n"));
    }
    for (data, mime) in images {
        message = message.with_image(data, mime);
    }
    if message.role == Role::Assistant {
        message = with_calls(message, row.calls.as_deref(), &mut thread.unreadable);
    }
    if message.content.is_empty() {
        return;
    }
    if summary {
        if !*noted {
            *noted = true;
            let mut note = Message::assistant()
                .with_text(format!(
                    "*{} had compressed the earlier part of this thread. Its summary goes to the \
                     model; the original messages were not imported.*",
                    AGENT.name
                ))
                .with_visibility(true, false);
            note.created = created;
            thread.messages.push(note);
        }
        message = message.with_visibility(false, true);
    }
    thread.messages.push(message);
}

/// The calls of a `tool_calls` column (the Chat Completions array).
fn with_calls(mut message: Message, calls: Option<&str>, unreadable: &mut usize) -> Message {
    let Some(calls) = calls.filter(|c| !c.trim().is_empty() && c.trim() != "null") else {
        return message;
    };
    let Ok(Value::Array(calls)) = serde_json::from_str::<Value>(calls) else {
        *unreadable += 1;
        return message;
    };
    for call in calls {
        let id = call["id"]
            .as_str()
            .or_else(|| call["call_id"].as_str())
            .unwrap_or_default();
        let Some(name) = call["function"]["name"].as_str() else {
            *unreadable += 1;
            continue;
        };
        let arguments: Map<String, Value> = match &call["function"]["arguments"] {
            Value::Object(o) => o.clone(),
            Value::String(text) if text.trim().is_empty() => Map::new(),
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(Value::Object(o)) => o,
                // Kept as it was written.
                _ => Map::from_iter([("arguments".to_string(), json!(text))]),
            },
            _ => Map::new(),
        };
        message = message.with_tool_request(
            id,
            Ok(CallToolRequestParams::new(name.to_string()).with_arguments(arguments)),
        );
    }
    message
}

/// A part of a message's content.
enum Part {
    Text(String),
    Attachment(Attachment),
}

/// Something that went with a message.
pub(super) struct Attachment {
    /// A data or web address, or a file's path; empty when it says none.
    pub(super) source: String,
    pub(super) name: String,
    pub(super) image: bool,
}

impl Attachment {
    /// `(base64, type)` of an image kept inside the message, when a provider would take it.
    pub(super) fn data_image(&self) -> Option<(String, String)> {
        let rest = self.source.strip_prefix("data:")?;
        let (kind, data) = rest.split_once(";base64,")?;
        let fits = self.image && IMAGE_KINDS.contains(&kind) && data.len() <= MAX_IMAGE_CHARS;
        let decoder = &base64::engine::general_purpose::STANDARD;
        (fits && !data.is_empty() && decoder.decode(data).is_ok())
            .then(|| (data.to_string(), kind.to_string()))
    }

    /// The attachment as words: a reference to a file that is still here, else its name.
    pub(super) fn named(&self, folder: Option<&str>) -> String {
        let what = if self.image { "image" } else { "file" };
        let source = self.source.as_str();
        if source.starts_with("http://") || source.starts_with("https://") {
            let url: String = source.chars().take(MAX_URL_CHARS).collect();
            return format!("[Attached {what}: {url}]");
        }
        if source.is_empty() || source.starts_with("data:") {
            return match self.name.as_str() {
                "" => format!("[Attached {what}, not kept]"),
                name => format!("[Attached {what} not kept: {name}]"),
            };
        }
        // `file:///C:/a.txt` is C:/a.txt; `file://server/a.txt` is a share, which is not looked at.
        let path = match source.strip_prefix("file://") {
            Some(rest) => match rest.strip_prefix('/') {
                Some(local) if local.as_bytes().get(1) == Some(&b':') => local.to_string(),
                Some(_) => rest.to_string(),
                None => format!("//{rest}"),
            },
            None => source.to_string(),
        };
        file_reference(&path, folder)
    }
}

/// A reference to the file at `path` (relative to the thread's `folder`) when it is a local file
/// that is still there, else a line that names it. The reference has the whole path: the thread
/// does not work in the folder it ran in.
fn file_reference(path: &str, folder: Option<&str>) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match resolved(path, folder) {
        Some(found) if found.is_file() => {
            format!("@file:`{}`", found.display().to_string().replace('/', "\\"))
        }
        _ => format!("[Attached file not found: {name}]"),
    }
}

/// `path` on this computer, when it is a local one (a network path is not even looked at).
fn resolved(path: &str, folder: Option<&str>) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    let path = if path.is_absolute() || path.has_root() {
        path
    } else {
        let folder = PathBuf::from(folder?);
        if !is_local_path(&folder) {
            return None;
        }
        folder.join(path)
    };
    is_local_path(&path).then_some(path)
}

/// `text` with each line that only refers to a file of an attachments folder made one that holds
/// here ([`file_reference`]). Other references stay as they are.
fn checked_references(text: &str, folder: Option<&str>) -> String {
    if !text.contains("@file:") {
        return text.to_string();
    }
    text.split('\n')
        .map(|line| {
            let Some(value) = line.trim().strip_prefix("@file:") else {
                return line.to_string();
            };
            let path = ['`', '"', '\'']
                .iter()
                .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q))
                .unwrap_or(value);
            if !path.split(['/', '\\']).any(|part| part == "attachments") {
                return line.to_string();
            }
            file_reference(path, folder)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A content column as its parts, and how many of them could not be read.
fn parts(content: &str) -> (Vec<Part>, usize) {
    let marked = content.strip_prefix(JSON_MARK);
    let json = marked.unwrap_or(content);
    let listed = match serde_json::from_str::<Value>(json.trim()) {
        Ok(Value::Array(items))
            if marked.is_some()
                || (!items.is_empty() && items.iter().all(|i| i["type"].is_string())) =>
        {
            items
        }
        Ok(Value::String(text)) if marked.is_some() => return (vec![Part::Text(text)], 0),
        _ if marked.is_some() => return (vec![Part::Text(json.to_string())], 1),
        // Plain text, whatever it looks like.
        _ => return (vec![Part::Text(content.to_string())], 0),
    };
    let mut parts = Vec::new();
    let mut unreadable = 0;
    for item in listed {
        let kind = item["type"].as_str().unwrap_or_default();
        let string = |value: &Value| value.as_str().unwrap_or_default().to_string();
        match kind {
            "text" | "input_text" | "output_text" => {
                parts.push(Part::Text(string(&item["text"])));
            }
            "image_url" | "input_image" | "image" => {
                let url = &item["image_url"];
                let source = url["url"]
                    .as_str()
                    .or_else(|| url.as_str())
                    .or_else(|| item["path"].as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let data = &item["source"];
                        match (data["media_type"].as_str(), data["data"].as_str()) {
                            (Some(kind), Some(data)) => format!("data:{kind};base64,{data}"),
                            _ => String::new(),
                        }
                    });
                parts.push(Part::Attachment(Attachment {
                    source,
                    name: string(&item["name"]),
                    image: true,
                }));
            }
            "file" | "input_file" | "document" => {
                let file = if item["file"].is_object() {
                    &item["file"]
                } else {
                    &item
                };
                parts.push(Part::Attachment(Attachment {
                    source: string(&file["path"]),
                    name: file["filename"]
                        .as_str()
                        .or_else(|| file["name"].as_str())
                        .unwrap_or_default()
                        .to_string(),
                    image: false,
                }));
            }
            _ => unreadable += 1,
        }
    }
    (parts, unreadable)
}

// --- hermes-rs ----------------------------------------------------------------------------------

pub(super) struct Port;

impl Source for Port {
    fn info(&self) -> SourceInfo {
        PORT
    }

    fn usual(&self, places: &Places) -> Vec<PathBuf> {
        let Some(roaming) = &places.roaming else {
            return Vec::new();
        };
        ["hermes-rs", "hermes-rs-dev"]
            .iter()
            .map(|folder| roaming.join(folder).join("sessions.db"))
            .filter(|db| db.is_file())
            .collect()
    }

    fn open(&self, picked: &Path, work: &Path) -> Result<Box<dyn Importer>> {
        let db = database(picked, "sessions.db")?;
        let conn = open_copy(&db, work)?;
        let sessions = columns(&conn, "sessions")?;
        let messages = columns(&conn, "messages")?;
        if messages.contains("content") && !messages.contains("json") {
            bail!(
                "This looks like {}'s database: pick it as {}.",
                AGENT.name,
                AGENT.name
            );
        }
        if !sessions.contains("id") || !["session_id", "json"].iter().all(|c| messages.contains(*c))
        {
            bail!("{} is not a database of {}.", db.display(), PORT.name);
        }
        Ok(Box::new(PortThreads {
            conn,
            sessions,
            messages,
            archived: archived_beside(&db),
        }))
    }
}

/// The ids in the archive's file beside the database (none when it is not there or not read).
fn archived_beside(db: &Path) -> HashSet<String> {
    let Some(folder) = db.parent() else {
        return HashSet::new();
    };
    std::fs::read(folder.join("archived-sessions.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|doc| doc["sessions"].as_object().cloned())
        .map(|sessions| sessions.keys().cloned().collect())
        .unwrap_or_default()
}

struct PortThreads {
    conn: Connection,
    sessions: HashSet<String>,
    messages: HashSet<String>,
    archived: HashSet<String>,
}

impl PortThreads {
    fn order(&self) -> &'static str {
        if self.messages.contains("seq") {
            "seq"
        } else {
            "rowid"
        }
    }
}

impl Importer for PortThreads {
    fn missing(&self) -> Vec<&'static str> {
        lacking(
            &self.sessions,
            &[
                ("titles", &["title"]),
                ("folders", &["cwd"]),
                ("dates", &["created_at"]),
                ("models", &["model"]),
            ],
        )
        .collect()
    }

    fn list(&mut self) -> Result<Vec<Found>> {
        let role = if self.messages.contains("role") {
            "role IN ('user', 'assistant')"
        } else {
            "1"
        };
        let mut counts: HashMap<String, usize> = HashMap::new();
        {
            let sql = format!(
                "SELECT session_id, COUNT(*) FROM messages WHERE {role} GROUP BY session_id"
            );
            let mut statement = self.conn.prepare(&sql)?;
            let rows = statement.query_map([], |row| Ok((text(row, 0)?, row.get::<_, i64>(1)?)))?;
            for row in rows {
                if let (Some(session), count) = row? {
                    counts.insert(session, usize::try_from(count).unwrap_or(0));
                }
            }
        }
        let mut first: HashMap<String, String> = HashMap::new();
        if self.messages.contains("role") {
            let sql = format!(
                "SELECT session_id, json, MIN({order}) FROM messages
                 WHERE role = 'user' GROUP BY session_id",
                order = self.order()
            );
            let mut statement = self.conn.prepare(&sql)?;
            let rows = statement.query_map([], |row| Ok((text(row, 0)?, text(row, 1)?)))?;
            for row in rows {
                if let (Some(session), Some(json)) = row?
                    && let Some((message, _)) = port_message(&json)
                {
                    let words = crate::transcript::user_messages(&[message], None)
                        .into_iter()
                        .next()
                        .map(|m| m.text);
                    if let Some(words) = words {
                        first.insert(session, words);
                    }
                }
            }
        }
        let have = &self.sessions;
        let sql = format!(
            "SELECT id, {}, {}, {}, {} FROM sessions",
            optional(have, "title"),
            optional(have, "cwd"),
            optional(have, "created_at"),
            optional(have, "updated_at"),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([], |row| {
            let id = text(row, 0)?.unwrap_or_default();
            let created_ms = time_ms(row, 3)?;
            Ok(Found {
                title: text(row, 1)?
                    .filter(|t| !t.trim().is_empty())
                    .or_else(|| first.get(&id).cloned())
                    .unwrap_or_default(),
                folder: text(row, 2)?.filter(|f| !f.trim().is_empty()),
                created_ms,
                updated_ms: created_ms.max(time_ms(row, 4)?),
                messages: counts.get(&id).copied().unwrap_or(0),
                archived: self.archived.contains(&id),
                subagent: false,
                id,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn read(&mut self, id: &str) -> Result<Thread> {
        let have = &self.sessions;
        let sql = format!(
            "SELECT {}, {}, {}, {}, {}, {} FROM sessions WHERE id = ?1",
            optional(have, "title"),
            optional(have, "cwd"),
            optional(have, "created_at"),
            optional(have, "updated_at"),
            optional(have, "model"),
            optional(have, "provider"),
        );
        let mut thread = self
            .conn
            .query_row(&sql, [id], |row| {
                let created_ms = time_ms(row, 2)?;
                Ok(Thread {
                    title: text(row, 0)?,
                    folder: text(row, 1)?.filter(|f| !f.trim().is_empty()),
                    created_ms,
                    updated_ms: created_ms.max(time_ms(row, 3)?),
                    model: text(row, 4)?,
                    provider: text(row, 5)?,
                    ..Default::default()
                })
            })
            .with_context(|| format!("reading the thread {id}"))?;
        let sql = format!(
            "SELECT json FROM messages WHERE session_id = ?1 ORDER BY {}",
            self.order()
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([id], |row| text(row, 0))?;
        let folder = thread.folder.clone();
        for row in rows {
            match row?.as_deref().and_then(port_message) {
                Some((mut message, unreadable)) => {
                    for content in &mut message.content {
                        if let MessageContent::Text(t) = content {
                            t.text = checked_references(&t.text, folder.as_deref());
                        }
                    }
                    // What was typed is kept beside the text the references became, and shown.
                    if let Some(typed) = athena_tools::references::typed_text(&message) {
                        let typed = checked_references(typed, folder.as_deref());
                        message.metadata.set_operation_note(
                            athena_tools::references::NOTE,
                            "typed",
                            typed.into(),
                        );
                    }
                    thread.unreadable += unreadable;
                    thread.messages.push(message);
                }
                None => thread.unreadable += 1,
            }
        }
        Ok(thread)
    }
}

/// A stored message of hermes-rs, which has Athena's shape; one of an older or later shape keeps
/// what can be read of it. With the number of its parts left out.
fn port_message(json: &str) -> Option<(Message, usize)> {
    if let Ok(message) = serde_json::from_str::<Message>(json) {
        return Some((message, 0));
    }
    let value: Value = serde_json::from_str(json).ok()?;
    let mut message = match value["role"].as_str()? {
        "user" => Message::user(),
        "assistant" => Message::assistant(),
        _ => return None,
    };
    message.created = value["created"].as_i64().unwrap_or(0);
    message.id = value["id"].as_str().map(str::to_string);
    let mut unreadable = 0;
    match &value["content"] {
        Value::Array(items) => {
            for item in items {
                match serde_json::from_value::<MessageContent>(item.clone()) {
                    Ok(content) => message.content.push(content),
                    Err(_) => {
                        unreadable += 1;
                        if let Some(text) = item["text"].as_str() {
                            message = message.with_text(text);
                        }
                    }
                }
            }
        }
        Value::String(text) => message = message.with_text(text),
        _ => unreadable += 1,
    }
    let seen = |key: &str| value["metadata"][key].as_bool().unwrap_or(true);
    let message = message.with_visibility(seen("userVisible"), seen("agentVisible"));
    Some((message, unreadable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_places_are_the_homes_their_profiles_and_the_ports_folders() {
        let dir = athena_testdir::tempdir().unwrap();
        let places = Places::under(dir.path());
        let named = dir.path().join("named");
        let local = places.local.clone().unwrap().join("hermes");
        let home = places.home.clone().unwrap().join(".hermes");
        let roaming = places.roaming.clone().unwrap();
        let file = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"").unwrap();
            path
        };
        assert!(Agent.usual(&places).is_empty());
        assert!(Port.usual(&places).is_empty());
        let in_named = file(named.join("state.db"));
        let in_local = file(local.join("state.db"));
        let work = file(local.join("profiles/work/state.db"));
        let play = file(local.join("profiles/play/state.db"));
        file(local.join("profiles/.staging/state.db"));
        let in_home = file(home.join("state.db"));
        let port = file(roaming.join("hermes-rs/sessions.db"));
        let dev = file(roaming.join("hermes-rs-dev/sessions.db"));
        let places = Places {
            named: Some(named),
            ..places
        };
        assert_eq!(
            Agent.usual(&places),
            [in_named, in_local, play, work, in_home]
        );
        assert_eq!(Port.usual(&places), [port, dev]);
        // No places (a test instance): nothing is looked at.
        assert!(Agent.usual(&Places::default()).is_empty());
        assert!(Port.usual(&Places::default()).is_empty());
    }

    #[test]
    fn content_is_text_or_a_list_of_parts() {
        let words = |content: &str| -> (Vec<String>, usize) {
            let (parts, unreadable) = parts(content);
            let words = parts
                .into_iter()
                .map(|p| match p {
                    Part::Text(t) => t,
                    Part::Attachment(a) => a.named(None),
                })
                .collect();
            (words, unreadable)
        };
        assert_eq!(words("just text"), (vec!["just text".into()], 0));
        // Text that looks like a list is text.
        assert_eq!(words("[1, 2]"), (vec!["[1, 2]".into()], 0));
        assert_eq!(words("[not json"), (vec!["[not json".into()], 0));
        let list = r#"[{"type":"text","text":"what is this"},{"type":"image_url","image_url":{"url":"https://example.com/a.png"}},{"type":"hologram"}]"#;
        for content in [list.to_string(), format!("{JSON_MARK}{list}")] {
            assert_eq!(
                words(&content),
                (
                    vec![
                        "what is this".into(),
                        "[Attached image: https://example.com/a.png]".into()
                    ],
                    1
                )
            );
        }
        // A marked column that does not read keeps its text and is counted.
        assert_eq!(
            words(&format!("{JSON_MARK}{{broken")),
            (vec!["{broken".into()], 1)
        );
    }

    #[test]
    fn files_still_here_are_referred_to_and_others_named() {
        let dir = athena_testdir::tempdir().unwrap();
        let folder = dir.path().display().to_string();
        std::fs::create_dir_all(dir.path().join(".app/attachments")).unwrap();
        std::fs::write(dir.path().join(".app/attachments/here.txt"), "x").unwrap();
        let text = "look\n@file:.app/attachments/here.txt\n@file:`.app/attachments/gone.txt`\n@file:src/gone.rs";
        assert_eq!(
            checked_references(text, Some(&folder)),
            format!(
                "look\n@file:`{folder}\\.app\\attachments\\here.txt`\n[Attached file not found: gone.txt]\n@file:src/gone.rs"
            )
        );
        let here = dir.path().join(r".app\attachments\here.txt");
        assert_eq!(
            file_reference(&here.display().to_string(), None),
            format!("@file:`{}`", here.display())
        );
        assert_eq!(
            file_reference(r"\\server\share\secret.txt", None),
            "[Attached file not found: secret.txt]"
        );
        // A file's address names a local file, or a share, which is not looked at.
        let address = |source: String| Attachment {
            source,
            name: String::new(),
            image: false,
        };
        let url = format!("file:///{}", here.display().to_string().replace('\\', "/"));
        assert_eq!(
            address(url).named(None),
            format!("@file:`{}`", here.display())
        );
        assert_eq!(
            address("file://server/share/secret.txt".into()).named(Some(&folder)),
            "[Attached file not found: secret.txt]"
        );
        // An image no provider takes is named.
        for bad in [
            "data:image/svg+xml;base64,aGk=",
            "data:image/png;base64,not base64",
            "data:image/png;base64,",
        ] {
            let image = Attachment {
                source: bad.into(),
                name: "x".into(),
                image: true,
            };
            assert_eq!(image.data_image(), None, "{bad}");
        }
        // A data image stays an image; data of another kind is named.
        let image = Attachment {
            source: "data:image/png;base64,aGk=".into(),
            name: String::new(),
            image: true,
        };
        assert_eq!(
            image.data_image(),
            Some(("aGk=".into(), "image/png".into()))
        );
        let other = Attachment {
            source: "data:application/pdf;base64,aGk=".into(),
            name: "plan.pdf".into(),
            image: false,
        };
        assert_eq!(other.data_image(), None);
        assert_eq!(other.named(None), "[Attached file not kept: plan.pdf]");
    }

    #[test]
    fn a_message_of_another_shape_keeps_what_reads() {
        let (message, unreadable) = port_message(
            r#"{"role":"assistant","created":5,"content":[{"type":"text","text":"hi"},{"type":"hologram","text":"beam"},{"type":"mystery"}]}"#,
        )
        .unwrap();
        assert_eq!(message.as_concat_text(), "hi\nbeam");
        assert_eq!(unreadable, 2);
        assert!(message.is_user_visible() && message.is_agent_visible());
        assert!(port_message("{broken").is_none());
        assert!(port_message(r#"{"role":"tool","content":[]}"#).is_none());
    }
}
