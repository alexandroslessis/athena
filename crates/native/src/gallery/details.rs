//! The thread details card's story (CP8.2, CP8.2.5): the box at the top right of the thread, in
//! the states that differ. `default`: a branch ahead of its remote, "Changes Uncommitted +233 -2"
//! and the context at 27k / 200k, as in `thread-details-card-dark.jpg`; and the same repository with
//! the working tree clean and a hot context. `edge`: a branch name far too long for the card, a
//! detached `HEAD`, a folder that is not a repository (the card has the open row and the context
//! only), no folder at all and no context yet (the card is empty and draws nothing). Then the
//! hover shapes of CP8.2.5, as in t3code's `details-*` screenshots: `hover-label` (the pointer on
//! the "Open in Zed" part: the whole rectangle lit a little, the part under it more), `hover-chevron`
//! (the same on the chevron), `hover-branch` and `hover-changes` (rows with one part), `menu` (the
//! chevron clicked: the editor menu open, the chevron kept lit), `menu-editors` (the same menu on a
//! machine with many editors, the default one, Cursor, chosen in Settings), and `changes-tip` (the
//! Changes tooltip, drawn beside the card). `usage` (CP10.1): the Requests row under the context
//! row, a prompt above the window ("over the window") and requests with no context yet.
//! `thread-details-skills` (CP11.12, v0.5.16): the "Skills" row closed, pointed at, and its list
//! open with a skill loaded each way. `stages`,
//! and `menu-logos`: a card whose git is still being read (the folder, editor and context rows
//! only) and one whose last git state is shown dimmed while the new one is read; and (CP11.2) the
//! menu with every editor Athena finds, each with its logo. t3code's two themes.
//!
//! Also the branch selector (CP11.3, `branch-selector`) and the Python environment selector
//! (CP11.4, `python-selector`): the row with an environment, with none and with an activation
//! warning, the list open and filtered, and the add flow's two steps.
//!
//! Each card lives in the story window's element state (`use_keyed_state`), so its model reads
//! survive the frames the harness draws.

use std::sync::Arc;

use athena_core::delegation::{BackgroundChild, SubagentLog};

use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    thread::{
        ThreadDetails,
        data::HistoryItem,
        branch_menu::{BranchMenu, Place},
        python_menu::PythonPicker,
        change_kinds::Breakdown,
        details_tip,
        header_data::{ChangesRow, GitState, GitSummary, HeaderInfo, ThreadAgent, Uncounted},
    },
    settings::editor::{Editor, EditorChoice},
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const fn on(name: &'static str, interaction: Interaction) -> State {
    State { name, interaction }
}

const STATES: [State; 14] = [
    at_rest("default"),
    at_rest("edge"),
    at_rest("usage"),
    at_rest("stages"),
    on("menu-logos", Interaction::Click("details-open-menu")),
    on("hover-label", Interaction::Hover("details-open")),
    on("hover-chevron", Interaction::Hover("details-open-chevron")),
    on("hover-branch", Interaction::Hover("details-branch")),
    on("hover-changes", Interaction::Hover("details-changes")),
    on("menu", Interaction::Click("details-open-menu")),
    on("menu-editors", Interaction::Click("details-open-menu")),
    at_rest("changes-tip"),
    at_rest("changes-tip-small"),
    at_rest("changes-tip-large"),
];

/// One card of a story.
struct Card {
    info: HeaderInfo,
    context: Option<(usize, usize)>,
    requests: Option<u64>,
}

fn info(cwd: &str, git: GitState) -> HeaderInfo {
    HeaderInfo {
        cwd: cwd.to_string(),
        archived: false,
        git,
        agent: None,
    }
}

/// The lines of the working tree, by kind of file, as t3code's screenshot has them.
fn kinds() -> Breakdown {
    Breakdown::of([
        ("crates/native/src/thread/details.rs", 6_145, 0),
        ("crates/native/tests/header.rs", 149, 0),
        ("Cargo.lock", 476, 0),
    ])
}

fn repo(branch: &str, ahead: i64, files: usize, now: (u64, u64), kinds: Breakdown) -> GitState {
    GitState::Repo(GitSummary {
        branch: Some(branch.to_string()),
        upstream: Some(format!("origin/{branch}")),
        ahead,
        changed: files,
        unstaged: files,
        added: now.0,
        removed: now.1,
        kinds,
        ..GitSummary::default()
    })
}

fn cards(state: &str) -> Vec<Card> {
    match state {
        // CP10.8: git still being read (nothing of git yet), and the last state shown while the
        // new one is read (dimmed).
        "agent" => ["code-reviewer", "an-agent-with-a-name-long-enough-to-be-cut-off"]
            .into_iter()
            .map(|name| Card {
                info: HeaderInfo {
                    agent: Some(ThreadAgent {
                        name: name.into(),
                        description: "Reviews a change for bugs and missing tests.".into(),
                        file: format!(r"C:\Users\sample\.claude\agents\{name}.md"),
                    }),
                    ..info("C:\\work\\athena", repo("main", 0, 0, (0, 0), Breakdown::default()))
                },
                context: Some((27_000, 200_000)),
                requests: Some(3),
            })
            .collect(),
        "stages" => vec![
            Card {
                info: info("C:\\work\\just-opened", GitState::Pending),
                context: Some((27_000, 200_000)),
                requests: Some(12),
            },
            Card {
                info: info(
                    "C:\\work\\athena",
                    repo("main", 2, 4, (233, 2), Breakdown::of([("src/a.rs", 233, 2)])),
                ),
                context: Some((27_000, 200_000)),
                requests: Some(12),
            },
        ],
        "edge" => vec![
            Card {
                info: info(
                    "C:\\work\\a-folder",
                    repo(
                        "feature/a-very-long-branch-name-that-keeps-going-and-going-and-going",
                        12,
                        3,
                        (12_345, 6_789),
                        Breakdown::of([("src/a.rs", 12_345, 6_789)]),
                    ),
                ),
                context: Some((190_000, 200_000)),
                requests: None,
            },
            Card {
                info: info(
                    "C:\\work\\a-folder",
                    GitState::Repo(GitSummary {
                        detached: true,
                        ..GitSummary::default()
                    }),
                ),
                context: Some((1_200, 128_000)),
                requests: None,
            },
            Card {
                info: info("C:\\work\\no-git-here", GitState::NoRepo),
                context: Some((18_000, 200_000)),
                requests: None,
            },
            Card {
                info: info("", GitState::NoRepo),
                context: None,
                requests: None,
            },
        ],
        "default" => vec![
            Card {
                info: info(
                    "C:\\work\\athena",
                    repo("main", 2, 4, (233, 2), Breakdown::of([("src/a.rs", 233, 2)])),
                ),
                context: Some((27_000, 200_000)),
                requests: None,
            },
            Card {
                info: info(
                    "C:\\work\\athena",
                    repo("native/p8-trial", 0, 0, (0, 0), Breakdown::default()),
                ),
                context: Some((182_000, 200_000)),
                requests: None,
            },
        ],
        // CP10.1: the Requests row under the context row; a prompt above the window ("over the
        // window": a full warning bar and the request's own number); requests with no context yet.
        "usage" => vec![
            Card {
                info: info("C:\\work\\athena", repo("main", 0, 0, (0, 0), Breakdown::default())),
                context: Some((27_000, 200_000)),
                requests: Some(100),
            },
            Card {
                info: info("C:\\work\\athena", repo("main", 0, 0, (0, 0), Breakdown::default())),
                context: Some((750_000, 256_000)),
                requests: Some(37),
            },
            Card {
                info: info("C:\\work\\no-git-here", GitState::NoRepo),
                context: None,
                requests: Some(1),
            },
        ],
        // The hover and menu states: one card, so the element a state points at is the only one.
        _ => vec![Card {
            info: info("C:\\work\\athena", repo("master", 2, 4, (6_770, 0), kinds())),
            context: Some((16_000, 200_000)),
            requests: None,
        }],
    }
}

/// A machine with many editors (`menu-editors`), as `athena_core::editors` lists them.
pub fn many_editors() -> Vec<EditorChoice> {
    ["zed", "vscode", "cursor", "windsurf", "vscode-insiders", "sublime", "idea", "visualstudio"]
        .into_iter()
        .map(EditorChoice::known)
        .collect()
}

/// Every editor this app finds (`menu-logos`).
pub fn every_editor() -> Vec<EditorChoice> {
    athena_core::editors::ids().map(EditorChoice::known).collect()
}

/// A thread's loaded skills, one of each way in (`thread-details-skills`).
fn loaded_skills() -> Vec<athena_core::loaded::ThreadSkill> {
    use athena_core::loaded::LoadedBy::{Agent, Automatically, User};
    [
        ("release-notes", vec![User]),
        ("lint", vec![Automatically]),
        ("deploy-checklist", vec![Agent]),
        (
            "write-a-design-document-before-changing-the-store",
            vec![User, Agent],
        ),
    ]
    .into_iter()
    .map(|(name, by)| athena_core::loaded::ThreadSkill {
        name: name.into(),
        by,
    })
    .collect()
}

const AGENT_ROW_STATES: [State; 1] = [at_rest("agent")];

/// The "Agent" row of the card (CP11.26), with a short name and with one that is cut.
pub static THREAD_DETAILS_AGENT: Story = Story {
    name: "thread-details-agent",
    title: "Thread details: agent",
    size: (320., 620.),
    themes: Themes::T3,
    states: &AGENT_ROW_STATES,
    render: cell,
};

const SKILL_ROW_STATES: [State; 3] = [
    at_rest("skills-closed"),
    on("skills-hover", Interaction::Hover("details-skills-chevron")),
    on("skills-open", Interaction::Click("details-skills")),
];

/// The "Skills" row of the card (CP11.12): the count, the row's two hovered parts, and the list
/// with how each skill came in (a long name is cut).
pub static THREAD_DETAILS_SKILLS: Story = Story {
    name: "thread-details-skills",
    title: "Thread details: skills",
    size: (384., 620.),
    themes: Themes::T3,
    states: &SKILL_ROW_STATES,
    render: cell,
};

const SUBAGENT_ROW_STATES: [State; 3] = [
    at_rest("subagents"),
    at_rest("subagents-ended"),
    on("subagents-open", Interaction::Click("details-subagents")),
];

/// The "Subagents" row of the card (CP12.4, v0.5.16): one waits for the user, all have ended, and
/// the list: those that run or wait, then the previous ones.
pub static THREAD_DETAILS_SUBAGENTS: Story = Story {
    name: "thread-details-subagents",
    title: "Thread details: subagents",
    size: (384., 720.),
    themes: Themes::T3,
    states: &SUBAGENT_ROW_STATES,
    render: cell,
};

const TODO_ROW_STATES: [State; 2] = [
    at_rest("todos"),
    on("todos-open", Interaction::Click("details-todos")),
];

/// The "To-do list" row of the card (CP12.12): how far it is, and the list with each step's mark
/// (a long step wraps, a step under another is set in).
pub static THREAD_DETAILS_TODOS: Story = Story {
    name: "thread-details-todos",
    title: "Thread details: to-do list",
    size: (384., 620.),
    themes: Themes::T3,
    states: &TODO_ROW_STATES,
    render: cell,
};

/// A list with a step in every state (`thread-details-todos`).
fn todo_list() -> Vec<athena_tools::TodoItem> {
    use athena_tools::TodoStatus::{Cancelled, Completed, InProgress, Pending};
    [
        ("Read the parser", Completed, None),
        ("Move it to its own crate", InProgress, None),
        (
            "Keep the public names the app uses, so nothing outside the crate has to change",
            Pending,
            Some("1"),
        ),
        ("Rewrite the old tokenizer", Cancelled, None),
        ("Run the tests", Pending, None),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (content, status, parent))| athena_tools::TodoItem {
        id: i.to_string(),
        content: content.into(),
        status,
        parent: parent.map(str::to_string),
    })
    .collect()
}

/// A call whose subagents ended (done, failed, stopped), and one in the background with two that
/// still run (not with `all_ended`).
fn subagents_of(backend: &FixtureBackend, all_ended: bool) {
    let call = |id: &str, goals: &[&str], result: serde_json::Value| HistoryItem::Tool {
        id: id.into(),
        name: "delegate_task".into(),
        args: serde_json::json!({
            "tasks": goals.iter().map(|goal| serde_json::json!({"goal": goal})).collect::<Vec<_>>(),
            "background": result["background"] == true,
        }),
        result: Some(result.to_string()),
        is_error: false,
        at_ms: NOW_MS - 200_000,
    };
    let ended = serde_json::json!({"results": [
        {"task_index": 0, "status": "completed", "summary": "Done.", "duration_seconds": 41.0},
        {"task_index": 1, "status": "failed", "error": "The model is overloaded",
            "duration_seconds": 12.0},
        {"task_index": 2, "status": "interrupted", "duration_seconds": 8.0},
    ]});
    let running = [
        "Find where the parser reads a frame, and what it does when the buffer ends inside one",
        "Haiku writer",
    ];
    let sent: Vec<_> = running
        .iter()
        .enumerate()
        .map(|(i, goal)| {
            serde_json::json!({"task_index": i, "subagent_id": format!("sa-{i}"), "goal": goal,
                "status": "running"})
        })
        .collect();
    let first = call(
        "c0",
        &["List the release's changes", "Read the protocol", "Count the tests"],
        ended,
    );
    if all_ended {
        backend.set_history("t1", vec![first]);
        return;
    }
    let second = call("c1", &running, serde_json::json!({"background": true, "subagents": sent}));
    backend.set_history("t1", vec![first, second]);
    let children = running
        .iter()
        .enumerate()
        .map(|(index, title)| BackgroundChild {
            subagent_id: format!("sa-{index}"),
            call: "c1".into(),
            index,
            title: (*title).into(),
            started_ms: NOW_MS - 7_000,
            run: 1,
        })
        .collect();
    backend.set_background_subagents("t1", children);
    // Their logs say that they still run.
    for (index, goal) in running.iter().enumerate() {
        backend.set_subagent_log(SubagentLog {
            call: "c1".into(),
            index,
            id: format!("sa-{index}"),
            goal: (*goal).into(),
            background: true,
            started_ms: (NOW_MS - 7_000) as u64,
            ..SubagentLog::default()
        });
    }
}

/// The card of one description, over the fixture thread `t1`; `ix` is its place in the story.
fn make(card: &Card, state: &str, ix: usize, cx: &mut App) -> Entity<ThreadDetails> {
    make_with(card, state, ix, |_| {}, cx)
}

fn make_with(
    card: &Card,
    state: &str,
    ix: usize,
    tweak: impl FnOnce(&FixtureBackend),
    cx: &mut App,
) -> Entity<ThreadDetails> {
    let many = matches!(state, "menu-editors" | "menu-logos");
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    tweak(&backend);
    if state.starts_with("subagents") {
        subagents_of(&backend, state == "subagents-ended");
    }
    if state.starts_with("todos") {
        backend.set_todos("t1", todo_list());
    }
    if state.contains("skills") {
        backend.set_loaded_skills("t1", loaded_skills());
    }
    if state == "menu-editors" {
        backend.set_editors(many_editors());
    } else if state == "menu-logos" {
        backend.set_editors(every_editor());
    }
    backend.set_header("t1", card.info.clone());
    let mut controls = FixtureBackend::default_controls();
    controls.context = card.context;
    controls.requests = card.requests;
    backend.set_controls("t1", controls);
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    if many {
        app.update(cx, |app, _| app.set_editor(Editor::app("cursor")));
    }
    if state == "stages" && ix == 1 {
        // This folder was read before: its last state shows while the new one is read.
        crate::thread::remember_git(cx, &card.info.cwd, card.info.git.clone());
    }
    app.update(cx, |app, cx| app.open("t1", cx));
    let thread = app
        .read(cx)
        .thread()
        .cloned()
        .expect("the open thread's model");
    if state == "stages" {
        // Git is not read: the record's rows are all there is, as in the first frame.
        // No grace before the dimming: the story draws the slow read's card at once.
        thread.update(cx, |thread, _| {
            thread.pause_header_git();
            thread.set_git_grace(std::time::Duration::ZERO);
        });
    }
    if state == "running" {
        backend.emit(athena_core::CoreEvent::TurnStarted {
            session_id: "t1".into(),
            admission_id: "a".into(),
        });
    }
    if state.starts_with("subagents") && state != "subagents-ended" {
        let asks = athena_core::CoreEvent::ApprovalRequested {
            session_id: "t1".into(),
            prompt_id: "p".into(),
            command: "cargo test".into(),
            description: "run a command".into(),
            choices: vec!["once", "deny"],
            asker: Some(athena_core::Asker {
                id: "sa-1".into(),
                call: Some("c1".into()),
                index: 1,
                of: 2,
                title: "Haiku writer".into(),
                background: true,
            }),
        };
        let asks = crate::thread::composer::ask::Request::from_event(&asks);
        thread.update(cx, |thread, cx| thread.wait_on(asks.into_iter().collect(), cx));
    }
    let composer = app.read(cx).composer().cloned();
    cx.new(|cx| ThreadDetails::new(app, thread, composer, cx))
}

/// The Changes tooltip beside nothing: the label and the table (`changes-tip`), or only the label
/// for a clean tree (`changes-tip-small`), or both and what is not counted (`changes-tip-large`).
fn tooltip(state: &str, cx: &App) -> AnyElement {
    let row = if state == "changes-tip-small" {
        ChangesRow {
            added: 0,
            removed: 0,
            kinds: Breakdown::default(),
            uncounted: Uncounted::default(),
        }
    } else {
        ChangesRow {
            added: 6_770,
            removed: 0,
            kinds: kinds(),
            uncounted: if state == "changes-tip-large" {
                Uncounted { too_large: 2, too_many: 1_250 }
            } else {
                Uncounted::default()
            },
        }
    };
    div()
        .id("details-frame")
        .p(px(12.))
        .child(details_tip::bubble(&row, cx))
        .probe()
        .into_any_element()
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    if name.starts_with("changes-tip") {
        return tooltip(name, cx);
    }
    let details = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("thread-details-story-{name}").into()),
        cx,
        |_, cx| {
            // The menu draws the key of the default row from the binding of its action.
            crate::keymap::bind(cx);
            cards(name)
                .iter()
                .enumerate()
                .map(|(ix, card)| make(card, name, ix, cx))
                .collect::<Vec<_>>()
        },
    );
    let rows: Vec<AnyElement> = details
        .read(cx)
        .clone()
        .into_iter()
        .enumerate()
        .map(|(ix, card)| {
            div()
                .id(gpui_kit::ElementId::Name(format!("card-{ix}").into()))
                .child(card)
                .into_any_element()
        })
        .collect();
    div()
        .id("details-frame")
        .flex()
        .flex_col()
        .gap(px(12.))
        // The lists are wider than the card and stand under its right edge, as in the app.
        .when(
            ["skills", "subagents", "todos"]
                .iter()
                .any(|list| name.starts_with(list)),
            |d| d.items_end().w(px(360.)).pr(px(12.)).pb(px(12.)),
        )
        .when(name == "skills-open", |d| d.min_h(px(480.)))
        .when(name == "subagents-open", |d| d.min_h(px(560.)))
        .when(name == "todos-open", |d| d.min_h(px(480.)))
        // Room under the card for the long menu (the story is as tall as what it draws).
        .when(name == "menu-editors", |d| d.min_h(px(380.)))
        .when(name == "menu-logos", |d| d.min_h(px(640.)))
        .children(rows)
        .probe()
        .into_any_element()
}

// --- the branch selector (CP11.3) ----------------------------------------------------------------

const BRANCH_STATES: [State; 8] = [
    on("open", Interaction::Click("details-branch")),
    on("hover-label", Interaction::Hover("details-branch")),
    on("hover-chevron", Interaction::Hover("details-branch-chevron")),
    at_rest("running"),
    at_rest("refused"),
    at_rest("create"),
    at_rest("confirm"),
    at_rest("empty"),
];

/// Git's words for a checkout it refuses.
const REFUSED: &str = "error: Your local changes to the following files would be overwritten by \
checkout:\n    crates/native/src/thread/details.rs\nPlease commit your changes or stash them before \
you switch branches.\nAborting";

/// The list on its own, `create` with a name typed, `confirm` after deleting an unmerged branch,
/// `empty` with no branch to list.
fn menu_alone(state: &str, window: &mut Window, cx: &mut App) -> Entity<BranchMenu> {
    let backend = FixtureBackend::new(fixture::snapshot());
    if state == "confirm" {
        backend.set_unmerged("fix/scroll-jump");
    }
    if state == "empty" {
        backend.set_branches(athena_core::git::Branches::default());
    }
    let menu = cx.new(|cx| {
        BranchMenu::new(Arc::clone(&backend) as _, Place::Thread("t1".into()), NOW_MS, window, cx)
    });
    match state {
        "create" => {
            let search = menu.read(cx).search().clone();
            search.update(cx, |search, cx| search.set_value("sea", window, cx));
        }
        "confirm" => {
            let branch = FixtureBackend::sample_branches().branches[2].clone();
            menu.update(cx, |menu, cx| menu.delete(&branch, cx));
        }
        _ => {}
    }
    menu
}

fn branch_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let id = |kind: &str| gpui_kit::ElementId::Name(format!("branch-story-{kind}-{name}").into());
    if matches!(name, "create" | "confirm" | "empty") {
        let menu = window.use_keyed_state(id("menu"), cx, |window, cx| {
            menu_alone(name, window, cx)
        });
        return div()
            .id("details-frame")
            .p(px(12.))
            .child(menu.read(cx).clone())
            .probe()
            .into_any_element();
    }
    let card = window.use_keyed_state(id("card"), cx, |_, cx| {
        crate::keymap::bind(cx);
        let card = Card {
            info: info(
                "C:\\work\\athena",
                repo("main", 2, 4, (233, 2), Breakdown::of([("src/a.rs", 233, 2)])),
            ),
            context: Some((27_000, 200_000)),
            requests: None,
        };
        let details = make(&card, name, 0, cx);
        if name == "refused" {
            details.update(cx, |details, cx| details.show_branch_error(REFUSED, cx));
        }
        details
    });
    div()
        .id("details-frame")
        .flex()
        .justify_end()
        // The card keeps its own height: the room left for the open list is the frame's.
        .items_start()
        .p(px(12.))
        .w(px(400.))
        // Room under the row for the list.
        .when(name == "open", |d| d.min_h(px(420.)))
        .child(card.read(cx).clone())
        .probe()
        .into_any_element()
}

// --- the Python environment selector (CP11.4) ------------------------------------------------------

const PYTHON_STATES: [State; 10] = [
    at_rest("row"),
    at_rest("none"),
    at_rest("suggested"),
    on("open-suggested", Interaction::Click("details-python")),
    at_rest("warning"),
    on("open", Interaction::Click("details-python")),
    on("hover-chevron", Interaction::Hover("details-python-chevron")),
    on("filtered", Interaction::Click("details-python")),
    at_rest("add-path"),
    at_rest("add-name"),
];

/// The add flow's list on its own: `add-path` after a path that holds no environment, `add-name`
/// after one that resolved (in a subproject: all three scopes offered, Project suggested).
fn python_alone(state: &str, window: &mut Window, cx: &mut App) -> Entity<PythonPicker> {
    let backend = FixtureBackend::new(fixture::snapshot());
    let (row, menu) = FixtureBackend::sample_python();
    let found = menu.found[1].clone();
    backend.set_python(row, menu);
    if state == "add-name" {
        backend.set_python_resolved(Some(athena_core::python_env::api::PythonResolved {
            toolchain: found,
            scope: athena_core::python_env::Scope::Project,
            in_subproject: true,
        }));
    }
    let menu = cx.new(|cx| PythonPicker::new(Arc::clone(&backend) as _, "t1".to_string(), window, cx));
    menu.update(cx, |menu, cx| {
        menu.start_add(cx);
        menu.set_path(
            if state == "add-name" {
                r"C:\Users\me\miniconda3\envs\ml"
            } else {
                r"C:\Users\me\nowhere"
            },
            cx,
        );
        menu.resolve(cx);
    });
    menu
}

fn python_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let id = |kind: &str| gpui_kit::ElementId::Name(format!("python-story-{kind}-{name}").into());
    if name.starts_with("add-") {
        let menu = window.use_keyed_state(id("menu"), cx, |window, cx| {
            crate::keymap::bind(cx);
            python_alone(name, window, cx)
        });
        return div()
            .id("details-frame")
            .p(px(12.))
            .child(menu.read(cx).clone())
            .probe()
            .into_any_element();
    }
    let card = window.use_keyed_state(id("card"), cx, |_, cx| {
        crate::keymap::bind(cx);
        let card = Card {
            info: info(
                "C:\\Users\\me\\code\\athena",
                repo("main", 2, 4, (233, 2), Breakdown::of([("src/a.py", 233, 2)])),
            ),
            context: Some((27_000, 200_000)),
            requests: None,
        };
        make_with(
            &card,
            name,
            0,
            |backend| {
                let (mut row, mut menu) = FixtureBackend::sample_python();
                match name {
                    "none" => row.active = None,
                    // Nothing picked or added: the first found one, not active.
                    "suggested" | "open-suggested" => {
                        let found = menu.found[0].clone();
                        row.active = None;
                        row.suggested = Some(found.clone());
                        menu.added.clear();
                        menu.active = None;
                        menu.suggested = Some(found);
                    }
                    "warning" => {
                        row.warning = Some(
                            "The term 'conda' is not recognized as the name of a cmdlet, \
                             function, script file, or operable program."
                                .into(),
                        )
                    }
                    _ => {}
                }
                backend.set_python(row, menu);
            },
            cx,
        )
    });
    if name == "filtered" {
        // The list opened by the harness's click, with a word typed.
        if let Some(menu) = card.read(cx).read(cx).python_menu().cloned() {
            let search = menu.read(cx).search().clone();
            if search.read(cx).value().is_empty() {
                search.update(cx, |search, cx| search.set_value("conda", window, cx));
            }
        }
    }
    div()
        .id("details-frame")
        .flex()
        .justify_end()
        .items_start()
        .p(px(12.))
        .w(px(424.))
        .when(matches!(name, "open" | "filtered" | "open-suggested"), |d| d.min_h(px(440.)))
        .child(card.read(cx).clone())
        .probe()
        .into_any_element()
}

/// The Python row of the details card and its list (Zed's toolchain selector): an environment
/// picked, none, a found one only suggested (muted, not active) and its list (the suggested row
/// tagged, no check), an activation the agent's shell could not run; the list open (the added one
/// first, the active one checked), the hovered chevron, a filter typed; the add flow's path that
/// holds nothing, and its name and scope step.
pub static PYTHON_SELECTOR: Story = Story {
    name: "python-selector",
    title: "Python environment selector",
    size: (448., 560.),
    themes: Themes::T3,
    states: &PYTHON_STATES,
    render: python_cell,
};

/// The branch row of the details card and its list: open, the hovered parts, a turn running, a
/// refused checkout; the list creating, asking before a forced delete, and with no branch.
pub static BRANCH_SELECTOR: Story = Story {
    name: "branch-selector",
    title: "Branch selector",
    size: (424., 520.),
    themes: Themes::T3,
    states: &BRANCH_STATES,
    render: branch_cell,
};

/// The thread details card: a branch ahead with changes and a calm context, a clean tree and a
/// hot context; a long branch, a detached `HEAD`, a folder without git and a thread with nothing
/// to show; the hovered label, chevron and rows; the open editor menu; the Changes tooltip.
pub static THREAD_DETAILS: Story = Story {
    name: "thread-details",
    title: "Thread details",
    size: (380., 760.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gallery::open_story;
    use crate::testing::{Layout, headless_app, layout};
    use crate::theme::ThemeChoice;
    use crate::thread::details::ROW;

    fn state_of(name: &str) -> usize {
        STATES.iter().position(|s| s.name == name).expect("a state")
    }

    fn open(cx: &mut gpui_kit::HeadlessAppContext, state: &str, theme: ThemeChoice) -> Layout {
        let window = open_story(cx, &THREAD_DETAILS, state_of(state), theme);
        layout(cx, window)
    }

    fn alpha(l: &Layout, name: &str) -> u8 {
        l.color_of(name).map_or(0, |c| c.0[3])
    }

    /// The card under a root that hears what its clicks ask for.
    struct Heard {
        card: Entity<ThreadDetails>,
        focus: gpui_kit::FocusHandle,
        said: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    impl gpui_kit::Render for Heard {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl IntoElement {
            use gpui_kit::{InteractiveElement as _, Styled as _};
            let open = self.said.clone();
            div()
                .size_full()
                .track_focus(&self.focus)
                .on_action(move |a: &crate::thread::OpenSubagent, _, _| {
                    open.borrow_mut().push(format!("open {} {}", a.call, a.index));
                })
                .child(self.card.clone())
        }
    }

    /// CP12.4: a subagent's row in the list opens it, the button leads to the tab, the ended ones
    /// stand under their heading, newest call first; each closes the list. A press on the other
    /// row goes from one list to the other.
    #[core::prelude::v1::test]
    fn the_cards_subagents_open_from_their_rows() {
        let mut cx = headless_app();
        cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let heard = said.clone();
        let window = crate::testing::open_window(
            &mut cx,
            gpui_kit::size(px(304.), px(700.)),
            move |window, cx| {
                let card = make(&cards("subagents")[0], "subagents-skills", 0, cx);
                cx.new(|cx| {
                    cx.subscribe(&card, |this: &mut Heard, _, event, _| {
                        if *event == crate::thread::DetailsEvent::ListSubagents {
                            this.said.borrow_mut().push("list".into());
                        }
                    })
                    .detach();
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    Heard { card, focus, said: heard }
                })
            },
        );
        let window: gpui_kit::AnyWindowHandle = window.into();
        let click = |cx: &mut gpui_kit::HeadlessAppContext, name: &str| {
            use gpui_kit::test::TestEventExt as _;
            let center = layout(cx, window).bounds(name).center();
            cx.update_window(window, |_, window, cx| {
                window.pointer_move(center, None, cx);
                window.pointer_down(center, gpui_kit::MouseButton::Left, cx);
                window.pointer_up(center, gpui_kit::MouseButton::Left, cx);
            })
            .expect("click");
            cx.run_until_parked();
        };
        cx.run_until_parked();
        let open = |cx: &mut gpui_kit::HeadlessAppContext, name: &str| {
            count(&layout(cx, window), name) == 1
        };
        let said_by_row = layout(&mut cx, window)
            .get("details-subagents-count")
            .unwrap()
            .text
            .clone();
        assert_eq!(said_by_row.as_deref(), Some("1 waiting for you"));
        assert!(!open(&mut cx, "details-subagents-menu"));
        click(&mut cx, "details-subagents");
        let l = layout(&mut cx, window);
        assert!((0..5).all(|ix| count(&l, &format!("details-subagent:{ix}")) == 1));
        let meta = |ix: usize| l.get(&format!("details-subagent-meta:{ix}")).unwrap().text.clone();
        assert_eq!(meta(0).as_deref(), Some("Running \u{b7} 0.0s"));
        assert_eq!(meta(1).as_deref(), Some("Waiting for you \u{b7} 0.0s"));
        assert_eq!(meta(3).as_deref(), Some("Failed \u{b7} 12s"));
        l.check()
            .apart("details-subagent:1", "details-previous")
            .apart("details-previous", "details-subagent:2")
            .assert();
        click(&mut cx, "details-subagent:0");
        assert!(!open(&mut cx, "details-subagents-menu"));
        click(&mut cx, "details-subagents-chevron");
        click(&mut cx, "details-subagents-panel");
        assert!(!open(&mut cx, "details-subagents-menu"));
        assert_eq!(*said.borrow(), ["open c1 0", "list"]);
        click(&mut cx, "details-subagents");
        click(&mut cx, "details-subagent:2");
        assert_eq!(said.borrow().last().map(String::as_str), Some("open c0 0"));
        // From one list to the other: the chevron of the row above is not under the open list.
        click(&mut cx, "details-skills");
        assert!(open(&mut cx, "details-skills-menu"));
        click(&mut cx, "details-subagents");
        assert!(open(&mut cx, "details-subagents-menu"));
        assert!(!open(&mut cx, "details-skills-menu"));
    }

    /// The fills of the hover shapes in both themes: white at 8% on a dark card, black at 3.5% on a
    /// light one; the whole rectangle and the part under the pointer, which stack.
    #[core::prelude::v1::test]
    fn the_hover_fills_are_t3codes_in_both_themes() {
        let mut cx = headless_app();
        for (theme, channel, a) in [
            (ThemeChoice::T3Dark, 255u8, 20u8),
            (ThemeChoice::T3Light, 0, 9),
        ] {
            let l = open(&mut cx, "hover-label", theme);
            for name in ["details-open-split", "details-open"] {
                let c = l.color_of(name).unwrap_or_else(|| panic!("{name} is not lit"));
                assert_eq!((c.0[0], c.0[3]), (channel, a), "{name}, {}", theme.label());
            }
            assert_eq!(alpha(&l, "details-open-chevron"), 0);
            let l = open(&mut cx, "hover-chevron", theme);
            for name in ["details-open-split", "details-open-chevron"] {
                assert_eq!(alpha(&l, name), a, "{name}, {}", theme.label());
            }
            assert_eq!(alpha(&l, "details-open"), 0);
            for (state, row) in [("hover-branch", "details-branch"), ("hover-changes", "details-changes")] {
                let l = open(&mut cx, state, theme);
                assert_eq!(alpha(&l, row), a, "{row}, {}", theme.label());
            }
            // Nothing lit at rest.
            let l = open(&mut cx, "default", theme);
            assert_eq!(alpha(&l, "details-branch"), 0);
        }
    }


    /// How many elements of a story are named `name` (a story has more than one card).
    fn count(l: &Layout, name: &str) -> usize {
        l.dump()
            .entries
            .iter()
            .filter(|e| e.name().rsplit('/').next() == Some(name))
            .count()
    }

    /// CP10.8: a card whose git is being read has the open row and no git rows; one that shows the
    /// last state while the new one is read has them, in a section of its own marked as such.
    #[core::prelude::v1::test]
    fn the_stages_story_shows_a_card_without_git_and_one_with_the_last_state_dimmed() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "stages", theme);
            assert_eq!(count(&l, "details-open"), 2, "{}", theme.label());
            assert_eq!(count(&l, "details-branch"), 1, "only the card with a last state");
            assert_eq!(count(&l, "details-git-refreshing"), 1);
            assert_eq!(count(&l, "details-git"), 0);
        }
    }

    /// CP10.8: with the editors' own logos the button and the menu draw pictures.
    #[core::prelude::v1::test]
    fn the_menu_with_every_editor_shows_each_ones_logo() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "menu-logos", theme);
            // Every editor with a logo, File Explorer, and the button's (Cursor, chosen).
            let with_logo = every_editor()
                .iter()
                .filter(|c| c.icon != crate::settings::editor::EditorIcon::Code)
                .count();
            let drawn = l.dump().entries.iter().filter(|e| e.path.last().is_some_and(|p| p.starts_with("logo:")))
                .count();
            assert_eq!(drawn, with_logo + 2, "{}", theme.label());
        }
    }
    /// The menu state: the chevron clicked, the menu open under the row with the three entries
    /// (Kit menu items, each with a name), inside the story, the default one with its key.
    #[core::prelude::v1::test]
    fn the_menu_state_shows_the_entries_under_the_open_row() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "menu", theme);
            let item = |name: &str| {
                l.dump()
                    .entries
                    .iter()
                    .find(|e| e.role.as_deref() == Some("MenuItem") && e.label.as_deref() == Some(name))
                    .unwrap_or_else(|| panic!("no menu item {name}: {}", l.dump().to_text()))
                    .bounds
            };
            let (zed, code, explorer) = (item("Zed"), item("VS Code"), item("File Explorer"));
            assert!(zed.top() >= l.bounds("details-open-split").bottom());
            assert!(zed.top() < code.top() && code.top() < explorer.top());
            assert!(l.bounds("story").contains(&explorer.center()));
            assert!(alpha(&l, "details-open-chevron") > 0, "the chevron stays lit");
        }
    }

    /// Many editors found: every one in the menu, in the order found, then File Explorer, each
    /// row the menu's height; Cursor, chosen in Settings, is the default (the button names it).
    #[core::prelude::v1::test]
    fn the_menu_lists_every_editor_found() {
        let mut cx = headless_app();
        let l = open(&mut cx, "menu-editors", ThemeChoice::T3Dark);
        let rows: Vec<_> = l
            .dump()
            .entries
            .iter()
            .filter(|e| e.role.as_deref() == Some("MenuItem"))
            .map(|e| (e.label.clone().unwrap_or_default(), e.bounds))
            .collect();
        let names: Vec<&str> = rows.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "Zed", "VS Code", "Cursor", "Windsurf", "VS Code Insiders", "Sublime Text",
                "IntelliJ IDEA", "Visual Studio", "File Explorer"
            ]
        );
        let row = crate::design::menu::row_height().as_f32();
        for (name, bounds) in &rows {
            assert_eq!(bounds.size.height.as_f32(), row, "{name}");
            assert!(l.bounds("story").contains(&bounds.center()), "{name} inside the story");
        }
        assert_eq!(l.get("details-open").unwrap().label.as_deref(), Some("Open in Cursor"));
    }

    /// The Changes tooltip: the label, then the table with the kinds that have changes in the
    /// order Code, Tests, Generated, a rule and Total; additions green, deletions red, a count of
    /// none grey (flaw 15).
    #[core::prelude::v1::test]
    fn the_changes_tooltip_is_a_table_by_kind_with_a_total() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "changes-tip", theme);
            let names = ["kind-code", "kind-tests", "kind-generated", "kind-total"];
            let tops: Vec<f32> = names.iter().map(|n| l.bounds(n).top().as_f32()).collect();
            assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
            assert!(l.get("kind-docs").is_err() && l.get("kind-mocks").is_err());
            // Three columns: labels, additions, deletions, each aligned across the rows.
            l.check()
                .same_row("kind-code", "added-code")
                .same_row("added-code", "removed-code")
                .same_row("kind-total", "added-total")
                .inside("changes-table", "story")
                .assert();
            assert!(
                (l.bounds("added-code").right() - l.bounds("added-total").right())
                    .as_f32()
                    .abs()
                    < 0.5,
                "the numbers line up on their right edge"
            );
            let palette = if theme.is_dark() {
                crate::design::tokens::Palette::dark()
            } else {
                crate::design::tokens::Palette::light()
            };
            assert_eq!(
                l.text_color_of("added-code").map(|c| c.0),
                Some([palette.success_foreground.r, palette.success_foreground.g, palette.success_foreground.b, 255])
            );
            let grey = palette.muted_foreground;
            assert_eq!(
                l.text_color_of("removed-code").map(|c| c.0),
                Some([grey.r, grey.g, grey.b, 255])
            );
            let red = palette.error_foreground.hsla();
            assert_eq!(crate::thread::cards::count_ink(3, red, &palette), red);
            // The label bubble is above the table.
            assert!(l.get("changes-tip").is_ok());
            // A clean tree: the label only.
            let small = open(&mut cx, "changes-tip-small", theme);
            assert!(small.get("changes-table").is_err(), "no table without changes");
            assert!(small.get("changes-uncounted").is_err() && l.get("changes-uncounted").is_err());
            // Files that are in none of the numbers: said under the table.
            let large = open(&mut cx, "changes-tip-large", theme);
            large.check().inside("changes-uncounted", "story").assert();
            assert!(large.bounds("changes-uncounted").top() >= large.bounds("changes-table").bottom());
        }
    }

    /// CP10.1: the Requests row sits under the context row, the card's row height, its number at
    /// the right edge, and says "N requests"; a prompt above the window is drawn as it is, a full
    /// bar and "over the window" in its name; with no context yet the row is alone in the section.
    #[core::prelude::v1::test]
    fn the_requests_row_is_under_the_context_and_an_over_the_window_prompt_is_said() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "usage", theme);
            let requests = l.dump().named("details-requests");
            let contexts = l.dump().named("details-context");
            assert_eq!(requests.len(), 3, "{}", l.dump().to_text());
            assert_eq!(contexts.len(), 2);
            let labels: Vec<_> = requests.iter().map(|e| e.label.clone().unwrap_or_default()).collect();
            assert_eq!(labels, ["100 requests", "37 requests", "1 request"]);
            for (request, context) in requests.iter().zip(&contexts) {
                assert_eq!(request.bounds.size.height.as_f32(), ROW);
                assert_eq!(request.bounds.top(), context.bounds.bottom(), "under the context row");
                assert_eq!(request.bounds.left(), context.bounds.left());
            }
            for number in l.dump().named("requests-number") {
                let row = requests
                    .iter()
                    .find(|r| r.bounds.contains(&number.bounds.center()))
                    .expect("a number inside its row");
                assert!(
                    (row.bounds.right().as_f32() - 16. - number.bounds.right().as_f32()).abs() < 0.5,
                    "the number is at the row's right padding"
                );
            }
            // The over card: 750k of 256k, named so, the bar full.
            let names: Vec<_> = contexts.iter().map(|e| e.label.clone().unwrap_or_default()).collect();
            assert_eq!(names[0], "Context 27k / 200k (13%)");
            assert_eq!(names[1], "Context 750k / 256k (over the window)");
            let (fills, bars) = (l.dump().named("context-fill"), l.dump().named("context-bar"));
            assert!((fills[1].bounds.size.width.as_f32() - bars[1].bounds.size.width.as_f32()).abs() < 0.5);
            // No context yet: the Requests row alone, as wide as a context row.
            let alone = requests[2];
            assert!((alone.bounds.size.width.as_f32() - contexts[0].bounds.size.width.as_f32()).abs() < 0.5);
        }
    }

    #[core::prelude::v1::test]
    fn each_state_of_the_branch_selector_shows_what_it_says() {
        let mut cx = headless_app();
        let state = |name: &str| BRANCH_STATES.iter().position(|s| s.name == name).unwrap();
        let mut open = |name: &str| {
            let window = open_story(&mut cx, &BRANCH_SELECTOR, state(name), ThemeChoice::T3Dark);
            layout(&mut cx, window)
        };
        for name in ["open", "create", "confirm"] {
            let l = open(name);
            l.get("branch-menu").unwrap_or_else(|_| panic!("{name}"));
            l.get("branch-row-0").unwrap_or_else(|_| panic!("{name}"));
            let mut check = l.check();
            check.inside("branch-row-0", "branch-list").inside("branch-list", "branch-menu");
            check.assert();
        }
        // The open list is inside the frame the snapshot is cropped to.
        let l = open("open");
        let mut check = l.check();
        check.inside("branch-menu", "details-frame");
        check.assert();
        // The card keeps its height: it is not stretched down to the frame's bottom.
        let bottom = |id: &str| {
            let b = l.get(id).unwrap_or_else(|_| panic!("{id}")).bounds;
            (b.origin.y + b.size.height).as_f32()
        };
        assert!(bottom("thread-details") < bottom("branch-menu"), "the card is stretched");
        open("running").get("details-branch-note").expect("running");
        open("refused").get("details-branch-error").expect("refused");
        open("confirm").get("branch-confirm").expect("confirm");
        open("empty").get("branch-status").expect("nothing listed");
    }

    #[core::prelude::v1::test]
    fn each_state_of_the_python_selector_shows_what_it_says_in_both_themes() {
        let mut cx = headless_app();
        let state = |name: &str| PYTHON_STATES.iter().position(|s| s.name == name).unwrap();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let mut open = |name: &str| {
                let window = open_story(&mut cx, &PYTHON_SELECTOR, state(name), theme);
                layout(&mut cx, window)
            };
            let l = open("row");
            let label = l.get("details-python").unwrap().label.clone().unwrap();
            assert_eq!(label, "Python environment Python 3.12.7 (athena; uv)");
            let none = open("none").get("details-python").unwrap().label.clone().unwrap();
            assert_eq!(none, "Python environment No virtual environment");
            open("warning").get("details-python-warning").expect("warning");
            let suggested = open("suggested").get("details-python").unwrap().label.clone().unwrap();
            assert_eq!(suggested, "Python environment Suggested: Python 3.12.7 (athena; uv)");
            open("open-suggested").get("python-row-0/python-suggested").expect("tagged");
            for name in ["open", "filtered"] {
                let l = open(name);
                l.get("python-menu").unwrap_or_else(|_| panic!("{name}"));
                let mut check = l.check();
                check
                    .inside("python-row-0", "python-list")
                    .inside("python-menu", "details-frame");
                check.assert();
            }
            // Filtered to the conda ones, the added one is not among them.
            let l = open("filtered");
            assert!(l.get("python-row-0/python-delete").is_err());
            l.get("python-row-1").expect("two conda environments");
            open("add-path").get("python-path-error").expect("nothing there");
            let l = open("add-name");
            for id in ["python-scope-global", "python-scope-project", "python-scope-subproject", "python-add-confirm"] {
                l.get(id).unwrap_or_else(|_| panic!("{id}"));
            }
        }
    }
}
