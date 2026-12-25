//! How long the diff tab takes to open, over a real `Core` and real git repositories (CP8.8):
//! a single README with 100 added lines (alone, and with 30 small untracked attachment copies
//! beside it and one of 64 MiB), and 200 changed files. Ignored by default (it makes repositories
//! and runs git hundreds of times); run it with
//! `cargo test -p athena --lib panel::perf_tests -- --ignored --nocapture --test-threads 1`
//! and read the `diff-open:` lines. Each case is opened five times; the median is printed.
//!
//! What is timed: from the tab asking for the changes to the first frame that shows the file
//! list (`list`), then until the background work Kit does for what it holds is finished
//! (`settled`); the backend's reads alone (the whole patch, and since CP8.8 the list); and
//! opening the first file (`expand`).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, HeadlessAppContext, px, size};
use athena_core::Core;
use athena_runtime::RuntimeConfig;
use serde_json::json;

use super::data::{DiffRequest, Scope, TurnContext};
use super::diff::{DiffPanel, Phase};
use crate::model::{AppModel, Backend, CoreBackend};
use crate::testing::{draw, headless_app, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

fn git(cwd: &Path, args: &[&str]) {
    let (ok, _) = athena_core::git::git(cwd, args);
    assert!(ok, "git {args:?} failed in {}", cwd.display());
}

fn repo(path: &Path) {
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "core.autocrlf", "false"]);
}

fn text(lines: usize, tag: &str) -> String {
    (0..lines)
        .map(|n| format!("{tag} line {n}: some words to diff, and a few more words.\n"))
        .collect()
}

/// A README of 40 lines, committed, then 100 lines added.
fn readme(path: &Path) {
    repo(path);
    std::fs::write(path.join("README.md"), text(40, "# old")).unwrap();
    git(path, &["add", "-A"]);
    git(path, &["commit", "-q", "-m", "first"]);
    let mut now = text(40, "# old");
    now.push_str(&text(100, "new"));
    std::fs::write(path.join("README.md"), now).unwrap();
}

/// [`readme`] and 30 small untracked copies under `.athena/attachments`, and one of 64 MiB.
fn readme_with_attachments(path: &Path) {
    readme(path);
    let dir = path.join(".athena").join("attachments");
    std::fs::create_dir_all(&dir).unwrap();
    for n in 0..30 {
        std::fs::write(dir.join(format!("note-{n}.txt")), text(20, "attached")).unwrap();
    }
    let big = std::fs::File::create(dir.join("video.bin")).unwrap();
    big.set_len(64 * 1024 * 1024).unwrap();
}

/// 200 committed files of 60 lines, each then changed (20 lines added, 5 replaced).
fn two_hundred(path: &Path) {
    repo(path);
    for n in 0..200 {
        let dir = path.join(format!("src/part{}", n / 20));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("file{n:03}.rs")), text(60, "fn old()")).unwrap();
    }
    git(path, &["add", "-A"]);
    git(path, &["commit", "-q", "-m", "first"]);
    for n in 0..200 {
        let file = path
            .join(format!("src/part{}", n / 20))
            .join(format!("file{n:03}.rs"));
        let mut now = text(60, "fn old()").replacen("fn old() line 1:", "fn new() line 1:", 5);
        now.push_str(&text(20, "fn added()"));
        std::fs::write(file, now).unwrap();
    }
}

struct World {
    backend: Arc<CoreBackend>,
    session: String,
    _core: Arc<Core>,
    _runtime: tokio::runtime::Runtime,
    _data: athena_testdir::TestDir,
}

fn world(cwd: &Path) -> World {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = athena_testdir::tempdir().unwrap();
    std::fs::write(
        data.path().join("config.json"),
        json!({
            "providers": [{"id": "mock", "name": "Mock", "base_url": "http://127.0.0.1:9/v1",
                           "models": ["mock"], "discover_models": false}],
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
    let (record, _) = core
        .create_session(athena_core::NewSession {
            provider: athena_runtime::ProviderConfig {
                id: "mock".into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                api_key: Some("key".into()),
            },
            model: "mock".into(),
            cwd: cwd.to_path_buf(),
            title: Some("Perf".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    World {
        backend: Arc::new(CoreBackend::new(core.clone())),
        session: record.id,
        _core: core,
        _runtime: runtime,
        _data: data,
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}

/// Opens the diff tab of a thread in `cwd` five times; prints the medians.
fn measure(name: &str, cwd: &Path) {
    let w = world(cwd);
    let request = DiffRequest {
        session: w.session.clone(),
        scope: Scope::WorkingTree,
        turn: TurnContext::default(),
    };
    // The backend's reads alone (warm: one read first): the whole patch (what the tab read before
    // CP8.8, and still reads for the Thread scope) and the list (what it reads first now).
    let _ = w.backend.diff(&request);
    let time = |read: &dyn Fn()| -> Vec<f64> {
        (0..5)
            .map(|_| {
                let started = Instant::now();
                read();
                ms(started.elapsed())
            })
            .collect()
    };
    let reads = time(&|| {
        w.backend.diff(&request).unwrap();
    });
    let list_reads = time(&|| {
        w.backend.diff_list(&request).unwrap();
    });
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
    let mut state = UiState::default();
    state.sidebar.open = false;
    state.right_panel.open = false;
    let handle = open_window(&mut cx, size(px(1100.), px(700.)), move |window, cx| {
        cx.new(|cx| Workspace::with_model(state, None, root, window, cx))
    });
    let window: gpui_kit::AnyWindowHandle = handle.into();
    let workspace: Entity<Workspace> = cx
        .update_window(window, |root, _, _| root.downcast().unwrap())
        .unwrap();
    let id = w.session.clone();
    let deadline = Instant::now() + Duration::from_secs(60);
    while cx.update(|cx| model.read(cx).snapshot().thread(&id).is_none()) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "the thread list");
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.update(|cx| model.update(cx, |m, cx| m.open(&id, cx)));
    cx.run_until_parked();
    let panel: Entity<DiffPanel> =
        cx.update(|cx| workspace.read(cx).right_panel().read(cx).diff().clone());

    let (mut lists, mut settles, mut expands) = (Vec::new(), Vec::new(), Vec::new());
    for round in 0..5 {
        // Hidden, then shown: the tab reads (the first round), or is asked to read again.
        let started = Instant::now();
        if round == 0 {
            cx.update(|cx| workspace.update(cx, |ws, cx| ws.toggle_right_panel(cx)));
        } else {
            cx.update(|cx| panel.update(cx, |p, cx| p.refresh(cx)));
        }
        wait_ready(&mut cx, window, &panel);
        lists.push(ms(started.elapsed()));
        for _ in 0..3 {
            cx.run_until_parked();
            draw(&mut cx, window);
        }
        settles.push(ms(started.elapsed()));
        // Opening the first file (if it is collapsed) until its frame is drawn and settled.
        let first = cx.update(|cx| panel.read(cx).entries().first().map(|e| e.path.clone()));
        if let Some(first) = first {
            let started = Instant::now();
            cx.update(|cx| panel.update(cx, |p, cx| p.set_expanded(&first, true, cx)));
            for _ in 0..3 {
                cx.run_until_parked();
                draw(&mut cx, window);
            }
            expands.push(ms(started.elapsed()));
            cx.update(|cx| panel.update(cx, |p, cx| p.set_expanded(&first, false, cx)));
            cx.run_until_parked();
        }
    }
    // The UI thread's part alone: the list installed and one frame drawn, then the work that
    // follows (Kit's background preparation runs on this thread in a headless test).
    let settle = |cx: &mut HeadlessAppContext| {
        let started = Instant::now();
        for _ in 0..3 {
            cx.run_until_parked();
            draw(cx, window);
        }
        ms(started.elapsed())
    };
    let list = w.backend.diff_list(&request).unwrap();
    let started = Instant::now();
    cx.update(|cx| panel.update(cx, |p, cx| p.show_list(Scope::WorkingTree, list, cx)));
    draw(&mut cx, window);
    let install = ms(started.elapsed());
    let prepare = settle(&mut cx);
    // What Kit was given before CP8.8: every file's hunks (here: all opened at once from the
    // whole patch, so Kit prepares them all).
    let data = w.backend.diff(&request).unwrap();
    let started = Instant::now();
    cx.update(|cx| {
        panel.update(cx, |p, cx| {
            p.show_data(Scope::WorkingTree, data, cx);
            let all: Vec<String> = p.entries().iter().map(|e| e.path.clone()).collect();
            let all: Vec<&str> = all.iter().map(String::as_str).collect();
            p.show_open(&all, cx);
        })
    });
    draw(&mut cx, window);
    let all_install = ms(started.elapsed());
    let all_prepare = settle(&mut cx);
    let files = cx.update(|cx| panel.read(cx).entries().len());
    println!(
        "diff-open: {name}: {files} files; whole patch read {:.0} ms, list read {:.0} ms; list shown {:.0} ms; settled {:.0} ms; \
         first file opened {:.0} ms (medians of 5); UI thread: list installed and first frame {install:.0} ms, then {prepare:.0} ms; \
         every file given to Kit (as before): {all_install:.0} ms, then {all_prepare:.0} ms",
        median(reads),
        median(list_reads),
        median(lists),
        median(settles),
        if expands.is_empty() {
            0.
        } else {
            median(expands)
        },
    );
    drop(workspace);
    drop(panel);
    drop(model);
    drop(cx);
    drop(w);
}

fn wait_ready(
    cx: &mut HeadlessAppContext,
    window: gpui_kit::AnyWindowHandle,
    panel: &Entity<DiffPanel>,
) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        cx.run_until_parked();
        draw(cx, window);
        if cx.update(|cx| panel.read(cx).phase() == &Phase::Ready) {
            return;
        }
        assert!(Instant::now() < deadline, "the diff did not load");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// What the header asks of git, on a folder with thousands of new files (CP12.6): `git status`
/// naming only the new folder and naming every file, then the whole read (`git_state`).
#[core::prelude::v1::test]
#[ignore = "timings: run with --ignored --nocapture"]
fn header_git_timings() {
    for count in [0, 1_000, 5_000, 20_000] {
        let dir = athena_testdir::tempdir().unwrap();
        readme(dir.path());
        for n in 0..count {
            let folder = dir.path().join(format!("new/part{}", n / 200));
            if n % 200 == 0 {
                std::fs::create_dir_all(&folder).unwrap();
            }
            std::fs::write(folder.join(format!("file{n:05}.rs")), text(40, "new")).unwrap();
        }
        let time = |read: &dyn Fn()| {
            read();
            let runs = (0..5).map(|_| {
                let started = Instant::now();
                read();
                ms(started.elapsed())
            });
            median(runs.collect())
        };
        let status = |mode: &'static str| {
            time(&|| git(dir.path(), &["status", "--porcelain=v2", "--branch", mode, "-z"]))
        };
        let (folders, files) = (status("--untracked-files=normal"), status("--untracked-files=all"));
        let folder = dir.path().display().to_string();
        let whole = time(&|| {
            crate::model::backend::git_state(&folder);
        });
        println!(
            "header-git: {count} new files: status by folder {folders:.0} ms, every file {files:.0} ms; \
             the header's whole read {whole:.0} ms (medians of 5)"
        );
    }
}

#[core::prelude::v1::test]
#[ignore = "timings: run with --ignored --nocapture"]
fn diff_open_timings() {
    let a = athena_testdir::tempdir().unwrap();
    readme(a.path());
    measure("one README, +100 lines", a.path());
    let b = athena_testdir::tempdir().unwrap();
    readme_with_attachments(b.path());
    measure("one README, +100, 31 untracked attachments", b.path());
    let c = athena_testdir::tempdir().unwrap();
    two_hundred(c.path());
    measure("200 files, +20 -5 each", c.path());
    // This repository as it is (read only: a large real tree).
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let here = here.canonicalize().unwrap();
    let here = std::path::PathBuf::from(
        here.to_string_lossy()
            .trim_start_matches(r"\?\")
            .to_string(),
    );
    measure("this repository", &here);
}
