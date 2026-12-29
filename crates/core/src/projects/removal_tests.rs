//! Remove project and the branch refusal (CP11.8) over a real core on a temporary data folder,
//! with a mock provider for the turns that have to be running (or to leave a process behind).

use std::sync::Arc;
use std::time::Duration;

use athena_runtime::{ProviderConfig, RuntimeConfig, TurnOptions};
use athena_store::SessionRecord;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::archive::Filter;
use crate::turns::{SubmitTurn, TurnHooks, TurnSettings};
use crate::{Core, NewSession};

/// A prompt whose reply never comes while a test looks (the turn stays running).
const HOLD: &str = "HOLD the turn";
/// A prompt whose turn leaves a background process behind.
const BACKGROUND: &str = "BACKGROUND process please";

struct Replies;

fn sse(delta: Value, finish: &str) -> ResponseTemplate {
    let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    ResponseTemplate::new(200).set_body_raw(
        format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        "text/event-stream",
    )
}

impl Respond for Replies {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let messages = body["messages"].as_array().cloned().unwrap_or_default();
        let last = messages.last().cloned().unwrap_or_default();
        let said = last["content"].to_string();
        if last["role"] == "user" && said.contains(BACKGROUND) {
            let args = json!({"command": "sleep 120", "background": true}).to_string();
            return sse(
                json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_bg",
                    "type": "function",
                    "function": {"name": "terminal", "arguments": args}}]}),
                "tool_calls",
            );
        }
        // After the background check: the two prompts of a stopped turn and the next are sent as
        // one message.
        if last["role"] == "user" && said.contains(HOLD) {
            return sse(json!({"role": "assistant", "content": "late"}), "stop")
                .set_delay(Duration::from_secs(120));
        }
        sse(json!({"role": "assistant", "content": "done"}), "stop")
    }
}

struct Fixture {
    core: Arc<Core>,
    provider: ProviderConfig,
    _server: MockServer,
    work: athena_testdir::TestDir,
    // Last: the core holds files in it until it drops.
    data: athena_testdir::TestDir,
}

fn core_over(data: &Path) -> Arc<Core> {
    let config = RuntimeConfig {
        data_dir: data.to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    Core::new(config, tokio::runtime::Handle::current()).unwrap()
}

async fn fixture() -> Fixture {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "m"}]})))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Replies)
        .mount(&server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let base_url = format!("{}/v1", server.uri());
    std::fs::write(
        data.path().join("config.json"),
        json!({"providers": [{"id": "mock", "name": "Mock", "base_url": base_url}],
               "provider": "mock", "model": "m", "approvals": {"mode": "yolo"}})
        .to_string(),
    )
    .unwrap();
    Fixture {
        core: core_over(data.path()),
        provider: ProviderConfig {
            id: "mock".into(),
            base_url,
            api_key: None,
        },
        _server: server,
        work: athena_testdir::tempdir().unwrap(),
        data,
    }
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

impl Fixture {
    /// A folder under the work folder, `git` with a `.git` in it (enough for the sidebar's
    /// grouping).
    fn folder(&self, name: &str, git: bool) -> PathBuf {
        let folder = self.work.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        if git {
            std::fs::create_dir_all(folder.join(".git")).unwrap();
        }
        folder
    }

    fn thread(&self, folder: &Path, title: &str) -> String {
        let (record, _) = self
            .core
            .create_session(NewSession {
                provider: self.provider.clone(),
                model: "m".into(),
                cwd: folder.to_path_buf(),
                title: Some(title.into()),
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        record.id
    }

    async fn submit(&self, session: &str, text: &str) {
        let hooks = Arc::new(Plain(self.core.clone()));
        let (core, id) = (self.core.clone(), session.to_string());
        let turn = SubmitTurn {
            text: text.into(),
            ..Default::default()
        };
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
            .unwrap();
    }

    /// Waits until the session's turn is over.
    async fn idle(&self, session: &str) {
        tokio::time::timeout(Duration::from_secs(60), async {
            while self.core.is_live(session) || self.core.runtime().is_running(session) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "the turn did not end: waiting={} messages={:?}",
                self.core.is_waiting(session),
                self.core.runtime().store().load_messages(session)
            )
        });
    }

    /// A restart: a new core over the same data folder.
    fn restart(&mut self) {
        self.core.runtime().store().shutdown().unwrap();
        self.core = core_over(self.data.path());
    }
}

/// A session row as the sidebar's snapshot places it.
struct Listed(crate::SessionSummary);

impl TreeRow for Listed {
    fn cwd(&self) -> &str {
        &self.0.record.cwd
    }
    fn last_active(&self) -> Option<f64> {
        Some(self.0.record.updated_at as f64)
    }
    fn id(&self) -> &str {
        &self.0.record.id
    }
}

/// The sidebar's groups (unarchived threads): kind, name and the thread titles, sorted.
fn groups(core: &Core) -> Vec<(NodeKind, String, Vec<String>)> {
    let projects = core.projects();
    let rows: Vec<Listed> = core
        .sessions(Filter::Exclude)
        .into_iter()
        .map(Listed)
        .collect();
    let members = core.project_members();
    let kept_out = core.kept_out_sessions();
    let scratch = core.scratch_root();
    let tree = tree_with(
        &projects,
        &rows,
        &Placement {
            members: Some(&members),
            scratch: Some(&scratch),
            kept_out: Some(&kept_out),
        },
    );
    tree.nodes
        .iter()
        .map(|node| {
            let mut titles: Vec<String> = node
                .sessions
                .iter()
                .map(|row| row.0.record.title.clone().unwrap_or_default())
                .collect();
            titles.sort();
            (node.kind, node.label.clone(), titles)
        })
        .collect()
}

fn home(titles: &[&str]) -> (NodeKind, String, Vec<String>) {
    (
        NodeKind::NoProject,
        NO_PROJECT_LABEL.to_string(),
        titles.iter().map(|t| t.to_string()).collect(),
    )
}

fn exists(core: &Core, id: &str) -> bool {
    core.runtime().store().session(id).unwrap().is_some()
}

fn pinned(core: &Core, id: &str) -> bool {
    core.runtime().store().session(id).unwrap().unwrap().pinned
}

fn is_archived(core: &Core, id: &str) -> bool {
    core.sessions(Filter::Only).iter().any(|s| s.record.id == id)
}

/// A user's project in and out of git and an automatic one: every thread is archived (none
/// deleted), the project does not come back after a restore or a restart, a new thread in the
/// folder makes an automatic one again (git), and a swept thread still comes back when used.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_a_project_archives_its_threads_and_nothing_rebuilds_it() {
    for (user, git) in [(true, true), (true, false), (false, true)] {
        let case = format!("user={user} git={git}");
        let mut f = fixture().await;
        let folder = f.folder("mine", git);
        let id = if user {
            f.core
                .create_project("mine", vec![folder.display().to_string()], None)
                .unwrap()
                .id
        } else {
            folder.display().to_string()
        };
        // The idle sweep hid one before the others were made (it sweeps once a day).
        let swept = f.thread(&folder, "swept");
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert_eq!(f.core.auto_archive(0.0), std::slice::from_ref(&swept), "{case}");
        let plain = f.thread(&folder, "plain");
        let pin = f.thread(&folder, "pinned");
        f.core.runtime().store().set_pinned(&pin, true).unwrap();
        let shelved = f.thread(&folder, "shelved");
        f.core.set_archived(&shelved, true).unwrap();

        let preview = f.core.project_removal(&id).unwrap();
        assert_eq!((preview.threads, preview.blocked), (2, None), "{case}");
        f.core.remove_project(&id).unwrap();

        assert!(f.core.projects().is_empty(), "{case}");
        assert!(groups(&f.core).is_empty(), "{case}: {:?}", groups(&f.core));
        for session in [&swept, &plain, &pin, &shelved] {
            assert!(exists(&f.core, session), "{case}: a thread was deleted");
            assert!(is_archived(&f.core, session), "{case}");
        }
        assert!(!pinned(&f.core, &pin), "{case}");
        f.restart();
        assert!(groups(&f.core).is_empty(), "{case}: after a restart");

        // Used again, the swept one comes back (into No project); the others stay.
        f.core.reopened(&swept);
        f.core.reopened(&plain);
        assert!(!is_archived(&f.core, &swept) && is_archived(&f.core, &plain), "{case}");
        assert_eq!(groups(&f.core), [home(&["swept"])], "{case}");
        // Restored by hand: No project, not a rebuilt automatic one, after a restart too.
        for session in [&plain, &pin, &shelved] {
            f.core.set_archived(session, false).unwrap();
        }
        let all = home(&["pinned", "plain", "shelved", "swept"]);
        assert_eq!(groups(&f.core), std::slice::from_ref(&all), "{case}");
        f.restart();
        assert_eq!(groups(&f.core), std::slice::from_ref(&all), "{case}: after a restart");

        // A new thread started in that folder makes the project again, with that thread alone.
        f.thread(&folder, "new");
        let now = groups(&f.core);
        if git {
            assert_eq!(
                now,
                [all, (NodeKind::Auto, "mine".to_string(), vec!["new".to_string()])],
                "{case}"
            );
        } else {
            assert_eq!(
                now,
                [home(&["new", "pinned", "plain", "shelved", "swept"])],
                "{case}"
            );
        }
        f.core.runtime().store().shutdown().unwrap();
    }
}

/// The user's case: a data folder from before Phase 8 (a project and its threads in a git
/// repository, no `projects.json`). Removing it used to leave an automatic project of the same
/// name; now nothing does, and a thread moved into a project later leaves the record.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_database_from_before_membership_loses_its_project_for_good() {
    let mut f = fixture().await;
    let folder = f.folder("athena", true);
    let made = f
        .core
        .create_project("athena", vec![folder.display().to_string()], None)
        .unwrap();
    let old = f.thread(&folder.join(".git"), "in a subfolder");
    let root = f.thread(&folder, "at the root");
    assert!(!f.data.path().join(crate::project_data::FILE).exists());
    f.restart();

    f.core.remove_project(&made.id).unwrap();
    f.restart();
    assert!(groups(&f.core).is_empty(), "{:?}", groups(&f.core));
    assert_eq!(f.core.kept_out_sessions().len(), 2);
    f.core.set_archived(&old, false).unwrap();
    f.core.set_archived(&root, false).unwrap();
    assert_eq!(groups(&f.core), [home(&["at the root", "in a subfolder"])]);

    // Moving one into a project clears its record; the other stays where it is.
    let other = f.core.create_project("Box", vec![], None).unwrap();
    f.core.set_session_project(&old, Some(&other.id)).unwrap();
    assert_eq!(f.core.kept_out_sessions(), HashSet::from([root.clone()]));
    f.core
        .move_session_in(&root, folder.clone(), None)
        .await
        .unwrap_or_else(|_| panic!("moved"));
    assert!(f.core.kept_out_sessions().is_empty());
    let now = groups(&f.core);
    assert!(
        now.contains(&(NodeKind::Auto, "athena".into(), vec!["at the root".into()])),
        "{now:?}"
    );
    f.core.runtime().store().shutdown().unwrap();
}

/// A branch of a removed project's restored thread stays beside it, under No project.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_branch_of_a_kept_out_thread_stays_with_it() {
    let f = fixture().await;
    let folder = f.folder("mine", true);
    let parent = f.thread(&folder, "parent");
    let said = athena_llm::conversation::message::Message::user()
        .with_text("hello")
        .with_generated_id_if_missing();
    f.core
        .runtime()
        .store()
        .replace_messages(&parent, &[said])
        .unwrap();
    f.core.remove_project(&folder.display().to_string()).unwrap();
    f.core.set_archived(&parent, false).unwrap();
    let provider = f.provider.clone();
    let branch = f
        .core
        .branch::<()>(
            crate::BranchRequest {
                parent,
                point: crate::BranchPoint::Whole,
                name: Some("child".into()),
                cwd: None,
                idempotency_key: None,
            },
            move || Ok(provider),
        )
        .unwrap_or_else(|_| panic!("branched"));
    assert!(f.core.kept_out_sessions().contains(&branch.child));
    assert_eq!(groups(&f.core), [home(&["child", "parent"])]);
    f.core.runtime().store().shutdown().unwrap();
}

/// A running thread stops the removal before anything changes, and so does a background process
/// it left behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_thread_or_background_work_holds_the_project() {
    let f = fixture().await;
    let folder = f.folder("mine", true);
    let made = f
        .core
        .create_project("mine", vec![folder.display().to_string()], None)
        .unwrap();
    let quiet = f.thread(&folder, "quiet");
    f.core.runtime().store().set_pinned(&quiet, true).unwrap();
    let busy = f.thread(&folder, "busy");
    f.submit(&busy, HOLD).await;
    let why = "\"busy\" is running. Stop it, then remove the project.";
    assert_eq!(
        f.core.project_removal(&made.id).unwrap().blocked.as_deref(),
        Some(why)
    );
    assert_eq!(
        f.core.remove_project(&made.id).unwrap_err().to_string(),
        why
    );
    assert_eq!(f.core.projects().len(), 1);
    assert!(f.core.sessions(Filter::Only).is_empty() && pinned(&f.core, &quiet));
    assert!(f.core.kept_out_sessions().is_empty());
    f.core.stop(&busy);
    f.idle(&busy).await;

    f.submit(&busy, BACKGROUND).await;
    f.idle(&busy).await;
    let why = "\"busy\" has a background process running. Ask it to stop the process, then \
               remove the project.";
    assert_eq!(
        f.core.project_removal(&made.id).unwrap().blocked.as_deref(),
        Some(why),
        "{:?}",
        f.core.processes(&busy)
    );
    assert!(f.core.remove_project(&made.id).is_err());
    assert_eq!(f.core.stop_processes(&busy).await, 1);
    // The kill is noticed by the process's waiter a moment later.
    tokio::time::timeout(Duration::from_secs(30), async {
        while f.core.processes(&busy).iter().any(|p| p["status"] == "running") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the process ends");
    f.core.remove_project(&made.id).unwrap();
    assert!(f.core.projects().is_empty() && exists(&f.core, &busy) && exists(&f.core, &quiet));
    f.core.runtime().store().shutdown().unwrap();
}

/// A removal that fails after some threads were archived (one of them cannot be, or
/// `projects.json` can be read but not replaced) brings them back, pins too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removal_that_fails_half_way_changes_nothing() {
    use std::os::windows::fs::OpenOptionsExt as _;

    let f = fixture().await;
    let folder = f.folder("mine", true);
    let made = f
        .core
        .create_project("mine", vec![folder.display().to_string()], None)
        .unwrap();
    let threads = ["one", "two", "three"].map(|title| f.thread(&folder, title));
    for id in &threads {
        f.core.runtime().store().set_pinned(id, true).unwrap();
    }
    let before = groups(&f.core);
    let unchanged = |case: &str| {
        assert_eq!(groups(&f.core), before, "{case}");
        assert!(threads.iter().all(|id| pinned(&f.core, id)), "{case}");
        assert!(f.core.kept_out_sessions().is_empty(), "{case}");
        // On disk too.
        let stored = crate::archive::Archive::load(f.data.path());
        assert!(threads.iter().all(|id| !stored.is_archived(id)), "{case}");
    };
    // The second one the removal comes to.
    let (_, order) = f.core.project_threads(&made.id).unwrap();
    *f.core.archive.fails_on.lock().unwrap() = Some(order[1].id.clone());
    let error = format!("{:#}", f.core.remove_project(&made.id).unwrap_err());
    let named = format!("Could not archive \"{}\"", thread_title(&order[1]));
    assert!(error.starts_with(&named), "{error}");
    unchanged("the second thread");
    *f.core.archive.fails_on.lock().unwrap() = None;

    // Held open by another program that lets it be read only (FILE_SHARE_READ).
    let file = f.data.path().join(crate::project_data::FILE);
    std::fs::write(&file, "{}").unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    let error = format!("{:#}", f.core.remove_project(&made.id).unwrap_err());
    assert!(error.starts_with("The project was not removed"), "{error}");
    unchanged("projects.json");
    drop(held);
    f.core.remove_project(&made.id).unwrap();
    assert!(threads.iter().all(|id| is_archived(&f.core, id)));
    f.core.runtime().store().shutdown().unwrap();
}

/// The archive cannot be written: the error names the thread, the project stays, no thread is
/// kept out or changed; once it can be, Remove works.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_that_cannot_be_archived_keeps_the_project() {
    let f = fixture().await;
    let folder = f.folder("mine", true);
    let made = f
        .core
        .create_project("mine", vec![folder.display().to_string()], None)
        .unwrap();
    let thread = f.thread(&folder, "Fix the parser");
    f.core.runtime().store().set_pinned(&thread, true).unwrap();
    // A folder where the file goes: every write of it fails.
    let file = f.data.path().join("archived-sessions.json");
    std::fs::create_dir(&file).unwrap();
    let error = format!("{:#}", f.core.remove_project(&made.id).unwrap_err());
    assert!(
        error.starts_with("Could not archive \"Fix the parser\", so the project was not removed"),
        "{error}"
    );
    assert_eq!(f.core.projects().len(), 1);
    assert!(f.core.sessions(Filter::Only).is_empty() && pinned(&f.core, &thread));
    assert!(f.core.kept_out_sessions().is_empty());
    std::fs::remove_dir(&file).unwrap();
    f.core.remove_project(&made.id).unwrap();
    assert!(is_archived(&f.core, &thread));
    // Gone is gone, and a broken `projects.json` is said before anything is archived.
    assert!(f.core.remove_project(&made.id).is_err());
    let again = f.thread(&folder, "again");
    std::fs::write(f.data.path().join(crate::project_data::FILE), "{ not json").unwrap();
    let folder_id = folder.display().to_string();
    let blocked = f.core.project_removal(&folder_id).unwrap().blocked.unwrap();
    assert!(blocked.contains("can't be read"), "{blocked}");
    assert!(f.core.remove_project(&folder_id).is_err());
    assert!(!is_archived(&f.core, &again));
    f.core.runtime().store().shutdown().unwrap();
}

fn git(folder: &Path, args: &[&str]) {
    let (ok, out) = crate::git::git(folder, args);
    assert!(ok, "{args:?}: {out}");
}

fn head(folder: &Path) -> String {
    crate::git::git_line(folder, &["symbolic-ref", "--short", "HEAD"])
}

/// A checkout is refused while another thread on the same folder runs, however the folder is
/// spelled (or from a folder inside the repository); a thread elsewhere does not count.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_branch_is_not_switched_under_another_running_thread() {
    let f = fixture().await;
    let repo = f.folder("repo", false);
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "t@example.invalid"],
        &["config", "user.name", "t"],
        &["commit", "-q", "--allow-empty", "-m", "one"],
        &["branch", "other"],
    ] {
        git(&repo, args);
    }
    std::fs::create_dir(repo.join("sub")).unwrap();
    let elsewhere = f.folder("elsewhere", true);
    let mine = f.thread(&repo, "mine");
    // The same folder, spelled another way.
    let shouted = PathBuf::from(format!("{}\\", repo.display().to_string().to_uppercase()));
    let other = f.thread(&shouted, "Other work");
    let inside = f.thread(&repo.join("sub"), "In a subfolder");
    let away = f.thread(&elsewhere, "away");
    let stored = |id: &str| f.core.runtime().store().session(id).unwrap().unwrap().cwd;
    assert_ne!(stored(&mine), stored(&other));
    let live = |id: &str, live: bool| {
        f.core
            .runtime()
            .session_handle(id)
            .unwrap()
            .set_live(live)
            .unwrap()
    };

    live(&away, true);
    f.core.switch_thread_branch(&mine, "other", false).unwrap();
    f.core.switch_thread_branch(&mine, "main", false).unwrap();
    for (busy, title) in [(&other, "Other work"), (&inside, "In a subfolder")] {
        live(busy, true);
        let why = format!("\"{title}\" is running in this folder. Stop it or wait, then switch.");
        assert_eq!(
            f.core.switch_thread_branch(&mine, "other", false),
            Err(why.clone())
        );
        assert_eq!(f.core.create_thread_branch(&mine, "third", None), Err(why.clone()));
        // The new-thread screen has no thread of its own: the same refusal (CP12.10).
        assert_eq!(f.core.switch_folder_branch(&repo, "other", false), Err(why.clone()));
        assert_eq!(f.core.create_folder_branch(&repo, "third", None), Err(why));
        assert_eq!(head(&repo), "main");
        live(busy, false);
    }
    // The thread's own turn has its own words.
    live(&mine, true);
    assert_eq!(
        f.core.switch_thread_branch(&mine, "other", false),
        Err("A turn is running in this thread: switch after it ends.".to_string())
    );
    live(&mine, false);
    f.core.switch_folder_branch(&repo, "other", false).unwrap();
    f.core.switch_folder_branch(&repo, "main", false).unwrap();
    // A real turn holds it too, and lets go when it is stopped.
    f.submit(&other, HOLD).await;
    assert!(f.core.create_thread_branch(&mine, "third", None).is_err());
    f.core.stop(&other);
    f.idle(&other).await;
    f.core.create_thread_branch(&mine, "third", None).unwrap();
    assert_eq!(head(&repo), "third");
    f.core.runtime().store().shutdown().unwrap();
}

/// CP12.13: "Undo" of a removal puts back the project under its old id with its icon, members,
/// archived threads and pins, and keeps what the user changed since.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removal_is_undone_whole() {
    let f = fixture().await;
    let folder = f.folder("mine", true);
    let made = f
        .core
        .create_project("mine", vec![folder.display().to_string()], None)
        .unwrap();
    let picture = f.work.path().join("icon.png");
    let png = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 10, 10, 255]));
    png.save(&picture).unwrap();
    f.core
        .set_project_icon(&made.id, crate::project_data::IconChoice::Picture(picture))
        .unwrap();
    let pin = f.thread(&folder, "pinned");
    f.core.runtime().store().set_pinned(&pin, true).unwrap();
    let plain = f.thread(&folder, "plain");
    let moved = f.thread(&folder, "moved later");
    let shelved = f.thread(&folder, "shelved");
    f.core.set_archived(&shelved, true).unwrap();
    let icons = f.core.project_icons();
    let before = (groups(&f.core), f.core.projects(), f.core.project_members());

    let removed = f.core.remove_project(&made.id).unwrap();
    assert!(f.core.projects().is_empty());
    f.core.restore_project(&removed).unwrap();

    assert_eq!((groups(&f.core), f.core.projects(), f.core.project_members()), before);
    assert_eq!(f.core.project_icons(), icons);
    assert!(f.core.kept_out_sessions().is_empty());
    assert!(pinned(&f.core, &pin) && !pinned(&f.core, &plain));
    assert!(is_archived(&f.core, &shelved), "it was archived before");
    // Twice does no harm.
    f.core.restore_project(&removed).unwrap();
    assert_eq!(f.core.projects().len(), 1);

    // What the user did in between stays: a thread given to another project.
    let removed = f.core.remove_project(&made.id).unwrap();
    let other = f.core.create_project("Box", vec![], None).unwrap();
    f.core.set_archived(&moved, false).unwrap();
    f.core.set_session_project(&moved, Some(&other.id)).unwrap();
    f.core.restore_project(&removed).unwrap();
    assert_eq!(f.core.project_members().get(&moved), Some(&other.id));

    // An automatic project has no row: its threads come back to it.
    let auto = f.folder("auto", true);
    let thread = f.thread(&auto, "in auto");
    let removed = f
        .core
        .remove_project(&auto.display().to_string())
        .unwrap();
    f.core.restore_project(&removed).unwrap();
    assert!(!is_archived(&f.core, &thread));
    assert!(!f.core.kept_out_sessions().contains(&thread));
    f.core.runtime().store().shutdown().unwrap();
}

/// CP12.13: "Undo" of an archive brings the pin back, also when the thread is back already (it
/// ran again), and says a deleted thread is gone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archive_is_undone_with_its_pin() {
    let mut f = fixture().await;
    let folder = f.folder("mine", true);
    let pin = f.thread(&folder, "pinned");
    f.core.runtime().store().set_pinned(&pin, true).unwrap();
    f.core.set_archived(&pin, true).unwrap();
    f.restart();
    assert!(f.core.unarchive(&pin, true).unwrap());
    assert!(!is_archived(&f.core, &pin) && pinned(&f.core, &pin));
    f.core.set_archived(&pin, true).unwrap();
    f.core.reopened(&pin);
    assert!(f.core.unarchive(&pin, true).unwrap());
    assert!(pinned(&f.core, &pin));
    f.core.runtime().store().delete_session(&pin).unwrap();
    assert!(!f.core.unarchive(&pin, true).unwrap());
    f.core.runtime().store().shutdown().unwrap();
}
