//! OpenCode (CP11.20): made-up data in each form it is read in (the database of version 1 and of
//! version 2, the `storage` folder of JSON files, the exported file), written from its published
//! table and message definitions.

use super::*;

const OPENCODE: &str = "opencode";

/// 2025-03-01 in milliseconds.
const MS: i64 = 1_740_787_200_000;

/// The tables of version 1, the columns that are read and some that are not.
const V1_SCHEMA: &str = "
CREATE TABLE session (id TEXT PRIMARY KEY, project_id TEXT, parent_id TEXT, slug TEXT,
    directory TEXT NOT NULL, title TEXT NOT NULL, version TEXT, model TEXT, revert TEXT,
    time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, time_archived INTEGER);
CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
    time_created INTEGER NOT NULL, time_updated INTEGER, data TEXT NOT NULL);
CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT NOT NULL, session_id TEXT NOT NULL,
    time_created INTEGER, time_updated INTEGER, data TEXT NOT NULL);
";

/// What version 2 adds to the same file.
const V2_SCHEMA: &str = "
CREATE TABLE session_v2 (id TEXT PRIMARY KEY, parent_id TEXT, fork_session_id TEXT,
    directory TEXT NOT NULL, title TEXT, model TEXT, revert TEXT,
    time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, time_archived INTEGER);
CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL,
    seq INTEGER NOT NULL, time_created INTEGER, data TEXT NOT NULL);
CREATE TABLE session_part (message_id TEXT NOT NULL, session_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL, type TEXT NOT NULL, call_id TEXT, data TEXT NOT NULL,
    PRIMARY KEY (message_id, ordinal));
";

/// A thread of version 1: `(info, parts)` for each message. The ids follow the thread's.
struct Talk {
    id: &'static str,
    messages: Vec<(Value, Vec<Value>)>,
}

impl Talk {
    fn new(id: &'static str) -> Self {
        Self {
            id,
            messages: Vec::new(),
        }
    }

    fn next(&self) -> (String, i64) {
        let n = self.messages.len() + 1;
        (format!("msg_{}_{n:02}", self.id), MS + 1000 * n as i64)
    }

    fn user(mut self, parts: Vec<Value>) -> Self {
        let (id, at) = self.next();
        let info = json!({"id": id, "role": "user", "time": {"created": at},
            "agent": "build", "model": {"providerID": "mock", "modelID": "first-model"},
            "system": "You are somebody else."});
        self.messages.push((info, parts));
        self
    }

    fn assistant(mut self, extra: Value, parts: Vec<Value>) -> Self {
        let (id, at) = self.next();
        let mut info = json!({"id": id, "role": "assistant",
            "time": {"created": at, "completed": at + 500},
            "providerID": "mock", "modelID": "open-model", "finish": "stop"});
        for (key, value) in extra.as_object().unwrap() {
            info[key] = value.clone();
        }
        self.messages.push((info, parts));
        self
    }
}

fn text(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn synthetic(text: &str) -> Value {
    json!({"type": "text", "text": text, "synthetic": true})
}

fn tool(call: &str, name: &str, state: Value) -> Value {
    json!({"type": "tool", "callID": call, "tool": name, "state": state})
}

fn done(output: &str) -> Value {
    json!({"status": "completed", "input": {"command": "ls"}, "output": output, "title": "t",
           "metadata": {}, "time": {"start": 1, "end": 2}})
}

/// The id a part gets: by message and place.
fn part_id(message: &str, at: usize) -> String {
    format!("prt_{message}_{at:02}")
}

/// A thread with every kind of part; `notes` is a file that is there.
fn talk(notes: &Path) -> Talk {
    let url = url::Url::from_file_path(notes).unwrap().to_string();
    let gone = url::Url::from_file_path(notes.with_file_name("gone.txt"))
        .unwrap()
        .to_string();
    Talk::new("talk")
        .user(vec![
            text("Look at my notes"),
            synthetic("Called the Read tool with the following input: {}"),
            synthetic("the secret is 42"),
            json!({"type": "file", "mime": "text/plain", "filename": "my notes.txt", "url": url}),
            json!({"type": "file", "mime": "text/plain", "filename": "gone.txt", "url": gone}),
            json!({"type": "file", "mime": "image/png", "filename": "a.png",
                   "url": "data:image/png;base64,aGk="}),
            json!({"type": "file", "mime": "application/pdf", "filename": "plan.pdf",
                   "url": "data:application/pdf;base64,aGk="}),
            json!({"type": "text", "text": "a remark to myself", "ignored": true}),
            json!({"type": "hologram"}),
        ])
        .assistant(
            json!({}),
            vec![
                json!({"type": "step-start", "snapshot": "x"}),
                json!({"type": "reasoning", "text": "List the folder.", "time": {"start": 1}}),
                text("Looking."),
                tool("call_1", "bash", done("a.rs\nb.rs")),
                tool(
                    "call_2",
                    "read",
                    json!({"status": "error", "input": {"filePath": "c"}, "error": "no such file",
                           "time": {"start": 1, "end": 2}}),
                ),
                json!({"type": "step-finish", "reason": "tool-calls", "cost": 0}),
                json!({"type": "step-start"}),
                tool(
                    "call_3",
                    "bash",
                    json!({"status": "running", "input": {"command": "sleep"},
                           "time": {"start": 1}}),
                ),
                json!({"type": "patch", "hash": "h", "files": []}),
                json!({"type": "brand-new-thing"}),
            ],
        )
        .user(vec![text("Thanks")])
        .assistant(
            json!({"error": {"name": "APIError", "data": {"message": "rate limited"}}}),
            vec![text("Half an ans")],
        )
}

struct Thread1<'a> {
    id: &'a str,
    title: &'a str,
    parent: Option<&'a str>,
    archived: bool,
    revert: Option<Value>,
    updated: i64,
}

fn thread<'a>(id: &'a str, title: &'a str) -> Thread1<'a> {
    Thread1 {
        id,
        title,
        parent: None,
        archived: false,
        revert: None,
        updated: MS + 60_000,
    }
}

/// Writes a thread into version 1's tables.
fn store(conn: &Connection, session: Thread1<'_>, talk: &Talk) {
    conn.execute(
        "INSERT INTO session (id, parent_id, directory, title, revert, time_created,
         time_updated, time_archived) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            session.id,
            session.parent,
            "C:\\work\\parser",
            session.title,
            session.revert.map(|r| r.to_string()),
            MS,
            session.updated,
            session.archived.then_some(MS),
        ],
    )
    .unwrap();
    for (info, parts) in &talk.messages {
        let id = info["id"].as_str().unwrap();
        // The rows hold the body without its ids.
        let mut body = info.clone();
        body.as_object_mut().unwrap().remove("id");
        conn.execute(
            "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
            params![
                id,
                session.id,
                info["time"]["created"].as_i64().unwrap(),
                body.to_string()
            ],
        )
        .unwrap();
        for (at, part) in parts.iter().enumerate() {
            conn.execute(
                "INSERT INTO part (id, message_id, session_id, data) VALUES (?1, ?2, ?3, ?4)",
                params![part_id(id, at), id, session.id, part.to_string()],
            )
            .unwrap();
        }
    }
}

fn small(id: &'static str) -> Talk {
    Talk::new(id)
        .user(vec![text("count them")])
        .assistant(json!({}), vec![text("three")])
}

/// A version 1 database with every kind of thread.
fn v1_database(dir: &Path) -> PathBuf {
    let notes = dir.join("my notes.txt");
    std::fs::write(&notes, "x").unwrap();
    let path = dir.join("opencode.db");
    let conn = database(&path, V1_SCHEMA);
    store(&conn, thread("talk", "Fix the parser"), &talk(&notes));
    store(
        &conn,
        thread("untitled", "New session - 2025-03-01T00:00:00.000Z"),
        &small("untitled"),
    );
    let mut helper = thread("helper", "Child session - 2025-03-01T00:00:00.000Z");
    helper.parent = Some("talk");
    store(&conn, helper, &small("helper"));
    let mut old = thread("old", "Put away");
    old.archived = true;
    store(&conn, old, &small("old"));
    store(&conn, thread("empty", "Never used"), &Talk::new("empty"));
    path
}

fn listed(scan: &Scan) -> Vec<(&str, &str, usize, bool)> {
    let mut list: Vec<(&str, &str, usize, bool)> = scan
        .threads
        .iter()
        .map(|t| {
            (
                t.found.id.as_str(),
                t.found.title.as_str(),
                t.found.messages,
                t.ticked_at_first(),
            )
        })
        .collect();
    list.sort();
    list
}

/// What the model gets of a thread.
fn for_model(messages: &[Message]) -> String {
    messages
        .iter()
        .filter(|m| m.is_agent_visible())
        .map(|m| format!("{:?}", m.content))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_of_version_1_arrives_whole() {
    let server = mock_provider().await;
    let fx = fixture_at(&format!("{}/v1", server.uri()));
    let db = v1_database(fx.other.path());
    let scan = fx.scan(OPENCODE, &db);
    assert_eq!(scan.empty, 1);
    assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    assert_eq!(
        listed(&scan),
        [
            ("helper", "count them", 2, false),
            ("old", "Put away", 2, false),
            ("talk", "Fix the parser", 4, true),
            ("untitled", "count them", 2, true),
        ]
    );
    let found = |id: &str| {
        let listed = scan.threads.iter().find(|t| t.found.id == id).unwrap();
        listed.found.clone()
    };
    assert!(found("helper").subagent && found("old").archived);
    assert_eq!(found("talk").folder.as_deref(), Some(r"C:\work\parser"));

    // A title OpenCode made up gives way to the first words.
    let (record, _) = fx.one(OPENCODE, &db, "untitled");
    assert_eq!(record.title.as_deref(), Some("count them"));

    let outcome = fx.import(OPENCODE, &db, &["talk"]);
    assert_eq!(outcome.failed, []);
    // The two parts of unknown kinds.
    assert_eq!(outcome.unreadable, 2);
    let (record, messages) = fx.stored(&outcome.imported[0]);
    assert_eq!(record.created_at, MS);
    assert_eq!(record.updated_at, MS + 60_000);
    assert_eq!(
        (record.provider.as_str(), record.model.as_str()),
        ("mock", "open-model")
    );
    assert!(!record.system_prompt.contains("somebody else"));
    assert!(athena_tools::taint::load(fx.data.path(), &record.id).is_some());

    // The reader sees what was typed and what was attached, not what OpenCode added.
    let notes = fx.other.path().join("my notes.txt");
    let prompt = messages
        .iter()
        .find(|m| m.is_user_visible() && m.role == Role::User)
        .unwrap();
    let shown = crate::transcript::shown_prompt(prompt, None).text;
    assert!(shown.starts_with("Look at my notes"), "{shown}");
    let sent = prompt.as_concat_text();
    assert!(sent.contains("the secret is 42") && !shown.contains("the secret"));
    assert!(shown.contains("a remark to myself") && !sent.contains("a remark"));
    let reference = format!("@file:`{}`", notes.display());
    assert!(sent.contains(&reference), "{sent}");
    assert!(
        sent.contains("[Attached file not found: gone.txt]"),
        "{sent}"
    );
    assert!(
        sent.contains("[Attached file not kept: plan.pdf]"),
        "{sent}"
    );
    assert!(
        prompt
            .content
            .iter()
            .any(|c| matches!(c, MessageContent::Image(i) if i.data == "aGk="))
    );
    assert_eq!(
        calls(&messages)
            .iter()
            .map(|c| (c.0.as_str(), c.1.as_str()))
            .collect::<Vec<_>>(),
        [("call_1", "bash"), ("call_2", "read"), ("call_3", "bash")]
    );
    assert_eq!(
        results(&messages),
        [
            ("call_1".into(), "a.rs\nb.rs".into()),
            ("call_2".into(), "no such file".into()),
            ("call_3".into(), history::NO_RESULT.into()),
        ]
    );
    // The failed reply stays for the reader and is not sent again.
    assert!(texts(&messages).contains(&"Half an ans".to_string()));
    assert!(!for_model(&messages).contains("Half an ans"));
    assert!(format!("{messages:?}").contains("List the folder."));

    let request = Value::Array(turn_after(&fx, &server, &record.id).await).to_string();
    assert!(request.contains("the secret is 42") && request.contains("call_3"));
    assert!(!request.contains("a remark to myself") && !request.contains("Half an ans"));
    assert!(!request.contains("somebody else"));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_compacted_is_kept_from_the_model_and_what_was_undone_is_left_out() {
    let fx = fixture();
    let path = fx.other.path().join("opencode.db");
    let conn = database(&path, V1_SCHEMA);
    let long = Talk::new("long")
        .user(vec![text("the oldest question")])
        .assistant(json!({}), vec![text("the oldest answer")])
        .user(vec![text("a question kept")])
        .assistant(json!({}), vec![text("an answer kept")])
        .user(vec![json!({"type": "compaction", "auto": true,
            "tail_start_id": "msg_long_03"})])
        .assistant(
            json!({"summary": true, "parentID": "msg_long_05"}),
            vec![text("In short: a parser.")],
        )
        .user(vec![text("go on")])
        .assistant(json!({}), vec![text("going")])
        .user(vec![text("undone question")])
        .assistant(json!({}), vec![text("undone answer")]);
    let mut session = thread("long", "Long");
    session.revert = Some(json!({"messageID": "msg_long_09"}));
    store(&conn, session, &long);
    // A compaction that failed changes nothing.
    let failed = Talk::new("failed")
        .user(vec![text("first")])
        .assistant(json!({}), vec![text("second")])
        .user(vec![json!({"type": "compaction", "auto": true})])
        .assistant(
            json!({"summary": true, "parentID": "msg_failed_03",
                   "error": {"name": "APIError"}}),
            vec![text("half a summary")],
        );
    store(&conn, thread("failed", "Failed"), &failed);
    drop(conn);

    let (_, messages) = fx.one(OPENCODE, &path, "long");
    let shown = texts(&messages);
    assert_eq!(
        shown[1..],
        [
            "the oldest question",
            "the oldest answer",
            "a question kept",
            "an answer kept",
            "*OpenCode had compressed the earlier part of this thread. The model gets its summary \
             in its place.*",
            "go on",
            "going",
        ]
        .map(str::to_string)
    );
    let model = for_model(&messages);
    for sent in [
        "a question kept",
        "What did we do so far?",
        "In short",
        "going",
    ] {
        assert!(model.contains(sent), "{sent}");
    }
    for kept_back in ["the oldest", "undone", "had compressed"] {
        assert!(!model.contains(kept_back), "{kept_back}");
    }
    assert!(!format!("{messages:?}").contains("undone"));

    let (_, messages) = fx.one(OPENCODE, &path, "failed");
    assert_eq!(
        texts(&messages)[1..],
        ["first", "second"].map(str::to_string)
    );
    assert!(for_model(&messages).contains("first"));
    assert!(!format!("{messages:?}").contains("half a summary"));
}

/// A message of version 2's `session_message`.
fn row(conn: &Connection, session: &str, seq: i64, kind: &str, data: Value) {
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, time_created, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            format!("msg_{session}_{seq:02}"),
            session,
            kind,
            seq,
            MS + seq * 1000,
            data.to_string()
        ],
    )
    .unwrap();
}

fn v2_session(conn: &Connection, id: &str, title: Option<&str>, parent: Option<&str>, at: i64) {
    conn.execute(
        "INSERT INTO session_v2 (id, parent_id, directory, title, model, time_created,
         time_updated) VALUES (?1, ?2, 'C:/work/parser', ?3, ?4, ?5, ?6)",
        params![
            id,
            parent,
            title,
            json!({"id": "second-model", "providerID": "mock"}).to_string(),
            MS,
            at
        ],
    )
    .unwrap();
}

/// What version 2 says of a thread, as `session_message` rows. The reply's parts have rows of
/// their own, as version 2 writes them.
fn v2_talk() -> Vec<(&'static str, Value)> {
    let time = |n: i64| json!({"created": MS + n * 1000});
    vec![
        ("agent-switched", json!({"agent": "build", "time": time(1)})),
        (
            "system",
            json!({"text": "You are somebody else.", "time": time(2)}),
        ),
        (
            "user",
            json!({"text": "the oldest question", "time": time(3)}),
        ),
        (
            "compaction",
            json!({"status": "completed", "reason": "auto", "summary": "In short: a parser.",
                   "time": time(4)}),
        ),
        (
            "user",
            json!({"text": "Look at this", "time": time(5), "files": [
                {"data": "aGVsbG8gZmlsZQ==", "mime": "text/plain", "name": "hello.txt",
                 "source": {"type": "inline"}},
                {"data": "aGk=", "mime": "image/png", "name": "a.png",
                 "source": {"type": "inline"}},
                {"uri": "media:abc", "mime": "application/pdf", "name": "plan.pdf"},
            ]}),
        ),
        (
            "synthetic",
            json!({"text": "a note for the model", "time": time(6)}),
        ),
        (
            "skill",
            json!({"skill": "s", "name": "review", "text": "Review carefully.", "time": time(7)}),
        ),
        (
            "shell",
            json!({"command": "git status", "status": "exited",
                   "output": {"output": "clean\n"}, "time": time(8)}),
        ),
        (
            "assistant",
            json!({"agent": "build", "model": {"id": "second-model", "providerID": "mock"},
                   "content": [], "time": time(9)}),
        ),
        ("idle", json!({"outcome": "succeeded", "time": time(10)})),
        ("teleport", json!({"time": time(11)})),
        ("user", json!({"text": "undone question", "time": time(12)})),
    ]
}

fn v2_parts() -> Vec<Value> {
    vec![
        json!({"type": "reasoning", "text": "Read it."}),
        json!({"type": "text", "text": "Reading."}),
        json!({"type": "tool", "id": "call_1", "name": "shell", "state": {"status": "completed",
            "input": {"command": "cat a"}, "content": [
                {"type": "text", "text": "contents of a"},
                {"type": "file", "uri": "media:def", "mime": "image/png", "name": "shot.png"}]}}),
        json!({"type": "tool", "id": "call_2", "name": "patch", "state": {"status": "error",
            "input": {}, "error": {"type": "x", "message": "it did not apply"}}}),
        json!({"type": "tool", "id": "call_3", "name": "shell",
               "state": {"status": "streaming", "input": "{\"comma"}}),
        json!({"type": "hologram"}),
    ]
}

/// A database that version 2 took over: its threads in its tables, version 1's left behind.
fn v2_database(dir: &Path) -> PathBuf {
    let path = dir.join("opencode.db");
    let conn = database(&path, V1_SCHEMA);
    conn.execute_batch(V2_SCHEMA).unwrap();
    // Migrated into version 2 (its old rows stay), deleted in version 2, and made by version 1
    // after the user went back to it.
    store(&conn, thread("talk", "Old rows of it"), &small("talk"));
    store(&conn, thread("deleted", "Deleted in 2"), &small("deleted"));
    let mut back = thread("back", "Back in 1");
    back.updated = MS + 900_000;
    store(&conn, back, &small("back"));

    v2_session(&conn, "talk", Some("In version 2"), None, MS + 100_000);
    for (seq, (kind, data)) in v2_talk().into_iter().enumerate() {
        row(&conn, "talk", seq as i64 + 1, kind, data);
    }
    for (ordinal, part) in v2_parts().into_iter().enumerate() {
        conn.execute(
            "INSERT INTO session_part VALUES ('msg_talk_09', 'talk', ?1, ?2, NULL, ?3)",
            params![
                ordinal as i64,
                part["type"].as_str().unwrap(),
                part.to_string()
            ],
        )
        .unwrap();
    }
    conn.execute(
        "UPDATE session_v2 SET revert = ?1 WHERE id = 'talk'",
        [json!({"messageID": "msg_talk_12"}).to_string()],
    )
    .unwrap();
    v2_session(&conn, "child", None, Some("talk"), MS + 50_000);
    row(
        &conn,
        "child",
        1,
        "user",
        json!({"text": "count the files", "time": {"created": MS}}),
    );
    path
}

/// What the reader sees of a thread.
fn for_reader(messages: &[Message]) -> String {
    messages
        .iter()
        .filter(|m| m.is_user_visible())
        .map(|m| match m.role {
            Role::User => crate::transcript::shown_prompt(m, None).text,
            Role::Assistant => m.as_concat_text(),
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn check_v2(messages: &[Message]) {
    let shown = for_reader(messages);
    for line in [
        "the oldest question",
        "had compressed",
        "Look at this",
        "[Attached file: hello.txt]",
        "[Attached file not kept: plan.pdf]",
        "[Skill loaded: review]",
        "Ran in the shell: `git status`",
        "Reading.",
    ] {
        assert!(shown.contains(line), "{line}: {shown}");
    }
    assert!(!shown.contains("hello file") && !shown.contains("Review carefully"));
    let model = for_model(messages);
    for sent in [
        "In short",
        "hello file",
        "a note for the model",
        "Review carefully.",
        "clean",
        "contents of a",
        "it did not apply",
    ] {
        assert!(model.contains(sent), "{sent}");
    }
    assert!(!model.contains("the oldest question"));
    let all = format!("{messages:?}");
    for gone in ["undone question", "somebody else"] {
        assert!(!all.contains(gone), "{gone}");
    }
    assert!(all.contains("Read it."));
    assert_eq!(
        results(messages),
        [
            (
                "call_1".into(),
                "contents of a\n[Attached image not kept: shot.png]".into()
            ),
            ("call_2".into(), "it did not apply".into()),
            ("call_3".into(), history::NO_RESULT.into()),
        ]
    );
    assert_eq!(calls(messages)[2].2, json!({"arguments": "{\"comma"}));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_database_version_2_took_over_is_read_from_its_tables() {
    let server = mock_provider().await;
    let fx = fixture_at(&format!("{}/v1", server.uri()));
    let db = v2_database(fx.other.path());
    let scan = fx.scan(OPENCODE, &db);
    assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    // What was deleted in version 2 does not come back.
    assert_eq!(
        listed(&scan),
        [
            ("back", "Back in 1", 2, true),
            ("child", "count the files", 1, false),
            ("talk", "In version 2", 5, true),
        ]
    );
    let outcome = fx.import(OPENCODE, &db, &["talk", "back"]);
    assert_eq!(outcome.failed, []);
    // A message and a part of unknown kinds.
    assert_eq!(outcome.unreadable, 2);
    let (record, messages) = fx.stored(&outcome.imported[0]);
    assert_eq!(record.title.as_deref(), Some("In version 2"));
    assert_eq!(
        (record.provider.as_str(), record.model.as_str()),
        ("mock", "second-model")
    );
    check_v2(&messages);
    let (_, back) = fx.stored(&outcome.imported[1]);
    assert_eq!(
        texts(&back)[1..],
        ["count them", "three"].map(str::to_string)
    );
    let request = Value::Array(turn_after(&fx, &server, &record.id).await).to_string();
    assert!(request.contains("In short") && !request.contains("the oldest question"));
}

/// The `storage` folder of the versions before the database, under `data`.
fn storage_folder(data: &Path) -> PathBuf {
    let storage = data.join("storage");
    let write = |path: PathBuf, value: &Value| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, value.to_string()).unwrap();
    };
    let session = |id: &str, parent: Option<&str>, title: &str| {
        write(
            storage.join(format!("session/proj/{id}.json")),
            &json!({"id": id, "projectID": "proj", "parentID": parent, "title": title,
                    "directory": "C:\\work\\parser",
                    "time": {"created": MS, "updated": MS + 60_000}}),
        );
    };
    let talk = |talk: Talk| {
        for (info, parts) in &talk.messages {
            let id = info["id"].as_str().unwrap();
            write(storage.join(format!("message/{}/{id}.json", talk.id)), info);
            for (at, part) in parts.iter().enumerate() {
                write(
                    storage.join(format!("part/{id}/{}.json", part_id(id, at))),
                    part,
                );
            }
        }
    };
    session("talk", None, "Fix the parser");
    talk(self::talk(&data.join("my notes.txt")));
    session("helper", Some("talk"), "A helper");
    talk(small("helper"));
    session("empty", None, "Never used");
    storage
}

#[tokio::test(flavor = "multi_thread")]
async fn the_storage_folder_of_json_files_imports() {
    let fx = fixture();
    let data = fx.other.path().join("data");
    let storage = storage_folder(&data);
    std::fs::write(data.join("my notes.txt"), "x").unwrap();
    // The folder that holds `storage` is as good as `storage`.
    let scan = fx.scan(OPENCODE, &data);
    assert_eq!(scan.empty, 1);
    assert_eq!(
        listed(&scan),
        [
            ("helper", "A helper", 2, false),
            ("talk", "Fix the parser", 4, true)
        ]
    );
    assert_eq!(fx.scan(OPENCODE, &storage).threads.len(), 2);
    // A file that does not read is counted.
    std::fs::write(storage.join("part/msg_talk_03/prt_zz.json"), "{broken").unwrap();
    let outcome = fx.import(OPENCODE, &storage, &["talk"]);
    assert_eq!(outcome.failed, []);
    assert_eq!(outcome.unreadable, 3);
    let (record, messages) = fx.stored(&outcome.imported[0]);
    assert_eq!(record.model, "open-model");
    assert_eq!(calls(&messages).len(), 3);
    assert_eq!(results(&messages)[0].1, "a.rs\nb.rs");
    fx.no_copies();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_exported_file_of_either_version_imports() {
    let fx = fixture();
    let talk = talk(&fx.other.path().join("my notes.txt"));
    let messages: Vec<Value> = talk
        .messages
        .iter()
        .map(|(info, parts)| json!({"info": info, "parts": parts}))
        .collect();
    let v1 = fx.other.path().join("v1.json");
    let doc = json!({"info": {"id": "talk", "title": "Fix the parser",
        "directory": "C:\\work\\parser", "time": {"created": MS, "updated": MS + 60_000}},
        "messages": messages});
    // As Windows PowerShell's `>` writes it: UTF-16 with a byte order mark.
    let mut wide = vec![0xff, 0xfe];
    wide.extend(
        serde_json::to_string_pretty(&doc)
            .unwrap()
            .encode_utf16()
            .flat_map(u16::to_le_bytes),
    );
    std::fs::write(&v1, wide).unwrap();
    let scan = fx.scan(OPENCODE, &v1);
    assert_eq!(listed(&scan), [("talk", "Fix the parser", 4, true)]);
    let (record, messages) = fx.one(OPENCODE, &v1, "talk");
    assert_eq!(record.created_at, MS);
    assert_eq!(calls(&messages).len(), 3);

    let parts = v2_parts();
    let messages: Vec<Value> = v2_talk()
        .into_iter()
        .enumerate()
        .map(|(seq, (kind, mut data))| {
            data["id"] = json!(format!("msg_talk_{:02}", seq + 1));
            data["type"] = json!(kind);
            if kind == "assistant" {
                data["content"] = json!(parts);
            }
            data
        })
        .collect();
    let v2 = fx.other.path().join("v2.json");
    let doc = json!({"info": {"id": "talk", "title": "In version 2", "parentID": "other",
        "location": {"directory": "C:/work/parser"}, "revert": {"messageID": "msg_talk_12"},
        "model": {"id": "second-model", "providerID": "mock"},
        "time": {"created": MS, "updated": MS + 60_000}}, "messages": messages});
    std::fs::write(&v2, doc.to_string()).unwrap();
    let scan = fx.scan(OPENCODE, &v2);
    assert_eq!(
        scan.threads[0].found.folder.as_deref(),
        Some(r"C:\work\parser")
    );
    assert!(scan.threads[0].found.subagent);
    // The same thread as from the other file: it says it is here.
    assert!(scan.threads[0].imported.is_some());
    let (_, messages) = fx.one(OPENCODE, &v2, "talk");
    check_v2(&messages);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_that_cannot_be_read_points_to_the_export() {
    let fx = fixture();
    let refused = |path: &Path| {
        let error = format!("{:#}", fx.core.import_scan(OPENCODE, path).unwrap_err());
        assert!(error.contains("opencode export"), "{error}");
        error
    };
    let other = fx.other.path().join("later.db");
    database(
        &other,
        "CREATE TABLE session (id TEXT); CREATE TABLE turns (id TEXT);",
    );
    refused(&other);
    // Version 2's threads with their messages kept some later way: not version 1's leftovers.
    let moved = fx.other.path().join("moved.db");
    let conn = database(&moved, V1_SCHEMA);
    store(&conn, thread("talk", "Left behind"), &small("talk"));
    conn.execute_batch(
        "CREATE TABLE session_v2 (id TEXT PRIMARY KEY); INSERT INTO session_v2 VALUES ('talk');",
    )
    .unwrap();
    drop(conn);
    refused(&moved);
    let notes = fx.other.path().join("notes.txt");
    std::fs::write(&notes, "just some text").unwrap();
    refused(&notes);
    let json_file = fx.other.path().join("config.json");
    std::fs::write(&json_file, r#"{"theme": "dark"}"#).unwrap();
    refused(&json_file);
    std::fs::write(&json_file, "{broken").unwrap();
    refused(&json_file);
    let storage = fx.other.path().join("odd/storage");
    std::fs::create_dir_all(storage.join("session/p")).unwrap();
    std::fs::write(storage.join("session/p/s.json"), r#"{"id":"s"}"#).unwrap();
    refused(&storage);
    let empty = fx.other.path().join("nothing-here");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(
        format!("{:#}", fx.core.import_scan(OPENCODE, &empty).unwrap_err())
            .contains("no opencode.db")
    );
    // A thread whose messages are all of another shape.
    let path = fx.other.path().join("opencode.db");
    let conn = database(&path, V1_SCHEMA);
    let strange = Talk::new("s").user(vec![json!({"type": "hologram"})]);
    store(&conn, thread("s", "Strange"), &strange);
    conn.execute("UPDATE message SET data = '{\"kind\":1}'", [])
        .unwrap();
    drop(conn);
    let outcome = fx.import(OPENCODE, &path, &["s"]);
    assert!(outcome.imported.is_empty());
    assert!(
        outcome.failed[0].1.contains("opencode export"),
        "{:?}",
        outcome.failed
    );
    assert_eq!(fx.sessions(), 0);
    fx.no_copies();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_early_database_says_what_it_lacks() {
    let fx = fixture();
    let path = fx.other.path().join("opencode.db");
    let conn = database(
        &path,
        "CREATE TABLE session (id TEXT, title TEXT);
         CREATE TABLE message (id TEXT, session_id TEXT, data TEXT);
         CREATE TABLE part (message_id TEXT, data TEXT);
         INSERT INTO session VALUES ('s', 'Early');
         INSERT INTO message VALUES ('m', 's', '{\"role\":\"user\"}');
         INSERT INTO part VALUES ('m', '{\"type\":\"text\",\"text\":\"hi\"}');
         INSERT INTO message VALUES ('n', 's', 'not json');",
    );
    drop(conn);
    let scan = fx.scan(OPENCODE, &path);
    for fact in ["folders", "dates", "the marks of subagents"] {
        assert!(scan.missing.contains(&fact), "{fact}: {:?}", scan.missing);
    }
    let outcome = fx.import(OPENCODE, &path, &["s"]);
    assert_eq!(outcome.unreadable, 1);
    assert_eq!(texts(&fx.stored(&outcome.imported[0]).1), ["hi"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_database_is_read_from_a_copy_and_never_written() {
    let fx = fixture();
    let db = fx.other.path().join("opencode.db");
    // OpenCode is running: the rows are still in the write-ahead log.
    let live = database(
        &db,
        "PRAGMA journal_mode = wal; PRAGMA wal_autocheckpoint = 0;",
    );
    live.execute_batch(V1_SCHEMA).unwrap();
    store(&live, thread("talk", "In the log"), &small("talk"));
    let wal = fx.other.path().join("opencode.db-wal");
    let files = || {
        let mut all: Vec<(String, Vec<u8>)> = std::fs::read_dir(fx.other.path())
            .unwrap()
            .map(|e| e.unwrap())
            .filter(|e| e.path().is_file())
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                // The -shm file's content changes with the writer's own connection only.
                (name, std::fs::read(e.path()).unwrap_or_default())
            })
            .collect();
        all.sort();
        all
    };
    assert!(wal.is_file());
    let before = files();
    let (record, _) = fx.one(OPENCODE, &db, "talk");
    assert_eq!(record.title.as_deref(), Some("In the log"));
    assert!(before == files(), "the source changed");
    fx.no_copies();
    drop(live);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_usual_places_are_the_data_folder_and_xdgs() {
    let fx = fixture();
    assert!(fx.core.import_usual(OPENCODE).unwrap().is_empty());
    let places = Places {
        home: Some(fx.other.path().join("home")),
        data_home: Some(fx.other.path().join("xdg")),
        ..Places::default()
    };
    fx.core.set_import_places(places);
    let file = |path: PathBuf| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"").unwrap();
        path
    };
    let home = fx.other.path().join("home/.local/share/opencode");
    let xdg = fx.other.path().join("xdg/opencode");
    // Without a database, the storage folder.
    std::fs::create_dir_all(home.join("storage/session")).unwrap();
    assert_eq!(
        fx.core.import_usual(OPENCODE).unwrap(),
        [home.join("storage")]
    );
    let channel = file(home.join("opencode-local.db"));
    let main = file(home.join("opencode.db"));
    file(home.join("other.db"));
    let in_xdg = file(xdg.join("opencode.db"));
    assert_eq!(
        fx.core.import_usual(OPENCODE).unwrap(),
        [in_xdg, main, channel]
    );
}

/// Version 2 moves version 1's threads from the largest id down and writes down how far it is.
#[tokio::test(flavor = "multi_thread")]
async fn threads_version_2_has_not_moved_yet_are_listed() {
    let fx = fixture();
    let path = fx.other.path().join("opencode.db");
    let conn = database(&path, V1_SCHEMA);
    conn.execute_batch(V2_SCHEMA).unwrap();
    conn.execute_batch("CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .unwrap();
    for id in ["a_waits", "b_moved", "c_deleted"] {
        store(&conn, thread(id, id), &small(id));
    }
    v2_session(&conn, "b_moved", Some("Moved"), None, MS + 100_000);
    row(&conn, "b_moved", 1, "user", json!({"text": "hi"}));
    let state = |value: Value| {
        conn.execute(
            "INSERT OR REPLACE INTO kv VALUES ('migration.v1-v2', ?1)",
            [value.to_string()],
        )
        .unwrap();
        let scan = fx.scan(OPENCODE, &path);
        let mut ids: Vec<String> = scan.threads.iter().map(|t| t.found.id.clone()).collect();
        ids.sort();
        ids
    };
    assert_eq!(
        state(json!({"phase": "sessions", "cursor": "b_moved"})),
        ["a_waits", "b_moved"]
    );
    assert_eq!(state(json!({"phase": "completed"})), ["b_moved"]);
}

/// What OpenCode 2 would send of a thread again (`to-llm-message.ts`, `history.ts`).
#[tokio::test(flavor = "multi_thread")]
async fn the_model_gets_of_version_2_what_opencode_would_send() {
    let fx = fixture();
    let path = fx.other.path().join("opencode.db");
    let conn = database(&path, V2_SCHEMA);
    let one = |id: &str, rows: Vec<(&str, Value)>| {
        v2_session(&conn, id, Some(id), None, MS);
        for (seq, (kind, data)) in rows.into_iter().enumerate() {
            row(&conn, id, seq as i64 + 1, kind, data);
        }
    };
    one(
        "failed",
        vec![
            ("user", json!({"text": "go"})),
            (
                "assistant",
                json!({"error": {"type": "provider", "message": "gone"}, "content": [
                    {"type": "text", "text": "before the call"},
                    {"type": "tool", "id": "c", "name": "shell", "state": {"status": "completed",
                     "input": {}, "content": [{"type": "text", "text": "it ran"}]}},
                    {"type": "text", "text": "half a sent"}]}),
            ),
            (
                "shell",
                json!({"command": "serve", "metadata": {"background": true},
                       "output": {"output": "listening"}}),
            ),
        ],
    );
    one(
        "compacted",
        vec![
            ("user", json!({"text": "the oldest"})),
            (
                "compaction",
                json!({"status": "completed", "summary": "In short.", "recent": "[User]: kept"}),
            ),
            ("user", json!({"text": "go on"})),
            // A window for the model that made it only.
            (
                "compaction",
                json!({"status": "completed", "summary": "opaque",
                       "native": {"messages": [{"role": "user"}]}}),
            ),
        ],
    );
    // Words an older build wrote into the message after its parts had rows.
    one(
        "both",
        vec![(
            "assistant",
            json!({"content": [{"type": "text", "text": "inline"}]}),
        )],
    );
    conn.execute(
        "INSERT INTO session_part VALUES ('msg_both_01', 'both', 0, 'text', NULL, ?1)",
        [text("in a row").to_string()],
    )
    .unwrap();
    drop(conn);

    let (_, messages) = fx.one(OPENCODE, &path, "failed");
    let model = for_model(&messages);
    assert!(model.contains("before the call") && model.contains("it ran"));
    assert!(!model.contains("half a sent") && !model.contains("listening"));
    let shown = for_reader(&messages);
    assert!(shown.contains("half a sent") && shown.contains("listening"));

    let (_, messages) = fx.one(OPENCODE, &path, "compacted");
    let model = for_model(&messages);
    for sent in ["In short.", "[User]: kept", "go on"] {
        assert!(model.contains(sent), "{sent}: {model}");
    }
    assert!(!model.contains("the oldest") && !model.contains("opaque"));

    let (_, messages) = fx.one(OPENCODE, &path, "both");
    let all = format!("{messages:?}");
    assert!(all.find("in a row").unwrap() < all.find("inline").unwrap());
}

/// Broken or hostile files: nothing is missing without a word, nothing outside is read.
#[tokio::test(flavor = "multi_thread")]
async fn odd_json_files_are_said_and_links_are_not_followed() {
    let fx = fixture();
    let data = fx.other.path().join("data");
    let storage = storage_folder(&data);
    // A thread's file that does not read is listed, and says so when it is imported.
    std::fs::write(storage.join("session/proj/broken.json"), "{").unwrap();
    std::fs::create_dir_all(storage.join("message/broken")).unwrap();
    std::fs::write(storage.join("message/broken/m.json"), "{}").unwrap();
    // Too deep to be read: counted, not a crash.
    let deep = format!(
        "{{\"type\":{}{}}}",
        "[".repeat(100_000),
        "]".repeat(100_000)
    );
    std::fs::write(storage.join("part/msg_helper_01/prt_deep.json"), deep).unwrap();
    // A junction to a folder elsewhere.
    let outside = fx.other.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("p.json"), text("a secret").to_string()).unwrap();
    std::fs::write(
        storage.join("message/helper/msg_linked.json"),
        json!({"role": "user", "time": {"created": MS + 9000}}).to_string(),
    )
    .unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(storage.join("part").join("msg_linked"))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let scan = fx.scan(OPENCODE, &storage);
    assert!(scan.threads.iter().any(|t| t.found.title == "broken"));
    let outcome = fx.import(OPENCODE, &storage, &["broken", "helper"]);
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(outcome.failed[0].0, "broken");
    assert_eq!(outcome.unreadable, 1);
    let (_, messages) = fx.stored(&outcome.imported[0]);
    assert!(!format!("{messages:?}").contains("a secret"));

    // An export whose messages are all of a kind that is not known, and one too large to hold.
    let file = fx.other.path().join("later.json");
    let doc = json!({"info": {"id": "s"}, "messages": [{"id": "m", "type": "turn"}]});
    std::fs::write(&file, doc.to_string()).unwrap();
    let error = fx.core.import_scan(OPENCODE, &file).unwrap_err();
    assert!(format!("{error:#}").contains("can't read"), "{error:#}");
    let large = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
    large.set_len(500_000_001).unwrap();
    let error = fx.core.import_scan(OPENCODE, &file).unwrap_err();
    assert!(format!("{error:#}").contains("too large"), "{error:#}");
}
