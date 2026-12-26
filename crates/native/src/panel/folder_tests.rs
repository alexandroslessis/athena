//! CP11.15, over a real `athena_core::Core` and temporary folders: what `project_root` accepts,
//! folder by folder, and the whole path the user takes (the menu, the tree, the writes, a file
//! link, the finder, the keys, the saved choice). Nothing is sent to any model, and nothing is
//! deleted here (that would fill the user's Recycle Bin).

use std::path::{Path, PathBuf};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, HeadlessAppContext, MouseButton, Pixels, px,
    size,
    test::{TestEventExt as _, TestWindowExt as _},
};

use super::files::{FilesEvent, FilesPanel, Mode};
use super::folders::{self, Place};
use super::fs::Refused;
use super::real_tests::{CoreWorld, core_world, git, wait};
use super::{RightPanel, Tab};
use crate::model::{AppModel, Backend as _};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::thread::OpenFileInPanel;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

const NOWHERE: &str = "http://127.0.0.1:9/v1";

/// Four folders of one project, two of them called `api`, one (`gone`) not on disk, and a folder
/// that is none of it. The thread works in the first.
struct Folders {
    /// As the disk spells it: `%TEMP%` may be an 8.3 short name, which git and a moved thread do
    /// not keep.
    root: PathBuf,
    _base: athena_testdir::TestDir,
}

impl Folders {
    fn new() -> Self {
        let base = athena_testdir::tempdir().unwrap();
        for (dir, files) in [
            ("api", &["a.txt", "README.md"][..]),
            ("web", &["a.txt", "w.txt", "src/lib.rs"][..]),
            ("old/api", &["o.txt"][..]),
            ("outside", &["secret.txt"][..]),
        ] {
            for file in files {
                let path = base.path().join(dir).join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, format!("{dir}/{file}\n")).unwrap();
            }
        }
        let root = athena_core::project_path::plain(&base.path().canonicalize().unwrap());
        Self { root, _base: base }
    }

    fn at(&self, dir: &str) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(dir.split('/'));
        path
    }

    fn text(&self, dir: &str) -> String {
        self.at(dir).display().to_string()
    }

    /// The project's folders, the primary first.
    fn project(&self) -> Vec<String> {
        ["api", "web", "old/api", "gone"]
            .map(|d| self.text(d))
            .to_vec()
    }
}

/// The names of every file and folder below `dir`, sorted.
fn everything(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, below: &str, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let name = format!("{below}{}", entry.file_name().to_string_lossy());
            if entry.path().is_dir() {
                walk(&entry.path(), &format!("{name}/"), out);
            }
            out.push(name);
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

fn names(w: &CoreWorld, at: &Place) -> Result<Vec<String>, Refused> {
    Ok(w.backend
        .project_list(at, "", false)?
        .entries
        .into_iter()
        .map(|e| e.name)
        .collect())
}

#[core::prelude::v1::test]
fn each_of_the_projects_folders_is_read_and_written_and_nothing_else() {
    let dirs = Folders::new();
    let w = core_world(&dirs.at("api"), NOWHERE);
    let b = &w.backend;
    let of = |dir: &str| Place::of(&w.session, &dirs.text(dir));
    let primary = Place::primary(&w.session);

    // Without a project: the thread's own folder (as the store spells it), and no other.
    let own = w.core.thread_folders(&w.session).unwrap().list;
    assert_eq!(own.len(), 1);
    assert!(folders::same_folder(&own[0], &dirs.text("api")), "{own:?}");
    assert_eq!(names(&w, &of("web")), Err(Refused::NotInProject));

    let project = w.core.create_project("p", dirs.project(), None).unwrap();
    assert_eq!(
        w.core.thread_folders(&w.session).unwrap().list,
        dirs.project()
    );

    // Each folder is its own tree; the primary one when none is named.
    assert_eq!(names(&w, &primary).unwrap(), ["a.txt", "README.md"]);
    assert_eq!(names(&w, &of("api")).unwrap(), ["a.txt", "README.md"]);
    assert_eq!(names(&w, &of("web")).unwrap(), ["src", "a.txt", "w.txt"]);
    assert_eq!(names(&w, &of("old/api")).unwrap(), ["o.txt"]);
    assert_eq!(names(&w, &of("gone")), Err(Refused::NoFolder));
    let gone = b.project_new(&of("gone"), "", "x.txt", false).unwrap_err();
    assert!(gone.contains("no longer exists"), "{gone}");
    assert!(!dirs.at("gone").exists(), "a write makes no folder");
    // Any spelling of one of them is it.
    let spelled = format!("{}/", dirs.text("web").replace('\\', "/").to_uppercase());
    assert_eq!(
        names(&w, &Place::of(&w.session, &spelled)).unwrap().len(),
        3
    );

    // Writes land in the folder named, and only there.
    let api_before = everything(&dirs.at("api"));
    assert_eq!(
        b.project_new(&of("web"), "src", "new.rs", false).unwrap(),
        "src/new.rs"
    );
    assert_eq!(b.project_new(&of("web"), "", "made", true).unwrap(), "made");
    assert_eq!(
        b.project_rename(&of("web"), "a.txt", "b.txt").unwrap(),
        "b.txt"
    );
    assert_eq!(
        b.project_duplicate(&of("web"), "w.txt").unwrap(),
        "w copy.txt"
    );
    assert_eq!(
        b.project_paste(&of("web"), &["w.txt".into()], "made", false)
            .unwrap(),
        ["made/w.txt"]
    );
    assert!(dirs.at("web/src/new.rs").is_file() && dirs.at("web/made/w.txt").is_file());
    assert!(dirs.at("web/b.txt").is_file() && !dirs.at("web/a.txt").exists());
    assert_eq!(everything(&dirs.at("api")), api_before);
    assert!(
        b.project_abs(&of("web"), "w.txt")
            .unwrap()
            .ends_with(r"web\w.txt")
    );
    assert_eq!(
        b.project_read(&of("old/api"), "o.txt").unwrap().rel,
        "o.txt"
    );
    let mut found = Vec::new();
    b.project_index(&of("old/api"), &mut |batch| {
        found.extend(batch);
        true
    })
    .unwrap();
    assert_eq!(found, ["o.txt"]);

    // Nothing outside the named folder, not even in another folder of the project.
    let before = everything(&dirs.root);
    let secret = dirs.text("outside/secret.txt");
    let sibling = dirs.text("api/a.txt");
    for path in [
        "../api/a.txt",
        "../outside/secret.txt",
        secret.as_str(),
        sibling.as_str(),
        "src/../../api/a.txt",
    ] {
        let web = of("web");
        assert!(
            matches!(b.project_read(&web, path), Err(Refused::Outside(_))),
            "{path}"
        );
        assert!(b.project_abs(&web, path).is_err(), "{path}");
        assert!(b.project_copy(&web, path).is_err(), "{path}");
        assert!(b.project_open(&web, path, None).is_err(), "{path}");
        assert!(b.project_rename(&web, path, "x.txt").is_err(), "{path}");
        assert!(b.project_duplicate(&web, path).is_err(), "{path}");
        assert!(b.project_delete(&web, path).is_err(), "{path}");
        assert!(
            b.project_paste(&web, &[path.to_string()], "", true)
                .is_err(),
            "{path}"
        );
    }
    assert!(b.project_new(&of("web"), "..", "x.txt", false).is_err());
    assert!(
        b.project_paste(&of("web"), &["w.txt".into()], &dirs.text("api"), false)
            .is_err()
    );

    // A folder that is none of the project's is refused whatever is asked of it: a sibling, the
    // folder holding them all, a folder inside one, `..` spellings, nothing.
    for folder in [
        dirs.text("outside"),
        dirs.root.display().to_string(),
        dirs.text("web/src"),
        format!("{}\\..\\outside", dirs.text("web")),
        format!(r"\\?\{}", dirs.text("outside")),
        r"\\127.0.0.1\c$".to_string(),
        String::new(),
        w.core.data_dir().display().to_string(),
    ] {
        let at = Place::of(&w.session, &folder);
        assert_eq!(names(&w, &at), Err(Refused::NotInProject), "{folder}");
        assert!(b.project_read(&at, "secret.txt").is_err(), "{folder}");
        assert!(b.project_new(&at, "", "x.txt", false).is_err(), "{folder}");
        assert!(
            b.project_rename(&at, "secret.txt", "x.txt").is_err(),
            "{folder}"
        );
        assert!(b.project_duplicate(&at, "secret.txt").is_err(), "{folder}");
        assert!(b.project_delete(&at, "secret.txt").is_err(), "{folder}");
        assert!(b.project_abs(&at, "secret.txt").is_err(), "{folder}");
    }
    assert_eq!(everything(&dirs.root), before, "nothing was touched");

    // A folder taken out of the project is refused at once; a write does not go elsewhere.
    let kept: Vec<String> = [dirs.text("api"), dirs.text("old/api")].to_vec();
    w.core
        .runtime()
        .store()
        .update_project(&project.id, "p", &kept)
        .unwrap();
    assert_eq!(names(&w, &of("web")), Err(Refused::NotInProject));
    assert!(b.project_new(&of("web"), "", "late.txt", false).is_err());
    assert!(!dirs.at("web/late.txt").exists() && !dirs.at("api/late.txt").exists());
    assert_eq!(names(&w, &primary).unwrap(), ["a.txt", "README.md"]);

    // A thread put in a project by choice, working elsewhere: that project's folders, then its
    // own, which is where it starts. Nothing of the other project.
    let other = w
        .core
        .create_project("q", vec![dirs.text("outside")], None)
        .unwrap();
    w.core
        .set_session_project(&w.session, Some(&other.id))
        .unwrap();
    let folders = w.core.thread_folders(&w.session).unwrap();
    assert!(folders.apart, "{folders:?}");
    assert_eq!(folders.list.len(), 2);
    assert_eq!(folders.list[0], dirs.text("outside"));
    assert_eq!(names(&w, &of("outside")).unwrap(), ["secret.txt"]);
    assert_eq!(names(&w, &of("api")).unwrap(), ["a.txt", "README.md"]);
    assert_eq!(names(&w, &primary).unwrap(), ["a.txt", "README.md"]);
    assert_eq!(names(&w, &of("old/api")), Err(Refused::NotInProject));
    assert!(w.core.thread_folders("nope").is_err());
}

// --- the window -------------------------------------------------------------------------------------

struct Ui {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    model: Entity<AppModel>,
    workspace: Entity<Workspace>,
}

fn ui(w: &CoreWorld, state: UiState) -> Ui {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
    });
    let model = {
        let backend = w.backend.clone();
        cx.update(|cx| cx.new(|cx| AppModel::with_backend(backend, cx)))
    };
    let root = model.clone();
    let mut made = None;
    let slot = &mut made;
    let window: AnyWindowHandle = open_window(&mut cx, size(px(1100.), px(700.)), |window, cx| {
        let workspace = cx.new(|cx| Workspace::with_model(state, None, root, window, cx));
        *slot = Some(workspace.clone());
        cx.new(|cx| gpui_kit::component::Root::new(workspace, window, cx))
    })
    .into();
    let mut ui = Ui {
        cx,
        window,
        model,
        workspace: made.expect("the workspace"),
    };
    let (model, id) = (ui.model.clone(), w.session.clone());
    wait(&mut ui.cx, "the list", |cx| {
        cx.update(|cx| model.read(cx).snapshot().thread(&id).is_some())
    });
    ui.cx.update(|cx| model.update(cx, |m, cx| m.open(&id, cx)));
    ui.settle();
    ui
}

impl Ui {
    fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            draw(&mut self.cx, self.window);
        }
    }

    fn layout(&mut self) -> Layout {
        layout(&mut self.cx, self.window)
    }

    fn right(&mut self) -> Entity<RightPanel> {
        let ws = self.workspace.clone();
        self.cx.update(|cx| ws.read(cx).right_panel().clone())
    }

    fn files(&mut self) -> Entity<FilesPanel> {
        let right = self.right();
        self.cx.update(|cx| right.read(cx).files().clone())
    }

    fn folder(&mut self) -> Option<String> {
        let files = self.files();
        self.cx
            .update(|cx| files.read(cx).folder().map(str::to_string))
    }

    /// Waits for the listings, then the names of the tree's rows.
    fn rows(&mut self) -> Vec<String> {
        let files = self.files();
        wait(&mut self.cx, "the tree", |cx| {
            cx.update(|cx| {
                files.read(cx).pending() == 0 && !files.read(cx).tree().rows().is_empty()
            })
        });
        self.settle();
        self.cx.update(|cx| {
            files
                .read(cx)
                .tree()
                .rows()
                .iter()
                .map(|r| r.path.clone())
                .collect()
        })
    }

    /// Waits for the file view to show `rel`.
    fn shows(&mut self, rel: &str) {
        let files = self.files();
        wait(&mut self.cx, rel, |cx| {
            cx.update(|cx| files.read(cx).view().read(cx).shown() == Some(rel))
        });
        self.settle();
    }

    fn click_at(&mut self, bounds: Bounds<Pixels>) {
        let at = bounds.center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }

    fn click(&mut self, name: &str) {
        let bounds = self.layout().bounds(name);
        self.click_at(bounds);
    }

    /// The menu's items, top to bottom: their labels and where they are.
    fn menu(&mut self) -> Vec<(String, Bounds<Pixels>)> {
        self.layout()
            .dump()
            .entries
            .iter()
            .filter(|e| e.role.as_deref() == Some("MenuItem"))
            .filter_map(|e| Some((e.label.clone()?, e.bounds)))
            .collect()
    }

    fn press(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }

    /// Makes `name` in the shown folder's root through the tree's own field.
    fn new_file(&mut self, name: &str) {
        let files = self.files();
        self.cx
            .update_window(self.window, |_, window, cx| {
                files.update(cx, |f, cx| f.start_new("", false, window, cx));
                let input = files.read(cx).edit_input().expect("a field").clone();
                input.update(cx, |input, cx| {
                    input.set_value(name.to_string(), window, cx)
                });
                files.update(cx, |f, cx| f.commit_edit(window, cx));
            })
            .unwrap();
        wait(&mut self.cx, "the write", |cx| {
            cx.update(|cx| files.read(cx).writing() == 0 && files.read(cx).pending() == 0)
        });
        self.settle();
    }

    fn link(&mut self, path: &str) {
        let right = self.right();
        let file = OpenFileInPanel {
            path: path.to_string(),
            line: None,
        };
        self.cx
            .update_window(self.window, |_, window, cx| {
                right.update(cx, |p, cx| p.open_file(&file, window, cx));
            })
            .unwrap();
        self.settle();
    }
}

#[core::prelude::v1::test]
fn a_folder_picked_in_the_menu_is_what_the_whole_tab_is_about() {
    let dirs = Folders::new();
    // The thread's folder is a repository with a change, and `web` has a file of the same name.
    let api = dirs.at("api");
    git(&api, &["init", "-q", "-b", "main"]);
    git(&api, &["config", "user.email", "test@example.com"]);
    git(&api, &["config", "user.name", "Test"]);
    git(&api, &["config", "core.autocrlf", "false"]);
    git(&api, &["add", "-A"]);
    git(&api, &["commit", "-q", "-m", "first"]);
    std::fs::write(api.join("a.txt"), "changed\n").unwrap();
    let w = core_world(&api, NOWHERE);
    let project = w.core.create_project("p", dirs.project(), None).unwrap();
    let mut state = UiState::default();
    state.sidebar.open = false;
    state.right_panel.open = true;
    let mut ui = ui(&w, state);
    let labels = folders::labels(&dirs.project());
    assert_eq!(labels[1], "web");
    assert!(
        labels[0].starts_with("api  (") && labels[2].starts_with("api  ("),
        "{labels:?}"
    );

    // The Diff tab is read (so the file view knows what is changed).
    let diff = {
        let right = ui.right();
        ui.cx.update(|cx| right.read(cx).diff().clone())
    };
    wait(&mut ui.cx, "the diff", |cx| {
        cx.update(|cx| !diff.read(cx).entries().is_empty())
    });

    // It starts on the primary folder; the chevron is in the strip, beside the Files tab.
    assert_eq!(ui.folder(), Some(dirs.text("api")));
    let l = ui.layout();
    let (tab, chevron) = (l.bounds("panel-tab-files"), l.bounds("panel-files-chevron"));
    assert_eq!(chevron.origin.y, tab.origin.y);
    assert_eq!(chevron.size.height, tab.size.height);
    assert_eq!(chevron.origin.x, tab.origin.x + tab.size.width);
    // The main part is the tab as before.
    ui.click("panel-tab-files");
    assert_eq!(ui.rows(), ["a.txt", "README.md"]);

    // The chevron's menu: the four folders, primary first.
    ui.click("panel-files-chevron");
    let menu = ui.menu();
    assert_eq!(menu.iter().map(|m| m.0.clone()).collect::<Vec<_>>(), labels);
    ui.click_at(menu[1].1);
    assert!(ui.menu().is_empty());
    assert_eq!(ui.folder(), Some(dirs.text("web")));
    assert_eq!(ui.rows(), ["src", "a.txt", "w.txt"]);
    let web_key = dirs.text("web");
    assert_eq!(
        ui.cx.update(|cx| ui
            .workspace
            .read(cx)
            .state()
            .panel_folders
            .get(&w.session)
            .map(str::to_string)),
        Some(web_key.clone())
    );

    // A new file made in the tree lands there.
    ui.new_file("made.txt");
    assert!(dirs.at("web/made.txt").is_file() && !dirs.at("api/made.txt").exists());

    // Rename, duplicate and paste from the menu's actions land there too.
    let files = ui.files();
    ui.cx
        .update(|cx| files.update(cx, |f, cx| f.duplicate("w.txt", cx)));
    wait(&mut ui.cx, "the copy", |_| {
        dirs.at("web/w copy.txt").is_file()
    });
    ui.settle();
    assert!(!dirs.at("api/w copy.txt").exists());

    // "Mention in the message" names another folder's file whole; "Copy path" too.
    ui.cx
        .update_window(ui.window, |_, window, cx| {
            files.update(cx, |f, cx| {
                f.act(Some("w.txt"), crate::menu::TreeAction::Mention, window, cx)
            });
        })
        .unwrap();
    ui.settle();
    let composer = ui
        .cx
        .update(|cx| ui.workspace.read(cx).composer_view().cloned())
        .expect("a composer");
    let slashed = dirs.text("web").replace('\\', "/");
    let typed = ui.cx.update(|cx| composer.read(cx).text(cx));
    assert!(typed.contains(&format!("{slashed}/w.txt")), "{typed}");

    // The file view reads from the shown folder: `a.txt` there is not the changed one.
    ui.cx
        .update_window(ui.window, |_, window, cx| {
            files.update(cx, |f, cx| {
                f.open_picked(&Place::of(&w.session, &web_key), "a.txt", window, cx)
            });
        })
        .unwrap();
    ui.shows("a.txt");
    assert!(
        ui.layout().get("file-diff").is_err(),
        "no change of this file"
    );

    // A link in the conversation is relative to the agent's folder, and switches the tree there.
    ui.link("a.txt");
    assert_eq!(ui.folder(), Some(dirs.text("api")));
    ui.shows("a.txt");
    assert!(ui.layout().get("file-diff").is_ok(), "the changed one");
    // Back on the primary folder, nothing is remembered.
    assert_eq!(
        ui.cx.update(|cx| ui
            .workspace
            .read(cx)
            .state()
            .panel_folders
            .get(&w.session)
            .map(str::to_string)),
        None
    );
    // And one into another folder, by its absolute path.
    ui.link(&dirs.text("web/src/lib.rs"));
    assert_eq!(ui.folder(), Some(dirs.text("web")));
    ui.shows("src/lib.rs");
    // Outside every folder: refused, and the tree stays.
    ui.link(&dirs.text("outside/secret.txt"));
    assert_eq!(ui.folder(), Some(dirs.text("web")));
    wait(&mut ui.cx, "the refusal", |cx| {
        cx.update(|cx| {
            let view = files.read(cx).view().read(cx);
            view.shown().is_none()
        })
    });
    ui.settle();

    // The finder searches the shown folder.
    ui.cx
        .update_window(ui.window, |_, window, cx| {
            ui.workspace.update(cx, |ws, cx| ws.open_finder(window, cx));
        })
        .unwrap();
    let finder = ui
        .cx
        .update(|cx| ui.workspace.read(cx).finder().cloned())
        .expect("the finder");
    assert_eq!(
        ui.cx.update(|cx| finder.read(cx).place().folder.clone()),
        Some(web_key.clone())
    );
    {
        let finder = finder.clone();
        wait(&mut ui.cx, "the index", |cx| {
            cx.update(|cx| finder.read(cx).files() >= 4)
        });
    }
    ui.cx
        .update_window(ui.window, |_, window, cx| {
            ui.workspace
                .update(cx, |ws, cx| ws.close_finder(window, cx));
        })
        .unwrap();
    ui.settle();

    // A folder that is not on disk says so, and still has its menu.
    let right = ui.right();
    ui.cx
        .update(|cx| right.update(cx, |p, cx| p.choose_folder(Tab::Files, &dirs.text("gone"), cx)));
    {
        let files = files.clone();
        wait(&mut ui.cx, "the answer", |cx| {
            cx.update(|cx| files.read(cx).tree().root_failure().is_some())
        });
    }
    ui.settle();
    assert!(ui.layout().get("files-failed").is_ok());
    assert!(ui.layout().get("panel-files-chevron").is_ok());

    // The choice is back when the app starts again, and only for its thread.
    ui.cx
        .update(|cx| right.update(cx, |p, cx| p.choose_folder(Tab::Files, &web_key, cx)));
    ui.settle();
    let saved = ui.cx.update(|cx| ui.workspace.read(cx).state().clone());
    let mut again = self::ui(&w, saved);
    assert_eq!(again.folder(), Some(web_key.clone()));
    drop(again);

    // Taken out of the project: back to the primary folder.
    w.core
        .runtime()
        .store()
        .update_project(&project.id, "p", &[dirs.text("api"), dirs.text("old/api")])
        .unwrap();
    let model = ui.model.clone();
    ui.cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
    {
        let files = files.clone();
        let api = dirs.text("api");
        wait(&mut ui.cx, "the fall back", |cx| {
            cx.update(|cx| files.read(cx).folder() == Some(api.as_str()))
        });
    }
    ui.settle();
    assert_eq!(ui.rows(), ["a.txt", "README.md"]);
    assert_eq!(ui.cx.update(|cx| files.read(cx).mode()), Mode::Tree);

    // By the keys: from the tab, Tab reaches the chevron, Enter opens, the arrows pick.
    ui.cx
        .update(|cx| right.update(cx, |p, cx| p.show_tab(Tab::Diff, cx)));
    ui.settle();
    ui.click("panel-tab-files");
    ui.press("tab");
    ui.press("enter");
    assert_eq!(ui.menu().len(), 2, "the menu is open");
    ui.press("down");
    ui.press("down");
    ui.press("enter");
    assert_eq!(ui.folder(), Some(dirs.text("old/api")));
    assert_eq!(ui.rows(), ["o.txt"]);
    // Escape closes it, changing nothing.
    ui.click("panel-files-chevron");
    ui.press("escape");
    assert!(ui.menu().is_empty());
    assert_eq!(ui.folder(), Some(dirs.text("old/api")));

    // One folder left: the tab has no chevron.
    w.core
        .runtime()
        .store()
        .update_project(&project.id, "p", &[dirs.text("api")])
        .unwrap();
    ui.cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
    {
        let files = files.clone();
        wait(&mut ui.cx, "one folder", |cx| {
            cx.update(|cx| files.read(cx).folders().list.len() == 1)
        });
    }
    ui.settle();
    assert!(ui.layout().get("panel-files-chevron").is_err());
    assert!(ui.layout().get("panel-tab-files").is_ok());
}

/// A directory junction (it needs no rights).
fn junction(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[core::prelude::v1::test]
fn links_between_the_projects_folders_do_not_widen_what_a_folder_holds() {
    let dirs = Folders::new();
    // `web/away` leads into another folder of the project, `web/out` out of it, and `alias` is
    // `old/api` under another name.
    junction(&dirs.at("web/away"), &dirs.at("api"));
    junction(&dirs.at("web/out"), &dirs.at("outside"));
    junction(&dirs.at("alias"), &dirs.at("old/api"));
    let w = core_world(&dirs.at("api"), NOWHERE);
    let folders = ["api", "web", "alias"].map(|d| dirs.text(d)).to_vec();
    w.core.create_project("p", folders, None).unwrap();
    let b = &w.backend;
    let web = Place::of(&w.session, &dirs.text("web"));
    for path in ["away/a.txt", "out/secret.txt"] {
        assert!(
            matches!(b.project_read(&web, path), Err(Refused::Escapes(_))),
            "{path}"
        );
        assert!(b.project_rename(&web, path, "x.txt").is_err(), "{path}");
        assert!(b.project_delete(&web, path).is_err(), "{path}");
    }
    assert!(b.project_new(&web, "away", "x.txt", false).is_err());
    assert!(b.project_new(&web, "out", "x.txt", false).is_err());
    assert!(!dirs.at("api/x.txt").exists() && !dirs.at("outside/x.txt").exists());

    // Which folder holds a path, as the disk spells it: the alias for its target's; none for a
    // path outside, a network path or one through a link that leads out.
    let of = |path: &str| b.project_folder_of(&w.session, path);
    assert_eq!(of(&dirs.text("old/api/o.txt")), Some(dirs.text("alias")));
    assert_eq!(of(&dirs.text("web/w.txt")), Some(dirs.text("web")));
    assert_eq!(of(&dirs.text("outside/secret.txt")), None);
    assert_eq!(of(&dirs.text("web/out/secret.txt")), None);
    assert_eq!(of(r"\\127.0.0.1\c$\x.txt"), None);

    // A link spelled that way opens there while another folder is shown.
    let mut ui = ui(&w, open_panel());
    assert_eq!(ui.folder(), Some(dirs.text("api")));
    ui.link(&dirs.text("old/api/o.txt"));
    ui.shows("o.txt");
    assert_eq!(ui.folder(), Some(dirs.text("alias")));
}

/// The state with the right panel open on it.
fn open_panel() -> UiState {
    let mut state = UiState::default();
    state.sidebar.open = false;
    state.right_panel.open = true;
    state
}

#[core::prelude::v1::test]
fn a_thread_whose_folder_is_none_of_the_projects_keeps_it() {
    // The thread works below the project's one folder (a worktree or a scratch folder is alike).
    let dirs = Folders::new();
    let w = core_world(&dirs.at("web/src"), NOWHERE);
    w.core
        .create_project("p", vec![dirs.text("web")], None)
        .unwrap();
    let mut ui = ui(&w, open_panel());
    ui.click("panel-tab-files");
    assert_eq!(ui.rows(), ["lib.rs"], "it starts on the agent's folder");
    ui.click("panel-files-chevron");
    let menu = ui.menu();
    assert_eq!(
        menu.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
        ["web", "src  (the agent's folder)"]
    );
    ui.click_at(menu[0].1);
    assert_eq!(ui.rows(), ["src", "a.txt", "w.txt"]);
    // A link is of the agent's folder, and the tree goes back there; nothing stays remembered.
    ui.link("lib.rs");
    ui.shows("lib.rs");
    let own = ui.folder().unwrap();
    assert!(folders::same_folder(&own, &dirs.text("web/src")), "{own}");
    let kept = ui.cx.update(|cx| {
        let state = ui.workspace.read(cx).state();
        state.panel_folders.get(&w.session).map(str::to_string)
    });
    assert_eq!(kept, None);
}

#[core::prelude::v1::test]
fn a_new_primary_folder_is_listed_once_the_core_has_it() {
    use crate::sidebar::data::Op;
    let dirs = Folders::new();
    let w = core_world(&dirs.at("api"), NOWHERE);
    w.core
        .create_project("p", vec![dirs.text("api")], None)
        .unwrap();
    let other = w
        .core
        .create_project("q", vec![dirs.text("web")], None)
        .unwrap();
    let mut ui = ui(&w, open_panel());
    ui.click("panel-tab-files");
    assert_eq!(ui.rows(), ["a.txt", "README.md"]);
    // The list shows the move at once; the tab waits for the core, which would refuse it.
    let (model, files) = (ui.model.clone(), ui.files());
    let op = Op::Move {
        id: w.session.clone(),
        project: other.id.clone(),
    };
    ui.cx.update(|cx| model.update(cx, |m, cx| m.apply(op, cx)));
    let web = dirs.text("web");
    {
        let files = files.clone();
        wait(&mut ui.cx, "the move", |cx| {
            cx.update(|cx| {
                assert!(files.read(cx).tree().root_failure().is_none());
                let shown = files.read(cx).folder();
                shown.is_some_and(|f| folders::same_folder(f, &web))
            })
        });
    }
    assert_eq!(ui.rows(), ["src", "a.txt", "w.txt"]);
}

#[core::prelude::v1::test]
fn a_write_that_fails_after_a_switch_says_so_and_lands_nowhere_else() {
    let dirs = Folders::new();
    let w = core_world(&dirs.at("api"), NOWHERE);
    w.core.create_project("p", dirs.project(), None).unwrap();
    let mut ui = ui(&w, open_panel());
    ui.click("panel-tab-files");
    ui.rows();
    let files = ui.files();
    let said = std::rc::Rc::new(std::cell::RefCell::new(0));
    let count = said.clone();
    let _listen = ui.cx.update(|cx| {
        cx.subscribe(&files, move |_, event: &FilesEvent, _| {
            if matches!(event, FilesEvent::Notice(_)) {
                *count.borrow_mut() += 1;
            }
        })
    });
    let before = everything(&dirs.root);
    // Asked of `api`, and another folder shown before it is answered.
    ui.cx.update(|cx| {
        files.update(cx, |f, cx| {
            f.duplicate("not-there.txt", cx);
            f.choose_folder(&dirs.text("web"), cx);
        })
    });
    wait(&mut ui.cx, "the answer", |cx| {
        cx.update(|cx| files.read(cx).writing() == 0)
    });
    ui.settle();
    assert_eq!(*said.borrow(), 1);
    assert_eq!(everything(&dirs.root), before);
    // One that works lands in the folder it was asked for, not the one shown.
    ui.cx.update(|cx| {
        files.update(cx, |f, cx| {
            f.duplicate("a.txt", cx);
            f.choose_folder(&dirs.text("api"), cx);
        })
    });
    wait(&mut ui.cx, "the copy", |_| {
        dirs.at("web/a copy.txt").is_file()
    });
    ui.settle();
    assert!(!dirs.at("api/a copy.txt").exists());
}

#[core::prelude::v1::test]
fn diff_on_a_file_of_a_nested_folder_goes_to_that_file() {
    let dirs = Folders::new();
    let base = dirs.root.clone();
    git(&base, &["init", "-q", "-b", "main"]);
    git(&base, &["config", "user.email", "test@example.com"]);
    git(&base, &["config", "user.name", "Test"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    std::fs::write(base.join("a.txt"), "root\n").unwrap();
    git(&base, &["add", "-A"]);
    git(&base, &["commit", "-q", "-m", "first"]);
    std::fs::write(base.join("a.txt"), "root changed\n").unwrap();
    std::fs::write(dirs.at("web/a.txt"), "web changed\n").unwrap();
    let w = core_world(&base, NOWHERE);
    let project = vec![base.display().to_string(), dirs.text("web")];
    w.core.create_project("p", project, None).unwrap();
    let mut ui = ui(&w, open_panel());
    let right = ui.right();
    let diff = ui.cx.update(|cx| right.read(cx).diff().clone());
    {
        let diff = diff.clone();
        wait(&mut ui.cx, "the diff", |cx| {
            cx.update(|cx| diff.read(cx).entries().len() == 2)
        });
    }
    ui.link(&dirs.text("web/a.txt"));
    ui.shows("a.txt");
    assert_eq!(ui.folder(), Some(dirs.text("web")));
    ui.click("file-diff");
    let open = ui.cx.update(|cx| diff.read(cx).open_path().map(str::to_string));
    assert_eq!(open.as_deref(), Some("web/a.txt"));
}

/// A repository in `dir` with everything in it committed.
fn repository(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "first"]);
}

#[core::prelude::v1::test]
fn a_folder_picked_in_the_diff_tabs_menu_shows_its_changes() {
    // Two repositories with a changed `a.txt` each; the agent works in `api`.
    let dirs = Folders::new();
    for name in ["api", "web"] {
        repository(&dirs.at(name));
        std::fs::write(dirs.at(name).join("a.txt"), format!("{name} changed\n")).unwrap();
    }
    std::fs::write(dirs.at("web/w.txt"), "web changed\n").unwrap();
    let w = core_world(&dirs.at("api"), NOWHERE);
    // The primary folder is not the agent's: the Diff tab starts on the agent's all the same.
    let project = vec![dirs.text("web"), dirs.text("api")];
    w.core.create_project("p", project, None).unwrap();
    let mut ui = ui(&w, open_panel());
    let right = ui.right();
    let diff = ui.cx.update(|cx| right.read(cx).diff().clone());
    let listed = |ui: &mut Ui, wanted: &[&str]| {
        let diff = diff.clone();
        wait(&mut ui.cx, "the list", |cx| {
            cx.update(|cx| {
                let paths = diff.read(cx).entries().iter().map(|e| e.path.clone());
                paths.collect::<Vec<_>>() == wanted
            })
        });
        ui.settle();
    };
    listed(&mut ui, &["a.txt"]);
    let shown = |ui: &mut Ui| ui.cx.update(|cx| diff.read(cx).folder().map(str::to_string));
    assert_eq!(shown(&mut ui), Some(dirs.text("api")));

    // The tab is the Files tab's split button, with the same list.
    let l = ui.layout();
    let mut c = l.check();
    c.same_row("panel-diff-split", "panel-files-split")
        .same_height(&["panel-diff-split", "panel-files-split"])
        .inside("panel-diff-chevron", "panel-diff-split");
    c.assert();
    let (tab, chevron) = (l.bounds("panel-tab-diff"), l.bounds("panel-diff-chevron"));
    assert_eq!(chevron.origin.x, tab.origin.x + tab.size.width);
    ui.click("panel-files-chevron");
    let files_menu = ui.menu();
    ui.press("escape");
    ui.click("panel-diff-chevron");
    let menu = ui.menu();
    let labels = |menu: &[(String, Bounds<Pixels>)]| -> Vec<String> {
        menu.iter().map(|m| m.0.clone()).collect()
    };
    assert_eq!(labels(&menu), ["web", "api"]);
    assert_eq!(labels(&menu), labels(&files_menu));

    // Another folder: its changes; the Files tab stays where it was.
    ui.click_at(menu[0].1);
    listed(&mut ui, &["a.txt", "w.txt"]);
    assert_eq!(ui.cx.update(|cx| right.read(cx).active_tab()), Tab::Diff);
    assert_eq!(ui.folder(), Some(dirs.text("web")));
    let kept = |ui: &mut Ui| {
        ui.cx.update(|cx| {
            let state = ui.workspace.read(cx).state();
            let of = |c: &folders::Choices| c.get(&w.session).map(str::to_string);
            (of(&state.panel_folders), of(&state.diff_folders))
        })
    };
    assert_eq!(kept(&mut ui), (None, Some(dirs.text("web"))));

    // The file opened and reverted is that folder's.
    ui.click("diff-row:0");
    {
        let diff = diff.clone();
        wait(&mut ui.cx, "the hunks", |cx| {
            cx.update(|cx| diff.read(cx).load_id().is_some())
        });
    }
    ui.settle();
    ui.click("diff-revert");
    ui.click("diff-confirm-ok");
    listed(&mut ui, &["w.txt"]);
    let read = |name: &str| std::fs::read_to_string(dirs.at(name)).unwrap();
    assert_ne!(read("web/a.txt"), "web changed\n");
    assert_eq!(read("api/a.txt"), "api changed\n", "the agent's is left alone");

    // "Diff" on a file: by its place on disk, not by its name. `api/a.txt` is changed, and the
    // Diff tab is on `web`, where a file of that name no longer is.
    ui.link("a.txt");
    ui.shows("a.txt");
    assert!(ui.layout().get("file-diff").is_err());

    // From the conversation: the agent's folder again, and nothing remembered.
    ui.cx.update(|cx| right.update(cx, |p, cx| p.open_diff(None, cx)));
    listed(&mut ui, &["a.txt"]);
    assert_eq!(kept(&mut ui).1, None);
    // A file elsewhere: the folder that holds it.
    let path = dirs.text("web/w.txt");
    ui.cx.update(|cx| right.update(cx, |p, cx| p.open_diff(Some(&path), cx)));
    assert_eq!(shown(&mut ui), Some(dirs.text("web")));

    // The choice is back when the app starts again.
    let saved = ui.cx.update(|cx| ui.workspace.read(cx).state().clone());
    let mut again = self::ui(&w, saved);
    let right = again.right();
    let folder = |cx: &mut gpui_kit::App| right.read(cx).diff().read(cx).folder().map(str::to_string);
    assert_eq!(again.cx.update(folder), Some(dirs.text("web")));
}

#[core::prelude::v1::test]
fn another_folders_list_holds_that_folders_changes_only() {
    use super::data::{DiffRequest, Scope, TurnContext};
    // One repository over `api` and `web`, another in `old/api`; the agent works in `api`.
    let dirs = Folders::new();
    repository(&dirs.at("old/api"));
    std::fs::write(dirs.root.join(".gitignore"), "old/\n").unwrap();
    repository(&dirs.root);
    let base = crate::panel::backend::base_of(&dirs.root);
    for file in ["api/a.txt", "web/a.txt", "old/api/o.txt"] {
        std::fs::write(dirs.at(file), "changed\n").unwrap();
    }
    std::fs::write(dirs.at("web/new.txt"), "new\n").unwrap();
    std::fs::write(dirs.at("api/new.txt"), "new\n").unwrap();
    git(&dirs.root, &["mv", "web/w.txt", "api/w.txt"]);
    let w = core_world(&dirs.at("api"), NOWHERE);
    let project = ["api", "web", "old/api"].map(|d| dirs.text(d)).to_vec();
    w.core.create_project("p", project, None).unwrap();
    let list = |folder: Option<&str>, scope: Scope, files: &[&str]| -> Result<Vec<String>, String> {
        let request = DiffRequest {
            session: w.session.clone(),
            folder: folder.map(|f| dirs.text(f)),
            scope,
            turn: TurnContext {
                base: base.clone(),
                files: files.iter().map(|f| f.to_string()).collect(),
            },
        };
        let list = w.backend.diff_list(&request)?;
        // What is listed can be opened.
        for entry in &list.entries {
            let patch = w.backend.diff_files(&request, &list, std::slice::from_ref(entry))?;
            assert!(patch.contains(&entry.path), "{} in {patch}", entry.path);
        }
        Ok(list.entries.into_iter().map(|e| e.path).collect())
    };
    let tree = Scope::WorkingTree;
    // The agent's folder: its whole repository, as before there was a menu.
    let mut whole = list(None, tree, &[]).unwrap();
    whole.sort();
    assert_eq!(whole, ["api/a.txt", "api/new.txt", "api/w.txt", "web/a.txt", "web/new.txt"]);
    // `web`: what is inside it, and what was moved out of it.
    let mut web = list(Some("web"), tree, &[]).unwrap();
    web.sort();
    assert_eq!(web, ["api/w.txt", "web/a.txt", "web/new.txt"]);
    assert_eq!(list(Some("old/api"), tree, &[]).unwrap(), ["o.txt"]);
    // The turn: the same one in the same repository; in another, only the files its edits named
    // there, never one of the agent's with the same name.
    let turn = list(Some("web"), Scope::Turn, &["../web/new.txt"]).unwrap();
    assert!(turn.contains(&"web/new.txt".to_string()) && turn.contains(&"web/a.txt".to_string()));
    assert!(list(Some("old/api"), Scope::Turn, &["o.txt"]).unwrap().is_empty());
    let named = dirs.text("old/api/o.txt");
    assert_eq!(list(Some("old/api"), Scope::Turn, &[&named]).unwrap(), ["o.txt"]);
    // A folder that is none of the project's is refused.
    assert!(list(Some("outside"), tree, &[]).is_err());
}
