//! Sessions over a real runtime on a temporary data folder (no model is called).

use std::sync::Arc;

use athena_llm::conversation::message::Message;
use athena_runtime::{ProviderConfig, RuntimeConfig};

use super::*;
use crate::events::CoreEvent;

struct Fixture {
    core: Arc<Core>,
    events: tokio::sync::mpsc::UnboundedReceiver<CoreEvent>,
    work: athena_testdir::TestDir,
    // Last: the runtime above holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

fn fixture() -> Fixture {
    let data = athena_testdir::tempdir().unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let events = core.subscribe();
    Fixture {
        core,
        events,
        work: athena_testdir::tempdir().unwrap(),
        _data: data,
    }
}

fn provider() -> ProviderConfig {
    ProviderConfig {
        id: "mock".into(),
        base_url: "http://127.0.0.1:1/v1".into(),
        api_key: None,
    }
}

fn new_session(f: &Fixture, seeded: Vec<Message>, parent: Option<&str>) -> String {
    let (record, _) = f
        .core
        .create_session(NewSession {
            provider: provider(),
            model: "mock".into(),
            cwd: f.work.path().to_path_buf(),
            title: Some("Fix the parser".into()),
            seeded,
            parent: parent.map(str::to_string),
        })
        .unwrap();
    record.id
}

fn conversation() -> Vec<Message> {
    vec![
        Message::user()
            .with_text("first")
            .with_generated_id_if_missing(),
        Message::assistant()
            .with_text("one")
            .with_generated_id_if_missing(),
        Message::user()
            .with_text("second")
            .with_generated_id_if_missing(),
        Message::assistant()
            .with_text("two")
            .with_generated_id_if_missing(),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_created_session_is_listed_with_its_title_and_parent() {
    let f = fixture();
    let parent = new_session(&f, vec![], None);
    let child = new_session(&f, conversation(), Some(&parent));
    let all = f.core.sessions(archive::Filter::Include);
    let row = all.iter().find(|s| s.record.id == child).unwrap();
    assert_eq!(row.record.title.as_deref(), Some("Fix the parser"));
    assert_eq!(row.parent.as_deref(), Some(parent.as_str()));
    assert_eq!(row.message_count, 4);
    assert!(!row.running && !row.waiting && !row.archived);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rename_is_trimmed_stored_and_announced() {
    let mut f = fixture();
    let id = new_session(&f, vec![], None);
    f.core.rename(&id, "  New name ").unwrap();
    let record = f.core.runtime().store().session(&id).unwrap().unwrap();
    assert_eq!(record.title.as_deref(), Some("New name"));
    match f.events.try_recv().unwrap() {
        CoreEvent::TitleChanged { session_id, title } => {
            assert_eq!(
                (session_id.as_str(), title.as_str()),
                (id.as_str(), "New name")
            )
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn archiving_hides_unpins_and_deleting_forgets() {
    let f = fixture();
    let id = new_session(&f, vec![], None);
    f.core.runtime().store().set_pinned(&id, true).unwrap();
    assert!(f.core.set_archived(&id, true).unwrap());
    assert!(
        !f.core.set_archived("nope", true).unwrap(),
        "no such session"
    );
    let record = f.core.runtime().store().session(&id).unwrap().unwrap();
    assert!(!record.pinned, "an archived session leaves the pins");
    assert!(
        f.core
            .sessions(archive::Filter::Exclude)
            .iter()
            .all(|s| s.record.id != id)
    );
    assert!(
        f.core
            .sessions(archive::Filter::Only)
            .iter()
            .any(|s| s.record.id == id && s.archived)
    );
    f.core.delete_session(&id).await.unwrap();
    assert!(!f.core.archive().is_archived(&id));
    assert!(f.core.runtime().store().session(&id).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_branch_cuts_where_asked_and_a_retry_gets_the_same_branch() {
    let f = fixture();
    let parent = new_session(&f, conversation(), None);
    let request = |point, key: Option<&str>| BranchRequest {
        parent: parent.clone(),
        point,
        cwd: None,
        name: None,
        idempotency_key: key.map(str::to_string),
    };
    let ok = || Ok::<_, ()>(provider());
    let made = f
        .core
        .branch(request(BranchPoint::ThroughRow(2), Some("k1")), ok)
        .unwrap();
    assert_eq!(made.kept.len(), 2);
    assert_eq!(made.parent.id, parent);
    let record = f
        .core
        .runtime()
        .store()
        .session(&made.child)
        .unwrap()
        .unwrap();
    assert_eq!(record.title.as_deref(), Some("Fix the parser (branch)"));
    assert_eq!(
        f.core.branches().parent(&made.child).as_deref(),
        Some(parent.as_str())
    );
    // The same key: the same branch, the provider not asked.
    let again = f
        .core
        .branch(request(BranchPoint::Whole, Some("k1")), || {
            Err::<ProviderConfig, _>("not asked")
        })
        .unwrap();
    assert_eq!(again.child, made.child);
    // Through the third visible entry: the second typed message's row.
    let third = f
        .core
        .branch(request(BranchPoint::ThroughEntry(3), None), ok)
        .unwrap();
    assert_eq!(third.kept.len(), 3);
    let second = f
        .core
        .runtime()
        .store()
        .session(&third.child)
        .unwrap()
        .unwrap();
    assert_eq!(second.title.as_deref(), Some("Fix the parser (branch 2)"));
    // Nothing to branch, an unknown parent, a provider that can't be found.
    assert!(matches!(
        f.core.branch(request(BranchPoint::ThroughRow(0), None), ok),
        Err(BranchError::Empty)
    ));
    let unknown = BranchRequest {
        parent: "nope".into(),
        ..request(BranchPoint::Whole, None)
    };
    assert!(matches!(
        f.core.branch(unknown, ok),
        Err(BranchError::UnknownSession(id)) if id == "nope"
    ));
    assert!(matches!(
        f.core.branch(
            request(BranchPoint::Whole, None),
            || Err::<ProviderConfig, _>(7)
        ),
        Err(BranchError::Provider(7))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rewind_drops_the_typed_message_and_what_followed() {
    let f = fixture();
    let id = new_session(&f, conversation(), None);
    let rewound = f.core.rewind_to_row(&id, 3).unwrap().unwrap();
    assert_eq!((rewound.removed, rewound.typed.as_str()), (2, "second"));
    assert_eq!(f.core.runtime().messages(&id).unwrap().len(), 2);
    assert!(f.core.rewind_to_row(&id, 9).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_to_a_missing_folder_is_refused() {
    let f = fixture();
    let id = new_session(&f, vec![], None);
    let missing = f.work.path().join("no-such-folder");
    assert!(matches!(
        f.core.move_session(&id, missing).await,
        Err(MoveError::InvalidFolder(_))
    ));
    let elsewhere = f.work.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let (cwd, branch, _) = f.core.move_session(&id, elsewhere).await.unwrap();
    assert!(cwd.ends_with("elsewhere"), "{cwd}");
    assert_eq!(branch, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_idle_sweep_archives_old_sessions_once() {
    let f = fixture();
    let id = new_session(&f, vec![], None);
    // Idle zero days: anything not touched this millisecond counts as idle.
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert_eq!(f.core.auto_archive(0.0), vec![id.clone()]);
    assert!(f.core.auto_archive(0.0).is_empty(), "once a day");
    f.core.reopened(&id);
    assert!(!f.core.archive().is_archived(&id), "used again: back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_project_keeps_its_primary_folder_first() {
    let f = fixture();
    let made = f
        .core
        .create_project(
            "Mine",
            vec!["C:/a".into(), "C:/b".into()],
            Some("C:/b".into()),
        )
        .unwrap();
    assert_eq!(made.folders, ["C:/b", "C:/a"]);
    let edit = crate::projects::ProjectEdit {
        name: Some(" Ours ".into()),
        folder: Some("C:/a".into()),
        primary: true,
    };
    let edited = f.core.update_project(&made.id, edit).unwrap().unwrap();
    assert_eq!(
        (edited.name.as_str(), edited.folders.clone()),
        ("Ours", vec!["C:/a".to_string(), "C:/b".to_string()])
    );
    assert_eq!(f.core.projects()[0].folders, ["C:/a", "C:/b"]);
    assert!(
        f.core
            .update_project("nope", Default::default())
            .unwrap()
            .is_none()
    );
    f.core.remove_project(&made.id).unwrap();
    assert!(f.core.projects().is_empty());
}

/// CP8.3: a project with no folder is a container. Its threads work in their own scratch folder,
/// belong to it by choice (`projects.json`), keep their place across a restart, and leave it
/// when the project is removed (nothing on disk is deleted but the data folder's own entries).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_project_holds_its_threads_across_a_restart() {
    let f = fixture();
    let made = f.core.create_project("Ideas", vec![], None).unwrap();
    assert!(made.folders.is_empty());
    let (record, _) = f
        .core
        .create_scratch_session(
            NewSession {
                provider: provider(),
                model: "mock".into(),
                cwd: f.work.path().to_path_buf(),
                title: Some("Brainstorm".into()),
                seeded: vec![],
                parent: None,
            },
            Some(&made.id),
        )
        .unwrap();
    // Its own folder, in the data folder's scratch: never the work folder, home or the app's.
    let scratch = f._data.path().join("scratch").join(&record.id);
    assert!(scratch.is_dir());
    assert!(f.core.is_scratch_session(&record.id, &record.cwd));
    assert!(!f.core.is_scratch_session("ses_other", &record.cwd));
    assert_eq!(f.core.project_members()[&record.id], made.id);
    f.core
        .set_project_icon(
            &made.id,
            crate::project_data::IconChoice::Glyph("rocket".into()),
        )
        .unwrap();
    // Folders come later through the edit; the session keeps its scratch folder.
    let folder = f.work.path().display().to_string();
    let edited = f
        .core
        .set_project(
            &made.id,
            "Ideas",
            vec![folder.clone(), folder.to_uppercase()],
        )
        .unwrap()
        .unwrap();
    assert_eq!(edited.folders, [folder]);

    // A restart: a new core over the same data folder.
    f.core.runtime().store().shutdown().unwrap();
    let again = Core::new(
        RuntimeConfig {
            data_dir: f._data.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        },
        tokio::runtime::Handle::current(),
    )
    .unwrap();
    assert_eq!(again.project_members()[&record.id], made.id);
    assert_eq!(
        again.project_icons()[&made.id],
        crate::project_data::ProjectIcon::Glyph("rocket".into())
    );
    let stored = again
        .runtime()
        .store()
        .session(&record.id)
        .unwrap()
        .unwrap();
    assert!(again.is_scratch_session(&record.id, &stored.cwd));

    // Removing the project forgets the membership and the icon and archives the thread, which
    // is kept under No project; the scratch folder stays (it is the session's, removed with it).
    again.remove_project(&made.id).unwrap();
    assert!(again.project_members().is_empty());
    assert!(again.project_icons().is_empty());
    assert!(again.kept_out_sessions().contains(&record.id));
    assert_eq!(again.sessions(archive::Filter::Only).len(), 1);
    assert!(again.runtime().store().session(&record.id).unwrap().is_some());
    assert!(scratch.is_dir());
    again.runtime().store().shutdown().unwrap();
}

/// CP8.3 review: a branch of a folderless thread works in its parent's scratch folder and stays in
/// the parent's project; deleting the parent leaves that folder (the branch's files) alone, and
/// deleting the last session working there removes it (the agent working there: `turns.rs`,
/// `a_folderless_session_works_in_its_scratch_folder_and_nowhere_else_in_the_data_folder`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scratch_folder_stays_while_a_branch_works_in_it() {
    let f = fixture();
    let made = f.core.create_project("Ideas", vec![], None).unwrap();
    let (parent, _) = f
        .core
        .create_scratch_session(
            NewSession {
                provider: provider(),
                model: "mock".into(),
                cwd: f.work.path().to_path_buf(),
                title: None,
                seeded: conversation(),
                parent: None,
            },
            Some(&made.id),
        )
        .unwrap();
    let scratch = f._data.path().join("scratch").join(&parent.id);
    std::fs::write(scratch.join("notes.md"), "the user's work").unwrap();

    let branch = f
        .core
        .branch(
            BranchRequest {
                parent: parent.id.clone(),
                point: BranchPoint::Whole,
                cwd: None,
                name: None,
                idempotency_key: None,
            },
            || Ok::<_, ()>(provider()),
        )
        .unwrap();
    let child = f
        .core
        .runtime()
        .store()
        .session(&branch.child)
        .unwrap()
        .unwrap();
    assert_eq!(
        crate::projects::path_key(&child.cwd),
        crate::projects::path_key(&parent.cwd)
    );
    assert_eq!(
        f.core.project_members()[&branch.child],
        made.id,
        "the branch stays in Ideas"
    );

    f.core.delete_session(&parent.id).await.unwrap();
    assert!(
        scratch.join("notes.md").exists(),
        "the branch still works there: nothing is deleted"
    );
    assert!(!f.core.project_members().contains_key(&parent.id));
    f.core.delete_session(&branch.child).await.unwrap();
    assert!(
        !scratch.exists(),
        "the last session working there took its folder"
    );
    f.core.runtime().store().shutdown().unwrap();
}

/// CP10.10: the `@` menu searches the thread's own folder first, then the other folders of its
/// project (the recorded one), and the new-thread screen the project's folders.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_at_menu_searches_the_threads_own_folder_then_its_projects_others() {
    let f = fixture();
    let (one, two, apart) = (
        f.work.path().join("one"),
        f.work.path().join("two"),
        f.work.path().join("apart"),
    );
    for dir in [&one, &two, &apart] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let project = f
        .core
        .create_project(
            "Pair",
            vec![one.display().to_string(), two.display().to_string()],
            None,
        )
        .unwrap();
    let new = |cwd: &std::path::Path| NewSession {
        provider: provider(),
        model: "mock".into(),
        cwd: cwd.to_path_buf(),
        title: None,
        seeded: vec![],
        parent: None,
    };
    // A thread in the second folder: its own folder first, then the project's other one.
    let (in_two, _) = f.core.create_session_in(new(&two), Some(&project.id)).unwrap();
    assert_eq!(f.core.mention_folders_of_thread(&in_two.id), [two.clone(), one.clone()]);
    // A thread of the project working elsewhere (a worktree) reaches both folders.
    let (elsewhere, _) = f.core.create_session_in(new(&apart), Some(&project.id)).unwrap();
    assert_eq!(
        f.core.mention_folders_of_thread(&elsewhere.id),
        [apart.clone(), one.clone(), two.clone()]
    );
    // A thread in no project: just its folder. A thread that is gone: nothing.
    let (lone, _) = f.core.create_session(new(&apart)).unwrap();
    assert_eq!(f.core.mention_folders_of_thread(&lone.id), [apart.clone()]);
    assert!(f.core.mention_folders_of_thread("ses_gone").is_empty());
    // The new-thread screen: the project's folders, the primary first; an automatic project is
    // its one folder.
    assert_eq!(f.core.mention_folders_of_project(&project.id), [one, two]);
    assert_eq!(
        f.core.mention_folders_of_project(&apart.display().to_string()),
        [apart]
    );
}

/// CP10.2: two projects hold the same folder. A thread started in the second stays in it, across
/// a reload and after the first message, and its prompt names the second's folders (not the
/// first's). A thread made without a project keeps the old placement by folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_stays_in_the_project_it_was_started_in() {
    let f = fixture();
    let shared = f.work.path().join("shared");
    let extra = f.work.path().join("extra-of-second");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::create_dir_all(&extra).unwrap();
    let shared_dir = shared.display().to_string();
    let first = f
        .core
        .create_project("First", vec![shared_dir.clone()], None)
        .unwrap();
    let second = f
        .core
        .create_project(
            "Second",
            vec![shared_dir.clone(), extra.display().to_string()],
            None,
        )
        .unwrap();
    let new = || NewSession {
        provider: provider(),
        model: "mock".into(),
        cwd: shared.clone(),
        title: Some("Thread".into()),
        seeded: vec![],
        parent: None,
    };
    let (in_second, _) = f.core.create_session_in(new(), Some(&second.id)).unwrap();
    let (in_first, _) = f.core.create_session_in(new(), Some(&first.id)).unwrap();
    let (old_style, _) = f.core.create_session(new()).unwrap();

    // The prompt names the second's own folders; the first has just the one.
    let prompt_of = |core: &Core, id: &str| {
        core.runtime()
            .store()
            .session(id)
            .unwrap()
            .unwrap()
            .system_prompt
    };
    let extra_name = "extra-of-second";
    assert!(prompt_of(&f.core, &in_second.id).contains("Project: Second"));
    assert!(prompt_of(&f.core, &in_second.id).contains(extra_name));
    assert!(prompt_of(&f.core, &in_first.id).contains("Project: First"));
    assert!(!prompt_of(&f.core, &in_first.id).contains(extra_name));

    // A restart: the membership is read back, and the sidebar places each where it was made.
    f.core.runtime().store().shutdown().unwrap();
    let again = Core::new(
        RuntimeConfig {
            data_dir: f._data.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        },
        tokio::runtime::Handle::current(),
    )
    .unwrap();
    let members = again.project_members();
    assert_eq!(members[&in_second.id], second.id);
    assert_eq!(members[&in_first.id], first.id);
    assert!(!members.contains_key(&old_style.id), "nothing is migrated");
    // A rebuilt prompt (a model switch) keeps naming the second's folders.
    again
        .runtime()
        .set_session_model(&in_second.id, "other-model", None)
        .unwrap();
    assert!(prompt_of(&again, &in_second.id).contains(extra_name));

    // Moving to the other project that holds the same folder: it goes there, in one write; a
    // move with no project chosen leaves it to its folder.
    again
        .move_session_in(&in_first.id, shared.clone(), Some(&second.id))
        .await
        .unwrap();
    assert_eq!(again.project_members()[&in_first.id], second.id);
    again.move_session(&in_first.id, shared.clone()).await.unwrap();
    assert!(!again.project_members().contains_key(&in_first.id));
    again.runtime().store().shutdown().unwrap();
}

/// CP12.13: the palette's search over every thread: the best message of each thread with the
/// words, placed as the thread's own find places it; archived threads and short queries give
/// nothing, and tool output is not searched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_is_found_across_threads() {
    let f = fixture();
    let said = |user: &str, reply: &str| {
        vec![
            Message::user()
                .with_text("hello")
                .with_generated_id_if_missing(),
            Message::assistant()
                .with_text("hi")
                .with_generated_id_if_missing(),
            Message::user()
                .with_text(user)
                .with_generated_id_if_missing(),
            Message::assistant()
                .with_text(reply)
                .with_generated_id_if_missing(),
        ]
    };
    let asked = new_session(&f, said("the parser drops quotes", "Looking."), None);
    let answered = new_session(
        &f,
        said("why?", "Because the tokenizer\nskips every Parser error."),
        None,
    );
    let other = new_session(&f, said("unrelated", "words"), None);

    let found = f.core.search_threads("pars", 20).unwrap();
    let ids: std::collections::HashSet<_> = found.iter().map(|m| m.session_id.clone()).collect();
    assert_eq!(ids, [asked.clone(), answered.clone()].into());
    assert!(!ids.contains(&other));
    for hit in &found {
        assert!(
            hit.line[hit.line_range.clone()].eq_ignore_ascii_case("pars"),
            "{hit:?}"
        );
        // The same place a find in the thread gives.
        let find = f
            .core
            .find_in_thread(&hit.session_id, &hit.query, false)
            .unwrap();
        assert!(
            find.hits
                .iter()
                .any(|h| h.turn_row == hit.turn_row && h.reply == hit.reply),
            "{hit:?} {find:?}"
        );
    }
    // Both words in one message, in either order.
    let found = f.core.search_threads("quotes parser", 20).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].session_id, asked);
    assert_eq!(f.core.search_threads("pars", 1).unwrap().len(), 1);
    assert!(f.core.search_threads("p", 20).unwrap().is_empty());
    assert!(f.core.search_threads("  ", 20).unwrap().is_empty());
    assert!(f.core.search_threads("\"(*", 20).unwrap().is_empty());
    f.core.set_archived(&asked, true).unwrap();
    let found = f.core.search_threads("pars", 20).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].session_id, answered);
}

/// CP12.13: the search over every thread with what a user can paste or type: signs, quotes, other
/// scripts, a page of text. Archived threads and one long thread do not crowd the others out, and
/// one that cannot be read does not take the others' lines with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_search_over_every_thread_holds_up() {
    let f = fixture();
    let say = |texts: &[String]| -> Vec<Message> {
        texts
            .iter()
            .map(|text| {
                Message::user()
                    .with_text(text)
                    .with_generated_id_if_missing()
            })
            .collect()
    };
    let quiet = new_session(
        &f,
        say(&["a long line about many things, one of them the walrus and its -> arrow".into()]),
        None,
    );
    let greek = new_session(&f, say(&["Η αναζήτηση βρίσκει λέξεις, 検索 too".into()]), None);
    // More matching messages than one read of the index gives, all ranked above the quiet one.
    let loud: Vec<String> = (0..450).map(|_| "walrus walrus".to_string()).collect();
    let loud = new_session(&f, say(&loud), None);
    let shelved: Vec<String> = (0..450).map(|_| "walrus".to_string()).collect();
    let shelved = new_session(&f, say(&shelved), None);
    f.core.set_archived(&shelved, true).unwrap();
    let ids = |query: &str| -> std::collections::HashSet<String> {
        let found = f.core.search_threads(query, 20).unwrap();
        found.into_iter().map(|m| m.session_id).collect()
    };
    assert_eq!(ids("walrus"), [quiet.clone(), loud.clone()].into());
    assert_eq!(ids("walrus ->"), ids("walrus"), "a sign is no word");
    assert_eq!(ids("αναζ"), [greek.clone()].into());
    assert_eq!(ids("検索"), [greek.clone()].into());
    for odd in ["->", "\"", "NOT", "a OR", "NEAR(", "content:walrus", "walrus*", "\0\0", "*^:"] {
        f.core.search_threads(odd, 20).unwrap_or_else(|e| panic!("{odd:?}: {e:#}"));
    }
    let page = "walrus, (many) \"words\" ".repeat(5_000);
    f.core.search_threads(&page, 20).unwrap();
    f.core.search_threads(&"x".repeat(200_000), 20).unwrap();

    let db = rusqlite::Connection::open(f.core.data_dir().join("sessions.db")).unwrap();
    let broken = db
        .execute("UPDATE messages SET json = '{' WHERE session_id = ?1", [&loud])
        .unwrap();
    assert_eq!(broken, 450);
    assert_eq!(ids("walrus"), [quiet].into());
}
