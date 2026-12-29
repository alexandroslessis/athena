//! Stories of the sidebar (CP3.1): the whole column over fixture data in each state a row or a
//! folder can be in, and the two empty states of the main area. Same rules as `design.rs`: t3code's
//! two themes, the reference named in the module header of `sidebar/render.rs`
//! (`app-sidebar_closeup-dark.png`, `sidebar.png`, `button-session-variants-*.png`,
//! `buttons-sidebar-down.png`; the grouped rows have no screenshot of their own).

use gpui_kit::{
    AnyElement, App, AppContext as _, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, div, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    sidebar::{FolderMenu, Sidebar, data::Prefs, empty, folder_menu},
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const ROW_STATES: [State; 7] = [
    at_rest("default"),
    State {
        name: "hover",
        interaction: Interaction::Hover("thread-t3"),
    },
    at_rest("open"),
    at_rest("statuses"),
    at_rest("pinned"),
    at_rest("subagents"),
    at_rest("awaits"),
];

const MORE_STATES: [State; 4] = [
    at_rest("closed-folders"),
    at_rest("filtered"),
    at_rest("renaming"),
    at_rest("confirm-delete"),
];

/// One sidebar, 256 px wide (t3code's default), in a state.
fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut snapshot = fixture::snapshot();
    let mut prefs = Prefs::default();
    let name = state.name;
    if name == "statuses" {
        snapshot.threads[0].working = true; // t1
        snapshot.threads[1].waiting = true; // t2
    }
    if name == "pinned" {
        snapshot.threads[2].pinned = true;
        snapshot.threads[4].pinned = true;
    }
    if name == "subagents" {
        // CP12.4: beside every status, and on a pinned row with a title that is cut.
        snapshot.threads[0].working = true;
        snapshot.threads[0].subagents = 1;
        snapshot.threads[1].waiting = true;
        snapshot.threads[1].subagents = 12;
        snapshot.threads[2].pinned = true;
        snapshot.threads[2].subagents = 2;
        snapshot.threads[2].title =
            "Read every file of the parser and say what each of them is for".into();
        snapshot.threads[3].subagents = 3; // t4, the open one
    }
    if name == "awaits" {
        // CP12.5: the turn is over and its subagents run: a row, a pinned one with a title that is
        // cut, the open one, and one whose turn failed.
        for (at, count) in [(0, 1), (2, 12), (3, 2), (4, 1)] {
            snapshot.threads[at].awaits = true;
            snapshot.threads[at].subagents = count;
        }
        snapshot.threads[2].pinned = true;
        snapshot.threads[2].title =
            "Read every file of the parser and say what each of them is for".into();
    }
    if name == "closed-folders" {
        snapshot.threads[3].waiting = true; // t4, in athena: its closed folder shows the dot
        prefs.collapsed.insert("prj_athena".into());
        prefs.collapsed.insert("prj_engine".into());
    }
    let backend = FixtureBackend::new(snapshot.clone());
    let open = matches!(name, "open" | "open-hover" | "statuses" | "renaming" | "subagents" | "awaits");
    let statuses = name == "statuses";
    let awaits = name == "awaits";
    let model = cx.new(|cx| {
        let mut model = AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS);
        if open {
            model = model.with_open("t4");
        }
        if statuses {
            model = model.with_failed(&["t3"]).with_unread(&["t5"]);
        }
        if awaits {
            model = model.with_failed(&["t5"]);
        }
        model
    });
    let sidebar = cx.new(|cx| {
        let sidebar = Sidebar::new(model, prefs, cx);
        match name {
            "filtered" => sidebar.with_filter("pal", window, cx),
            "renaming" => sidebar.with_rename_of("t3", window, cx),
            "confirm-delete" => sidebar.with_delete_question("t5", cx),
            _ => sidebar,
        }
    });
    // The column and the rows gallery stories pass both stay in the cell: "No project" and its
    // thread are at the very bottom (flaw 35: at 600 px its row was cut off).
    div()
        .id("sidebar-frame")
        .w(px(256.))
        .h(px(680.))
        .child(sidebar)
        .probe()
        .into_any_element()
}

/// The whole sidebar column: a thread at rest, under the pointer (its actions show), the open
/// one, every status, pinned threads, threads whose subagents run, and threads that wait for theirs
/// after their turn.
pub static SIDEBAR: Story = Story {
    name: "sidebar",
    title: "Sidebar",
    size: (1400., 720.),
    themes: Themes::T3AndDelta,
    states: &ROW_STATES,
    render: cell,
};

/// The sidebar with closed folders (and their dots), filtered, a rename in place, the delete
/// question.
pub static SIDEBAR_MORE: Story = Story {
    name: "sidebar-more",
    title: "Sidebar, more states",
    size: (1130., 720.),
    themes: Themes::T3,
    states: &MORE_STATES,
    render: cell,
};

/// The open thread under the pointer: its fill and its action buttons' backdrop meet at the
/// row's right edge, and the row's four corners must all be round (CP10.9: the right two were
/// square).
const CORNER_STATES: [State; 1] = [State {
    name: "open-hover",
    interaction: Interaction::Hover("thread-t4"),
}];

/// The open row hovered, for the corners of its highlight.
pub static SIDEBAR_CORNERS: Story = Story {
    name: "sidebar-corners",
    title: "Sidebar, the open row under the pointer",
    size: (300., 720.),
    themes: Themes::T3,
    states: &CORNER_STATES,
    render: cell,
};

const EMPTY: [State; 3] = [
    at_rest("no-projects"),
    at_rest("no-active-thread"),
    at_rest("sidebar-empty"),
];

/// `NoProjectsHero`, `NoActiveThreadState`, and the sidebar with nothing in it.
pub static EMPTY_STATES: Story = Story {
    name: "empty-states",
    title: "Empty states",
    size: (1700., 420.),
    themes: Themes::T3,
    states: &EMPTY,
    render: |state, _, cx| match state.name {
        "no-projects" => div()
            .id("empty-frame")
            .w(px(560.))
            .h(px(380.))
            .flex()
            .child(empty::no_projects_hero(|_, _| {}, |_, _| {}))
            .probe()
            .into_any_element(),
        "no-active-thread" => div()
            .id("empty-frame")
            .w(px(560.))
            .h(px(380.))
            .flex()
            .child(empty::no_active_thread())
            .probe()
            .into_any_element(),
        _ => {
            let backend = FixtureBackend::new(fixture::empty());
            let model = cx.new(|cx| {
                AppModel::with_snapshot(backend, fixture::empty(), cx).with_clock(|| NOW_MS)
            });
            let sidebar = cx.new(|cx| Sidebar::new(model, Prefs::default(), cx));
            div()
                .id("empty-frame")
                .w(px(256.))
                .h(px(380.))
                .child(sidebar)
                .probe()
                .into_any_element()
        }
    },
};

const WAITING: [State; 2] = [at_rest("approval-and-input"), at_rest("closed-folder")];

/// The sidebar while threads wait for the user (CP5.3): one for an approval ("Approval", the
/// warning shield), one for a question ("Input"), and a closed folder with the attention dot.
pub static SIDEBAR_WAITING: Story = Story {
    name: "sidebar-waiting",
    title: "Sidebar: threads that wait",
    size: (580., 640.),
    themes: Themes::T3,
    states: &WAITING,
    render: |state, _, cx| {
        let mut snapshot = fixture::snapshot();
        let mut prefs = Prefs::default();
        if state.name == "approval-and-input" {
            snapshot.threads[0].working = true; // t1 works
            snapshot.threads[1].waiting = true; // t2 waits for an approval
            snapshot.threads[2].waiting = true; // t3 waits for an answer
            snapshot.threads[2].asking = true;
        } else {
            snapshot.threads[3].waiting = true; // t4, in athena
            snapshot.threads[3].asking = true;
            prefs.collapsed.insert("prj_athena".into());
            prefs.collapsed.insert("prj_engine".into());
        }
        let backend = FixtureBackend::new(snapshot.clone());
        let model =
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS));
        let sidebar = cx.new(|cx| Sidebar::new(model, prefs, cx));
        div()
            .id("sidebar-frame")
            .w(px(256.))
            .h(px(600.))
            .child(sidebar)
            .probe()
            .into_any_element()
    },
};

// --- removing a project (CP11.8) ------------------------------------------------------------

const REMOVE_STATES: [State; 4] = [
    at_rest("menu-automatic"),
    at_rest("menu-project"),
    at_rest("question"),
    at_rest("stop-first"),
];

/// CP11.8: the menu of an automatic project (the user's, less "Edit project…", plus "Change
/// icon…") beside a user project's, the question Remove asks (an automatic project's), and the
/// card a project with a running thread gets instead.
pub static SIDEBAR_REMOVE: Story = Story {
    name: "sidebar-remove",
    title: "Sidebar: removing a project",
    size: (1130., 720.),
    themes: Themes::T3,
    states: &REMOVE_STATES,
    render: remove_cell,
};

/// The fixture's automatic project.
const AUTO: &str = r"C:\repos\scratch-repo";

struct HeldMenu(gpui_kit::Entity<crate::design::kit_menu::PopupMenu>);

fn remove_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    use crate::sidebar::data::ProjectKind;

    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let model = cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS));
    let name = state.name;
    let frame = div().id("sidebar-frame").w(px(256.)).h(px(600.));
    if let Some(of) = name.strip_prefix("menu-") {
        let of = if of == "automatic" {
            FolderMenu {
                id: AUTO.into(),
                kind: ProjectKind::Auto,
                color: "amber",
            }
        } else {
            FolderMenu {
                id: "prj_athena".into(),
                kind: ProjectKind::User,
                color: "emerald",
            }
        };
        let held = window.use_keyed_state(
            gpui_kit::ElementId::Name(format!("folder-menu-{name}").into()),
            cx,
            move |window, cx| {
                let sidebar = cx.new(|cx| Sidebar::new(model, Prefs::default(), cx));
                HeldMenu(crate::design::kit_menu::PopupMenu::build(
                    window,
                    cx,
                    move |menu, window, cx| folder_menu(menu, &sidebar, &of, window, cx),
                ))
            },
        );
        let menu = held.read(cx).0.clone();
        return frame
            .flex()
            .flex_col()
            .items_start()
            .p(px(12.))
            .child(menu)
            .probe()
            .into_any_element();
    }
    let sidebar = cx.new(|cx| {
        let sidebar = Sidebar::new(model, Prefs::default(), cx);
        if name == "question" {
            sidebar.with_remove_question(AUTO, cx)
        } else {
            sidebar.with_stop_first(
                "prj_athena",
                "\"Fix the sidebar width\" is running. Stop it, then remove the project.",
                cx,
            )
        }
    });
    frame.child(sidebar).probe().into_any_element()
}

// --- projects as containers (CP8.3) ---------------------------------------------------------

const CONTAINER_STATES: [State; 4] = [
    at_rest("containers"),
    State {
        name: "hover-header",
        interaction: Interaction::Hover("folder-prj_engine"),
    },
    State {
        name: "hover-button",
        interaction: Interaction::Hover("add-project"),
    },
    at_rest("renaming-project"),
];

/// CP8.3: a project with no folder holding a thread (its glyph icon in the header), an empty
/// project, a folder header and a sidebar button under the pointer, and a project renamed in
/// place (Zed's inset field).
pub static SIDEBAR_CONTAINERS: Story = Story {
    name: "sidebar-containers",
    title: "Sidebar: projects as containers",
    size: (1130., 760.),
    themes: Themes::T3,
    states: &CONTAINER_STATES,
    render: |state, window, cx| {
        let snapshot = fixture::containers();
        let backend = FixtureBackend::new(snapshot.clone());
        let model =
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS));
        let sidebar = cx.new(|cx| {
            let sidebar = Sidebar::new(model, Prefs::default(), cx);
            if state.name == "renaming-project" {
                sidebar.with_project_rename_of("prj_docs", window, cx)
            } else {
                sidebar
            }
        });
        div()
            .id("sidebar-frame")
            .w(px(256.))
            .h(px(720.))
            .child(sidebar)
            .probe()
            .into_any_element()
    },
};

const DIALOG_STATES: [State; 4] = [
    at_rest("new"),
    at_rest("new-filled"),
    at_rest("edit"),
    at_rest("empty-name"),
];

/// CP8.3's project dialog: new (empty), new with a glyph and two folders, editing a project
/// (its folders, "Remove project…"), and the sentence an empty name gets.
pub static PROJECT_DIALOG: Story = Story {
    name: "project-dialog",
    title: "Project dialog",
    size: (2240., 820.),
    themes: Themes::T3,
    states: &DIALOG_STATES,
    render: |state, window, cx| {
        use crate::sidebar::{
            color::ProjectColor,
            data::{ProjectItem, ProjectKind},
            project_dialog::{DialogTarget, ProjectDialog},
        };
        let mut engine = ProjectItem::new(
            "prj_engine",
            "engine",
            Some(r"C:\work\engine".into()),
            ProjectKind::User,
        );
        engine.folders.push(r"D:\assets\engine-art".into());
        let color = ProjectColor::for_name("engine");
        let name = state.name;
        let dialog = cx.new(|cx| {
            let (target, project) = if name == "edit" {
                (DialogTarget::Edit("prj_engine".into()), Some(&engine))
            } else {
                (DialogTarget::New, None)
            };
            let mut dialog = ProjectDialog::new(target, project, color, window, cx);
            if name == "new-filled" {
                dialog.set_name("Launch", window, cx);
                dialog.pick_glyph("rocket", cx);
                dialog.add_folder(r"C:\work\launch-site", cx);
                dialog.add_folder(r"C:\work\launch-copy", cx);
            }
            if name == "empty-name" {
                dialog.save(cx);
            }
            dialog
        });
        div()
            .id("dialog-frame")
            .w(px(520.))
            .child(dialog)
            .probe()
            .into_any_element()
    },
};
