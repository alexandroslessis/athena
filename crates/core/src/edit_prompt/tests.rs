//! Editing a sent message over a real runtime and a mock provider that writes files, and what the
//! question names, read from messages.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use athena_llm::conversation::message::Message;
use athena_runtime::{ProviderConfig, RuntimeConfig, TurnOptions};
use athena_store::SessionRecord;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::{CoreEvent, NewSession, NoHooks, Outcome, TurnEnd, TurnSettings};

/// One scripted reply: the calls it makes, or its text.
enum Reply {
    Calls(Vec<(&'static str, Value)>),
    Text(&'static str),
}

struct Script {
    replies: Arc<Mutex<VecDeque<Reply>>>,
    requests: Arc<Mutex<Vec<Value>>>,
    count: AtomicUsize,
}

impl Respond for Script {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        let body = serde_json::from_slice(&request.body).unwrap();
        self.requests.lock().unwrap().push(body);
        let reply = self.replies.lock().unwrap().pop_front();
        let (delta, finish) = match reply.unwrap_or(Reply::Text("fine")) {
            Reply::Text(text) => (json!({"role": "assistant", "content": text}), "stop"),
            Reply::Calls(calls) => {
                let calls: Vec<Value> = calls
                    .into_iter()
                    .enumerate()
                    .map(|(index, (name, args))| {
                        json!({"index": index, "id": format!("c{n}-{index}"), "type": "function",
                               "function": {"name": name, "arguments": args.to_string()}})
                    })
                    .collect();
                (
                    json!({"role": "assistant", "tool_calls": calls}),
                    "tool_calls",
                )
            }
        };
        // Every reply has the same id, as some local servers answer: nothing may rely on it.
        let chunk = json!({"id": "same", "object": "chat.completion.chunk", "model": "mock",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
        let usage = json!({"id": "same", "object": "chat.completion.chunk", "model": "mock",
            "choices": [],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110}});
        ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        )
    }
}

struct Rig {
    core: Arc<Core>,
    events: UnboundedReceiver<CoreEvent>,
    hooks: Arc<dyn TurnHooks>,
    session: String,
    replies: Arc<Mutex<VecDeque<Reply>>>,
    requests: Arc<Mutex<Vec<Value>>>,
    _server: MockServer,
    work: athena_testdir::TestDir,
    // Last: the runtime above holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

async fn rig() -> Rig {
    let server = MockServer::start().await;
    let (replies, requests) = (Arc::default(), Arc::default());
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Script {
            replies: Arc::clone(&replies),
            requests: Arc::clone(&requests),
            count: AtomicUsize::new(0),
        })
        .mount(&server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let work = athena_testdir::tempdir().unwrap();
    std::fs::write(work.path().join("a.txt"), "one\n").unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    core.runtime().checkpoints().set_enabled(true);
    let provider = ProviderConfig {
        id: "mock".into(),
        base_url: format!("{}/v1", server.uri()),
        api_key: Some("key".into()),
    };
    let (record, _) = core
        .create_session(NewSession {
            provider: provider.clone(),
            model: "mock".into(),
            cwd: work.path().to_path_buf(),
            title: Some("Edit".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let events = core.subscribe();
    Rig {
        events,
        hooks: Arc::new(NoHooks {
            provider: Some(provider),
            options: Default::default(),
        }),
        session: record.id,
        replies,
        requests,
        core,
        _server: server,
        work,
        _data: data,
    }
}

fn prompt(text: &str) -> SubmitTurn {
    SubmitTurn {
        text: text.into(),
        ..SubmitTurn::default()
    }
}

fn patch(file: &str, old: &str, new: &str) -> (&'static str, Value) {
    (
        "patch",
        json!({"path": file, "old_string": old, "new_string": new}),
    )
}

impl Rig {
    /// Sends `text`; the provider answers with `replies`.
    async fn turn(&mut self, text: &str, replies: Vec<Reply>) {
        self.replies.lock().unwrap().extend(replies);
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        let turn = prompt(text);
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(self.end().await.outcome, Outcome::Complete);
    }

    async fn end(&mut self) -> TurnEnd {
        let events = &mut self.events;
        let wait = async {
            let mut ended = None;
            while let Some(event) = events.recv().await {
                match event {
                    CoreEvent::TurnEnded { end, .. } => ended = Some(*end),
                    CoreEvent::Idle { .. } => break,
                    _ => {}
                }
            }
            ended.expect("the turn ended")
        };
        tokio::time::timeout(Duration::from_secs(60), wait)
            .await
            .expect("the turn ends")
    }

    async fn edit(
        &self,
        row: usize,
        turn: SubmitTurn,
        agreed: Option<EditEffects>,
    ) -> Result<Edited, SubmitError> {
        self.edit_with(row, turn, agreed, self.hooks.clone()).await
    }

    async fn edit_with(
        &self,
        row: usize,
        turn: SubmitTurn,
        agreed: Option<EditEffects>,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Edited, SubmitError> {
        let (core, id) = (self.core.clone(), self.session.clone());
        tokio::task::spawn_blocking(move || {
            core.edit_prompt(
                &id,
                row,
                RetryShown::default(),
                turn,
                agreed.as_ref(),
                hooks,
            )
        })
        .await
        .unwrap()
    }

    /// What is asked before the message at `row` is sent again; nothing may have changed.
    async fn asked(&self, row: usize) -> EditEffects {
        let before = self.said();
        match self.edit(row, prompt("in other words"), None).await {
            Ok(Edited::Ask(effects)) => {
                assert_eq!(self.said(), before);
                *effects
            }
            other => panic!("not asked: {other:?}"),
        }
    }

    fn stored(&self) -> Vec<Message> {
        let store = self.core.runtime().store();
        store.load_messages(&self.session).unwrap()
    }

    /// The stored messages' words (a call or a result has none), without what the index attached.
    fn said(&self) -> Vec<String> {
        self.stored()
            .iter()
            .map(athena_runtime::preinject::user_text)
            .collect()
    }

    /// How many model calls the thread's usage counts.
    fn calls(&self) -> i64 {
        let store = self.core.runtime().store();
        store.usage_totals(&self.session).unwrap().calls
    }

    /// The row of the prompt `text`.
    fn row(&self, text: &str) -> usize {
        self.said().iter().position(|said| said == text).unwrap() + 1
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.work.path().join(name), text).unwrap();
    }

    fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.work.path().join(name)).ok()
    }

    /// What the provider was last sent, without the system prompt.
    fn last_request(&self) -> String {
        let requests = self.requests.lock().unwrap();
        let messages = requests.last().unwrap()["messages"].as_array().unwrap();
        serde_json::to_string(&messages[1..]).unwrap()
    }
}

fn staying(effects: &EditEffects) -> Vec<(&str, WhyStays)> {
    effects
        .staying
        .iter()
        .map(|file| (file.path.as_str(), file.why))
        .collect()
}

/// Two turns that change a file each, and a third that only talks.
async fn three_turns(rig: &mut Rig) {
    rig.turn(
        "first",
        vec![
            Reply::Calls(vec![patch("a.txt", "one", "two")]),
            Reply::Text("changed a"),
        ],
    )
    .await;
    rig.turn(
        "second",
        vec![
            Reply::Calls(vec![
                patch("a.txt", "two", "three"),
                (
                    "write_file",
                    json!({"path": "new/b.txt", "content": "made\n"}),
                ),
            ]),
            Reply::Text("changed a, made b"),
        ],
    )
    .await;
    rig.turn("third", vec![Reply::Text("yes")]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edited_message_cuts_the_thread_and_the_files_go_back() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("three\n"));
    let row = rig.row("second");
    let kept: Vec<Option<String>> = rig.stored()[..row - 1]
        .iter()
        .map(|m| m.id.clone())
        .collect();
    let calls = rig.calls();
    assert_eq!(calls, 5);

    let sent = rig.edit(row, prompt("second, in other words"), None).await;
    let Ok(Edited::Sent { put_back, .. }) = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(put_back, ["a.txt", "new/b.txt"]);
    let end = rig.end().await;
    assert_eq!(end.outcome, Outcome::Complete);
    // As the second message found them: the first turn's change is there, the second's is not.
    assert_eq!(rig.file("a.txt").as_deref(), Some("two\n"));
    assert_eq!(rig.file("new/b.txt"), None);
    // The provider sees what was kept and the new words, and nothing of what was cut.
    let request = rig.last_request();
    for there in ["first", "changed a", "second, in other words"] {
        assert!(request.contains(there), "{there}: {request}");
    }
    for gone in ["made", "third", "yes"] {
        assert!(!request.contains(gone), "{gone}: {request}");
    }
    // What was before it is as it was, row by row: the cached beginning holds.
    let stored = rig.stored();
    let ids: Vec<Option<String>> = stored.iter().map(|m| m.id.clone()).collect();
    assert_eq!(ids[..row - 1], kept);
    assert_eq!(stored.len(), row + 1);
    assert_eq!(rig.said()[row - 1..], ["second, in other words", "fine"]);
    assert_eq!(end.persisted.user_row_ids, [row]);
    // What was spent stays spent.
    assert_eq!(rig.calls(), calls + 1);
}

/// The editor's attachments come from the store: every image whole, the files where they lie.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_went_with_a_message_is_read_from_the_store() {
    let png = |side: u32| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(side, side)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    };
    let mut rig = rig().await;
    let source = rig.work.path().join("my notes.txt");
    std::fs::write(&source, "hello").unwrap();
    let copy = Default::default();
    let core = rig.core.clone();
    let attached = core
        .attach_path(&rig.session, "", &source, 100, &copy)
        .unwrap();
    let turn = SubmitTurn {
        text: format!(
            "look\n\n{}\n@file:.athena/attachments/gone.txt",
            attached.ref_text
        ),
        image_data: vec![png(300), png(2)],
        ..SubmitTurn::default()
    };
    let (session, hooks) = (rig.session.clone(), rig.hooks.clone());
    let sent = tokio::task::spawn_blocking(move || core.submit(&session, turn, hooks));
    sent.await.unwrap().unwrap();
    rig.end().await;

    let read = |row, shown: RetryShown<'_>| rig.core.sent_with(&rig.session, row, shown);
    let with = read(1, RetryShown::default()).unwrap();
    let sizes: Vec<u32> = with
        .images
        .iter()
        .map(|bytes| image::load_from_memory(bytes).unwrap().width())
        .collect();
    assert_eq!(sizes, [300, 2]);
    let folder = rig.work.path().join(".athena").join("attachments");
    let same = |a: &Path, b: &Path| a.components().eq(b.components());
    assert_eq!(with.files.len(), 2);
    assert!(
        same(&with.files[0], &folder.join("my notes.txt")),
        "{:?}",
        with.files
    );
    assert!(same(&with.files[1], &folder.join("gone.txt")));
    // Not the message that was shown, or no message.
    let other = RetryShown {
        message_id: Some("another"),
        text: None,
    };
    assert!(matches!(read(1, other), Err(SubmitError::Invalid(_))));
    assert!(matches!(
        read(2, RetryShown::default()),
        Err(SubmitError::Invalid(_))
    ));
}

/// The first message too, and unchanged text; a file already as it was needs nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_message_can_be_sent_again_unchanged() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    rig.write("a.txt", "one\n");
    let sent = rig.edit(1, prompt("first"), None).await;
    let Ok(Edited::Sent { put_back, .. }) = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(put_back, ["new/b.txt"]);
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("one\n"));
    assert_eq!(rig.file("new/b.txt"), None);
    assert_eq!(rig.said(), ["first", "fine"]);
}

/// Each time from what the message first found, not from what the last answer to it left.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_message_can_be_edited_again_and_again() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let row = rig.row("second");
    for (text, new) in [("other words", "four"), ("better words", "five")] {
        rig.replies.lock().unwrap().extend([
            Reply::Calls(vec![patch("a.txt", "two", new)]),
            Reply::Text("done"),
        ]);
        let sent = rig.edit(row, prompt(text), None).await;
        assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
        rig.end().await;
        assert_eq!(rig.file("a.txt"), Some(format!("{new}\n")), "{text}");
        assert_eq!(rig.file("new/b.txt"), None);
    }
    // And the one before it still finds what it found.
    let sent = rig.edit(1, prompt("first"), None).await;
    assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("one\n"));
}

/// A retry leaves the files as they are. Its thread's earlier message, edited later, still finds
/// them as it first did.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_a_retry_replaced_is_undone_too() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let row = rig.row("second");
    rig.replies.lock().unwrap().extend([
        Reply::Calls(vec![patch("a.txt", "three", "four")]),
        Reply::Text("again"),
    ]);
    let (core, id, hooks) = (rig.core.clone(), rig.session.clone(), rig.hooks.clone());
    tokio::task::spawn_blocking(move || core.retry_prompt(&id, row, RetryShown::default(), hooks))
        .await
        .unwrap()
        .unwrap();
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("four\n"));
    let sent = rig.edit(1, prompt("first"), None).await;
    assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("one\n"));
    assert_eq!(rig.file("new/b.txt"), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_changed_by_hand_keeps_every_file_and_is_asked_about() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    rig.write("a.txt", "three\nand mine\n");
    let row = rig.row("second");
    let effects = rig.asked(row).await;
    assert_eq!(
        staying(&effects),
        [
            ("a.txt", WhyStays::ChangedSince),
            ("new/b.txt", WhyStays::WithTheOthers)
        ]
    );
    assert!(effects.put_back.is_empty());
    // Another change meanwhile is another question: a yes to the first is no yes to it.
    rig.write("new/b.txt", "mine too\n");
    let sent = rig.edit(row, prompt("other words"), Some(effects)).await;
    let Ok(Edited::Ask(effects)) = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(staying(&effects)[1], ("new/b.txt", WhyStays::ChangedSince));
    let sent = rig.edit(row, prompt("other words"), Some(*effects)).await;
    assert!(
        matches!(&sent, Ok(Edited::Sent { put_back, .. }) if put_back.is_empty()),
        "{sent:?}"
    );
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("three\nand mine\n"));
    assert_eq!(rig.file("new/b.txt").as_deref(), Some("mine too\n"));
    assert_eq!(rig.said()[row - 1..], ["other words", "fine"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_checkpoints_off_the_files_stay_and_are_named() {
    let mut rig = rig().await;
    rig.core.runtime().checkpoints().set_enabled(false);
    three_turns(&mut rig).await;
    let row = rig.row("second");
    let effects = rig.asked(row).await;
    let off = [
        ("a.txt", WhyStays::CheckpointsOff),
        ("new/b.txt", WhyStays::CheckpointsOff),
    ];
    assert_eq!(staying(&effects), off);
    // Turned on since: what was not kept is still not there (that a file did not exist is known).
    rig.core.runtime().checkpoints().set_enabled(true);
    let effects = rig.asked(row).await;
    assert_eq!(
        staying(&effects),
        [
            ("a.txt", WhyStays::CheckpointsOff),
            ("new/b.txt", WhyStays::WithTheOthers),
        ]
    );
    let sent = rig.edit(row, prompt("other words"), Some(effects)).await;
    assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("three\n"));
    assert_eq!(rig.file("new/b.txt").as_deref(), Some("made\n"));
}

/// A thread from before there was a log, or a branch (it has its parent's messages, not its log).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_the_log_does_not_know_is_asked_about() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    rig.core
        .runtime()
        .checkpoints()
        .forget_writes(&rig.session.clone());
    let effects = rig.asked(rig.row("second")).await;
    assert_eq!(
        staying(&effects),
        [
            ("a.txt", WhyStays::NotKnown),
            ("new/b.txt", WhyStays::NotKnown)
        ]
    );
    assert_eq!(rig.file("a.txt").as_deref(), Some("three\n"));
}

/// Hooks whose provider is gone at the second question: the checks pass, the start after the cut
/// is refused.
struct ProviderGoesAway {
    inner: Arc<dyn TurnHooks>,
    asked: AtomicUsize,
}

impl TurnHooks for ProviderGoesAway {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        let mut settings = self.inner.settings(record);
        if self.asked.fetch_add(1, Ordering::SeqCst) > 0 {
            settings.provider = None;
        }
        settings
    }

    fn options(&self, session_id: &str) -> TurnOptions {
        self.inner.options(session_id)
    }
}

/// Whatever keeps the turn from starting, the thread and the files are as they were, and the same
/// edit goes through afterwards.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_cannot_start_puts_everything_back() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let row = rig.row("second");
    let ids =
        |rig: &Rig| -> Vec<Option<String>> { rig.stored().iter().map(|m| m.id.clone()).collect() };
    let before = (ids(&rig), rig.said());
    let as_before = |rig: &Rig, what: &str| {
        assert_eq!((ids(rig), rig.said()), before, "{what}");
        assert_eq!(rig.file("a.txt").as_deref(), Some("three\n"), "{what}");
        assert_eq!(rig.file("new/b.txt").as_deref(), Some("made\n"), "{what}");
    };
    // Refused after the cut.
    let hooks = Arc::new(ProviderGoesAway {
        inner: rig.hooks.clone(),
        asked: AtomicUsize::new(0),
    });
    let refused = rig.edit_with(row, prompt("x"), None, hooks).await;
    assert!(
        matches!(refused, Err(SubmitError::Failed(_))),
        "{refused:?}"
    );
    as_before(&rig, "no provider");
    // An attached picture that is gone.
    let turn = SubmitTurn {
        images: vec![rig.work.path().join("gone.png").display().to_string()],
        ..prompt("x")
    };
    let refused = rig.edit(row, turn, None).await;
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{refused:?}"
    );
    as_before(&rig, "a picture that is gone");
    // One that is no picture: the turn starts, and ends before the prompt is stored.
    let turn = SubmitTurn {
        image_data: vec![b"no picture".to_vec()],
        ..prompt("x")
    };
    let started = rig.edit(row, turn, None).await;
    assert!(matches!(started, Ok(Edited::Sent { .. })), "{started:?}");
    let end = rig.end().await;
    assert!(end.restored && end.error.is_some(), "{end:?}");
    as_before(&rig, "no picture");
    // A file that cannot be written stops it before the cut.
    let locked = rig.work.path().join("new/b.txt");
    let held = std::fs::OpenOptions::new();
    let held = {
        use std::os::windows::fs::OpenOptionsExt as _;
        // Others may read it, not write or remove it.
        let mut open = held;
        open.read(true).share_mode(1).open(&locked).unwrap()
    };
    let refused = rig.edit(row, prompt("x"), None).await;
    let why = refused.unwrap_err();
    assert!(
        why.message().starts_with("Nothing was changed.") && why.message().contains("b.txt"),
        "{why:?}"
    );
    as_before(&rig, "a file in use");
    drop(held);
    // Nothing to send.
    let refused = rig.edit(row, prompt("  "), None).await;
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{refused:?}"
    );
    as_before(&rig, "no text");

    let sent = rig.edit(row, prompt("other words"), None).await;
    assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("two\n"));
    assert_eq!(rig.file("new/b.txt"), None);
}

impl Rig {
    fn ids(&self) -> Vec<Option<String>> {
        self.stored().iter().map(|m| m.id.clone()).collect()
    }

    /// The files of set-aside messages.
    fn set_aside(&self) -> usize {
        std::fs::read_dir(self._data.path().join("cuts")).map_or(0, Iterator::count)
    }

    /// Another core over the same data, started as the app starts it.
    fn next_start(&self) -> Arc<Core> {
        let config = RuntimeConfig {
            data_dir: self._data.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
        tokio::task::block_in_place(|| core.start(false));
        core
    }

    /// An edit of the message at `row`, as far as `steps`: 0 the messages are set aside, 1 the
    /// files are back, 2 the thread is cut.
    fn edit_begun(&self, row: usize, steps: usize) -> crate::turns::Cut {
        let (core, id) = (&self.core, &self.session);
        let shown = RetryShown::default();
        let planned = core.planned_edit(id, row, shown, &*self.hooks).unwrap();
        let mut cut = core.begin_cut(id, planned.messages, planned.at).unwrap();
        if steps > 0 {
            let checkpoints = core.runtime().checkpoints();
            cut.files = checkpoints
                .put_back(id, Path::new(""), &planned.files)
                .unwrap();
        }
        if steps > 1 {
            core.make_cut(id, &mut cut).unwrap();
        }
        cut
    }
}

/// The app is closed, or crashes, after an edit began and before its prompt is stored. Wherever
/// that was, the next start finds the whole thread and the agent's files again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_the_app_closed_in_is_taken_back_at_the_next_start() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let row = rig.row("second");
    let before = rig.ids();
    for steps in 0..3 {
        let cut = rig.edit_begun(row, steps);
        assert_eq!(rig.ids().len() < before.len(), steps == 2);
        assert_eq!(rig.file("new/b.txt").is_none(), steps > 0);
        // While the process that cuts is there, another one leaves its thread alone.
        rig.next_start();
        assert_eq!(rig.ids().len() < before.len(), steps == 2);
        assert_eq!(
            (rig.file("new/b.txt").is_none(), rig.set_aside()),
            (steps > 0, 1)
        );
        // It is gone.
        drop(cut);
        rig.next_start();
        assert_eq!(rig.ids(), before, "{steps}");
        assert_eq!(rig.file("a.txt").as_deref(), Some("three\n"), "{steps}");
        assert_eq!(rig.file("new/b.txt").as_deref(), Some("made\n"), "{steps}");
        assert_eq!(rig.set_aside(), 0, "{steps}");
    }
    // The same edit goes through then, and leaves nothing behind.
    let sent = rig.edit(row, prompt("other words"), None).await;
    assert!(
        matches!(&sent, Ok(Edited::Sent { put_back, .. }) if put_back.len() == 2),
        "{sent:?}"
    );
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("two\n"));
    assert_eq!(rig.set_aside(), 0);
}

/// The prompt was stored before the app closed: the edit stands, also when the thread went on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_whose_prompt_was_stored_is_not_taken_back() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let row = rig.row("second");
    let cut = rig.edit_begun(row, 2);
    let mut now = rig.stored();
    now.push(Message::user().with_text("other words").with_id("new"));
    let store = rig.core.runtime().store();
    store.replace_messages(&rig.session, &now).unwrap();
    drop(cut);
    rig.next_start();
    assert_eq!(rig.said().last().unwrap(), "other words");
    assert_eq!(rig.ids().len(), row);
    assert_eq!(rig.file("new/b.txt"), None);
    assert_eq!(rig.set_aside(), 0);
    // One of a thread that is gone, and one that was not written to its end.
    let cut = rig.edit_begun(1, 0);
    drop(cut);
    let folder = rig._data.path().join("cuts");
    std::fs::write(folder.join("half.json"), "{\"session\": \"ses").unwrap();
    store.delete_session(&rig.session).unwrap();
    rig.next_start();
    assert_eq!(rig.set_aside(), 0);
}

/// A prompt sent while an edit is being made, or taken back, waits for that: started in between,
/// it would leave the deleted messages with no thread to go back to.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_sent_while_a_cut_is_undone_waits_for_it() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let (row, before) = (rig.row("second"), rig.ids());
    let cut = rig.edit_begun(row, 2);
    // No second cut, no compaction.
    let refused = rig.edit(1, prompt("x"), None).await;
    assert_eq!(refused.unwrap_err(), SubmitError::Busy);
    let (core, id, hooks) = (rig.core.clone(), rig.session.clone(), rig.hooks.clone());
    let compact = {
        let (core, id, hooks) = (core.clone(), id.clone(), hooks.clone());
        tokio::task::spawn_blocking(move || core.compact_session(&id, None, hooks))
    };
    assert_eq!(compact.await.unwrap().unwrap_err(), SubmitError::Busy);
    let sent = tokio::task::spawn_blocking(move || core.submit(&id, prompt("next"), hooks));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!sent.is_finished());
    assert_eq!(rig.ids().len(), row - 1);
    let undone = rig.core.undo_cut(&rig.session, cut, 0);
    assert_eq!(undone, crate::turns::Undone::Back(vec![]));
    sent.await.unwrap().unwrap();
    rig.end().await;
    assert_eq!(rig.ids()[..before.len()], before);
    assert_eq!(rig.said()[before.len()..], ["next", "fine"]);
}

/// Hooks that change a file while the turn starts, after it was put back; with a provider that is
/// gone by then, the start is refused.
struct WritesMeanwhile {
    inner: Arc<dyn TurnHooks>,
    file: PathBuf,
    refuses: bool,
    asked: AtomicUsize,
}

impl TurnHooks for WritesMeanwhile {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        let mut settings = self.inner.settings(record);
        if self.asked.fetch_add(1, Ordering::SeqCst) > 0 {
            std::fs::write(&self.file, "by hand").unwrap();
            if self.refuses {
                settings.provider = None;
            }
        }
        settings
    }

    fn options(&self, session_id: &str) -> TurnOptions {
        self.inner.options(session_id)
    }
}

/// A file that something else wrote meanwhile does not get the agent's changes back, and the user
/// is told: the rest is as it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_that_cannot_be_given_back_is_named() {
    for refuses in [true, false] {
        let mut rig = rig().await;
        three_turns(&mut rig).await;
        let (row, before) = (rig.row("second"), rig.ids());
        let hooks = Arc::new(WritesMeanwhile {
            inner: rig.hooks.clone(),
            file: rig.work.path().join("a.txt"),
            refuses,
            asked: AtomicUsize::new(0),
        });
        let turn = SubmitTurn {
            image_data: vec![b"no picture".to_vec()],
            ..prompt("x")
        };
        let sent = rig.edit_with(row, turn, None, hooks).await;
        let says = if refuses {
            sent.unwrap_err().message().to_string()
        } else {
            sent.unwrap();
            let end = rig.end().await;
            assert!(end.restored, "{end:?}");
            crate::files_left(&end.files_left).unwrap()
        };
        assert!(says.contains("a.txt") && !says.contains("b.txt"), "{says}");
        assert_eq!(rig.ids(), before);
        assert_eq!(rig.file("a.txt").as_deref(), Some("by hand"));
        assert_eq!(rig.file("new/b.txt").as_deref(), Some("made\n"));
        assert_eq!(rig.set_aside(), 0);
    }
}

/// A message whose text is another one's now is not cut at.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_that_holds_something_else_is_refused() {
    let mut rig = rig().await;
    three_turns(&mut rig).await;
    let before = rig.said();
    let (core, id, hooks) = (rig.core.clone(), rig.session.clone(), rig.hooks.clone());
    let row = rig.row("second");
    let refused = tokio::task::spawn_blocking(move || {
        let shown = RetryShown {
            message_id: Some("another"),
            text: None,
        };
        core.edit_prompt(&id, row, shown, prompt("x"), None, hooks)
    })
    .await
    .unwrap();
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{refused:?}"
    );
    assert_eq!(rig.said(), before);
    assert_eq!(rig.file("a.txt").as_deref(), Some("three\n"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_before_a_compaction_is_refused_and_one_after_it_is_not() {
    let mut rig = rig().await;
    let long = "x".repeat(40_000);
    for text in ["one", "two", long.as_str(), "four"] {
        rig.turn(text, vec![Reply::Text("ok")]).await;
    }
    let (core, id, hooks) = (rig.core.clone(), rig.session.clone(), rig.hooks.clone());
    tokio::task::spawn_blocking(move || core.compact_session(&id, None, hooks))
        .await
        .unwrap()
        .unwrap();
    rig.end().await;
    rig.turn("five", vec![Reply::Text("ok")]).await;
    let before = rig.said();
    let index = rig.core.user_messages(&rig.session).unwrap();
    assert_eq!(index.len(), 5);
    for message in &index {
        let after = message.text == "five";
        assert_eq!(message.compacted, !after, "{message:?}");
        if !after {
            let refused = rig.edit(message.row, prompt("x"), None).await;
            assert!(
                matches!(&refused, Err(SubmitError::Invalid(why)) if why.contains("compacted")),
                "{refused:?}"
            );
            assert_eq!(rig.said(), before);
        }
    }
    let sent = rig.edit(index[4].row, prompt("other words"), None).await;
    assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
    rig.end().await;
    let after = rig.said();
    assert_eq!(after[..after.len() - 2], before[..before.len() - 2]);
}

/// What a subagent wrote goes back with the rest; what it ran is named.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subagents_files_go_back_and_a_command_is_asked_about() {
    let mut rig = rig().await;
    rig.turn(
        "delegate",
        vec![
            Reply::Calls(vec![(
                "delegate_task",
                json!({"tasks": [{"goal": "change a"}]}),
            )]),
            Reply::Calls(vec![patch("a.txt", "one", "two")]),
            Reply::Text("done"),
            Reply::Text("it did"),
        ],
    )
    .await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("two\n"));
    let sent = rig.edit(1, prompt("delegate again"), None).await;
    assert!(
        matches!(&sent, Ok(Edited::Sent { put_back, .. }) if put_back == &["a.txt"]),
        "{sent:?}"
    );
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("one\n"));

    rig.turn(
        "run it",
        vec![
            Reply::Calls(vec![
                ("terminal", json!({"command": "echo hello"})),
                patch("a.txt", "one", "two"),
            ]),
            Reply::Text("ran"),
        ],
    )
    .await;
    let row = rig.row("run it");
    let effects = rig.asked(row).await;
    assert_eq!(effects.commands, ["echo hello"]);
    assert_eq!(effects.put_back, ["a.txt"]);
    assert_eq!(rig.file("a.txt").as_deref(), Some("two\n"));
    let sent = rig.edit(row, prompt("run it again"), Some(effects)).await;
    assert!(matches!(sent, Ok(Edited::Sent { .. })), "{sent:?}");
    rig.end().await;
    assert_eq!(rig.file("a.txt").as_deref(), Some("one\n"));
}

/// The ids of the thread's `delegate_task` calls, in order.
fn delegations(messages: &[Message]) -> Vec<String> {
    messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|c| c.as_tool_request())
        .filter(|r| r.tool_call.as_ref().is_ok_and(|c| c.name == "delegate_task"))
        .map(|r| r.id.clone())
        .collect()
}

/// The subagents' logs (CP11.21) follow the calls they belong to: a cut that stands takes them, one
/// that is taken back does not, a branch has those of the turns it keeps, and a thread's go with
/// it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_threads_subagent_logs_go_where_its_calls_go() {
    let mut rig = rig().await;
    for (text, did) in [("first", "one"), ("second", "two"), ("third", "three")] {
        let goal = json!({"tasks": [{"goal": text}]});
        rig.turn(
            text,
            vec![
                Reply::Calls(vec![("delegate_task", goal)]),
                Reply::Text(did),
                Reply::Text("it did"),
            ],
        )
        .await;
    }
    let calls = delegations(&rig.stored());
    assert_eq!(calls.len(), 3);
    let kept = |core: &Core, session: &str| -> Vec<Option<String>> {
        calls
            .iter()
            .map(|call| core.subagent_log(session, call, 0).map(|log| log.summary))
            .collect()
    };
    let all = ["one", "two", "three"].map(|did| Some(did.to_string()));
    assert_eq!(kept(&rig.core, &rig.session), all);

    // A branch of the first two turns, deleted again: the thread's own stay.
    let (core, parent) = (rig.core.clone(), rig.session.clone());
    let row = rig.row("third") - 1;
    let branch = tokio::task::spawn_blocking(move || {
        core.branch(
            crate::BranchRequest {
                parent,
                point: crate::BranchPoint::ThroughRow(row),
                cwd: None,
                name: None,
                idempotency_key: None,
            },
            || {
                Ok::<_, ()>(ProviderConfig {
                    id: "mock".into(),
                    base_url: "http://127.0.0.1:9/v1".into(),
                    api_key: None,
                })
            },
        )
        .unwrap()
        .child
    })
    .await
    .unwrap();
    assert_eq!(kept(&rig.core, &branch)[..2], all[..2]);
    assert_eq!(kept(&rig.core, &branch)[2], None);
    rig.core.delete_session(&branch).await.unwrap();
    assert_eq!(kept(&rig.core, &branch), [None, None, None]);
    assert_eq!(kept(&rig.core, &rig.session), all);

    // A cut the app closed in is taken back, with its logs.
    let row = rig.row("third");
    drop(rig.edit_begun(row, 2));
    assert_eq!(kept(&rig.next_start(), &rig.session), all);
    assert_eq!(delegations(&rig.stored()), calls);
    // One whose prompt was stored stands.
    let cut = rig.edit_begun(row, 2);
    let mut now = rig.stored();
    now.push(Message::user().with_text("other words").with_id("new"));
    let store = rig.core.runtime().store();
    store.replace_messages(&rig.session, &now).unwrap();
    drop(cut);
    rig.next_start();
    let without = |n: usize| -> Vec<Option<String>> {
        let kept = all[..n].iter().cloned();
        kept.chain(std::iter::repeat(None)).take(3).collect()
    };
    assert_eq!(kept(&rig.core, &rig.session), without(2));

    // An edit as the user makes it, and a rewind.
    let sent = rig.edit(rig.row("second"), prompt("in other words"), None);
    assert!(matches!(sent.await, Ok(Edited::Sent { .. })));
    rig.end().await;
    assert_eq!(kept(&rig.core, &rig.session), without(1));
    let (core, id) = (rig.core.clone(), rig.session.clone());
    tokio::task::spawn_blocking(move || core.rewind_to_row(&id, 1).unwrap())
        .await
        .unwrap();
    assert_eq!(kept(&rig.core, &rig.session), without(0));
}

fn call(id: &str, name: &str, args: Value) -> Message {
    let mut params = CallToolRequestParams::new(name.to_string());
    params.arguments = args.as_object().cloned();
    Message::assistant()
        .with_id(format!("m-{id}"))
        .with_tool_request(id, Ok(params))
}

fn answer(id: &str, result: Value) -> Message {
    let failed = result["success"] == false;
    let content = vec![ContentBlock::text(result.to_string())];
    let result = if failed {
        CallToolResult::error(content)
    } else {
        CallToolResult::success(content)
    };
    Message::user().with_tool_response(id, Ok(result))
}

/// Everything the question names, and what it leaves out: what was refused, failed or only read.
#[test]
fn what_is_not_undone_is_read_from_the_calls() {
    let done = json!({"success": true});
    let steps = [
        (
            "terminal",
            json!({"command": "\n  npm install\nnpm test"}),
            json!({"output": "", "exit_code": 1}),
        ),
        (
            "terminal",
            json!({"command": "npm install"}),
            json!({"output": "", "exit_code": 0}),
        ),
        (
            "terminal",
            json!({"command": "rm -rf /"}),
            json!({"status": "blocked", "exit_code": -1}),
        ),
        (
            "terminal",
            json!({"command": "npm run dev", "background": true}),
            json!({"status": "running"}),
        ),
        (
            "run_script",
            json!({"language": "python", "code": "print(1)"}),
            json!({"output": "1"}),
        ),
        (
            "memory",
            json!({"target": "user", "operations": [{"action": "add"}, {"action": "remove"}]}),
            done.clone(),
        ),
        (
            "memory",
            json!({"target": "user", "operations": [{"action": "note_read"}]}),
            done.clone(),
        ),
        (
            "memory",
            json!({"target": "user", "operations": [{"action": "add"}]}),
            json!({"success": false}),
        ),
        (
            "skill_manage",
            json!({"operations": [{"action": "create", "name": "deploy"}, {"action": "edit", "name": "deploy"}]}),
            json!({"success": true, "staged": true}),
        ),
        ("skill_view", json!({"name": "other"}), done.clone()),
        ("mcp__github__create_issue", json!({}), done.clone()),
        (
            "mcp__github__create_issue",
            json!({}),
            json!({"success": false}),
        ),
        ("mcp__github__read__all", json!({}), done),
        (
            "read_file",
            json!({"path": "a.txt"}),
            json!({"content": "x"}),
        ),
        (
            "patch",
            json!({"path": "same.txt"}),
            json!({"success": true, "no_change": true, "files_modified": []}),
        ),
        (
            "patch",
            json!({"path": "c.txt"}),
            json!({"success": true, "files_modified": ["c.txt"]}),
        ),
        (
            "write_file",
            json!({"path": "no.txt"}),
            json!({"success": false}),
        ),
        (
            "delegate_task",
            json!({}),
            json!({"results": [
                {"tool_trace": [{"tool": "read_file", "status": "ok"}]},
                {"tool_trace": [{"tool": "mcp__github__read__all", "status": "ok"}]},
                {"tool_trace": [{"tool": "terminal", "status": "error"}, {"tool": "patch", "status": "error"}]},
                {"tool_trace": [{"tool": "mcp__mail__send", "status": "ok"}]},
            ]}),
        ),
    ];
    let mut messages = vec![Message::user().with_text("go")];
    for (at, (name, args, result)) in steps.into_iter().enumerate() {
        let id = format!("c{at}");
        messages.push(call(&id, name, args));
        messages.push(answer(&id, result));
    }
    // Stopped while it ran.
    messages.push(call("last", "terminal", json!({"command": "cargo build"})));
    let only_read = HashSet::from(["mcp__github__read__all".to_string()]);
    // As the core has it for subagents whose logs are not there.
    let none = |_: &str, result: Value| match result["subagents"].is_array() {
        true => Value::Null,
        false => result,
    };
    let effects = read_effects(&messages, &[], Path::new("C:/work"), &only_read, &none);
    assert_eq!(
        effects,
        EditEffects {
            staying: vec![StayingFile {
                path: "c.txt".into(),
                why: WhyStays::NotKnown,
            }],
            commands: vec![
                "npm install".into(),
                "print(1)".into(),
                "cargo build".into()
            ],
            processes: vec!["npm run dev".into()],
            memory: 2,
            skills: vec!["deploy".into()],
            mcp: vec!["github: create_issue".into()],
            subagents: 2,
            ..EditEffects::default()
        }
    );
    assert!(effects.leaves_something());
    assert!(
        !EditEffects {
            put_back: vec!["a.txt".into()],
            ..EditEffects::default()
        }
        .leaves_something()
    );
    // A subagent that wrote more than the log has.
    let messages = [
        call("d", "delegate_task", json!({})),
        answer(
            "d",
            json!({"results": [{"tool_trace": [{"tool": "write_file", "status": "ok"}]}]}),
        ),
    ];
    let read = |messages: &[Message], traces: &dyn Fn(&str, Value) -> Value| {
        read_effects(messages, &[], Path::new("C:/work"), &HashSet::new(), traces)
    };
    assert!(read(&messages, &none).unknown_files);
    // Background subagents: what their logs say, and one without a log counts as having acted.
    let messages = [
        call("d", "delegate_task", json!({"background": true})),
        answer(
            "d",
            json!({"background": true, "subagents": [{"task_index": 0}, {"task_index": 1}]}),
        ),
    ];
    let effects = read(&messages, &|call, result| {
        assert_eq!((call, result["subagents"].as_array().map(Vec::len)), ("d", Some(2)));
        json!({"results": [
            {"tool_trace": [{"tool": "terminal", "status": "ok"}]},
            {"tool_trace": [{"tool": "write_file", "status": "ok"}]},
        ]})
    });
    assert!(effects.unknown_files && effects.subagents == 1);
    assert_eq!(read(&messages, &none).subagents, 1);
}

#[test]
fn paths_are_named_from_the_threads_folder_and_commands_by_one_line() {
    let cwd = Path::new(r"C:\Work\app");
    for (path, shown) in [
        (r"c:\work\app\src\a.rs", "src/a.rs"),
        (r"C:\Work\application\a.rs", "C:/Work/application/a.rs"),
        (r"C:\Wörk\ä.rs", "C:/Wörk/ä.rs"),
        ("notes.txt", "notes.txt"),
    ] {
        assert_eq!(shown_path(Path::new(path), cwd), shown);
    }
    let long = "é".repeat(COMMAND_CHARS + 1);
    assert_eq!(first_line(&long).chars().count(), COMMAND_CHARS + 1);
    assert!(first_line(&long).ends_with('…'));
    assert_eq!(first_line("\n\n ls -la \n"), "ls -la");
}
