//! The composer's model over a real `athena_core::Core` on a temporary data folder and a mock
//! provider (wiremock): it sends, queues behind a running turn, removes a queued prompt, stops,
//! picks a model that applies from the next turn, and starts a new thread from the new-thread
//! screen, through [`CoreBackend`] and the app model as the app wires them. No window: the models
//! are entities of a headless GPUI app, and the core's events reach them through the channel the
//! app model drains. The first reply is held until the test releases it, so the turn runs for as
//! long as the test needs, with no timing assumed.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, HeadlessAppContext};
use athena_core::Core;
use athena_runtime::RuntimeConfig;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::data::Mode;
use super::*;
use crate::model::{AppModel, CoreBackend, Selection};
use crate::testing::headless_app;
use crate::thread::model::RowKind;

mod edit;

/// Answers every chat request with `reply-<n>`; the first one only once the test releases it.
struct Replies {
    count: AtomicUsize,
    hold: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl Respond for Replies {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        if n == 0
            && let Some(hold) = self.hold.lock().unwrap().take()
        {
            let _ = hold.recv_timeout(Duration::from_secs(60));
        }
        let chunk = |delta: Value, finish: Option<&str>| {
            json!({"id": format!("r{n}"), "object": "chat.completion.chunk", "model": "mock",
                   "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
        };
        let usage = json!({"id": format!("r{n}"), "object": "chat.completion.chunk",
            "model": "mock", "choices": [],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110}});
        let body = format!(
            "data: {}\n\ndata: {usage}\n\ndata: [DONE]\n\n",
            chunk(
                json!({"role": "assistant", "content": format!("reply-{n}")}),
                Some("stop")
            ),
        );
        ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
    }
}

/// How long one of these tests may take, end to end (the world's teardown included), before it
/// fails instead of hanging the run: a real core, a mock server and a tokio runtime have more
/// than one way to wait for good (a runtime's drop waits for its blocking tasks with no limit,
/// the mock server's drop blocks on its state), and a run of `scripts/native/check.ps1` once sat
/// for 70 minutes in `stopping_a_turn_that_waits_closes_its_panel_at_once`.
const DEADLINE: Duration = Duration::from_secs(240);

/// Runs `body` on a thread of its own and fails the test when it panics or outlives
/// [`DEADLINE`] (the stuck thread is left behind; the harness exits without it).
fn bounded(name: &str, body: fn()) {
    let (done, finished) = std::sync::mpsc::channel();
    let worker = std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            let outcome = std::panic::catch_unwind(body);
            let _ = done.send(());
            outcome
        })
        .expect("start the test's thread");
    match finished.recv_timeout(DEADLINE) {
        Ok(()) => {
            if let Err(panic) = worker.join().expect("the test's thread") {
                std::panic::resume_unwind(panic);
            }
        }
        Err(_) => panic!("{name} did not finish within {DEADLINE:?}: it hangs"),
    }
}

struct World {
    cx: HeadlessAppContext,
    core: Arc<Core>,
    model: Entity<AppModel>,
    session: String,
    project: String,
    /// Lets the first reply go (dropped before the server, so a held reply never outlives it).
    release: Option<std::sync::mpsc::Sender<()>>,
    // Drop order: the models and the core first, then the server, the runtime, the folders.
    _server: MockServer,
    _runtime: tokio::runtime::Runtime,
    _work: athena_testdir::TestDir,
    // Last: the runtime above holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

fn world() -> World {
    world_with(|hold| Replies {
        count: AtomicUsize::new(0),
        hold: Mutex::new(Some(hold)),
    })
}

/// A world whose mock provider answers as `make` says (it gets the receiver the first reply may
/// wait on).
fn world_with<R: Respond + 'static>(
    make: impl FnOnce(std::sync::mpsc::Receiver<()>) -> R,
) -> World {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = athena_testdir::tempdir().unwrap();
    let work = athena_testdir::tempdir().unwrap();
    let (release, hold) = std::sync::mpsc::channel();
    let server = runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(make(hold))
            .mount(&server)
            .await;
        server
    });
    // The user's settings, as a synthetic data folder has them: one endpoint, two models.
    std::fs::write(
        data.path().join("config.json"),
        json!({
            "providers": [{
                "id": "mock", "name": "Mock endpoint",
                "base_url": format!("{}/v1", server.uri()),
                "models": ["mock", "mock-b"], "discover_models": false
            }],
            "provider": "mock", "model": "mock"
        })
        .to_string(),
    )
    .unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = runtime
        .block_on(async { Core::new(config, tokio::runtime::Handle::current()) })
        .unwrap();
    // As every front end does before it serves anything (the approvals mode, Auto by default).
    core.apply_settings();
    let project = core
        .create_project(
            "work",
            vec![work.path().display().to_string()],
            Some(work.path().display().to_string()),
        )
        .unwrap();
    let provider = athena_runtime::ProviderConfig {
        id: "mock".into(),
        base_url: format!("{}/v1", server.uri()),
        api_key: Some("key".into()),
    };
    let (record, _) = core
        .create_session(athena_core::NewSession {
            provider,
            model: "mock".into(),
            cwd: work.path().to_path_buf(),
            title: Some("Composer".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let mut cx = headless_app();
    let backend = Arc::new(CoreBackend::new(core.clone()));
    let model = cx.update(|cx| cx.new(|cx| AppModel::with_backend(backend, cx)));
    World {
        cx,
        core,
        model,
        session: record.id,
        project: project.id,
        release: Some(release),
        _server: server,
        _runtime: runtime,
        _work: work,
        _data: data,
    }
}

impl World {
    /// Runs the app until `done` holds (the core's events arrive from other threads).
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut HeadlessAppContext) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            self.cx.run_until_parked();
            if done(&mut self.cx) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn open(&mut self) -> (Entity<ComposerModel>, Entity<crate::thread::ThreadModel>) {
        let (model, id) = (self.model.clone(), self.session.clone());
        self.wait("the list", |cx| {
            cx.update(|cx| model.read(cx).snapshot().thread(&id).is_some())
        });
        self.cx
            .update(|cx| model.update(cx, |m, cx| m.open(&id, cx)));
        self.cx.run_until_parked();
        let composer = self
            .cx
            .update(|cx| model.read(cx).composer().cloned())
            .unwrap();
        let thread = self
            .cx
            .update(|cx| model.read(cx).thread().cloned())
            .unwrap();
        // The footer's first read has landed.
        let c = composer.clone();
        self.wait("the controls", |cx| cx.update(|cx| c.read(cx).loaded()));
        (composer, thread)
    }
}

fn user_rows(
    cx: &mut HeadlessAppContext,
    thread: &Entity<crate::thread::ThreadModel>,
) -> Vec<String> {
    cx.update(|cx| {
        thread
            .read(cx)
            .rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::User { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    })
}

fn reply_rows(
    cx: &mut HeadlessAppContext,
    thread: &Entity<crate::thread::ThreadModel>,
) -> Vec<String> {
    cx.update(|cx| {
        thread
            .read(cx)
            .rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::Assistant { body } => Some(body.text(cx).to_string()),
                _ => None,
            })
            .collect()
    })
}

#[core::prelude::v1::test]
fn the_composer_sends_queues_removes_and_a_queued_prompt_runs_after_the_turn_on_a_real_core() {
    bounded("the_composer_sends_queues_removes_and_a_queued_prompt_runs_after_the_turn_on_a_real_core", the_composer_sends_queues_removes_and_a_queued_prompt_runs_after_the_turn_on_a_real_core_body);
}

fn the_composer_sends_queues_removes_and_a_queued_prompt_runs_after_the_turn_on_a_real_core_body() {
    let mut w = world();
    let (composer, thread) = w.open();
    // The footer reads the real thread: its model, Settings' mode, nothing queued.
    let controls = w.cx.update(|cx| composer.read(cx).controls().clone());
    assert_eq!(
        (controls.provider.as_str(), controls.model.as_str()),
        ("mock", "mock")
    );
    assert_eq!(controls.provider_name, "Mock endpoint");
    assert_eq!(controls.mode, Mode::Auto, "Settings' default mode");
    assert!(!controls.running && controls.queue.is_empty());

    // First prompt: the turn starts (held by the mock) and its row shows.
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("first", false, cx)));
    let c = composer.clone();
    w.wait("the turn to run", |cx| cx.update(|cx| c.read(cx).running()));
    let t = thread.clone();
    w.wait("the first row", |cx| user_rows(cx, &t) == ["first"]);

    // Two more wait behind it, in the core's queue; the composer lists them.
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("second", false, cx)));
    let c = composer.clone();
    w.wait("one queued", |cx| {
        cx.update(|cx| c.read(cx).queue().len() == 1)
    });
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("third", false, cx)));
    let c = composer.clone();
    w.wait("two queued", |cx| {
        cx.update(|cx| {
            let queue = c.read(cx).queue();
            queue.len() == 2 && queue[0].text == "second" && queue[1].text == "third"
        })
    });
    assert_eq!(
        w.core
            .queue(&w.session)
            .iter()
            .map(|t| t.text.clone())
            .collect::<Vec<_>>(),
        ["second", "third"],
        "the core's own queue is what the strip shows"
    );
    // No row yet for them.
    assert_eq!(user_rows(&mut w.cx, &thread), ["first"]);

    // Remove the third from the strip: the core's queue loses it.
    let third = w.cx.update(|cx| composer.read(cx).queue()[1].id.clone());
    w.cx.update(|cx| composer.update(cx, |c, cx| c.remove_queued(&third, cx)));
    let c = composer.clone();
    w.wait("the removal", |cx| {
        cx.update(|cx| c.read(cx).queue().len() == 1)
    });
    assert_eq!(w.core.queue(&w.session).len(), 1);

    // The first reply goes: both turns run, in order, and the queued one's row appears when
    // its turn starts (not before).
    w.release.take();
    let (c, t) = (composer.clone(), thread.clone());
    w.wait("both turns", |cx| {
        let done = !cx.update(|cx| c.read(cx).running());
        done && user_rows(cx, &t) == ["first", "second"] && reply_rows(cx, &t).len() == 2
    });
    assert_eq!(reply_rows(&mut w.cx, &thread), ["reply-0", "reply-1"]);
    assert!(w.cx.update(|cx| composer.read(cx).queue().is_empty()));
    let stored = w.core.runtime().store().load_messages(&w.session).unwrap();
    let typed: Vec<String> = stored
        .iter()
        .filter(|m| athena_core::transcript::is_typed(m))
        .map(athena_runtime::preinject::user_text)
        .collect();
    assert_eq!(typed, ["first", "second"], "the removed prompt never ran");
    // The context meter has numbers once a call reported its usage.
    let c = composer.clone();
    w.wait("the context", |cx| {
        cx.update(|cx| c.read(cx).controls().context.is_some())
    });
}

#[core::prelude::v1::test]
fn stop_cancels_the_running_turn_on_a_real_core() {
    bounded("stop_cancels_the_running_turn_on_a_real_core", stop_cancels_the_running_turn_on_a_real_core_body);
}

fn stop_cancels_the_running_turn_on_a_real_core_body() {
    let mut w = world();
    let (composer, _thread) = w.open();
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("never answered", false, cx)));
    let c = composer.clone();
    w.wait("the turn to run", |cx| cx.update(|cx| c.read(cx).running()));
    w.cx.update(|cx| composer.update(cx, |c, cx| c.stop(cx)));
    let c = composer.clone();
    w.wait("the turn to stop", |cx| {
        !cx.update(|cx| c.read(cx).running())
    });
    assert!(!w.core.is_live(&w.session));
    // Nothing is left to run and the session is ready for the next prompt.
    assert!(w.core.queue(&w.session).is_empty());
    w.release.take();
}

#[core::prelude::v1::test]
fn a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core() {
    bounded("a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core", a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core_body);
}

fn a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core_body() {
    let mut w = world();
    let (composer, _thread) = w.open();
    // The picker lists the endpoint's models (the read-only list).
    w.cx.update(|cx| composer.update(cx, |c, cx| c.load_choices(cx)));
    let c = composer.clone();
    w.wait("the model list", |cx| {
        cx.update(|cx| matches!(c.read(cx).choices(), Choices::Ready(_)))
    });
    let listed: Vec<String> = w.cx.update(|cx| match composer.read(cx).choices() {
        Choices::Ready(choices) => choices.entries.iter().map(|e| e.model.clone()).collect(),
        _ => Vec::new(),
    });
    assert_eq!(listed, ["mock", "mock-b"]);

    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("go", false, cx)));
    let c = composer.clone();
    w.wait("the turn to run", |cx| cx.update(|cx| c.read(cx).running()));
    // Picked mid-turn: shown at once, but the session's own model is still the old one.
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.pick_model("mock", "mock-b", cx);
            c.pick_effort(Some("high"), cx);
            c.pick_mode(Mode::Plan, cx);
        })
    });
    let c = composer.clone();
    w.wait("the picks to show", |cx| {
        cx.update(|cx| {
            let controls = c.read(cx).controls();
            controls.model == "mock-b" && controls.mode == Mode::Plan
        })
    });
    let record = w
        .core
        .runtime()
        .store()
        .session(&w.session)
        .unwrap()
        .unwrap();
    assert_eq!(record.model, "mock", "the running turn keeps its model");
    assert_eq!(
        w.core.runtime().approval_mode(&w.session),
        athena_tools::ApprovalMode::Plan,
        "the mode is the session's at once"
    );
    assert_eq!(w.core.effort(&w.session), "high");
    // The turn ends: the pick is applied between turns.
    w.release.take();
    let (c, core, session) = (composer.clone(), w.core.clone(), w.session.clone());
    w.wait("the turn to end and the model to move", |cx| {
        // At no point does the footer go back to the old model: every read, before, during
        // and after the core applies the pick between turns, says the picked one.
        let shown = cx.update(|cx| c.read(cx).controls().model.clone());
        assert_eq!(shown, "mock-b", "the footer showed the old model");
        let idle = !cx.update(|cx| c.read(cx).running());
        idle && core
            .runtime()
            .store()
            .session(&session)
            .unwrap()
            .unwrap()
            .model
            == "mock-b"
    });
    assert_eq!(
        w.core.pending_route(&w.session),
        None,
        "the pick was applied"
    );
    // The reads the Idle started have landed (no timer: nothing is read later).
    w.cx.run_until_parked();
    let controls = w.cx.update(|cx| composer.read(cx).controls().clone());
    assert_eq!(controls.model, "mock-b");
    // A pick made while nothing runs is applied at once and leaves nothing pending.
    w.cx.update(|cx| composer.update(cx, |c, cx| c.pick_model("mock", "mock", cx)));
    let (core, session) = (w.core.clone(), w.session.clone());
    w.wait("the idle pick", |_| {
        core.runtime().store().session(&session).unwrap().unwrap().model == "mock"
    });
    let c = composer.clone();
    w.wait("the footer to follow", |cx| {
        cx.update(|cx| c.read(cx).controls().model == "mock")
    });
}

/// The branch under the composer through the real core: the thread's folder, a project's on the
/// new-thread screen, and nothing for a thread with no folder, whatever lies above its scratch
/// folder.
#[core::prelude::v1::test]
fn the_branch_is_read_in_the_threads_folder_and_never_for_a_scratch_one() {
    bounded("the_branch_is_read_in_the_threads_folder_and_never_for_a_scratch_one", the_branch_is_read_in_the_threads_folder_and_never_for_a_scratch_one_body);
}

fn the_branch_is_read_in_the_threads_folder_and_never_for_a_scratch_one_body() {
    use crate::model::Backend as _;
    use crate::model::backend::CompletionScope;
    use athena_core::git::{Head, git};
    let w = world();
    let backend = CoreBackend::new(w.core.clone());
    let thread = CompletionScope::Thread(w.session.clone());
    assert_eq!(backend.checkout(&thread), None, "not a repository");
    git(w._work.path(), &["init", "-q", "-b", "work-branch"]);
    for scope in [thread, CompletionScope::Project(w.project.clone())] {
        assert_eq!(
            backend.checkout(&scope).map(|c| c.head),
            Some(Head::Branch("work-branch".into())),
            "{scope:?}"
        );
    }
    // A repository around the data folder is not the scratch thread's.
    git(w._data.path(), &["init", "-q", "-b", "data-branch"]);
    let provider = athena_runtime::ProviderConfig {
        id: "mock".into(),
        base_url: "http://127.0.0.1:1/v1".into(),
        api_key: None,
    };
    let scratch = w
        .core
        .runtime()
        .create_scratch_session(&provider, "mock", None)
        .unwrap();
    assert_eq!(backend.checkout(&CompletionScope::Thread(scratch.id)), None);
}

#[core::prelude::v1::test]
fn a_new_thread_from_the_new_thread_screen_is_made_opened_and_answered_on_a_real_core() {
    bounded("a_new_thread_from_the_new_thread_screen_is_made_opened_and_answered_on_a_real_core", a_new_thread_from_the_new_thread_screen_is_made_opened_and_answered_on_a_real_core_body);
}

fn a_new_thread_from_the_new_thread_screen_is_made_opened_and_answered_on_a_real_core_body() {
    let mut w = world();
    let (model, project) = (w.model.clone(), w.project.clone());
    let m = model.clone();
    w.wait("the list", |cx| {
        cx.update(|cx| matches!(m.read(cx).phase(), crate::model::Phase::Ready))
    });
    w.cx.update(|cx| model.update(cx, |m, cx| m.new_thread(&project, cx)));
    w.cx.run_until_parked();
    let composer =
        w.cx.update(|cx| model.read(cx).composer().cloned())
            .unwrap();
    let c = composer.clone();
    w.wait("the new thread's controls", |cx| {
        cx.update(|cx| c.read(cx).loaded())
    });
    let controls = w.cx.update(|cx| composer.read(cx).controls().clone());
    assert_eq!(
        (controls.provider.as_str(), controls.model.as_str()),
        ("mock", "mock"),
        "Settings' default"
    );
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.pick_mode(Mode::Manual, cx);
            c.send("build it", false, cx);
        })
    });
    // The thread is made in the project's folder and opened; the prompt is answered.
    let m = model.clone();
    w.wait("the thread to open", |cx| {
        cx.update(|cx| matches!(m.read(cx).selected(), Selection::Thread(_)))
    });
    let id = w.cx.update(|cx| match model.read(cx).selected() {
        Selection::Thread(id) => id.clone(),
        other => panic!("{other:?}"),
    });
    let record = w.core.runtime().store().session(&id).unwrap().unwrap();
    assert_eq!(
        record.cwd.replace('/', "\\"),
        w._work.path().display().to_string().replace('/', "\\")
    );
    let thread = w.cx.update(|cx| model.read(cx).thread().cloned()).unwrap();
    w.release.take();
    let t = thread.clone();
    w.wait("the answer", |cx| {
        reply_rows(cx, &t).first().is_some_and(|r| r == "reply-0")
    });
    assert_eq!(user_rows(&mut w.cx, &thread), ["build it"]);
    assert_eq!(
        w.core.runtime().approval_mode(&id),
        athena_tools::ApprovalMode::Manual,
        "the mode picked on the screen went to the new thread"
    );
}

#[core::prelude::v1::test]
fn a_prompt_with_a_mention_an_image_and_a_file_reaches_the_provider_and_the_store_on_a_real_core() {
    bounded("a_prompt_with_a_mention_an_image_and_a_file_reaches_the_provider_and_the_store_on_a_real_core", a_prompt_with_a_mention_an_image_and_a_file_reaches_the_provider_and_the_store_on_a_real_core_body);
}

fn a_prompt_with_a_mention_an_image_and_a_file_reaches_the_provider_and_the_store_on_a_real_core_body() {
    let mut w = world();
    // A file of the thread's folder, mentioned by its reference.
    std::fs::write(w._work.path().join("notes.txt"), "NOTES-CONTENT-42\n").unwrap();
    let (composer, thread) = w.open();
    w.release.take();
    // An image and another file, from outside the thread's folder.
    let outside = athena_testdir::tempdir().unwrap();
    let image = outside.path().join("shot.png");
    std::fs::write(&image, super::attach::test_png(40, 30)).unwrap();
    let log = outside.path().join("log.txt");
    std::fs::write(&log, "LOG-CONTENT-7\n").unwrap();
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.add_attachments(
                vec![
                    crate::model::backend::AttachmentSource::Path(image.clone()),
                    crate::model::backend::AttachmentSource::Path(log.clone()),
                ],
                cx,
            )
        })
    });
    let c = composer.clone();
    w.wait("both attachments read", |cx| {
        cx.update(|cx| c.read(cx).attachments().len() == 2)
    });
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("look at @file:notes.txt", false, cx)));
    let (c, t) = (composer.clone(), thread.clone());
    w.wait("the turn", |cx| {
        let idle = !cx.update(|cx| c.read(cx).running());
        idle && reply_rows(cx, &t).len() == 1
    });
    // What the provider received: the mention expanded, the attached file referenced from the
    // thread's folder and expanded, the image noted by its saved path.
    let requests = w
        ._runtime
        .block_on(w._server.received_requests())
        .expect("requests are recorded");
    let body: Value = requests.last().expect("a request").body_json().unwrap();
    let sent = body["messages"].to_string();
    assert!(sent.contains("NOTES-CONTENT-42"), "the mention is expanded: {sent}");
    assert!(sent.contains("LOG-CONTENT-7"), "the attached file is read: {sent}");
    assert!(sent.contains("[Attached image: "), "the image is named: {sent}");
    assert!(
        w._work
            .path()
            .join(".athena")
            .join("attachments")
            .join("log.txt")
            .is_file(),
        "the file was copied into the thread's folder"
    );
    // The image was saved under the data folder (the core's own `images`).
    let saved: Vec<_> = std::fs::read_dir(w._data.path().join("images"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(saved.len(), 1);
    // What the store holds: the typed text with the file's reference, and the image.
    let stored = w.core.runtime().store().load_messages(&w.session).unwrap();
    let typed: Vec<&athena_llm::conversation::message::Message> = stored
        .iter()
        .filter(|m| athena_core::transcript::is_typed(m))
        .collect();
    assert_eq!(typed.len(), 1);
    // The message starts with what was typed and the reference the send added (what follows is
    // the runtime's expansion of both).
    let text = athena_runtime::preinject::user_text(typed[0]);
    assert!(
        text.starts_with("look at @file:notes.txt\n\n@file:.athena/attachments/log.txt\n\n"),
        "{text}"
    );
    assert_eq!(crate::model::backend::images_of(Some(typed[0])).len(), 1);
    // The row the thread showed has the image as a thumbnail, and the strip is empty again.
    let t = thread.clone();
    let thumbs: Vec<usize> = w.cx.update(|cx| {
        t.read(cx)
            .rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::User { images, .. } => Some(images.len()),
                _ => None,
            })
            .collect()
    });
    assert_eq!(thumbs, [1]);
    assert!(w.cx.update(|cx| composer.read(cx).attachments().is_empty()));
    // Read back from the store (as after a restart): what was typed, with the file as a chip
    // and none of what the runtime put under it.
    use crate::model::Backend as _;
    use crate::thread::data::{FileChip, HistoryItem};
    let backend = CoreBackend::new(w.core.clone());
    let read = |backend: &CoreBackend, session: &str| {
        backend
            .history(session, None, 50)
            .unwrap()
            .items
            .into_iter()
            .find_map(|item| match item {
                HistoryItem::User {
                    text,
                    images,
                    files,
                    row,
                    ..
                } => Some((text, images.len(), files, row)),
                _ => None,
            })
            .expect("the prompt")
    };
    let chip = FileChip {
        name: "log.txt".into(),
        size: Some(14),
    };
    let (text, images, files, row) = read(&backend, &w.session);
    assert_eq!(text, "look at @file:notes.txt");
    assert_eq!((images, files), (1, vec![chip.clone()]));
    // Retry checks the row against what it shows, and sends the file and the image again.
    let before = requests.len();
    let hooks_runtime = w.core.handle();
    let _entered = hooks_runtime.enter();
    backend
        .retry(
            &w.session,
            row.unwrap(),
            athena_core::RetryShown {
                message_id: None,
                text: Some(&text),
            },
        )
        .expect("retried");
    let (server, runtime) = (&w._server, &w._runtime);
    let deadline = Instant::now() + Duration::from_secs(60);
    let again = loop {
        let requests = runtime.block_on(server.received_requests()).unwrap();
        if requests.len() > before && !w.core.runtime().is_running(&w.session) {
            break requests;
        }
        assert!(Instant::now() < deadline, "the retried turn");
        std::thread::sleep(Duration::from_millis(20));
    };
    let body: Value = again.last().unwrap().body_json().unwrap();
    let sent = body["messages"].to_string();
    assert!(sent.contains("LOG-CONTENT-7"), "{sent}");
    assert!(sent.contains("[Attached image: "), "{sent}");
    let (text, images, files, _) = read(&backend, &w.session);
    assert_eq!(text, "look at @file:notes.txt");
    assert_eq!((images, files), (1, vec![chip]));
}

#[core::prelude::v1::test]
fn a_file_over_the_limit_or_a_stopped_copy_leaves_nothing_on_a_real_core() {
    bounded("a_file_over_the_limit_or_a_stopped_copy_leaves_nothing_on_a_real_core", a_file_over_the_limit_or_a_stopped_copy_leaves_nothing_on_a_real_core_body);
}

fn a_file_over_the_limit_or_a_stopped_copy_leaves_nothing_on_a_real_core_body() {
    use crate::model::Backend as _;
    let w = world();
    let backend = CoreBackend::new(w.core.clone());
    let outside = athena_testdir::tempdir().unwrap();
    let big = outside.path().join("big.bin");
    std::fs::write(&big, vec![7u8; 4096]).unwrap();
    let limits = super::attach::Limits {
        file: 8192,
        image: 8192,
    };
    backend.set_attach_limits(limits);
    let prepared = backend
        .prepare_attachment(&crate::model::backend::AttachmentSource::Path(big.clone()))
        .unwrap();
    let request = || data::SendRequest {
        text: "read it".into(),
        admission_id: "a".into(),
        attachments: vec![prepared.clone().into_attachment(1)],
        ..Default::default()
    };
    let copies = || {
        std::fs::read_dir(w._work.path().join(".athena").join("attachments"))
            .map(|d| d.count())
            .unwrap_or(0)
    };
    // Stopped before it began.
    let stopped = request();
    stopped.copy.0.cancel();
    let refused = backend.send(&w.session, &stopped, &Default::default());
    assert_eq!(refused.unwrap_err(), "big.bin: The copy was stopped.");
    // The file grew past the limit after it was added.
    std::fs::write(&big, vec![7u8; 9000]).unwrap();
    let refused = backend.send(&w.session, &request(), &Default::default());
    assert_eq!(
        refused.unwrap_err(),
        "big.bin: The file is larger than 8192 bytes."
    );
    assert_eq!(copies(), 0);
    assert!(
        w.core
            .runtime()
            .store()
            .load_messages(&w.session)
            .unwrap()
            .is_empty()
    );
}

#[core::prelude::v1::test]
fn the_core_refuses_an_image_that_is_not_one_and_nothing_is_sent_on_a_real_core() {
    bounded("the_core_refuses_an_image_that_is_not_one_and_nothing_is_sent_on_a_real_core", the_core_refuses_an_image_that_is_not_one_and_nothing_is_sent_on_a_real_core_body);
}

fn the_core_refuses_an_image_that_is_not_one_and_nothing_is_sent_on_a_real_core_body() {
    let mut w = world();
    let (composer, thread) = w.open();
    w.release.take();
    // A file with an image's name that the core's sniffing refuses at send time (the strip's
    // own check is lighter: it decodes a thumbnail, which fails first).
    let outside = athena_testdir::tempdir().unwrap();
    let image = outside.path().join("fake.png");
    std::fs::write(&image, b"not an image").unwrap();
    let failures = Rc::new(RefCell::new(Vec::<ComposerEvent>::new()));
    let seen = failures.clone();
    let _sub = w.cx.update(|cx| {
        cx.subscribe(&composer, move |_, e: &ComposerEvent, _| {
            seen.borrow_mut().push(e.clone())
        })
    });
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.add_attachments(
                vec![crate::model::backend::AttachmentSource::Path(image)],
                cx,
            )
        })
    });
    w.cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(200));
    w.cx.run_until_parked();
    assert!(w.cx.update(|cx| composer.read(cx).attachments().is_empty()));
    assert!(failures
        .borrow()
        .iter()
        .any(|e| matches!(e, ComposerEvent::Problem { why, .. } if why.starts_with("fake.png: "))));
    assert!(user_rows(&mut w.cx, &thread).is_empty());
}

#[core::prelude::v1::test]
fn a_send_the_core_refuses_leaves_no_copies_behind_on_a_real_core() {
    bounded("a_send_the_core_refuses_leaves_no_copies_behind_on_a_real_core", a_send_the_core_refuses_leaves_no_copies_behind_on_a_real_core_body);
}

fn a_send_the_core_refuses_leaves_no_copies_behind_on_a_real_core_body() {
    let mut w = world();
    let (composer, thread) = w.open();
    w.release.take();
    // A file (copied first into the thread's folder) and an image that is broken by send time.
    let outside = athena_testdir::tempdir().unwrap();
    let log = outside.path().join("log.txt");
    std::fs::write(&log, "LOG\n").unwrap();
    let image = outside.path().join("later.png");
    std::fs::write(&image, super::attach::test_png(8, 8)).unwrap();
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.add_attachments(
                vec![
                    crate::model::backend::AttachmentSource::Path(log.clone()),
                    crate::model::backend::AttachmentSource::Path(image.clone()),
                ],
                cx,
            )
        })
    });
    let c = composer.clone();
    w.wait("both attachments read", |cx| {
        cx.update(|cx| c.read(cx).attachments().len() == 2)
    });
    std::fs::write(&image, b"no longer an image").unwrap();
    let images_before = std::fs::read_dir(w.core.data_dir().join("images"))
        .map(|d| d.count())
        .unwrap_or(0);
    let failures = Rc::new(RefCell::new(Vec::<ComposerEvent>::new()));
    let seen = failures.clone();
    let _sub = w.cx.update(|cx| {
        cx.subscribe(&composer, move |_, e: &ComposerEvent, _| {
            seen.borrow_mut().push(e.clone())
        })
    });
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("look", false, cx)));
    let f = failures.clone();
    w.wait("the refusal", |_| {
        f.borrow()
            .iter()
            .any(|e| matches!(e, ComposerEvent::Failed { .. }))
    });
    // The copy of log.txt made before the image was refused is gone again, no image was saved,
    // the attachments stay in the strip and nothing reached the thread.
    let copies: Vec<_> = std::fs::read_dir(w._work.path().join(".athena").join("attachments"))
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(copies.is_empty(), "{copies:?}");
    let images_after = std::fs::read_dir(w.core.data_dir().join("images"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(images_after, images_before);
    assert_eq!(w.cx.update(|cx| composer.read(cx).attachments().len()), 2);
    assert!(user_rows(&mut w.cx, &thread).is_empty());
}

// --- CP5.3: a turn that asks for an answer, answered from the composer's model ------------------

/// A mock provider that asks twice: a clarify question, then a terminal call that the runtime
/// flags for approval (`chmod 777` of a file that does not exist, in the test's own temp folder:
/// allowing it changes nothing), then a reply that quotes the two tool results.
struct Asks {
    count: AtomicUsize,
}

impl Respond for Asks {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let chunk = |delta: Value, finish: Option<&str>| {
            json!({"id": format!("a{n}"), "object": "chat.completion.chunk", "model": "mock",
                   "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
        };
        let call = |name: &str, args: Value| {
            chunk(
                json!({"role": "assistant", "tool_calls": [{
                    "index": 0, "id": format!("call_{n}"), "type": "function",
                    "function": {"name": name, "arguments": args.to_string()}}]}),
                Some("tool_calls"),
            )
        };
        let first = match n {
            0 => call(
                "clarify",
                json!({"questions": [{"question": "Which colour?", "choices": ["blue", "green"]}]}),
            ),
            1 => call("terminal", json!({"command": "chmod 777 live-check-note.txt"})),
            _ => {
                // The tool results the model got, quoted back.
                let results: Vec<String> = body["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| m["role"] == "tool")
                    .map(|m| m["content"].as_str().unwrap_or_default().replace('\n', " "))
                    .collect();
                chunk(
                    json!({"role": "assistant", "content": format!("ANSWERS {}", results.join(" || "))}),
                    Some("stop"),
                )
            }
        };
        let usage = json!({"id": format!("a{n}"), "object": "chat.completion.chunk",
            "model": "mock", "choices": [],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110}});
        ResponseTemplate::new(200).set_body_raw(
            format!("data: {first}\n\ndata: {usage}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        )
    }
}

impl World {
    /// The request the composer shows now, once there is one.
    fn wait_for_ask(&mut self, composer: &Entity<ComposerModel>) -> ask::Request {
        let c = composer.clone();
        self.wait("a request", |cx| {
            cx.update(|cx| c.read(cx).current_ask().is_some())
        });
        self.cx
            .update(|cx| composer.read(cx).current_ask().cloned().unwrap())
    }
}

fn run_an_asking_turn(approval: ask::Answer) -> String {
    let mut w = world_with(|_hold| Asks {
        count: AtomicUsize::new(0),
    });
    let (composer, thread) = w.open();
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("please ask", false, cx)));

    // The question comes first: the panel's model has it, the sidebar marks the thread.
    let question = w.wait_for_ask(&composer);
    let ask::Ask::Clarify(q) = &question.ask else {
        panic!("a question first: {question:?}");
    };
    assert_eq!(q.choices, ["blue", "green"]);
    let (model, id) = (w.model.clone(), w.session.clone());
    let marked = w.cx.update(|cx| {
        let t = model.read(cx).snapshot().thread(&id).unwrap().clone();
        (t.waiting, t.asking)
    });
    assert_eq!(marked, (true, true), "waiting for an answer to a question");
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.answer(&question.prompt_id, ask::Answer::Text("blue".into()), cx);
            // Answering twice is harmless.
            c.answer(&question.prompt_id, ask::Answer::Text("green".into()), cx);
        })
    });

    // Then the flagged command, with the runtime's reason and the choices Accept edits offers.
    let c = composer.clone();
    let before = question.prompt_id.clone();
    w.wait("the approval", |cx| {
        cx.update(|cx| {
            c.read(cx)
                .current_ask()
                .is_some_and(|r| r.prompt_id != before)
        })
    });
    let approval_request = w.cx.update(|cx| composer.read(cx).current_ask().cloned().unwrap());
    let ask::Ask::Approval(a) = &approval_request.ask else {
        panic!("an approval second: {approval_request:?}");
    };
    assert!(a.command.contains("chmod 777"), "{}", a.command);
    assert!(!a.reason.is_empty(), "the runtime says why it was flagged");
    assert!(a.choices.contains(&ask::Choice::Once) && a.choices.contains(&ask::Choice::Deny));
    let marked = w.cx.update(|cx| {
        let t = model.read(cx).snapshot().thread(&id).unwrap().clone();
        (t.waiting, t.asking)
    });
    assert_eq!(marked, (true, false), "an approval");
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| c.answer(&approval_request.prompt_id, approval, cx))
    });

    // The turn goes on to its end, and the panel and the mark are gone.
    let (c, t) = (composer.clone(), thread.clone());
    w.wait("the turn to end", |cx| {
        !cx.update(|cx| c.read(cx).running()) && reply_rows(cx, &t).iter().any(|r| r.starts_with("ANSWERS"))
    });
    assert!(w.cx.update(|cx| composer.read(cx).current_ask().is_none()));
    let marked = w.cx.update(|cx| {
        let t = model.read(cx).snapshot().thread(&id).unwrap().clone();
        t.waiting
    });
    assert!(!marked, "nothing waits any more");
    assert!(!w.core.is_waiting(&w.session));
    reply_rows(&mut w.cx, &thread)
        .into_iter()
        .find(|r| r.starts_with("ANSWERS"))
        .unwrap()
}

#[core::prelude::v1::test]
fn a_turn_that_asks_a_question_and_an_approval_continues_with_the_answers_when_allowed() {
    bounded("a_turn_that_asks_a_question_and_an_approval_continues_with_the_answers_when_allowed", a_turn_that_asks_a_question_and_an_approval_continues_with_the_answers_when_allowed_body);
}

fn a_turn_that_asks_a_question_and_an_approval_continues_with_the_answers_when_allowed_body() {
    let reply = run_an_asking_turn(ask::Answer::Approval(ask::Choice::Once));
    assert!(reply.contains("blue"), "the question's answer reached the model: {reply}");
    assert!(!reply.contains("green"), "the second answer to it was nothing: {reply}");
    assert!(!reply.contains("BLOCKED"), "the command was let through: {reply}");
}

#[core::prelude::v1::test]
fn a_turn_that_asks_a_question_and_an_approval_continues_with_the_denial_when_denied() {
    bounded("a_turn_that_asks_a_question_and_an_approval_continues_with_the_denial_when_denied", a_turn_that_asks_a_question_and_an_approval_continues_with_the_denial_when_denied_body);
}

fn a_turn_that_asks_a_question_and_an_approval_continues_with_the_denial_when_denied_body() {
    let reply = run_an_asking_turn(ask::Answer::Approval(ask::Choice::Deny));
    assert!(reply.contains("blue"), "{reply}");
    assert!(reply.contains("BLOCKED: User denied"), "the model was told: {reply}");
}

#[core::prelude::v1::test]
fn stopping_a_turn_that_waits_closes_its_panel_at_once() {
    bounded("stopping_a_turn_that_waits_closes_its_panel_at_once", stopping_a_turn_that_waits_closes_its_panel_at_once_body);
}

fn stopping_a_turn_that_waits_closes_its_panel_at_once_body() {
    let mut w = world_with(|_hold| Asks {
        count: AtomicUsize::new(0),
    });
    let (composer, _thread) = w.open();
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send("please ask", false, cx)));
    let _ = w.wait_for_ask(&composer);
    w.cx.update(|cx| composer.update(cx, |c, cx| c.stop(cx)));
    let c = composer.clone();
    w.wait("the panel to close", |cx| {
        cx.update(|cx| c.read(cx).current_ask().is_none())
    });
    let (model, id) = (w.model.clone(), w.session.clone());
    w.wait("the mark to clear", |cx| {
        cx.update(|cx| !model.read(cx).snapshot().thread(&id).unwrap().waiting)
    });
    assert!(!w.core.is_waiting(&w.session));
}

/// Answers the first two chat requests with a 404 (no output), then like [`Replies`].
struct FailsTwice(AtomicUsize);

impl Respond for FailsTwice {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            return ResponseTemplate::new(404)
                .set_body_json(json!({"error": {"message": "model not found"}}));
        }
        let chunk = json!({"id": format!("r{n}"), "object": "chat.completion.chunk",
            "model": "mock", "choices": [{"index": 0,
                "delta": {"role": "assistant", "content": format!("reply-{n}")},
                "finish_reason": "stop"}]});
        ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        )
    }
}

#[core::prelude::v1::test]
fn a_failed_command_with_a_file_reference_retries_from_the_live_row_and_after_a_reopen() {
    bounded(
        "a_failed_command_with_a_file_reference_retries_from_the_live_row_and_after_a_reopen",
        a_failed_command_with_a_file_reference_retries_body,
    );
}

/// CP11.7: `/demo do it @file:README.md` on the first turn, failed, then "Could not retry: This
/// thread changed since it was shown" every time.
fn a_failed_command_with_a_file_reference_retries_body() {
    const TYPED: &str = "/demo do it @file:README.md";
    let mut w = world_with(|_| FailsTwice(AtomicUsize::new(0)));
    w.release.take();
    let mut knobs = w.core.runtime().budget();
    knobs.http_retries = 0;
    w.core.runtime().set_budget(knobs);
    let skill = "---\nname: demo\ndescription: A demo skill.\n---\n\n# demo\n\nDo the demo.\n";
    let created = w.core.runtime().skills().manage_tool(
        &json!({"operations": [{"action": "create", "name": "demo", "content": skill}]}),
    );
    assert_eq!(created["success"], true, "{created}");
    std::fs::write(w._work.path().join("README.md"), "README-CONTENT\n").unwrap();

    let (composer, thread) = w.open();
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send(TYPED, false, cx)));
    let key = w.wait_for_retry(&thread, 1);
    assert_eq!(user_rows(&mut w.cx, &thread), [TYPED]);

    // From the row as it was drawn when sent: it fails again, but it is sent.
    w.cx.update(|cx| thread.update(cx, |t, cx| t.retry_prompt(key, cx)));
    w.wait_for_retry(&thread, 2);
    assert_eq!(could_not_retry(&mut w.cx, &thread), Vec::<String>::new());
    assert_eq!(user_rows(&mut w.cx, &thread), [TYPED]);
    // The turn's end gave the row the stored message's id (what the next Retry checks).
    w.row_holds_the_stored_prompt(&thread);

    // The thread closed and opened again: the row is read back from the store.
    let model = w.model.clone();
    w.cx.update(|cx| model.update(cx, |m, cx| m.clear_selection(cx)));
    w.cx.run_until_parked();
    let (_, reopened) = w.open();
    assert_ne!(reopened.entity_id(), thread.entity_id());
    let again = w.wait_for_retry(&reopened, 2);
    assert_eq!(user_rows(&mut w.cx, &reopened), [TYPED]);
    w.row_holds_the_stored_prompt(&reopened);
    w.cx.update(|cx| reopened.update(cx, |t, cx| t.retry_prompt(again, cx)));
    let t = reopened.clone();
    w.wait("the reply", |cx| reply_rows(cx, &t) == ["reply-2"]);
    assert_eq!(could_not_retry(&mut w.cx, &reopened), Vec::<String>::new());
    assert_eq!(user_rows(&mut w.cx, &reopened), [TYPED]);
    // The file went with each of the three sends.
    let requests = w._runtime.block_on(chats(&w._server));
    assert_eq!(requests.len(), 3);
    for request in &requests {
        let body = String::from_utf8_lossy(&request.body);
        assert!(body.contains("README-CONTENT"), "{body}");
    }
}

#[core::prelude::v1::test]
fn a_message_with_two_skills_shows_the_same_when_sent_retried_and_reopened_on_a_real_core() {
    bounded(
        "a_message_with_two_skills_shows_the_same_when_sent_retried_and_reopened_on_a_real_core",
        a_message_with_two_skills_shows_the_same_body,
    );
}

/// CP11.11: the stored prompt holds both skills' text and a note of what was typed; the row, the
/// text Retry sends back and the row read from the store again are the typed one, with its chips.
fn a_message_with_two_skills_shows_the_same_body() {
    use super::mention::Typed;
    const TEXT: &str = "first /demo, then /lint @file:README.md and not /etc";
    let typed = Typed::new(TEXT, &["demo".to_string(), "lint".to_string()]);
    let mut w = world_with(|_| FailsTwice(AtomicUsize::new(0)));
    w.release.take();
    let mut knobs = w.core.runtime().budget();
    knobs.http_retries = 0;
    w.core.runtime().set_budget(knobs);
    for name in ["demo", "lint"] {
        let skill = format!(
            "---\nname: {name}\ndescription: A skill.\n---\n\n# {name}\n\nSKILL-TEXT-{name}\n"
        );
        let created = w.core.runtime().skills().manage_tool(
            &json!({"operations": [{"action": "create", "name": name, "content": skill}]}),
        );
        assert_eq!(created["success"], true, "{created}");
    }
    std::fs::write(w._work.path().join("README.md"), "README-CONTENT\n").unwrap();

    let (composer, thread) = w.open();
    let sent = typed.clone();
    w.cx.update(|cx| composer.update(cx, |c, cx| c.send(sent, false, cx)));
    let key = w.wait_for_retry(&thread, 1);
    assert_eq!(typed_rows(&mut w.cx, &thread), std::slice::from_ref(&typed));
    w.cx.update(|cx| thread.update(cx, |t, cx| t.retry_prompt(key, cx)));
    w.wait_for_retry(&thread, 2);
    assert_eq!(could_not_retry(&mut w.cx, &thread), Vec::<String>::new());
    assert_eq!(typed_rows(&mut w.cx, &thread), std::slice::from_ref(&typed));
    w.row_holds_the_stored_prompt(&thread);

    let model = w.model.clone();
    w.cx.update(|cx| model.update(cx, |m, cx| m.clear_selection(cx)));
    w.cx.run_until_parked();
    let (_, reopened) = w.open();
    let again = w.wait_for_retry(&reopened, 2);
    assert_eq!(typed_rows(&mut w.cx, &reopened), std::slice::from_ref(&typed));
    // What "Copy message" copies: the typed text, and which of its names are chips.
    let copied = w.cx.update(|cx| reopened.read(cx).copy_item(again, cx)).unwrap();
    assert_eq!(copied.text().as_deref(), Some(TEXT));
    assert_eq!(super::mention::copied_skills(&copied), ["demo", "lint"]);
    w.cx.update(|cx| reopened.update(cx, |t, cx| t.retry_prompt(again, cx)));
    let t = reopened.clone();
    w.wait("the reply", |cx| reply_rows(cx, &t) == ["reply-2"]);
    assert_eq!(typed_rows(&mut w.cx, &reopened), [typed]);
    // Each send had the typed line, both skills once and the file.
    let requests = w._runtime.block_on(chats(&w._server));
    assert_eq!(requests.len(), 3);
    for request in &requests {
        let body: Value = request.body_json().unwrap();
        let messages = body["messages"].as_array().unwrap();
        let user = messages.last().unwrap()["content"].to_string();
        for part in [
            "first /demo, then /lint",
            "SKILL-TEXT-demo",
            "SKILL-TEXT-lint",
            "README-CONTENT",
        ] {
            assert_eq!(user.matches(part).count(), 1, "{part}: {user}");
        }
    }
}

/// The user rows as they were typed: the text and the skills it loaded.
fn typed_rows(
    cx: &mut HeadlessAppContext,
    thread: &Entity<crate::thread::ThreadModel>,
) -> Vec<super::mention::Typed> {
    cx.update(|cx| {
        thread
            .read(cx)
            .rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::User { text, skills, .. } => {
                    Some(super::mention::Typed::new(text.to_string(), skills))
                }
                _ => None,
            })
            .collect()
    })
}

impl World {
    /// The thread's one user row carries the id of the prompt stored in its session.
    fn row_holds_the_stored_prompt(&mut self, thread: &Entity<crate::thread::ThreadModel>) {
        let thread = thread.clone();
        let shown: Vec<Option<String>> = self.cx.update(|cx| {
            thread
                .read(cx)
                .rows()
                .iter()
                .filter_map(|r| match &r.kind {
                    RowKind::User { message_id, .. } => {
                        Some(message_id.as_ref().map(ToString::to_string))
                    }
                    _ => None,
                })
                .collect()
        });
        let store = self.core.runtime().store();
        let stored = store.load_messages(&self.session).unwrap();
        assert_eq!(shown, [stored[0].id.clone()]);
    }

    /// Waits until the `requests`-th chat request is answered, the turn is over and the thread's
    /// user row offers Retry; that row's key.
    fn wait_for_retry(
        &mut self,
        thread: &Entity<crate::thread::ThreadModel>,
        requests: usize,
    ) -> u64 {
        let thread = thread.clone();
        let (core, session) = (self.core.clone(), self.session.clone());
        let server = &self._server;
        let runtime = &self._runtime;
        let cx = &mut self.cx;
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            cx.run_until_parked();
            let asked = runtime.block_on(chats(server)).len();
            let ready = cx.update(|cx| {
                let t = thread.read(cx);
                t.user_rows()
                    .last()
                    .map(|(k, _)| *k)
                    .filter(|k| t.can_retry_prompt(*k))
            });
            if asked == requests
                && !core.runtime().is_running(&session)
                && let Some(key) = ready
            {
                return key;
            }
            assert!(
                Instant::now() < deadline,
                "no retry after {requests} requests ({asked})"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The chat requests the provider got (not the model list's).
async fn chats(server: &MockServer) -> Vec<Request> {
    let mut requests = server.received_requests().await.unwrap();
    requests.retain(|r| r.url.path().ends_with("/chat/completions"));
    requests
}

/// The notices that say a retry was refused.
fn could_not_retry(
    cx: &mut HeadlessAppContext,
    thread: &Entity<crate::thread::ThreadModel>,
) -> Vec<String> {
    cx.update(|cx| {
        thread
            .read(cx)
            .rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::Notice { text, .. } if text.starts_with("Could not retry") => {
                    Some(text.to_string())
                }
                _ => None,
            })
            .collect()
    })
}

/// The model picker names each endpoint (never its id), and two of one name are told apart by
/// their hosts (CP11.7).
#[core::prelude::v1::test]
fn the_model_picker_names_endpoints_and_tells_two_of_one_name_apart() {
    bounded(
        "the_model_picker_names_endpoints_and_tells_two_of_one_name_apart",
        the_model_picker_names_endpoints_body,
    );
}

fn the_model_picker_names_endpoints_body() {
    use crate::model::{Backend as _, CoreBackend};

    let w = world();
    let endpoint = |id: &str, host: &str| {
        json!({"id": id, "name": "Athena Test Twin", "base_url": format!("http://{host}/v1"),
               "models": ["m"], "discover_models": false})
    };
    std::fs::write(
        w.core.data_dir().join("config.json"),
        json!({"providers": [
            endpoint("athena-test-a", "a.athena.invalid"),
            endpoint("athena-test-b", "b.athena.invalid"),
        ]})
        .to_string(),
    )
    .unwrap();
    let choices = CoreBackend::new(w.core).model_choices(None).unwrap();
    let shown: Vec<(&str, &str)> = choices
        .entries
        .iter()
        .map(|e| (e.provider.as_str(), e.provider_name.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("athena-test-a", "Athena Test Twin (a.athena.invalid)"),
            ("athena-test-b", "Athena Test Twin (b.athena.invalid)"),
        ]
    );
}
