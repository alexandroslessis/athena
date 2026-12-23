//! OpenCode's database, read from a copy (`sqlite.rs`). Its column names are those of the
//! published table definitions (`packages/core/src/session/sql.ts`); each is read only when the
//! table has it.
//!
//! Version 2 writes into the file version 1 wrote and leaves `session`, `message` and `part` as
//! they were: its own tables are read when they hold threads, so that one deleted in version 2
//! does not come back. Two kinds of version 1 thread are listed from version 1's tables too: one
//! changed after the newest of them (the user went back to version 1), and one version 2 has not
//! moved yet (it moves them one at a time and writes down how far it is).
//!
//! Ours.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context as _, Result};
use rusqlite::{Connection, Row};
use serde_json::{Value, json};

use super::super::sqlite::{columns, open_copy, optional, text, time_ms};
use super::v1::Message1;
use super::{EXPORT_HINT, Facts, readable, string, v1, v2};
use crate::import::{Found, Importer, Thread};

/// A table of threads and its columns.
struct Sessions {
    table: &'static str,
    have: HashSet<String>,
}

struct DbThreads {
    conn: Connection,
    /// Version 1's threads.
    old: Option<Sessions>,
    /// Version 2's.
    new: Option<Sessions>,
    /// While version 2 has not moved every thread of version 1: the last one it did, once it has
    /// begun. Those with a smaller id wait.
    moving: Option<Option<String>>,
    /// Of the listed threads, those to read from version 1's tables.
    from_old: HashSet<String>,
    message: HashSet<String>,
    part: HashSet<String>,
    rows: HashSet<String>,
    row_parts: HashSet<String>,
}

pub(super) fn open(db: &Path, work: &Path) -> Result<Box<dyn Importer>> {
    let conn = open_copy(db, work)?;
    let session = columns(&conn, "session")?;
    let session_v2 = columns(&conn, "session_v2")?;
    let message = columns(&conn, "message")?;
    let part = columns(&conn, "part")?;
    let rows = columns(&conn, "session_message")?;
    let row_parts = columns(&conn, "session_part")?;
    let has = |have: &HashSet<String>, wanted: &[&str]| wanted.iter().all(|c| have.contains(*c));
    let old = session.contains("id")
        && has(&message, &["id", "session_id", "data"])
        && has(&part, &["message_id", "data"]);
    let messages_v2 = has(&rows, &["id", "session_id", "type", "data"]);
    let unreadable = || {
        anyhow::anyhow!(
            "{} is not an OpenCode database this version of Athena can read. {EXPORT_HINT}",
            db.display()
        )
    };
    // Version 2's threads with messages kept some other way: version 1's tables beside them are
    // not what the user has now.
    if session_v2.contains("id") && !messages_v2 && count(&conn, "session_v2")? > 0 {
        return Err(unreadable());
    }
    let new = if session_v2.contains("id") {
        messages_v2.then_some(Sessions {
            table: "session_v2",
            have: session_v2,
        })
    } else if message.is_empty() && messages_v2 && session.contains("id") {
        // A preview of version 2 kept its threads in `session`.
        Some(Sessions {
            table: "session",
            have: session.clone(),
        })
    } else {
        None
    };
    // Version 2's tables count once they hold threads.
    let new = match new {
        Some(new) if !old || count(&conn, new.table)? > 0 => Some(new),
        _ => None,
    };
    if new.is_some() && only_unknown_kinds(&conn)? {
        return Err(unreadable());
    }
    let moving = moving(&conn)?;
    let old = old.then_some(Sessions {
        table: "session",
        have: session,
    });
    if old.is_none() && new.is_none() {
        return Err(unreadable());
    }
    Ok(Box::new(DbThreads {
        conn,
        old,
        new,
        moving,
        from_old: HashSet::new(),
        message,
        part,
        rows,
        row_parts,
    }))
}

fn count(conn: &Connection, table: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
}

/// Whether version 2's messages are there and none is of a kind that is known.
fn only_unknown_kinds(conn: &Connection) -> Result<bool> {
    let known: Vec<String> = v2::KINDS.iter().map(|k| format!("'{k}'")).collect();
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM session_message)
         AND NOT EXISTS (SELECT 1 FROM session_message WHERE type IN ({}))",
        known.join(", ")
    );
    Ok(conn.query_row(&sql, [], |r| r.get(0))?)
}

/// Where version 2's move of version 1's threads stands ([`DbThreads::moving`]): it goes from the
/// largest id down (`database/v1-migration.bun.ts`).
fn moving(conn: &Connection) -> Result<Option<Option<String>>> {
    let have = columns(conn, "kv")?;
    if !have.contains("key") || !have.contains("value") {
        return Ok(None);
    }
    let mut statement = conn.prepare("SELECT value FROM kv WHERE key = 'migration.v1-v2'")?;
    let mut rows = statement.query_map([], |row| text(row, 0))?;
    let state: Value = rows
        .next()
        .transpose()?
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok((state["phase"] == "sessions").then(|| state["cursor"].as_str().map(str::to_string)))
}

/// The select list of a thread's facts.
fn select(sessions: &Sessions) -> String {
    let columns: Vec<String> = [
        "title",
        "directory",
        "time_created",
        "time_updated",
        "time_archived",
        "parent_id",
        "model",
        "revert",
    ]
    .iter()
    .map(|c| optional(&sessions.have, c))
    .collect();
    format!("SELECT id, {} FROM {}", columns.join(", "), sessions.table)
}

fn facts(row: &Row<'_>) -> rusqlite::Result<(String, Facts)> {
    let body = |at| -> rusqlite::Result<Value> {
        Ok(text(row, at)?
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default())
    };
    let id = text(row, 0)?.unwrap_or_default();
    let (provider, model) = super::model_of(&body(7)?);
    let facts = Facts {
        title: text(row, 1)?,
        folder: text(row, 2)?.and_then(|f| super::folder(&f)),
        created_ms: time_ms(row, 3)?,
        updated_ms: time_ms(row, 4)?,
        archived: time_ms(row, 5)? > 0,
        subagent: text(row, 6)?.is_some_and(|parent| !parent.is_empty()),
        provider,
        model,
        revert: body(8)?,
    };
    Ok((id, facts))
}

impl DbThreads {
    fn threads(&self, sessions: &Sessions) -> Result<Vec<(String, Facts)>> {
        let mut statement = self.conn.prepare(&select(sessions))?;
        let rows = statement.query_map([], facts)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Thread → its messages of the user and the assistant, and the time of the last.
    fn counts(
        &self,
        table: &str,
        have: &HashSet<String>,
        condition: &str,
    ) -> Result<HashMap<String, (usize, i64)>> {
        let sql = format!(
            "SELECT session_id, COUNT(*), MAX({}) FROM {table} {condition} GROUP BY session_id",
            optional(have, "time_created"),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([], |row| {
            Ok((text(row, 0)?, row.get::<_, i64>(1)?, time_ms(row, 2)?))
        })?;
        let mut counts = HashMap::new();
        for row in rows {
            if let (Some(session), count, last) = row? {
                counts.insert(session, (usize::try_from(count).unwrap_or(0), last));
            }
        }
        Ok(counts)
    }

    /// Refuses a thread too large to hold in memory, before any of it is read.
    fn fits(&self, session: &str, old: bool) -> Result<()> {
        let (messages, parts, have) = if old {
            ("message", "part", &self.part)
        } else {
            ("session_message", "session_part", &self.row_parts)
        };
        let sum = |from: String| -> Result<u64> {
            let sql = format!("SELECT coalesce(sum(length(data)), 0) FROM {from}");
            let size: i64 = self.conn.query_row(&sql, [session], |r| r.get(0))?;
            Ok(u64::try_from(size).unwrap_or(0))
        };
        let mut size = sum(format!("{messages} WHERE session_id = ?1"))?;
        if have.contains("message_id") && have.contains("data") {
            size += sum(format!(
                "{parts} WHERE message_id IN (SELECT id FROM {messages} WHERE session_id = ?1)"
            ))?;
        }
        super::fits(size)
    }

    /// The order of a thread's rows.
    fn order(have: &HashSet<String>) -> &'static str {
        match (have.contains("seq"), have.contains("time_created")) {
            (true, _) => "seq",
            (false, true) => "time_created, id",
            (false, false) => "id",
        }
    }

    /// A JSON body as an object.
    fn object(body: Option<String>) -> Option<Value> {
        body.and_then(|b| serde_json::from_str::<Value>(&b).ok())
            .filter(Value::is_object)
    }

    /// The row's time, for a body that says none.
    fn timed(body: &mut Value, ms: i64) {
        if body["time"]["created"].is_null() && body["time"].is_null() {
            body["time"] = json!({ "created": ms });
        } else if body["time"].is_object() && body["time"]["created"].is_null() {
            body["time"]["created"] = json!(ms);
        }
    }

    /// The parts of a version 1 message, in order.
    fn parts(&self, message: &str, unreadable: &mut usize) -> Result<Vec<Value>> {
        let order = if self.part.contains("id") {
            "id"
        } else {
            "rowid"
        };
        let sql = format!(
            "SELECT {}, data FROM part WHERE message_id = ?1 ORDER BY {order}",
            optional(&self.part, "id"),
        );
        let mut statement = self.conn.prepare_cached(&sql)?;
        let rows = statement.query_map([message], |row| Ok((text(row, 0)?, text(row, 1)?)))?;
        let mut parts = Vec::new();
        for row in rows {
            let (id, body) = row?;
            match Self::object(body) {
                Some(mut part) => {
                    part["id"] = json!(id);
                    parts.push(part);
                }
                None => *unreadable += 1,
            }
        }
        Ok(parts)
    }

    fn old_messages(&self, session: &str, thread: &mut Thread) -> Result<Vec<Message1>> {
        let sql = format!(
            "SELECT id, data, {} FROM message WHERE session_id = ?1 ORDER BY {}",
            optional(&self.message, "time_created"),
            Self::order(&self.message),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([session], |row| {
            Ok((text(row, 0)?, text(row, 1)?, time_ms(row, 2)?))
        })?;
        let mut messages = Vec::new();
        for row in rows {
            let (id, body, ms) = row?;
            let (Some(id), Some(mut info)) = (id, Self::object(body)) else {
                thread.unreadable += 1;
                continue;
            };
            Self::timed(&mut info, ms);
            let parts = self.parts(&id, &mut thread.unreadable)?;
            messages.push(Message1 { id, info, parts });
        }
        Ok(messages)
    }

    /// A version 2 reply's parts, when they have rows of their own.
    fn rows_of(&self, message: &str, unreadable: &mut usize) -> Result<Vec<Value>> {
        if !["message_id", "data"]
            .iter()
            .all(|c| self.row_parts.contains(*c))
        {
            return Ok(Vec::new());
        }
        let order = if self.row_parts.contains("ordinal") {
            "ordinal"
        } else {
            "rowid"
        };
        let sql = format!(
            "SELECT {}, data FROM session_part WHERE message_id = ?1 ORDER BY {order}",
            optional(&self.row_parts, "type"),
        );
        let mut statement = self.conn.prepare_cached(&sql)?;
        let rows = statement.query_map([message], |row| Ok((text(row, 0)?, text(row, 1)?)))?;
        let mut parts = Vec::new();
        for row in rows {
            let (kind, body) = row?;
            match Self::object(body) {
                Some(mut part) => {
                    // The row's own column counts, as in OpenCode.
                    if kind.is_some() {
                        part["type"] = json!(kind);
                    }
                    parts.push(part);
                }
                None => *unreadable += 1,
            }
        }
        Ok(parts)
    }

    fn new_messages(&self, session: &str, thread: &mut Thread) -> Result<Vec<Value>> {
        let sql = format!(
            "SELECT id, type, data, {} FROM session_message WHERE session_id = ?1 ORDER BY {}",
            optional(&self.rows, "time_created"),
            Self::order(&self.rows),
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map([session], |row| {
            Ok((
                text(row, 0)?,
                text(row, 1)?,
                text(row, 2)?,
                time_ms(row, 3)?,
            ))
        })?;
        let mut messages = Vec::new();
        for row in rows {
            let (id, kind, body, ms) = row?;
            let (Some(id), Some(mut message)) = (id, Self::object(body)) else {
                thread.unreadable += 1;
                continue;
            };
            Self::timed(&mut message, ms);
            message["id"] = json!(id);
            message["type"] = json!(kind);
            if string(&message["type"]) == "assistant" {
                let mut parts = self.rows_of(&id, &mut thread.unreadable)?;
                if !parts.is_empty() {
                    // What an older build wrote into the message afterwards comes after them.
                    if let Value::Array(inline) = message["content"].take() {
                        parts.extend(inline);
                    }
                    message["content"] = Value::Array(parts);
                }
            }
            messages.push(message);
        }
        Ok(messages)
    }

    /// The first thing the user typed in a version 1 thread.
    fn old_first_words(&self, session: &str) -> Result<Option<String>> {
        let sql = format!(
            "SELECT id, data FROM message WHERE session_id = ?1 ORDER BY {} LIMIT 20",
            Self::order(&self.message),
        );
        let mut statement = self.conn.prepare_cached(&sql)?;
        let rows = statement.query_map([session], |row| Ok((text(row, 0)?, text(row, 1)?)))?;
        for row in rows {
            let (Some(id), body) = row? else { continue };
            if !Self::object(body).is_some_and(|info| info["role"] == "user") {
                continue;
            }
            let words = super::typed_words(&self.parts(&id, &mut 0)?);
            if words.is_some() {
                return Ok(words);
            }
        }
        Ok(None)
    }

    fn new_first_words(&self, session: &str) -> Result<Option<String>> {
        let sql = format!(
            "SELECT data FROM session_message WHERE session_id = ?1 AND type = 'user'
             ORDER BY {} LIMIT 1",
            Self::order(&self.rows),
        );
        let mut statement = self.conn.prepare_cached(&sql)?;
        let mut rows = statement.query_map([session], |row| text(row, 0))?;
        let body = rows.next().transpose()?.flatten();
        Ok(Self::object(body).map(|m| string(&m["text"]).chars().take(200).collect()))
    }
}

impl Importer for DbThreads {
    fn missing(&self) -> Vec<&'static str> {
        let Some(sessions) = self.new.as_ref().or(self.old.as_ref()) else {
            return Vec::new();
        };
        [
            ("titles", "title"),
            ("folders", "directory"),
            ("dates", "time_created"),
            ("the marks of archived threads", "time_archived"),
            ("the marks of subagents", "parent_id"),
        ]
        .into_iter()
        .filter(|(_, column)| !sessions.have.contains(*column))
        .map(|(fact, _)| fact)
        .collect()
    }

    fn list(&mut self) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        let mut newest = 0;
        let mut here = HashSet::new();
        if let Some(sessions) = &self.new {
            let counts = self.counts(
                "session_message",
                &self.rows,
                "WHERE type IN ('user', 'assistant', 'shell')",
            )?;
            for (id, facts) in self.threads(sessions)? {
                let (messages, last) = counts.get(&id).copied().unwrap_or_default();
                newest = newest.max(facts.updated_ms);
                here.insert(id.clone());
                let first = || self.new_first_words(&id).ok().flatten();
                found.push(facts.found(&id, messages, last, first));
            }
        }
        let mut from_old = HashSet::new();
        if let Some(sessions) = &self.old {
            let counts = self.counts("message", &self.message, "")?;
            for (id, facts) in self.threads(sessions)? {
                let waits = match &self.moving {
                    Some(Some(last)) => id < *last,
                    Some(None) => true,
                    None => false,
                };
                let gone = !waits && facts.updated_ms <= newest;
                if self.new.is_some() && (here.contains(&id) || gone) {
                    continue;
                }
                let (messages, last) = counts.get(&id).copied().unwrap_or_default();
                let first = || self.old_first_words(&id).ok().flatten();
                found.push(facts.found(&id, messages, last, first));
                from_old.insert(id);
            }
        }
        self.from_old = from_old;
        Ok(found)
    }

    fn read(&mut self, id: &str) -> Result<Thread> {
        let old = self.new.is_none() || self.from_old.contains(id);
        let sessions = if old { &self.old } else { &self.new };
        let sessions = sessions.as_ref().context("no such thread")?;
        let sql = format!("{} WHERE id = ?1", select(sessions));
        let (_, facts) = self
            .conn
            .query_row(&sql, [id], facts)
            .with_context(|| format!("reading the thread {id}"))?;
        self.fits(id, old)?;
        let mut thread = facts.thread();
        let folder = facts.folder.as_deref();
        if old {
            let messages = self.old_messages(id, &mut thread)?;
            v1::convert(messages, &facts.revert, folder, &mut thread);
        } else {
            let messages = self.new_messages(id, &mut thread)?;
            v2::convert(messages, &facts.revert, folder, &mut thread);
        }
        readable(thread)
    }
}
