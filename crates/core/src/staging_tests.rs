//! The waiting writes as a screen uses them, over a real runtime on a temporary data folder:
//! the refreshed list, the changes of one skill applied together, and Adapt against a mock model.

use std::sync::Arc;

use athena_runtime::RuntimeConfig;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::Core;
use crate::staging::{
    Failure, Queue, Read, Waiting, adapt_waiting, apply_all, apply_waiting, discard_all, waiting,
};

const SKILL: &str = "---\nname: deploy\ndescription: Use when deploying the app. Runs the script.\n---\n# Deploy\n\nRun `make deploy`.\n\nOpen the status page.\n\nTell the team.\n";

struct Fixture {
    core: Arc<Core>,
    // Last: the runtime above holds files in it until it drops.
    data: athena_testdir::TestDir,
}

fn fixture(config: &Value) -> Fixture {
    let data = athena_testdir::tempdir().unwrap();
    std::fs::write(data.path().join("config.json"), config.to_string()).unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let f = Fixture { core, data };
    f.write(json!([{"action": "create", "name": "deploy", "content": SKILL}]));
    f
}

impl Fixture {
    fn write(&self, ops: Value) {
        let done = self
            .core
            .runtime()
            .skills()
            .manage_tool(&json!({"operations": ops}));
        assert_eq!(done["success"], true, "{done}");
    }

    fn stage(&self, old: &str, new: &str) {
        let runtime = self.core.runtime();
        let meta = athena_tools::staging::Meta {
            session_id: "s1".into(),
            sources: vec!["a web page".into()],
            reason: "this turn read a web page".into(),
        };
        let staged = runtime.staging().stage_skill_call(
            &runtime.skills(),
            &json!({"operations": [{"action": "patch", "name": "deploy", "old_string": old, "new_string": new}]}),
            athena_tools::WriteOrigin::Foreground,
            &meta,
        );
        assert_eq!(staged["success"], true, "{staged}");
        // The list is ordered by the millisecond.
        std::thread::sleep(std::time::Duration::from_millis(3));
    }

    fn waiting(&self) -> Vec<Waiting> {
        waiting(self.core.runtime())
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.core.runtime().skills().root().join("deploy/SKILL.md")).unwrap()
    }
}

fn read(items: &[Waiting]) -> Vec<Read> {
    items
        .iter()
        .map(|w| Read {
            queue: w.queue,
            id: w.item.id.clone(),
            diff: w.item.diff.clone(),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_beside_another_is_listed_with_a_new_diff_and_applied_from_it_only() {
    let f = fixture(&json!({}));
    f.stage("make deploy", "make ship");
    f.stage("Open the status page.", "Open the dashboard.");
    let items = f.waiting();
    assert!(items.iter().all(|w| w.item.skill == "deploy" && !w.item.updated));
    let runtime = f.core.runtime();
    let apply = |w: &Waiting, diff: &str| {
        let (id, diff) = (w.item.id.clone(), diff.to_string());
        async move { apply_waiting(runtime, Queue::Staging, &id, &diff).await }
    };
    apply(&items[0], &items[0].item.diff).await.unwrap();
    let now = f.waiting().remove(0);
    assert!(now.item.updated && now.item.status == "pending" && now.item.error.is_none());
    assert!(now.item.diff.contains("make ship"), "{}", now.item.diff);
    let old = apply(&now, &items[1].item.diff).await.unwrap_err();
    assert!(old.message().contains("no longer what was shown"), "{old:?}");
    apply(&now, &now.item.diff).await.unwrap();
    assert!(f.text().contains("make ship") && f.text().contains("Open the dashboard."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_all_applies_the_changes_of_a_skill_in_order() {
    let f = fixture(&json!({}));
    f.stage("make deploy", "make ship");
    f.stage("Open the status page.", "Open the dashboard.");
    f.stage("Tell the team.", "Tell everybody.");
    let said = apply_all(f.core.runtime(), &read(&f.waiting())).unwrap();
    assert_eq!(said, "Applied 3 changes.");
    for part in ["make ship", "Open the dashboard.", "Tell everybody."] {
        assert!(f.text().contains(part), "{part}");
    }
    assert!(f.waiting().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_all_stops_at_a_conflict_in_the_middle_and_says_what_went_in() {
    let f = fixture(&json!({}));
    f.stage("Run `make deploy`.", "Run `make ship`.");
    f.stage("make deploy", "make deploy-prod");
    f.stage("Tell the team.", "Tell everybody.");
    let stopped = apply_all(f.core.runtime(), &read(&f.waiting())).unwrap_err();
    let said = stopped.message();
    assert!(said.starts_with("Applied the first of 3."), "{said}");
    assert!(said.contains("Stopped at") && said.contains("is no longer there"), "{said}");
    // The one after the conflict was not tried.
    assert!(f.text().contains("make ship") && f.text().contains("Tell the team."));
    let left = f.waiting();
    assert_eq!(left.len(), 2);
    assert_eq!((left[0].item.status, left[0].item.can_adapt), ("stale", true));
    assert_eq!(left[1].item.status, "pending");
    // From the top again: the conflict is first now, so nothing goes in.
    let again = apply_all(f.core.runtime(), &read(&left)).unwrap_err();
    assert!(again.message().starts_with("Nothing was applied."), "{}", again.message());
    assert!(f.text().contains("Tell the team."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_all_writes_nothing_when_a_change_is_not_the_one_that_was_read() {
    let f = fixture(&json!({}));
    f.stage("make deploy", "make ship");
    f.stage("Tell the team.", "Tell everybody.");
    let seen = read(&f.waiting());
    // Somebody edits the file after the user read the diffs.
    f.write(json!([{"action": "patch", "name": "deploy", "old_string": "Open the status page.", "new_string": "Open the dashboard."}]));
    let refused = apply_all(f.core.runtime(), &seen).unwrap_err();
    assert!(refused.message().contains("Nothing was applied"), "{refused:?}");
    assert!(f.text().contains("make deploy") && f.text().contains("Tell the team."));
    // One that was discarded in the meantime: the same.
    let mut seen = read(&f.waiting());
    seen[1].id = "0123456789ab".into();
    assert!(apply_all(f.core.runtime(), &seen).is_err());
    assert_eq!(f.waiting().len(), 2);
    let both: Vec<_> = f.waiting().iter().map(|w| (w.queue, w.item.id.clone())).collect();
    assert_eq!(discard_all(f.core.runtime(), &both), 2);
    assert!(f.waiting().is_empty() && f.text().contains("make deploy"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_all_never_follows_a_line_to_another_place() {
    let f = fixture(&json!({}));
    let text = SKILL.replace("Tell the team.\n", "## Staging\n\nWait: 30 s\n\n## Production\n\nAsk first.\n");
    f.write(json!([{"action": "edit", "name": "deploy", "content": text}]));
    // The first moves the line the second was read against to another section.
    f.stage("## Staging\n\nWait: 30 s\n\n## Production\n\nAsk first.", "## Staging\n\nNo wait.\n\n## Production\n\nWait: 30 s");
    f.stage("Wait: 30 s", "Wait: 0 s");
    let stopped = apply_all(f.core.runtime(), &read(&f.waiting())).unwrap_err();
    assert!(stopped.message().starts_with("Applied the first of 2."), "{stopped:?}");
    assert!(stopped.message().contains("no longer what was shown"), "{stopped:?}");
    assert!(f.text().contains("## Production\n\nWait: 30 s"), "{}", f.text());
    // Read again where it is now, it goes in.
    apply_all(f.core.runtime(), &read(&f.waiting())).unwrap();
    assert!(f.text().contains("## Production\n\nWait: 0 s"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_all_does_not_apply_a_change_that_was_in_conflict_when_it_was_read() {
    let f = fixture(&json!({}));
    f.stage("Open the status page.", "Open the dashboard.");
    f.stage("Tell the team.", "Tell everybody.");
    // By now the second one's words are there twice; the first of these changes takes one away.
    f.write(json!([{"action": "patch", "name": "deploy", "old_string": "Run `make deploy`.", "new_string": "Run `make deploy`. Tell the team."}]));
    f.stage("Run `make deploy`. Tell the team.", "Run `make ship`.");
    let mut seen = read(&f.waiting());
    seen.swap(1, 2);
    let stopped = apply_all(f.core.runtime(), &seen).unwrap_err();
    assert!(stopped.message().starts_with("Applied the first 2 of 3."), "{stopped:?}");
    assert!(stopped.message().contains("more than once"), "{stopped:?}");
    assert!(f.text().contains("Tell the team.") && !f.text().contains("Tell everybody."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_of_the_users_own_skill_names_no_repository() {
    let f = fixture(&json!({}));
    let root = f.data.path().join("repo");
    let theirs = root.join(".agents/skills/release");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let root = athena_tools::project_skills::find_root(&root).unwrap();
    std::fs::create_dir_all(&theirs).unwrap();
    std::fs::write(theirs.join("SKILL.md"), SKILL.replace("name: deploy", "name: release")).unwrap();
    let runtime = f.core.runtime();
    for name in ["deploy", "release"] {
        let staged = runtime.staging().stage_skill_call_in(
            &runtime.skills(),
            Some(&root),
            &json!({"operations": [{"action": "patch", "name": name, "old_string": "Tell the team.", "new_string": "Tell everybody."}]}),
            athena_tools::WriteOrigin::Foreground,
            &Default::default(),
            None,
        );
        assert_eq!(staged["success"], true, "{staged}");
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let items = f.waiting();
    let of = |i: usize| (items[i].item.skill.as_str(), items[i].item.project.as_str());
    assert_eq!(of(0), ("deploy", ""));
    assert_eq!(of(1), ("release", root.display().to_string().as_str()));
    let listed = crate::staging::list(runtime).await;
    assert_eq!((listed[0].project.as_str(), listed[1].project.is_empty()), ("", false));
}

// ---- Adapt ---------------------------------------------------------------------------------------

async fn mock_model(answers: Vec<ResponseTemplate>) -> MockServer {
    let server = MockServer::start().await;
    let answers = std::sync::Mutex::new(std::collections::VecDeque::from(answers));
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(move |_: &wiremock::Request| {
            let next = answers.lock().unwrap().pop_front();
            next.unwrap_or_else(|| ResponseTemplate::new(400))
        })
        .mount(&server)
        .await;
    server
}

fn answer(reply: Value) -> ResponseTemplate {
    let chunk = json!({"id": "c", "object": "chat.completion.chunk", "created": 1, "model": "m",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": reply.to_string()}, "finish_reason": "stop"}]});
    ResponseTemplate::new(200)
        .insert_header("content-type", "text/event-stream")
        .set_body_string(format!("data: {chunk}\n\ndata: [DONE]\n\n"))
}

fn with_model(server: &MockServer, review: bool) -> Value {
    let mut config = json!({"providers": [{"id": "mock", "name": "Mock", "base_url": format!("{}/v1", server.uri())}],
        "provider": "mock", "model": "main-model"});
    if review {
        config["aux_models"] = json!({"review": {"provider": "mock", "model": "side-model"}});
    }
    config
}

fn conflict(f: &Fixture) -> Waiting {
    f.stage("Tell the team.", "Tell the team in #releases.");
    f.write(json!([{"action": "patch", "name": "deploy", "old_string": "Tell the team.", "new_string": "Tell everybody."}]));
    let item = f.waiting().remove(0);
    assert!(item.item.can_adapt && item.item.status == "stale", "{item:?}");
    item
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adapt_puts_a_new_change_in_the_old_ones_place_with_the_side_jobs_model() {
    for (review, model) in [(true, "side-model"), (false, "main-model")] {
        let server = mock_model(vec![answer(json!({"action": "change", "why": "same meaning", "changes": [
            {"file": "deploy/SKILL.md", "old": "Tell everybody.", "new": "Tell everybody in #releases."}]}))])
        .await;
        let f = fixture(&with_model(&server, review));
        let old = conflict(&f);
        let said = adapt_waiting(f.core.runtime(), f.data.path(), old.queue, &old.item.id)
            .await
            .unwrap();
        assert!(said.contains("Read the new change"), "{said}");
        let sent: Value = server.received_requests().await.unwrap()[0].body_json().unwrap();
        assert_eq!(sent["model"], model);
        let items = f.waiting();
        assert_eq!(items.len(), 1);
        let new = &items[0].item;
        assert!(new.adapted && new.status == "pending" && !new.updated && new.id != old.item.id);
        assert_eq!((&new.sources, &new.reason), (&old.item.sources, &old.item.reason));
        assert!(f.text().contains("Tell everybody.\n"), "nothing is applied by itself");
        // The diff of the old change does not approve the new one.
        let by_old = apply_waiting(f.core.runtime(), Queue::Staging, &new.id, &old.item.diff).await;
        assert!(matches!(by_old, Err(Failure::Conflict(_))), "{by_old:?}");
        apply_waiting(f.core.runtime(), Queue::Staging, &new.id, &new.diff).await.unwrap();
        assert!(f.text().contains("Tell everybody in #releases."));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adapt_says_why_when_it_cannot_and_already_there_offers_no_apply() {
    // No model at all.
    let f = fixture(&json!({}));
    let old = conflict(&f);
    let adapt = |f: &Fixture, w: &Waiting| {
        let (runtime, dir) = (f.core.runtime().clone(), f.data.path().to_path_buf());
        let (queue, id) = (w.queue, w.item.id.clone());
        async move { adapt_waiting(&runtime, &dir, queue, &id).await }
    };
    let none = adapt(&f, &old).await.unwrap_err();
    assert!(none.message().contains("No model is set up"), "{none:?}");
    // The request fails.
    let server = mock_model(vec![]).await;
    let f = fixture(&with_model(&server, false));
    let old = conflict(&f);
    let failed = adapt(&f, &old).await.unwrap_err();
    assert!(failed.message().starts_with("The request failed"), "{failed:?}");
    assert_eq!(f.waiting(), [old]);
    // The text has it already: said on the item, which only a discard takes away.
    let server = mock_model(vec![answer(json!({"action": "already", "changes": [], "why": "x"}))]).await;
    let f = fixture(&with_model(&server, false));
    let old = conflict(&f);
    adapt(&f, &old).await.unwrap();
    let now = f.waiting().remove(0);
    assert!(now.item.already && !now.item.can_adapt && now.item.status == "stale");
    assert!(apply_waiting(f.core.runtime(), now.queue, &now.item.id, &now.item.diff).await.is_err());
    // A change held by write approval is not adapted.
    let other = adapt_waiting(f.core.runtime(), f.data.path(), Queue::SkillApproval, "0123456789ab").await;
    assert!(matches!(other, Err(Failure::Conflict(_))));
}
