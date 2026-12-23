//! OpenCode's threads as JSON files: the `storage` folder of the versions before the database
//! (`session/<project>/<thread>.json`, `message/<thread>/<message>.json`,
//! `part/<message>/<part>.json`, as its own move into the database reads them), and the file
//! `opencode export` writes (`{info, messages}`, of version 1 or 2). The files are only read.
//!
//! An id is the name of its file, never what the file says, so no file can point the reading
//! elsewhere; a link below the folder is not followed.
//!
//! Ours.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

use super::v1::Message1;
use super::{EXPORT_HINT, Facts, MAX_THREAD, fits, readable, string, typed_words, v1, v2};
use crate::import::{Found, Importer, Thread};

/// A file of the storage folder larger than this is not read.
const MAX_FILE: u64 = 100_000_000;
/// How many messages are looked through for the first thing typed.
const FIRST_MESSAGES: usize = 20;

/// Text in the encoding its byte order mark names (a shell's redirection of the export can write
/// UTF-16), else UTF-8.
pub(super) fn decoded(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| read([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn read_json(path: &Path, most: u64) -> Result<Value> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("looking at {}", path.display()))?
        .len();
    if size > most {
        bail!("{} is too large to read.", path.display());
    }
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    // As it is when it can be: a large file is not copied to be decoded.
    if let Ok(value) = serde_json::from_slice(&bytes) {
        return Ok(value);
    }
    serde_json::from_str(&decoded(&bytes)).with_context(|| format!("reading {}", path.display()))
}

/// Whether `path` is a link (a symbolic one or a junction).
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// `(name without .json, path)` of the JSON files in `folder`, by name. Links are left out.
fn files(folder: &Path) -> Vec<(String, PathBuf)> {
    if is_link(folder) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".json")?;
            let file = e.file_type().is_ok_and(|t| t.is_file());
            (!id.is_empty() && !id.starts_with('.') && file).then(|| (id.to_string(), path))
        })
        .collect();
    files.sort();
    files
}

// --- The storage folder ---------------------------------------------------------------------------

struct StorageThreads {
    root: PathBuf,
    /// Thread id → its file.
    sessions: HashMap<String, PathBuf>,
}

pub(super) fn storage(root: &Path) -> Result<Box<dyn Importer>> {
    for part in ["session", "message", "part"].map(|name| root.join(name)) {
        if is_link(&part) {
            bail!("{} is a link to another folder.", part.display());
        }
    }
    let projects = std::fs::read_dir(root.join("session"))
        .with_context(|| format!("reading {}", root.display()))?;
    let sessions: HashMap<String, PathBuf> = projects
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .flat_map(|e| files(&e.path()))
        .collect();
    if !sessions.is_empty() && !root.join("message").is_dir() {
        bail!(
            "{} is laid out in a way this version of Athena can't read. {EXPORT_HINT}",
            root.display()
        );
    }
    Ok(Box::new(StorageThreads {
        root: root.to_path_buf(),
        sessions,
    }))
}

impl StorageThreads {
    fn message_files(&self, session: &str) -> Vec<(String, PathBuf)> {
        files(&self.root.join("message").join(session))
    }

    fn part_files(&self, message: &str) -> Vec<(String, PathBuf)> {
        files(&self.root.join("part").join(message))
    }

    /// The bytes of a thread's files.
    fn size(&self, session: &str) -> u64 {
        let size = |path: &Path| std::fs::metadata(path).map_or(0, |m| m.len());
        self.message_files(session)
            .iter()
            .map(|(id, path)| {
                let parts = self.part_files(id);
                size(path) + parts.iter().map(|(_, part)| size(part)).sum::<u64>()
            })
            .sum()
    }

    /// A message with its parts, by id. A file that does not read is counted.
    fn message(&self, id: String, path: &Path, unreadable: &mut usize) -> Option<Message1> {
        let Some(info) = read_json(path, MAX_FILE).ok().filter(Value::is_object) else {
            *unreadable += 1;
            return None;
        };
        let mut parts = self.parts(&id, unreadable);
        // Before parts had files of their own, a message held them.
        if parts.is_empty() {
            parts = info["parts"].as_array().cloned().unwrap_or_default();
        }
        Some(Message1 { id, info, parts })
    }

    fn parts(&self, message: &str, unreadable: &mut usize) -> Vec<Value> {
        self.part_files(message)
            .into_iter()
            .filter_map(|(id, path)| match read_json(&path, MAX_FILE) {
                Ok(mut part) if part.is_object() => {
                    part["id"] = json!(id);
                    Some(part)
                }
                _ => {
                    *unreadable += 1;
                    None
                }
            })
            .collect()
    }

    fn messages(&self, session: &str, unreadable: &mut usize) -> Vec<Message1> {
        let mut messages: Vec<Message1> = self
            .message_files(session)
            .into_iter()
            .filter_map(|(id, path)| self.message(id, &path, unreadable))
            .collect();
        messages.sort_by_key(|m| super::value_ms(&m.info["time"]["created"]));
        messages
    }

    /// Read one message at a time: an id grows with time, so the first file is the oldest.
    fn first_words(&self, session: &str) -> Option<String> {
        self.message_files(session)
            .into_iter()
            .take(FIRST_MESSAGES)
            .filter_map(|(id, path)| self.message(id, &path, &mut 0))
            .filter(|m| m.info["role"] == "user")
            .find_map(|m| typed_words(&m.parts))
    }
}

impl Importer for StorageThreads {
    fn missing(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn list(&mut self) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        for (id, path) in &self.sessions {
            let messages = self.message_files(id).len();
            let Some(info) = read_json(path, MAX_FILE).ok().filter(Value::is_object) else {
                // Listed by its id, so that it is not missing without a word: importing it says why.
                found.push(Found {
                    id: id.clone(),
                    title: id.clone(),
                    messages,
                    ..Default::default()
                });
                continue;
            };
            let first = || self.first_words(id);
            found.push(Facts::of_info(&info).found(id, messages, 0, first));
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(found)
    }

    fn read(&mut self, id: &str) -> Result<Thread> {
        let path = self.sessions.get(id).context("no such thread")?;
        let info = read_json(path, MAX_FILE)?;
        if !info.is_object() {
            bail!("{} is not a thread. {EXPORT_HINT}", path.display());
        }
        fits(self.size(id))?;
        let facts = Facts::of_info(&info);
        let mut thread = facts.thread();
        let messages = self.messages(id, &mut thread.unreadable);
        v1::convert(
            messages,
            &facts.revert,
            facts.folder.as_deref(),
            &mut thread,
        );
        readable(thread)
    }
}

// --- An exported thread ---------------------------------------------------------------------------

struct ExportThread {
    id: String,
    info: Value,
    messages: Vec<Value>,
}

pub(super) fn export(path: &Path) -> Result<Box<dyn Importer>> {
    let mut doc = read_json(path, MAX_THREAD)
        .with_context(|| format!("It is not a file OpenCode's export wrote. {EXPORT_HINT}"))?;
    if !doc.is_object() {
        doc = Value::Null;
    }
    let info = doc["info"].take();
    let (Some(id), Value::Array(messages)) = (info["id"].as_str(), doc["messages"].take()) else {
        bail!(
            "{} is not a file OpenCode's export wrote, or one this version of Athena can't read. \
             {EXPORT_HINT}",
            path.display()
        );
    };
    let thread = ExportThread {
        id: id.to_string(),
        info,
        messages,
    };
    let old = thread.old();
    let known = |m: &Value| old || v2::KINDS.contains(&string(&m["type"]));
    if !thread.messages.is_empty() && !thread.messages.iter().any(known) {
        bail!(
            "The messages in {} are of a version this version of Athena can't read.",
            path.display()
        );
    }
    Ok(Box::new(thread))
}

impl ExportThread {
    /// Version 1 writes each message as `{info, parts}`.
    fn old(&self) -> bool {
        self.messages.iter().any(|m| m["info"].is_object())
    }

    fn old_messages(&self, unreadable: &mut usize) -> Vec<Message1> {
        self.messages
            .iter()
            .filter_map(|m| {
                if !m["info"].is_object() {
                    *unreadable += 1;
                    return None;
                }
                Some(Message1 {
                    id: string(&m["info"]["id"]).to_string(),
                    info: m["info"].clone(),
                    parts: m["parts"].as_array().cloned().unwrap_or_default(),
                })
            })
            .collect()
    }
}

impl Importer for ExportThread {
    fn missing(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn list(&mut self) -> Result<Vec<Found>> {
        let old = self.old();
        let said = |m: &&Value| {
            let kind = string(if old { &m["info"]["role"] } else { &m["type"] });
            matches!(kind, "user" | "assistant" | "shell")
        };
        let messages = self.messages.iter().filter(said).count();
        let first = || {
            if old {
                self.messages
                    .iter()
                    .filter(|m| m["info"]["role"] == "user")
                    .find_map(|m| typed_words(m["parts"].as_array()?))
            } else {
                self.messages
                    .iter()
                    .find(|m| m["type"] == "user")
                    .map(|m| string(&m["text"]).chars().take(200).collect())
            }
        };
        Ok(vec![
            Facts::of_info(&self.info).found(&self.id, messages, 0, first),
        ])
    }

    fn read(&mut self, id: &str) -> Result<Thread> {
        if id != self.id {
            bail!("no such thread");
        }
        let facts = Facts::of_info(&self.info);
        let mut thread = facts.thread();
        let folder = facts.folder.as_deref();
        if self.old() {
            let messages = self.old_messages(&mut thread.unreadable);
            v1::convert(messages, &facts.revert, folder, &mut thread);
        } else {
            v2::convert(self.messages.clone(), &facts.revert, folder, &mut thread);
        }
        readable(thread)
    }
}
