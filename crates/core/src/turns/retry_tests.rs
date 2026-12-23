//! Retry after a failed first turn, for every shape of prompt (CP11.7). What broke: a command
//! with an `@file` in it was stored as the command's generated prompt with the file's content
//! under it, shown as the command, and checked against neither, so every retry of it said the
//! thread had changed. So each shape, alone, with a reference and with an attached file, fails its
//! first turn three ways (404, 401, a dropped connection) and must then: read back as the text the
//! window showed, retry from the live row (no stored id: the text is checked), and retry again
//! after a reopen (the stored id is checked) on another provider and model, sending the same
//! prompt with its images.

use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use athena_llm::conversation::message::{Message, MessageContent};
use athena_runtime::{ProviderConfig, RuntimeConfig};
use base64::Engine as _;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::NewSession;
use crate::attachments::AttachSource;
use crate::commands::CommandOutcome;

/// A 1 x 1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// How the endpoint fails a turn before any output.
#[derive(Clone, Copy, Debug)]
enum Failure {
    NotFound,
    Unauthorized,
    Dropped,
}

const FAILURES: [Failure; 3] = [Failure::NotFound, Failure::Unauthorized, Failure::Dropped];

/// What is typed into the composer.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// Sent as typed.
    Text(&'static str),
    /// With an image attached.
    Image(&'static str),
    /// A command and its argument: sent as the command's prompt, shown as typed.
    Command(&'static str, &'static str),
    /// Skills as chips anywhere in the text: sent as the text with each loaded under it.
    Skills(&'static str, &'static [&'static str]),
}

const SHAPES: &[(&str, Shape)] = &[
    ("plain", Shape::Text("say hello")),
    (
        "multi-line",
        Shape::Text("first line\nsecond line\n\nfourth line"),
    ),
    (
        "code block",
        Shape::Text("look at this:\n```rust\nfn main() {}\n```\nwhy?"),
    ),
    ("@file", Shape::Text("summarise @file:README.md")),
    ("@folder", Shape::Text("what is in @folder:src")),
    ("image", Shape::Image("describe it")),
    ("/skill", Shape::Command("demo", "do it")),
    (
        "/skill, several lines",
        Shape::Command("demo", "do it\n\nthen stop"),
    ),
    ("/bundle", Shape::Command("pair", "do it\nand this")),
    ("/plan", Shape::Command("plan", "do it")),
    ("/init", Shape::Command("init", "be brief")),
    ("/learn", Shape::Command("learn", "how we test")),
    (
        "skill in the middle",
        Shape::Skills("please /demo do it", &["demo"]),
    ),
    (
        "two skills",
        Shape::Skills("first /demo\n\nthen /lint, slowly", &["demo", "lint"]),
    ),
    (
        "a skill and a bundle",
        Shape::Skills("/lint it, then /pair", &["lint", "pair"]),
    ),
];

/// What goes with it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum With {
    Nothing,
    /// An `@file:` reference in the text.
    Reference,
    /// A file attached in the composer (copied into the folder and named under the text). A
    /// command with an attachment is not run: it goes as typed.
    Attachment,
}

const WITHS: [With; 3] = [With::Nothing, With::Reference, With::Attachment];

struct Rig {
    core: Arc<Core>,
    events: UnboundedReceiver<CoreEvent>,
    failing: Vec<ProviderConfig>,
    good: ProviderConfig,
    good_server: MockServer,
    _not_found: MockServer,
    _unauthorized: MockServer,
    work: athena_testdir::TestDir,
    outside: athena_testdir::TestDir,
    // Last: the runtime above holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

async fn answering(status: u16, message: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(status).set_body_json(json!({"error": {"message": message}})),
        )
        .mount(&server)
        .await;
    server
}

/// An endpoint that takes each connection and drops it.
fn dropping() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            drop(stream);
        }
    });
    format!("http://{address}/v1")
}

fn provider(id: &str, base_url: String) -> ProviderConfig {
    ProviderConfig {
        id: id.into(),
        base_url,
        api_key: Some("key".into()),
    }
}

async fn rig() -> Rig {
    let not_found = answering(404, "model not found").await;
    let unauthorized = answering(401, "bad key").await;
    let good_server = MockServer::start().await;
    let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "other-model",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": "fine"},
            "finish_reason": "stop"}]});
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        ))
        .mount(&good_server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let work = athena_testdir::tempdir().unwrap();
    let outside = athena_testdir::tempdir().unwrap();
    std::fs::write(work.path().join("README.md"), "# The project\n").unwrap();
    std::fs::create_dir(work.path().join("src")).unwrap();
    std::fs::write(work.path().join("src/lib.rs"), "// code\n").unwrap();
    std::fs::write(outside.path().join("log.txt"), "a log\n").unwrap();
    std::fs::write(
        outside.path().join("shot.png"),
        base64::engine::general_purpose::STANDARD
            .decode(PNG)
            .unwrap(),
    )
    .unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    // No retries of a failed request: they would only wait.
    let mut knobs = core.runtime().budget();
    knobs.http_retries = 0;
    core.runtime().set_budget(knobs);
    let skills = core.runtime().skills();
    for name in ["demo", "lint"] {
        let skill = format!(
            "---\nname: {name}\ndescription: A {name} skill.\n---\n\n# {name}\n\nDo the {name}.\n"
        );
        let created = skills.manage_tool(
            &json!({"operations": [{"action": "create", "name": name, "content": skill}]}),
        );
        assert_eq!(created["success"], true, "{created}");
    }
    skills
        .save_bundle("pair", "", &["demo".into()], "Both at once.", None)
        .unwrap();
    let events = core.subscribe();
    Rig {
        events,
        failing: vec![
            provider("not-found", format!("{}/v1", not_found.uri())),
            provider("unauthorized", format!("{}/v1", unauthorized.uri())),
            provider("dropped", dropping()),
        ],
        good: provider("good", format!("{}/v1", good_server.uri())),
        good_server,
        _not_found: not_found,
        _unauthorized: unauthorized,
        work,
        outside,
        core,
        _data: data,
    }
}

/// What the composer sends for a shape, what its row shows, and the files the row names.
struct Typed {
    turn: SubmitTurn,
    shown: String,
    files: Vec<String>,
}

impl Rig {
    fn session(&self, provider: &ProviderConfig) -> String {
        let (record, _) = self
            .core
            .create_session(NewSession {
                provider: provider.clone(),
                model: "mock".into(),
                cwd: self.work.path().to_path_buf(),
                title: Some("Retry".into()),
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        record.id
    }

    fn hooks(&self, provider: &ProviderConfig) -> Arc<dyn TurnHooks> {
        Arc::new(NoHooks {
            provider: Some(provider.clone()),
            options: Default::default(),
        })
    }

    fn typed(&self, session: &str, shape: Shape, with: With) -> Typed {
        let reference = if with == With::Reference {
            " @file:README.md"
        } else {
            ""
        };
        let mut images = Vec::new();
        let (mut text, shown) = match shape {
            Shape::Text(text) => {
                let text = format!("{text}{reference}");
                (text.clone(), text)
            }
            Shape::Image(text) => {
                let image = self.outside.path().join("shot.png");
                images.push(image.display().to_string());
                let text = format!("{text}{reference}");
                (text.clone(), text)
            }
            // Loaded with an attachment too: the text is not a command.
            Shape::Skills(text, names) => {
                let text = format!("{text}{reference}");
                let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
                (self.core.skill_prompt(&text, &names).unwrap(), text)
            }
            // A command with a file attached is not run (the composer sends it as typed).
            Shape::Command(name, argument) if with == With::Attachment => {
                let text = format!("/{name} {argument}");
                (text.clone(), text)
            }
            Shape::Command(name, argument) => {
                let argument = format!("{argument}{reference}");
                match self
                    .core
                    .dispatch_command(Some(session), name, &argument)
                    .unwrap_or_else(|e| panic!("/{name}: {e:?}"))
                {
                    CommandOutcome::Send { message, display }
                    | CommandOutcome::Skill {
                        message, display, ..
                    } => (message, display),
                    other => panic!("/{name} sends nothing: {other:?}"),
                }
            }
        };
        let mut files = Vec::new();
        if with == With::Attachment {
            let log = self.outside.path().join("log.txt");
            let attached = self
                .core
                .attach_file(
                    session,
                    "log.txt",
                    Some(AttachSource::Path(log.display().to_string())),
                )
                .unwrap();
            // As the app's send does: the references go under what was typed.
            text = format!("{text}\n\n{}", attached.ref_text);
            files.push(
                attached
                    .ref_path
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_string(),
            );
        }
        Typed {
            turn: SubmitTurn {
                text,
                images,
                ..SubmitTurn::default()
            },
            shown,
            files,
        }
    }

    /// Waits for the session to settle; how its turn ended.
    async fn end(&mut self, session: &str) -> TurnEnd {
        let mut end = None;
        let events = &mut self.events;
        let wait = async {
            while let Some(event) = events.recv().await {
                match event {
                    CoreEvent::TurnEnded {
                        session_id,
                        end: turn,
                        ..
                    } if session_id == session => end = Some(*turn),
                    CoreEvent::Idle { session_id } if session_id == session => break,
                    _ => {}
                }
            }
        };
        if tokio::time::timeout(Duration::from_secs(60), wait)
            .await
            .is_err()
        {
            panic!("timed out waiting for the turn to end");
        }
        end.expect("the turn ended")
    }

    async fn retry(
        &mut self,
        session: &str,
        shown: (Option<String>, Option<String>),
        provider: &ProviderConfig,
    ) -> Result<Submitted, SubmitError> {
        let (core, id, hooks) = (self.core.clone(), session.to_string(), self.hooks(provider));
        tokio::task::spawn_blocking(move || {
            let (message_id, text) = shown;
            core.retry_prompt(
                &id,
                1,
                RetryShown {
                    message_id: message_id.as_deref(),
                    text: text.as_deref(),
                },
                hooks,
            )
        })
        .await
        .unwrap()
    }

    fn stored(&self, session: &str) -> Vec<Message> {
        self.core.runtime().messages(session).unwrap()
    }
}

/// What a retry of `message` sends.
fn resent(message: &Message) -> String {
    athena_tools::references::typed_text(message)
        .map(str::to_string)
        .unwrap_or_else(|| athena_runtime::preinject::user_text(message))
}

fn images(message: &Message) -> usize {
    message
        .content
        .iter()
        .filter(|c| matches!(c, MessageContent::Image(_)))
        .count()
}

/// The stored prompt as a window shows it after reading the thread again.
fn reopened(message: &Message, work: &Path) -> (String, Vec<String>) {
    let shown = transcript::shown_prompt(message, Some(work));
    let files = shown.files.into_iter().map(|f| f.name).collect();
    (shown.text, files)
}

async fn case(rig: &mut Rig, failure: Failure, name: &str, shape: Shape, with: With) {
    let what = format!("{name} + {with:?} after {failure:?}");
    let failing = rig.failing[failure as usize].clone();
    let session = rig.session(&failing);
    let typed = rig.typed(&session, shape, with);
    let hooks = rig.hooks(&failing);
    let (core, id, turn) = (rig.core.clone(), session.clone(), typed.turn.clone());
    let started = tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
        .await
        .unwrap();
    assert!(
        matches!(started, Ok(Submitted::Started { .. })),
        "{what}: {started:?}"
    );
    let end = rig.end(&session).await;
    assert_eq!(end.outcome, Outcome::Error, "{what}");
    let stored = rig.stored(&session);
    let prompt = stored[0].clone();
    assert_eq!(end.persisted.user_row_ids, [1], "{what}");
    assert_eq!(
        end.persisted.user_message_ids,
        std::slice::from_ref(&prompt.id),
        "{what}"
    );
    // The thread read again shows what the live row showed.
    let (text, files) = reopened(&prompt, rig.work.path());
    assert_eq!(text.trim(), typed.shown.trim(), "{what}");
    assert_eq!(files, typed.files, "{what}");
    // A reference or an attachment was expanded: the stored message is not what was typed, which
    // is what broke the check.
    let expands = with != With::Nothing || matches!(name, "@file" | "@folder");
    if expands {
        assert!(
            athena_tools::references::typed_text(&prompt).is_some(),
            "{what}: {prompt:?}"
        );
        assert_ne!(prompt.as_concat_text().trim(), typed.shown.trim(), "{what}");
    }
    if let Shape::Skills(_, names) = shape {
        let shown = transcript::shown_prompt(&prompt, Some(rig.work.path()));
        assert_eq!(shown.skills.len(), names.len(), "{what}");
        assert!(
            resent(&prompt).contains("Do the lint.") || names == ["demo"],
            "{what}"
        );
    }
    let (sent, pictures) = (resent(&prompt), images(&prompt));
    assert_eq!(pictures, typed.turn.images.len(), "{what}");

    // Another message's id is refused and nothing is deleted.
    let gone = (Some("gone".to_string()), Some(text.clone()));
    let refused = rig.retry(&session, gone, &failing).await;
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{what}: {refused:?}"
    );
    let ids = |messages: &[Message]| -> Vec<Option<String>> {
        messages.iter().map(|m| m.id.clone()).collect()
    };
    assert_eq!(ids(&rig.stored(&session)), ids(&stored), "{what}");

    // Retry from the live row: no id yet, so the text is checked. It fails again.
    let live = (None, Some(typed.shown.clone()));
    let again = rig.retry(&session, live, &failing).await;
    assert!(
        matches!(again, Ok(Submitted::Started { .. })),
        "{what}: {again:?}"
    );
    assert_eq!(rig.end(&session).await.outcome, Outcome::Error, "{what}");

    // Reopened, and another provider and model picked: the stored id is checked.
    let prompt = rig.stored(&session)[0].clone();
    let (text, _) = reopened(&prompt, rig.work.path());
    rig.core
        .route_session(&session, &rig.good.id.clone(), "other-model")
        .unwrap();
    let good = rig.good.clone();
    let last = rig
        .retry(&session, (prompt.id.clone(), Some(text)), &good)
        .await;
    assert!(
        matches!(last, Ok(Submitted::Started { .. })),
        "{what}: {last:?}"
    );
    let end = rig.end(&session).await;
    assert_eq!(end.outcome, Outcome::Complete, "{what}: {:?}", end.error);
    let request: Value = serde_json::from_slice(
        &rig.good_server
            .received_requests()
            .await
            .unwrap()
            .last()
            .expect("asked")
            .body,
    )
    .unwrap();
    assert_eq!(request["model"], "other-model", "{what}");
    // The same prompt went again, with its images, and only it and the reply are left.
    let stored = rig.stored(&session);
    assert_eq!(resent(&stored[0]), sent, "{what}");
    assert_eq!(images(&stored[0]), pictures, "{what}");
    assert_eq!(
        reopened(&stored[0], rig.work.path()).0.trim(),
        typed.shown.trim(),
        "{what}"
    );
    assert_eq!(stored.len(), 2, "{what}: {stored:?}");
    edited(rig, &session, shape, with, &typed.shown, &what).await;
}

/// The same prompt typed again and sent in place of the first (CP11.17): it is stored as if it
/// had been sent the first time, and nothing of the old turn is left.
async fn edited(rig: &mut Rig, session: &str, shape: Shape, with: With, first: &str, what: &str) {
    let old = rig.stored(session);
    let again = rig.typed(session, shape, with);
    let good = rig.good.clone();
    let (core, id, hooks) = (rig.core.clone(), session.to_string(), rig.hooks(&good));
    let (message_id, shown) = (old[0].id.clone(), first.to_string());
    let turn = again.turn.clone();
    let sent = tokio::task::spawn_blocking(move || {
        let shown = RetryShown {
            message_id: message_id.as_deref(),
            text: Some(&shown),
        };
        core.edit_prompt(&id, 1, shown, turn, None, hooks)
    })
    .await
    .unwrap();
    assert!(
        matches!(&sent, Ok(crate::Edited::Sent { put_back, .. }) if put_back.is_empty()),
        "{what}: {sent:?}"
    );
    let end = rig.end(session).await;
    assert_eq!(end.outcome, Outcome::Complete, "{what}: {:?}", end.error);
    assert!(!end.restored, "{what}");
    let stored = rig.stored(session);
    assert_eq!(stored.len(), 2, "{what}: {stored:?}");
    assert_ne!(stored[0].id, old[0].id, "{what}");
    assert_eq!(resent(&stored[0]).trim(), again.turn.text.trim(), "{what}");
    assert_eq!(images(&stored[0]), again.turn.images.len(), "{what}");
    let (text, files) = reopened(&stored[0], rig.work.path());
    assert_eq!(text.trim(), again.shown.trim(), "{what}");
    assert_eq!(files, again.files, "{what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_shape_of_a_failed_first_prompt_can_be_retried() {
    let mut rig = rig().await;
    for failure in FAILURES {
        for &(name, shape) in SHAPES {
            for with in WITHS {
                case(&mut rig, failure, name, shape, with).await;
            }
        }
    }
}
