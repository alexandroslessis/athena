//! Import threads over a real core on a temporary data folder, from made-up databases built here
//! in several versions of each source's schema. Nothing reads this machine's own folders: the
//! usual places are set to a temporary one, and every file is picked.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use athena_llm::conversation::message::{Message, MessageContent};
use athena_runtime::{RuntimeConfig, TurnOptions};
use athena_store::{SessionRecord, Store};
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, Role};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::turns::{SubmitTurn, TurnHooks, TurnSettings};

/// OpenCode's forms (CP11.20).
mod of_opencode;

/// The sources' ids, in the order the screen offers them.
const AGENT: &str = "agent";
const PORT: &str = "port";

/// 2025-03-01 and the minutes after it, in seconds.
const THEN: f64 = 1_740_787_200.0;

fn mock_base() -> &'static str {
    "http://127.0.0.1:9/v1"
}

struct Fixture {
    core: Arc<Core>,
    /// Where the made-up databases are.
    other: athena_testdir::TestDir,
    // Last: the core holds files in it until it drops.
    data: athena_testdir::TestDir,
}

fn fixture_at(base_url: &str) -> Fixture {
    let data = athena_testdir::tempdir().unwrap();
    std::fs::write(
        data.path().join("config.json"),
        json!({"providers": [{"id": "mock", "name": "Mock", "base_url": base_url}],
               "provider": "mock", "model": "m", "approvals": {"mode": "yolo"}})
        .to_string(),
    )
    .unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let other = athena_testdir::tempdir().unwrap();
    core.set_import_places(Places::under(&other.path().join("places")));
    Fixture { core, other, data }
}

fn fixture() -> Fixture {
    fixture_at(mock_base())
}

impl Fixture {
    fn scan(&self, source: &str, db: &Path) -> Scan {
        self.core.import_scan(source, db).unwrap()
    }

    fn import(&self, source: &str, db: &Path, ids: &[&str]) -> Outcome {
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        self.core
            .import_threads(source, db, &ids, &AtomicBool::new(false), &|_| {})
            .unwrap()
    }

    /// Imports one thread and returns its record and messages.
    fn one(&self, source: &str, db: &Path, id: &str) -> (SessionRecord, Vec<Message>) {
        let outcome = self.import(source, db, &[id]);
        assert_eq!(outcome.failed, [], "{id}");
        self.stored(&outcome.imported[0])
    }

    fn stored(&self, session: &str) -> (SessionRecord, Vec<Message>) {
        let store = self.core.runtime().store();
        let record = store.session(session).unwrap().unwrap();
        (record, store.load_messages(session).unwrap())
    }

    fn sessions(&self) -> usize {
        self.core
            .runtime()
            .store()
            .list_sessions(1_000_000)
            .unwrap()
            .len()
    }

    /// Nothing of a copy is left.
    fn no_copies(&self) {
        assert!(!self.data.path().join(WORK).exists());
    }
}

/// The other agent's tables as its current version has them.
const AGENT_SCHEMA: &str = "
CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT NOT NULL DEFAULT 'cli', model TEXT,
    title TEXT, cwd TEXT, started_at REAL NOT NULL, ended_at REAL, last_activity_at REAL,
    billing_provider TEXT, parent_session_id TEXT, archived INTEGER NOT NULL DEFAULT 0,
    end_reason TEXT,
    system_prompt TEXT);
CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL,
    role TEXT NOT NULL, content TEXT, tool_call_id TEXT, tool_calls TEXT, tool_name TEXT,
    timestamp REAL NOT NULL, reasoning TEXT, reasoning_content TEXT,
    active INTEGER NOT NULL DEFAULT 1, compacted INTEGER NOT NULL DEFAULT 0,
    _compressed_summary INTEGER NOT NULL DEFAULT 0);
";

/// An early version of them: only what a thread needs.
const AGENT_OLD: &str = "
CREATE TABLE sessions (id TEXT PRIMARY KEY, started_at REAL);
CREATE TABLE messages (session_id TEXT, role TEXT, content TEXT);
";

fn database(path: &Path, schema: &str) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(schema).unwrap();
    conn
}

struct Row<'a> {
    role: &'a str,
    content: Option<&'a str>,
    call: Option<&'a str>,
    calls: Option<Value>,
    reasoning: Option<&'a str>,
    active: bool,
    compacted: bool,
    summary: bool,
}

impl<'a> Row<'a> {
    fn new(role: &'a str, content: &'a str) -> Self {
        Row {
            role,
            content: Some(content),
            call: None,
            calls: None,
            reasoning: None,
            active: true,
            compacted: false,
            summary: false,
        }
    }

    fn answer(call: &'a str, content: &'a str) -> Self {
        Row {
            call: Some(call),
            ..Row::new("tool", content)
        }
    }
}

fn call(id: &str, name: &str, arguments: &str) -> Value {
    json!({"id": id, "type": "function", "function": {"name": name, "arguments": arguments}})
}

/// Adds rows to the session `session`, a second apart.
fn rows(conn: &Connection, session: &str, list: Vec<Row<'_>>) {
    let start: i64 = conn
        .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    for (i, row) in list.into_iter().enumerate() {
        conn.execute(
            "INSERT INTO messages (session_id, role, content, tool_call_id, tool_calls,
             timestamp, reasoning_content, active, compacted, _compressed_summary)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                session,
                row.role,
                row.content,
                row.call,
                row.calls.map(|c| match c {
                    Value::String(broken) => broken,
                    list => list.to_string(),
                }),
                THEN + 60.0 + (start + i as i64) as f64,
                row.reasoning,
                row.active,
                row.compacted,
                row.summary,
            ],
        )
        .unwrap();
    }
}

#[allow(clippy::too_many_arguments)]
fn session(
    conn: &Connection,
    id: &str,
    title: Option<&str>,
    cwd: Option<&str>,
    model: Option<&str>,
    provider: Option<&str>,
    parent: Option<&str>,
    archived: bool,
) {
    conn.execute(
        "INSERT INTO sessions (id, title, cwd, model, billing_provider, parent_session_id,
         archived, started_at, ended_at, system_prompt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'You are somebody else.')",
        params![
            id,
            title,
            cwd,
            model,
            provider,
            parent,
            archived,
            THEN,
            THEN + 30.0
        ],
    )
    .unwrap();
}

/// A database of the other agent with every kind of thread; `work` is the folder `talk` ran in.
fn agent_database(dir: &Path, work: &Path) -> PathBuf {
    let path = dir.join("state.db");
    let conn = database(&path, AGENT_SCHEMA);
    let work = work.display().to_string();
    session(
        &conn,
        "talk",
        Some("Fix the parser"),
        Some(&work),
        Some("old-model"),
        Some("mock"),
        None,
        false,
    );
    rows(
        &conn,
        "talk",
        vec![
            Row::new("session_meta", "{}"),
            Row {
                active: false,
                compacted: true,
                ..Row::new("user", "gone by compression")
            },
            Row {
                summary: true,
                ..Row::new("user", "[CONTEXT COMPACTION] earlier we read the parser")
            },
            Row::new("user", "Fix the parser"),
            Row {
                reasoning: Some("Read it first."),
                calls: Some(json!([
                    call("call_1", "read_file", r#"{"path":"a.rs"}"#),
                    call("call_2", "browser_click", "not json"),
                ])),
                content: None,
                ..Row::new("assistant", "")
            },
            Row::answer("call_1", "fn parse() {}"),
            // call_2 has no result, and a result has no call.
            Row::answer("call_9", "nobody asked"),
            Row {
                active: false,
                ..Row::new("user", "taken back")
            },
            Row::new("assistant", "Fixed."),
            Row {
                calls: Some(Value::String("{broken".into())),
                ..Row::new("assistant", "One more check.")
            },
        ],
    );
    session(
        &conn,
        "untitled",
        None,
        None,
        None,
        Some("elsewhere"),
        None,
        false,
    );
    rows(
        &conn,
        "untitled",
        vec![
            Row::new(
                "user",
                "\u{0}json:[{\"type\":\"text\",\"text\":\"What is in this picture?\"},{\"type\":\"image_url\",\"image_url\":{\"url\":\"data:image/png;base64,aGk=\"}},{\"type\":\"file\",\"file\":{\"filename\":\"plan.pdf\",\"path\":\"C:/nowhere/plan.pdf\"}}]",
            ),
            Row::new("assistant", "A plan."),
        ],
    );
    session(&conn, "old", Some("Archived"), None, None, None, None, true);
    rows(
        &conn,
        "old",
        vec![Row::new("user", "hi"), Row::new("assistant", "hello")],
    );
    session(
        &conn,
        "helper",
        Some("A helper"),
        None,
        None,
        None,
        Some("talk"),
        false,
    );
    rows(
        &conn,
        "helper",
        vec![Row::new("user", "count"), Row::new("assistant", "3")],
    );
    session(
        &conn,
        "empty",
        Some("Never used"),
        None,
        None,
        None,
        None,
        false,
    );
    path
}

fn texts(messages: &[Message]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| m.is_user_visible())
        .map(|m| m.as_concat_text())
        .filter(|t| !t.is_empty())
        .collect()
}

fn calls(messages: &[Message]) -> Vec<(String, String, Value)> {
    messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|c| match c {
            MessageContent::ToolRequest(r) => {
                let call = r.tool_call.as_ref().unwrap();
                Some((
                    r.id.clone(),
                    call.name.to_string(),
                    Value::Object(call.arguments.clone().unwrap_or_default()),
                ))
            }
            _ => None,
        })
        .collect()
}

fn results(messages: &[Message]) -> Vec<(String, String)> {
    messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|c| match c {
            MessageContent::ToolResponse(r) => {
                let text = r
                    .tool_result
                    .as_ref()
                    .unwrap()
                    .content
                    .iter()
                    .filter_map(|c| c.as_text().map(|t| t.text.clone()))
                    .collect::<String>();
                Some((r.id.clone(), text))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_of_the_other_agent_arrives_whole_in_no_project() {
    let fx = fixture();
    let work = fx.other.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let db = agent_database(fx.other.path(), &work);
    let scan = fx.scan(AGENT, &db);
    assert_eq!(scan.empty, 1);
    let mut listed: Vec<(&str, usize, bool)> = scan
        .threads
        .iter()
        .map(|t| (t.found.id.as_str(), t.found.messages, t.ticked_at_first()))
        .collect();
    listed.sort();
    assert_eq!(
        listed,
        [
            ("helper", 2, false),
            ("old", 2, false),
            ("talk", 5, true),
            ("untitled", 2, true)
        ]
    );
    let found = |id: &str| {
        scan.threads
            .iter()
            .find(|t| t.found.id == id)
            .unwrap()
            .found
            .clone()
    };
    assert_eq!(found("untitled").title, "What is in this picture?");
    assert_eq!(found("talk").created_ms, THEN as i64 * 1000);
    assert!(found("talk").updated_ms > found("talk").created_ms);
    assert!(found("helper").subagent && found("old").archived);

    let (record, messages) = fx.one(AGENT, &db, "talk");
    assert_eq!(record.title.as_deref(), Some("Fix the parser"));
    assert_eq!(record.created_at, THEN as i64 * 1000);
    assert_eq!(record.updated_at, found("talk").updated_ms);
    assert_eq!(
        (record.provider.as_str(), record.model.as_str()),
        ("mock", "old-model")
    );
    // In No project, in a scratch folder of its own; where it ran is said, to the reader only.
    assert!(fx.core.runtime().is_scratch_cwd(&record.id, &record.cwd));
    assert!(fx.core.project_data.kept_out().contains(&record.id));
    let note = format!(
        "*Imported from {}. It ran in* `{}`",
        sources()[0].name,
        work.display()
    );
    assert!(!messages[0].is_agent_visible());
    // Athena's prompt, never the old one.
    assert!(!record.system_prompt.contains("somebody else"));
    assert!(record.system_prompt.len() > 200);
    assert_eq!(
        texts(&messages),
        [
            note,
            format!(
                "*{} had compressed the earlier part of this thread. Its summary goes to the \
                 model; the original messages were not imported.*",
                sources()[0].name
            ),
            "Fix the parser".into(),
            "Fixed.".into(),
            "One more check.".into()
        ]
    );
    // The summary is for the model only; what compression and a rewind took out is gone.
    let all = format!("{messages:?}");
    assert!(all.contains("earlier we read the parser"));
    assert!(!all.contains("gone by compression") && !all.contains("taken back"));
    assert!(!all.contains("nobody asked"));
    assert_eq!(
        calls(&messages),
        [
            ("call_1".into(), "read_file".into(), json!({"path": "a.rs"})),
            (
                "call_2".into(),
                "browser_click".into(),
                json!({"arguments": "not json"})
            ),
        ]
    );
    assert_eq!(
        results(&messages),
        [
            ("call_1".into(), "fn parse() {}".into()),
            ("call_2".into(), history::NO_RESULT.into())
        ]
    );
    assert!(
        messages
            .iter()
            .flat_map(|m| &m.content)
            .any(|c| matches!(c, MessageContent::Thinking(t) if t.thinking == "Read it first."))
    );
    assert!(athena_tools::taint::load(fx.data.path(), &record.id).is_some());

    // A thread with no title, no folder and a provider that is not set up here.
    let (record, messages) = fx.one(AGENT, &db, "untitled");
    assert_eq!(record.title.as_deref(), Some("What is in this picture?"));
    assert_eq!(
        (record.provider.as_str(), record.model.as_str()),
        ("mock", "m")
    );
    assert!(fx.core.runtime().is_scratch_cwd(&record.id, &record.cwd));
    assert!(
        messages[0]
            .content
            .iter()
            .any(|c| matches!(c, MessageContent::Image(i) if i.data == "aGk="))
    );
    assert_eq!(
        texts(&messages),
        [
            "What is in this picture?\n[Attached file not found: plan.pdf]".to_string(),
            "A plan.".into()
        ]
    );
    // Tool results or not, its text came from a file.
    assert!(athena_tools::taint::load(fx.data.path(), &record.id).is_some());
    // A database of the current version lacks nothing.
    assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    fx.no_copies();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_early_version_of_the_tables_imports_too() {
    let fx = fixture();
    let db = fx.other.path().join("state.db");
    let conn = database(&db, AGENT_OLD);
    conn.execute_batch(
        "INSERT INTO sessions VALUES ('s', NULL);
         INSERT INTO messages VALUES ('s', 'user', 'first question');
         INSERT INTO messages VALUES ('s', 'assistant', 'an answer');
         INSERT INTO messages VALUES ('s', 'tool', 'an answer to nothing');
         INSERT INTO messages VALUES ('s', 'weather', 'sunny');
         INSERT INTO messages VALUES ('s', 'user', NULL);",
    )
    .unwrap();
    drop(conn);
    let scan = fx.scan(AGENT, &db);
    assert_eq!(scan.threads[0].found.title, "first question");
    assert_eq!(scan.threads[0].found.created_ms, 0);
    // What this version has no column for is said.
    for fact in ["titles", "models", "tool calls", "thinking"] {
        assert!(scan.missing.contains(&fact), "{fact}: {:?}", scan.missing);
    }
    let before = chrono::Utc::now().timestamp_millis();
    let outcome = fx.import(AGENT, &db, &["s"]);
    assert_eq!(outcome.unreadable, 2);
    let (record, messages) = fx.stored(&outcome.imported[0]);
    assert!(record.created_at >= before);
    assert_eq!(texts(&messages), ["first question", "an answer"]);
    // Messages without a time have the thread's, not 1970.
    assert!(messages.iter().all(|m| m.created >= before / 1000));
}

/// Older versions of the other agent end a thread when they compress it and go on in a new one
/// that names it as its parent; a branch does too. Neither is a subagent's.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_carries_another_on_is_not_a_subagents() {
    let fx = fixture();
    let db = fx.other.path().join("state.db");
    let conn = database(&db, AGENT_SCHEMA);
    let add = |id: &str, parent: Option<&str>, start: f64, end: f64, why: Option<&str>| {
        session(&conn, id, Some(id), None, None, None, parent, false);
        conn.execute(
            "UPDATE sessions SET started_at = ?2, ended_at = ?3, end_reason = ?4 WHERE id = ?1",
            params![id, start, end, why],
        )
        .unwrap();
        rows(&conn, id, vec![Row::new("user", "hi")]);
    };
    add("long", None, THEN, THEN + 100., Some("compression"));
    add(
        "long 2",
        Some("long"),
        THEN + 100.,
        THEN + 200.,
        Some("branched"),
    );
    add("branch", Some("long 2"), THEN + 201., THEN + 300., None);
    // Started while the first part still ran, or by a thread that just ended.
    add("helper", Some("long"), THEN + 50., THEN + 60., None);
    add("helper 2", Some("branch"), THEN + 250., THEN + 260., None);
    add("marked", Some("long"), THEN + 150., THEN + 160., None);
    conn.execute(
        "UPDATE sessions SET source = 'subagent' WHERE id = 'marked'",
        [],
    )
    .unwrap();
    let scan = fx.scan(AGENT, &db);
    let mut subagents: Vec<&str> = scan
        .threads
        .iter()
        .filter(|t| t.found.subagent)
        .map(|t| t.found.id.as_str())
        .collect();
    subagents.sort();
    assert_eq!(subagents, ["helper", "helper 2", "marked"]);
}

/// Times that cannot be do not reach the sidebar or the messages.
#[tokio::test(flavor = "multi_thread")]
async fn a_time_to_come_is_now() {
    let fx = fixture();
    let db = agent_database(fx.other.path(), fx.other.path());
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "UPDATE sessions SET last_activity_at = 9e10 WHERE id = 'talk';
         UPDATE messages SET timestamp = 9e18 WHERE session_id = 'talk' AND role = 'tool';",
    )
    .unwrap();
    drop(conn);
    let (record, messages) = fx.one(AGENT, &db, "talk");
    let now = chrono::Utc::now().timestamp_millis();
    assert_eq!(record.created_at, THEN as i64 * 1000);
    assert!(record.updated_at <= now);
    let times: Vec<i64> = messages.iter().map(|m| m.created).collect();
    assert!(
        times.iter().all(|t| *t >= THEN as i64 && *t <= now / 1000),
        "{times:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_look_shows_what_is_here_and_a_deleted_one_can_come_again() {
    let fx = fixture();
    let work = fx.other.path().join("work");
    let db = agent_database(fx.other.path(), &work);
    let first = fx.import(AGENT, &db, &["talk", "untitled"]);
    assert_eq!(first.imported.len(), 2);
    let scan = fx.scan(AGENT, &db);
    let state = |scan: &Scan, id: &str| {
        let listed = scan.threads.iter().find(|t| t.found.id == id).unwrap();
        (listed.imported.clone(), listed.ticked_at_first())
    };
    assert_eq!(
        state(&scan, "talk"),
        (Some(first.imported[0].clone()), false)
    );
    assert_eq!(state(&scan, "untitled").1, false);
    // Looking again stored nothing by itself.
    assert_eq!(fx.sessions(), 2);
    // Ticked all the same: a second copy, and the first is left as it is.
    let again = fx.import(AGENT, &db, &["talk"]);
    assert_ne!(again.imported[0], first.imported[0]);
    assert_eq!(fx.sessions(), 3);
    assert_eq!(
        state(&fx.scan(AGENT, &db), "talk").0,
        Some(again.imported[0].clone())
    );
    fx.core.delete_session(&again.imported[0]).await.unwrap();
    // The later copy is gone, the first is still here.
    assert_eq!(
        state(&fx.scan(AGENT, &db), "talk"),
        (Some(first.imported[0].clone()), false)
    );
    fx.core.delete_session(&first.imported[1]).await.unwrap();
    assert_eq!(state(&fx.scan(AGENT, &db), "untitled"), (None, true));
    // An archive record that cannot be read refuses the import rather than losing what it says.
    std::fs::write(fx.data.path().join("imports.json"), "{broken").unwrap();
    let kept_out = fx.core.project_data.kept_out();
    let refused = fx.import(AGENT, &db, &["untitled"]);
    assert_eq!(fx.core.project_data.kept_out(), kept_out);
    assert!(refused.imported.is_empty());
    assert!(
        refused.failed[0].1.contains("imports.json"),
        "{:?}",
        refused.failed
    );
    assert_eq!(
        std::fs::read_to_string(fx.data.path().join("imports.json")).unwrap(),
        "{broken"
    );
    assert_eq!(fx.sessions(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_source_is_read_from_a_copy_and_never_written() {
    let fx = fixture();
    let db = fx.other.path().join("state.db");
    // The other app is running: its rows are still in the write-ahead log.
    let live = database(&db, AGENT_SCHEMA);
    live.pragma_update(None, "journal_mode", "wal").unwrap();
    live.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    session(
        &live,
        "talk",
        Some("In the log"),
        None,
        None,
        None,
        None,
        false,
    );
    rows(
        &live,
        "talk",
        vec![Row::new("user", "hi"), Row::new("assistant", "hello")],
    );
    let wal = fx.other.path().join("state.db-wal");
    assert!(wal.is_file());
    let listing = || {
        let mut names: Vec<String> = std::fs::read_dir(fx.other.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let files = |path: &Path| {
        let meta = std::fs::metadata(path).unwrap();
        (std::fs::read(path).unwrap(), meta.modified().unwrap())
    };
    let before = (listing(), files(&db), files(&wal));
    let (record, messages) = fx.one(AGENT, &db, "talk");
    assert_eq!(record.title.as_deref(), Some("In the log"));
    assert_eq!(texts(&messages), ["hi", "hello"]);
    assert_eq!(before, (listing(), files(&db), files(&wal)));
    fx.no_copies();
    drop(live);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_of_five_thousand_messages_arrives_whole() {
    let fx = fixture();
    let db = fx.other.path().join("state.db");
    let conn = database(&db, AGENT_SCHEMA);
    session(&conn, "long", Some("Long"), None, None, None, None, false);
    conn.execute_batch("BEGIN").unwrap();
    let ids: Vec<String> = (0..1250).map(|i| format!("call_{i}")).collect();
    for (i, id) in ids.iter().enumerate() {
        let said = format!("step {i}");
        rows(
            &conn,
            "long",
            vec![
                Row::new("user", &said),
                Row {
                    calls: Some(json!([call(id, "terminal", r#"{"command":"ls"}"#)])),
                    ..Row::new("assistant", "")
                },
                Row::answer(id, "ok"),
                Row::new("assistant", "done"),
            ],
        );
    }
    conn.execute_batch("COMMIT").unwrap();
    drop(conn);
    assert_eq!(fx.scan(AGENT, &db).threads[0].found.messages, 3750);
    let (_, messages) = fx.one(AGENT, &db, "long");
    assert_eq!(messages.len(), 5000);
    assert_eq!(calls(&messages).len(), 1250);
    assert_eq!(results(&messages).len(), 1250);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_keeps_whole_threads_only() {
    let fx = fixture();
    let db = agent_database(fx.other.path(), fx.other.path());
    let ids: Vec<String> = ["talk", "untitled", "old"].map(str::to_string).into();
    // Pressed while the second is about to be read.
    let cancel = AtomicBool::new(false);
    let seen = std::sync::Mutex::new(Vec::new());
    let outcome = fx
        .core
        .import_threads(AGENT, &db, &ids, &cancel, &|progress| {
            seen.lock().unwrap().push(progress);
            if progress.done == 1 {
                cancel.store(true, Ordering::SeqCst);
            }
        })
        .unwrap();
    assert!(outcome.cancelled);
    assert_eq!(outcome.imported.len(), 1);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            Progress { done: 0, total: 3 },
            Progress { done: 1, total: 3 }
        ]
    );
    assert_eq!(fx.sessions(), 1);
    assert_eq!(fx.stored(&outcome.imported[0]).1.len(), 9);
    assert_eq!(fx.core.project_data.kept_out().len(), 1);
    // Pressed before the first: nothing.
    let outcome = fx
        .core
        .import_threads(AGENT, &db, &ids, &AtomicBool::new(true), &|_| {})
        .unwrap();
    assert!(outcome.cancelled && outcome.imported.is_empty());
    assert_eq!(fx.sessions(), 1);
    fx.no_copies();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_fails_is_named_and_leaves_nothing() {
    let fx = fixture();
    let db = agent_database(fx.other.path(), fx.other.path());
    let outcome = fx.import(AGENT, &db, &["no-such-thread", "empty", "old"]);
    assert_eq!(outcome.imported.len(), 1);
    assert_eq!(outcome.failed.len(), 2);
    assert_eq!(outcome.failed[1].0, "Never used");
    assert_eq!(fx.sessions(), 1);
    // A projects file that cannot be written: the thread cannot go to No project.
    std::fs::write(fx.data.path().join("projects.json"), "{broken").unwrap();
    let broken = fixture_reopened(&fx);
    let outcome = broken
        .import_threads(
            AGENT,
            &db,
            &["talk".to_string()],
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap();
    assert!(outcome.imported.is_empty(), "{outcome:?}");
    assert_eq!(outcome.failed[0].0, "Fix the parser");
    assert_eq!(
        broken.runtime().store().list_sessions(100).unwrap().len(),
        1
    );
}

/// A second core over the same data folder (a restart).
fn fixture_reopened(fx: &Fixture) -> Arc<Core> {
    let config = RuntimeConfig {
        data_dir: fx.data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    Core::new(config, tokio::runtime::Handle::current()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sweep_counts_an_imported_thread_from_when_it_came() {
    let fx = fixture();
    let db = agent_database(fx.other.path(), fx.other.path());
    let outcome = fx.import(AGENT, &db, &["talk"]);
    let swept = fx.core.auto_archive(30.0);
    assert!(swept.is_empty(), "{swept:?}");
    assert_eq!(
        fx.stored(&outcome.imported[0]).0.created_at,
        THEN as i64 * 1000
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn files_that_are_not_the_sources_database_say_so() {
    let fx = fixture();
    let db = agent_database(fx.other.path(), fx.other.path());
    let port = port_database(&fx.other.path().join("port"), PORT_SCHEMA);
    let error =
        |source: &str, path: &Path| format!("{:#}", fx.core.import_scan(source, path).unwrap_err());
    assert!(error(PORT, &db).contains(sources()[0].name));
    assert!(error(AGENT, &port).contains(sources()[1].name));
    let text = fx.other.path().join("notes.db");
    std::fs::write(
        &text,
        "not a database, just a long enough line of text to be read as one",
    )
    .unwrap();
    assert!(error(AGENT, &text).contains("can't be read as a database"));
    let other = fx.other.path().join("other.db");
    database(&other, "CREATE TABLE things (id TEXT);");
    assert!(error(AGENT, &other).contains("is not a database of"));
    assert!(error(PORT, &other).contains("is not a database of"));
    let empty = fx.other.path().join("nothing-here");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(error(AGENT, &empty).contains("There is no state.db"));
    assert!(error(AGENT, &fx.other.path().join("gone.db")).contains("is not a file"));
    assert!(fx.core.import_scan("nobody", &db).is_err());
    fx.no_copies();
    // A folder is as good as its database.
    assert_eq!(fx.scan(AGENT, fx.other.path()).threads.len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_usual_places_are_the_ones_given() {
    let fx = fixture();
    assert!(fx.core.import_usual(AGENT).unwrap().is_empty());
    // The folder the other agent's own environment variable would name.
    let home = fx.other.path().join("home-of-the-agent");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("state.db"), b"").unwrap();
    fx.core.set_import_places(Places {
        named: Some(home.clone()),
        ..Places::default()
    });
    assert_eq!(
        fx.core.import_usual(AGENT).unwrap(),
        [home.join("state.db")]
    );
    assert!(fx.core.import_usual(PORT).unwrap().is_empty());
}

#[test]
fn a_copy_left_by_a_crash_is_removed() {
    let data = athena_testdir::tempdir().unwrap();
    let left = data.path().join(WORK).join("x");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("copy.db"), b"x").unwrap();
    remove_copies(data.path());
    assert!(!data.path().join(WORK).exists());
    remove_copies(data.path());
}

/// The tables of the port: Athena's own.
const PORT_SCHEMA: &str = "
CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, cwd TEXT NOT NULL, provider TEXT NOT NULL,
    model TEXT NOT NULL, system_prompt TEXT NOT NULL, created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0);
CREATE TABLE messages (session_id TEXT NOT NULL, id TEXT NOT NULL, seq INTEGER NOT NULL,
    role TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (session_id, seq));
";

/// An early version: no pinned column, no model, no times.
const PORT_OLD: &str = "
CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT);
CREATE TABLE messages (session_id TEXT, json TEXT);
";

fn port_database(dir: &Path, schema: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("sessions.db");
    database(&path, schema);
    path
}

fn port_messages(conn: &Connection, session: &str, messages: &[String]) {
    for (seq, json) in messages.iter().enumerate() {
        let role = serde_json::from_str::<Value>(json)
            .ok()
            .and_then(|v| v["role"].as_str().map(str::to_string))
            .unwrap_or_else(|| "user".into());
        conn.execute(
            "INSERT INTO messages (session_id, id, seq, role, json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session, format!("m{seq}"), seq as i64, role, json],
        )
        .unwrap();
    }
}

fn stored_json(message: Message, id: &str) -> String {
    serde_json::to_string(&message.with_id(id)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_of_the_port_keeps_its_messages() {
    let fx = fixture();
    let dir = fx.other.path().join("port");
    let path = port_database(&dir, PORT_SCHEMA);
    let conn = Connection::open(&path).unwrap();
    let work = fx.other.path().join("work");
    std::fs::create_dir_all(work.join(".app/attachments")).unwrap();
    std::fs::write(work.join(".app/attachments/kept.txt"), "x").unwrap();
    conn.execute(
        "INSERT INTO sessions VALUES ('p1', 'Ported', ?1, 'nowhere', 'port-model',
         'You are somebody else.', 1700000000000, 1700000600000, 1)",
        [work.display().to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO sessions VALUES ('p2', NULL, ?1, 'mock', 'port-model', 's', 1700000000000,
         1700000000001, 0)",
        [fx.data.path().display().to_string()],
    )
    .unwrap();
    std::fs::write(
        dir.join("archived-sessions.json"),
        json!({"sessions": {"p2": {"at": 1, "auto": false}}}).to_string(),
    )
    .unwrap();
    let request = Message::assistant()
        .with_thinking("hm", "sig")
        .with_tool_request("t1", Ok(CallToolRequestParams::new("patch")))
        .with_tool_request("t2", Ok(CallToolRequestParams::new("patch")));
    let result = Message::user().with_tool_response(
        "t1",
        Ok(CallToolResult::success(vec![ContentBlock::text("patched")])),
    );
    port_messages(
        &conn,
        "p1",
        &[
            stored_json(
                Message::user()
                    .with_text("read these\n@file:.app/attachments/kept.txt\n@file:.app/attachments/lost.txt"),
                "a",
            ),
            stored_json(request, "b"),
            stored_json(result, "c"),
            "{broken".to_string(),
            r#"{"role":"assistant","created":5,"content":[{"type":"text","text":"done"},{"type":"hologram"}]}"#
                .to_string(),
            stored_json(
                Message::user()
                    .with_text("hidden from the screen")
                    .with_visibility(false, true),
                "d",
            ),
        ],
    );
    port_messages(
        &conn,
        "p2",
        &[stored_json(Message::user().with_text("Second one"), "a")],
    );
    // A network path is written down like any other folder, and never worked in.
    conn.execute(
        "INSERT INTO sessions VALUES ('p3', 'p3', ?1, 'mock', 'm', 's', 1, 1, 0)",
        [r"\\no-such-server\share\work"],
    )
    .unwrap();
    port_messages(
        &conn,
        "p3",
        &[stored_json(Message::user().with_text("x"), "a")],
    );
    drop(conn);
    let scan = fx.scan(PORT, &dir);
    assert_eq!(scan.threads[0].found.title, "Ported");
    assert_eq!(scan.threads[1].found.title, "Second one");
    assert!(scan.threads[1].found.archived && !scan.threads[1].ticked_at_first());
    assert!(!scan.threads[0].found.subagent);

    let outcome = fx.import(PORT, &dir, &["p1", "p2", "p3"]);
    assert_eq!(outcome.failed, []);
    assert_eq!(outcome.unreadable, 2);
    let (record, messages) = fx.stored(&outcome.imported[0]);
    assert_eq!(
        (record.created_at, record.updated_at),
        (1_700_000_000_000, 1_700_000_600_000)
    );
    assert_eq!(
        (record.provider.as_str(), record.model.as_str()),
        ("mock", "port-model")
    );
    assert!(!record.pinned);
    assert_eq!(
        messages[1].as_concat_text(),
        format!(
            "read these\n@file:`{}`\n[Attached file not found: lost.txt]",
            work.join(r".app\attachments\kept.txt").display()
        )
    );
    assert_eq!(
        results(&messages),
        [
            ("t1".into(), "patched".into()),
            ("t2".into(), history::NO_RESULT.into())
        ]
    );
    assert!(
        messages
            .iter()
            .any(|m| !m.is_user_visible() && m.is_agent_visible())
    );
    // Each works in a scratch folder of its own, whatever folder it ran in.
    for id in &outcome.imported {
        let (record, _) = fx.stored(id);
        assert!(
            fx.core.runtime().is_scratch_cwd(&record.id, &record.cwd),
            "{}",
            record.cwd
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_early_port_database_imports_too() {
    let fx = fixture();
    let path = port_database(&fx.other.path().join("port"), PORT_OLD);
    let conn = Connection::open(&path).unwrap();
    conn.execute("INSERT INTO sessions VALUES ('p', 'Early')", [])
        .unwrap();
    for json in [
        stored_json(Message::user().with_text("hi"), "a"),
        stored_json(Message::assistant().with_text("hello"), "b"),
    ] {
        conn.execute("INSERT INTO messages VALUES ('p', ?1)", [json])
            .unwrap();
    }
    drop(conn);
    assert_eq!(fx.scan(PORT, &path).threads[0].found.messages, 2);
    let (record, messages) = fx.one(PORT, &path, "p");
    assert_eq!(record.title.as_deref(), Some("Early"));
    assert_eq!(
        (record.provider.as_str(), record.model.as_str()),
        ("mock", "m")
    );
    assert_eq!(texts(&messages), ["hi", "hello"]);
}

/// What the port's side of [`Store`] writes reads back through the importer: the same tables.
#[tokio::test(flavor = "multi_thread")]
async fn a_database_written_by_todays_store_imports() {
    let fx = fixture();
    let path = fx.other.path().join("sessions.db");
    {
        let store = Store::open(&path).unwrap();
        let record = SessionRecord {
            id: "s".into(),
            title: Some("Stored".into()),
            cwd: "C:/nowhere".into(),
            provider: "p".into(),
            model: "x".into(),
            system_prompt: "s".into(),
            created_at: 1_000_000_000_000,
            updated_at: 1_000_000_000_500,
            pinned: false,
        };
        let messages = [
            Message::user().with_text("q").with_id("1"),
            Message::assistant().with_text("a").with_id("2"),
        ];
        store.insert_session(&record, &messages).unwrap();
    }
    let (record, messages) = fx.one(PORT, &path, "s");
    assert_eq!(record.title.as_deref(), Some("Stored"));
    assert_eq!(record.updated_at, 1_000_000_000_500);
    assert_eq!(texts(&messages)[1..], ["q".to_string(), "a".to_string()]);
}

struct Plain(Arc<Core>);

impl TurnHooks for Plain {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        let settings = crate::providers::Settings::load(self.0.data_dir());
        TurnSettings {
            provider: settings.provider(&record.provider).map(|p| p.runtime()),
            titles_configured: false,
            title_model: None,
        }
    }

    fn options(&self, session: &str) -> TurnOptions {
        self.0.turn_options(session)
    }
}

/// A provider that answers every turn with "going on".
async fn mock_provider() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "m"}]})))
        .mount(&server)
        .await;
    let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": "going on"},
        "finish_reason": "stop"}]});
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        ))
        .mount(&server)
        .await;
    server
}

/// Sends "and now?" in the thread `id` and returns the messages the provider got, after checking
/// that it got Athena's prompt and that every call in them has its result.
async fn turn_after(fx: &Fixture, server: &MockServer, id: &str) -> Vec<Value> {
    let core = fx.core.clone();
    let session = id.to_string();
    let hooks = Arc::new(Plain(core.clone()));
    tokio::task::spawn_blocking(move || {
        core.submit(
            &session,
            SubmitTurn {
                text: "and now?".into(),
                ..Default::default()
            },
            hooks,
        )
    })
    .await
    .unwrap()
    .unwrap();
    let started = Instant::now();
    while fx.core.is_live(id) || fx.core.runtime().is_running(id) {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the turn hangs"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (_, messages) = fx.stored(id);
    assert_eq!(texts(&messages).last().unwrap(), "going on");
    assert_eq!(messages.last().unwrap().role, Role::Assistant);

    let sent: Vec<Value> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .find_map(|body| {
            let messages = body["messages"].as_array()?.clone();
            messages
                .iter()
                .any(|m| m.to_string().contains("and now?"))
                .then_some(messages)
        })
        .expect("the turn's request");
    assert_eq!(sent[0]["role"], "system");
    // Every call is answered by the tool messages right after it, and nothing answers nothing.
    let mut open: Vec<String> = Vec::new();
    for message in &sent[1..] {
        if message["role"] == "tool" {
            let id = message["tool_call_id"].as_str().unwrap();
            let at = open.iter().position(|o| o == id);
            open.remove(at.unwrap_or_else(|| panic!("orphan result {id}")));
            continue;
        }
        assert!(open.is_empty(), "no result for {open:?} before {message}");
        for call in message["tool_calls"].as_array().into_iter().flatten() {
            open.push(call["id"].as_str().unwrap().to_string());
        }
    }
    assert!(open.is_empty());
    sent
}

/// A turn after an import: what the provider gets is Athena's prompt and a history in which each
/// call has its result.
#[tokio::test(flavor = "multi_thread")]
async fn an_imported_thread_goes_on() {
    let server = mock_provider().await;
    let fx = fixture_at(&format!("{}/v1", server.uri()));
    let db = agent_database(fx.other.path(), fx.other.path());
    let (record, _) = fx.one(AGENT, &db, "talk");
    let sent = turn_after(&fx, &server, &record.id).await;
    let system = sent[0]["content"].to_string();
    assert!(!system.contains("somebody else"), "{system}");
    let whole = Value::Array(sent).to_string();
    assert!(whole.contains("call_2") && whole.contains(history::NO_RESULT));
    assert!(whole.contains("earlier we read the parser"));
    assert!(!whole.contains("had compressed the earlier part"));
}
