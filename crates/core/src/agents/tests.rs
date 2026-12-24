//! Settings ▸ Agents over made-up folders, and a thread's agent through `Core` (no model is
//! called).

use std::sync::Arc;

use athena_llm::conversation::message::Message;
use athena_runtime::{ProviderConfig, RuntimeConfig};

use super::*;
use crate::{BranchPoint, BranchRequest, NewSession};

struct Fixture {
    core: Arc<Core>,
    home: PathBuf,
    project: PathBuf,
    // Last: the runtime above holds files in it until it drops.
    _dir: athena_testdir::TestDir,
}

fn write(folder: &Path, name: &str, front: &str, text: &str) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(
        folder.join(format!("{name}.md")),
        format!("---\nname: {name}\ndescription: Does {name}.\n{front}---\n{text}\n"),
    )
    .unwrap();
}

fn fixture() -> Fixture {
    let dir = athena_testdir::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("config.json"),
        json!({"providers": [
            {"id": "one", "name": "One", "base_url": "http://127.0.0.1:1/v1",
             "discover_models": false, "models": ["small"]},
            {"id": "two", "name": "Two", "base_url": "http://127.0.0.1:2/v1",
             "discover_models": false, "models": ["small", "big"]},
        ], "provider": "two", "model": "big"})
        .to_string(),
    )
    .unwrap();
    let home = dir.path().join("made-up-home");
    let project = dir.path().join("repo");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let config = RuntimeConfig {
        data_dir: data,
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    core.set_agents_home(Some(home.clone()));
    Fixture {
        core,
        home,
        project,
        _dir: dir,
    }
}

impl Fixture {
    fn home_agents(&self) -> PathBuf {
        self.home.join(".claude").join("agents")
    }

    fn project_agents(&self) -> PathBuf {
        self.project.join(".claude").join("agents")
    }

    fn choices(&self) -> Vec<String> {
        self.core
            .agent_choices(Some(&self.project))
            .into_iter()
            .map(|choice| choice.name)
            .collect()
    }

    fn new_session(&self) -> NewSession {
        NewSession {
            provider: ProviderConfig {
                id: "one".into(),
                base_url: "http://127.0.0.1:1/v1".into(),
                api_key: None,
            },
            model: "small".into(),
            cwd: self.project.clone(),
            title: None,
            seeded: Vec::new(),
            parent: None,
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_read_until_the_switch_is_on_and_a_projects_folder_waits_for_its_own() {
    let f = fixture();
    write(&f.home_agents(), "mine", "", "Text.");
    write(&f.home_agents(), "shared", "", "From home.");
    write(&f.project_agents(), "shared", "", "From the project.");
    f.core
        .create_session(f.new_session())
        .expect("a thread works in the project");
    assert_eq!(f.core.agents_page(), AgentsPage::default());
    assert!(f.choices().is_empty());

    f.core.set_use_agent_folders(true).unwrap();
    assert_eq!(f.choices(), ["mine", "shared"]);
    let page = f.core.agents_page();
    let project = page.folders.iter().find(|row| row.project).unwrap();
    assert!(!project.on && project.found && project.agents == 1);
    assert!(page.agents.iter().all(|row| !row.folder.contains("repo")));

    f.core
        .set_agent_folder_enabled(&f.project_agents(), true, true)
        .unwrap();
    let choices = f.core.agent_choices(Some(&f.project));
    let shared = choices.iter().find(|c| c.name == "shared").unwrap();
    assert!(shared.project, "the project's comes first");
    // Of another folder the project's are not offered.
    assert!(
        !f.core
            .agent_choices(None)
            .iter()
            .any(|choice| choice.project)
    );
    f.core
        .set_agent_folder_enabled(&f.project_agents(), true, false)
        .unwrap();
    assert!(
        !f.core
            .agent_choices(Some(&f.project))
            .iter()
            .any(|c| c.project)
    );

    f.core
        .set_agent_folder_enabled(&f.home_agents(), false, false)
        .unwrap();
    assert!(f.choices().is_empty());
    f.core
        .set_agent_folder_enabled(&f.home_agents(), false, true)
        .unwrap();
    assert_eq!(f.choices(), ["mine", "shared"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_page_says_what_an_agent_asks_for_and_what_is_not_used() {
    let f = fixture();
    write(
        &f.home_agents(),
        "a",
        "tools: Read, Frobnicate\nmodel: small\ntemperature: 0.1\n",
        "A.",
    );
    write(&f.home_agents(), "b", "mode: subagent\nmodel: opus\n", "B.");
    write(&f.home_agents(), "c", "model: one/small\n", "C.");
    std::fs::write(f.home_agents().join("bad.md"), "---\nname: [\n---\nx").unwrap();
    write(&f.home_agents(), "d", "", "D.");
    let added = f.home.join("more");
    write(&added, "d", "", "Another d.");
    f.core.set_use_agent_folders(true).unwrap();
    f.core.add_agent_folder(&added).unwrap();
    assert!(
        f.core
            .add_agent_folder(&added)
            .unwrap_err()
            .contains("already")
    );
    let inside = f.core.data_dir().join("agents");
    std::fs::create_dir_all(&inside).unwrap();
    assert!(f.core.add_agent_folder(&inside).is_err());

    let page = f.core.agents_page();
    let row = |name: &str| page.agents.iter().find(|r| r.name == name).unwrap();
    assert_eq!(row("a").unknown_tools, ["Frobnicate"]);
    assert_eq!(
        row("a").tools.as_deref(),
        Some("Only read_file, vision_analyze")
    );
    assert_eq!(row("a").ignored, ["temperature"]);
    // The default provider's, when two have the model.
    assert_eq!(row("a").model, Some(("small".into(), true)));
    assert_eq!(row("b").model, Some(("opus".into(), false)));
    assert_eq!(row("b").mode, Mode::Subagent);
    // The added folder's `d` comes before the home folder's.
    assert_eq!(row("d").folder, folder_label(&added, Some(&f.home)));
    let home_row = page.folders.iter().find(|r| !r.added && r.found).unwrap();
    assert_eq!((home_row.agents, home_row.hidden), (4, 1));
    assert_eq!(home_row.left_out.len(), 1, "{:?}", home_row.left_out);

    let choices = f.core.agent_choices(None);
    assert!(!choices.iter().any(|c| c.name == "b"), "a subagent only");
    let c = choices.iter().find(|c| c.name == "c").unwrap();
    assert_eq!(c.model, Some(("one".into(), "small".into())));
    let a = choices.iter().find(|c| c.name == "a").unwrap();
    assert_eq!(a.model, Some(("two".into(), "small".into())));
    let d = choices.iter().find(|c| c.name == "d").unwrap();
    assert_eq!((d.model.clone(), d.model_missing.clone()), (None, None));

    f.core.remove_agent_folder(&added).unwrap();
    assert!(f.core.remove_agent_folder(&added).is_err());
    assert_eq!(f.core.agents_page().agents.len(), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_thread_takes_its_agent_and_a_branch_keeps_it() {
    let f = fixture();
    write(&f.home_agents(), "a", "tools: Read\n", "Read only.");
    f.core.set_use_agent_folders(true).unwrap();
    let mut new = f.new_session();
    new.seeded = vec![
        Message::user()
            .with_text("first")
            .with_generated_id_if_missing(),
        Message::assistant()
            .with_text("one")
            .with_generated_id_if_missing(),
    ];
    let (record, _) = f.core.create_session_as(new, None, Some("a")).unwrap();
    assert!(record.system_prompt.contains("Read only."));
    let (name, description, path) = f.core.thread_agent(&record.id).unwrap();
    assert_eq!((name.as_str(), description.as_str()), ("a", "Does a."));
    assert!(path.ends_with("a.md"));

    // The file goes; the thread and a branch of it keep the agent.
    std::fs::remove_dir_all(f.home_agents()).unwrap();
    let branch = f
        .core
        .branch(
            BranchRequest {
                parent: record.id.clone(),
                point: BranchPoint::Whole,
                cwd: None,
                name: None,
                idempotency_key: None,
            },
            || Ok::<_, ()>(f.new_session().provider),
        )
        .map_err(|_| "branch failed")
        .unwrap();
    assert_eq!(f.core.thread_agent(&branch.child).unwrap().0, "a");
    let made = f
        .core
        .runtime()
        .store()
        .session(&branch.child)
        .unwrap()
        .unwrap();
    assert!(
        made.system_prompt.contains("Read only."),
        "{}",
        made.system_prompt
    );

    let refused = f
        .core
        .create_session_as(f.new_session(), None, Some("a"))
        .unwrap_err();
    assert!(format!("{refused:#}").contains("not there any more"));
    let (scratch, _) = f
        .core
        .create_scratch_session_as(f.new_session(), None, None)
        .unwrap();
    assert!(f.core.thread_agent(&scratch.id).is_none());
}
