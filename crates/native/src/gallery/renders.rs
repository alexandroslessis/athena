//! Pictures for a looker (CP12.14): every screen as the app draws it, in both themes, at three
//! window widths, at text sizes 12, 14 and 18, at 100% and 150% display scale, and every gallery
//! state at those sizes and scales. Not baselines: nothing is compared, nothing is committed.
//! `scripts/native/renders.ps1` runs it; everything lands in `<target>/renders/`:
//!
//! - `base/<screen>--<theme>.png`: the screen at 1280 x 800, text 14, 100%. Look here first.
//! - `sheets/<screen>--<theme>--s<scale>.png`: the screen at half size, the three widths left to
//!   right (640, 1280, 1920), the three text sizes top to bottom (12, 14, 18).
//! - `all/<screen>/<theme>-w<width>-t<text>-s<scale>.png`: each of those alone, full size.
//! - `stories/<story>--<theme>--t<text>-s<scale>.png`: a story's states, left to right and then
//!   in the next row.
//! - `findings.txt` (joined by the script): per screen what is cut off and what is out of line by 1 to 4 px
//!   ([`crate::dev::align`]); per story state the same.
//! - `index.txt`: what there is.
//!
//! Text "14" is the app's defaults (code 13); 12 and 18 set the interface, chat and code text to
//! that. The window stays the given logical size at 150%: the picture is half again as large.
//! `RENDERS_ONLY=<substring>` renders only the screens and stories whose name holds it,
//! `RENDERS_PART=screens` or `stories` only that half, `findings` only `findings.txt` (no
//! pictures; a few minutes less). `RENDERS_SHARD=<i>/<n>` renders every
//! n-th from the i-th: the script runs n processes at once and joins what they write
//! (`index-<i>.txt`, `findings-<i>.tsv`).
//!
//! No t3code source: a developer tool. What each screen copies is in that screen's own module.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    mpsc::{self, SyncSender},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, HeadlessAppContext, Window,
    component::Root, px, size, test::TestWindowExt as _,
};
use image::{Rgba, RgbaImage, imageops};

use super::snapshots::{crop, rendering_app};
use super::{Story, all, open_story_with};
use crate::design::toast;
use crate::dev::align;
use crate::model::fixture::{self, NOW_MS};
use crate::model::{AppModel, FixtureBackend};
use crate::palette::Mode;
use crate::panel::Tab;
use crate::settings::Section;
use crate::testing::{Layout, draw};
use crate::theme::ThemeChoice;
use crate::thread::OpenFileInPanel;
use crate::thread::composer::Menu;
use crate::thread::composer::data::QueuedItem;
use crate::thread::data::HistoryItem;
use crate::thread::recording::Recording;
use crate::ui_state::{TextPrefs, UiState};
use crate::workspace::Workspace;

const THEMES: [ThemeChoice; 2] = [ThemeChoice::T3Light, ThemeChoice::T3Dark];
const SIZES: [(f32, f32); 3] = [(640., 640.), (1280., 800.), (1920., 1032.)];
const TEXTS: [u32; 3] = [12, 14, 18];
const SCALES: [f32; 2] = [1., 1.5];
const GAP: u32 = 6;
const GAP_COLOR: Rgba<u8> = Rgba([255, 0, 255, 255]);

/// What the app is started over.
#[derive(Clone, Copy, PartialEq)]
enum Base {
    /// The fixture's projects and threads.
    Fixture,
    /// No project and no thread.
    Empty,
    /// The first run: no endpoint either.
    FirstRun,
    /// The data is still being read.
    Starting,
    /// The data would not open.
    Failed,
    /// One project with forty threads.
    Many,
}

struct Rig<'a> {
    cx: &'a mut HeadlessAppContext,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    backend: Arc<FixtureBackend>,
}

impl Rig<'_> {
    fn settle(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            draw(self.cx, self.window);
        }
    }

    fn with(&mut self, f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)) {
        let workspace = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                workspace.update(cx, |w, cx| f(w, window, cx));
            })
            .expect("update the workspace");
        self.settle();
    }

    fn open(&mut self, thread: &str) {
        self.with(|w, _, cx| {
            w.model().clone().update(cx, |m, cx| m.open(thread, cx));
        });
        self.with(|w, window, cx| w.focus(window, cx));
    }

    /// Writes `text` in the message box and puts the keyboard there.
    fn write(&mut self, text: &str) {
        self.with(|w, window, cx| {
            let composer = w.composer_view().expect("a composer").clone();
            composer.update(cx, |c, cx| {
                c.focus_input(window, cx);
                c.set_text(text, window, cx);
            });
        });
    }

    fn menu(&mut self, menu: Menu) {
        self.with(|w, window, cx| {
            let composer = w.composer_view().expect("a composer").clone();
            composer.update(cx, |c, cx| c.toggle_menu(menu, window, cx));
        });
    }

    fn submit(&mut self, text: &str) {
        self.write(text);
        self.with(|w, window, cx| {
            let composer = w.composer_view().expect("a composer").clone();
            composer.update(cx, |c, cx| c.submit(false, window, cx));
        });
    }

    /// The recorded turn in an empty thread "t1", `events` of it played.
    fn turn(&mut self, events: usize) {
        self.backend.set_history("t1", Vec::new());
        self.backend.replay_by_hand(Recording::fixture());
        self.open("t1");
        self.submit("Read notes.md and sketch the fix, with a table of the timings.");
        self.backend.play("t1", events);
        self.settle();
    }

    fn settings(&mut self, section: Section) {
        self.with(|w, window, cx| w.open_settings(Some(section), window, cx));
        self.settle();
    }
}

struct Screen {
    name: String,
    base: Base,
    setup: Box<dyn Fn(&mut Rig)>,
}

fn screen(name: &str, base: Base, setup: impl Fn(&mut Rig) + 'static) -> Screen {
    Screen {
        name: name.to_string(),
        base,
        setup: Box::new(setup),
    }
}

/// A history with a message far longer than the lane and a reply with long unbroken things.
fn long_history() -> Vec<HistoryItem> {
    let url = "https://example.com/a/very/long/path/that/has/no/place/to/break/anywhere/at/all/in/it/report-2026-12-29-final.html";
    vec![
        HistoryItem::User {
            text: format!("Look at {url} and tell me what is wrong with it. ").repeat(4),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 120_000,
            row: None,
            skills: Vec::new(),
        },
        HistoryItem::Assistant {
            text: format!(
                "# A heading that is long enough to need a second line in a narrow window\n\n\
                 {url}\n\n| Step | What it does | How long it takes on this machine |\n|---|---|---|\n\
                 | parse | reads every file of the project once | 1.2 s |\n\
                 | check | `crates/native/src/thread/composer/view.rs` | 14 min 3 s |\n\n\
                 ```rust\nfn a_function_with_a_very_long_name_and_many_arguments(first: usize, second: &str, third: Option<Vec<String>>) -> Result<(), String> {{ Ok(()) }}\n```\n\n\
                 1. One\n2. Two\n   - nested\n\n> A quoted line."
            ),
            at_ms: NOW_MS - 60_000,
        },
    ]
}

fn failed_history() -> Vec<HistoryItem> {
    vec![
        HistoryItem::User {
            text: "Summarise the changes of the last week.".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 60_000,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Failed {
            text: "Your request was not processed.".into(),
            kind: athena_llm::conversation::message::MessageErrorKind::Authentication,
            error: "401 Unauthorized: {\"error\":{\"message\":\"Incorrect API key provided\"}}"
                .into(),
        },
    ]
}

fn queued(id: &str, text: &str) -> QueuedItem {
    QueuedItem {
        id: id.into(),
        text: text.into(),
        skills: Vec::new(),
        shown: false,
        steer: false,
        can_steer: true,
    }
}

fn screens() -> Vec<Screen> {
    let mut list = vec![
        screen("start", Base::Fixture, |_| {}),
        screen("start-no-projects", Base::Empty, |_| {}),
        screen("welcome", Base::FirstRun, |_| {}),
        screen("app-starting", Base::Starting, |_| {}),
        screen("app-failed", Base::Failed, |_| {}),
        screen("thread", Base::Fixture, |r| r.open("t1")),
        screen("thread-long", Base::Fixture, |r| {
            r.backend.set_history("t1", long_history());
            r.open("t1");
        }),
        screen("thread-turn-thinking", Base::Fixture, |r| r.turn(3)),
        screen("thread-turn-running", Base::Fixture, |r| r.turn(24)),
        screen("thread-turn-done", Base::Fixture, |r| r.turn(1000)),
        screen("thread-turn-queued", Base::Fixture, |r| {
            r.turn(24);
            r.backend.set_controls("t1", {
                let mut c = FixtureBackend::default_controls();
                c.queue = vec![
                    queued("q1", "Then run the tests"),
                    queued("q2", "And update the changelog with what changed in the footer, in the words a user would use"),
                ];
                c
            });
            r.backend.emit(athena_core::CoreEvent::QueueChanged {
                session_id: "t1".into(),
            });
            r.settle();
        }),
        screen("thread-turn-failed", Base::Fixture, |r| {
            r.backend.set_history("t1", failed_history());
            r.open("t1");
        }),
        screen("thread-load-failed", Base::Fixture, |r| {
            r.backend.fail_history("t1", Some("database is locked (close the other program and try again)"));
            r.open("t1");
        }),
        screen("thread-empty", Base::Fixture, |r| {
            r.backend.set_history("t1", Vec::new());
            r.open("t1");
        }),
        screen("thread-ask-approval", Base::Fixture, |r| {
            r.turn(24);
            for event in super::composer::asks_for("approval-command") {
                r.backend.emit(event);
            }
            r.settle();
        }),
        screen("thread-ask-edit", Base::Fixture, |r| {
            r.turn(24);
            for event in super::composer::asks_for("approval-edit") {
                r.backend.emit(event);
            }
            r.settle();
        }),
        screen("thread-ask-choices", Base::Fixture, |r| {
            r.turn(24);
            for event in super::composer::asks_for("question-choices") {
                r.backend.emit(event);
            }
            r.settle();
        }),
        screen("thread-find", Base::Fixture, |r| {
            r.turn(1000);
            r.with(|w, window, cx| w.find_in_thread(window, cx));
        }),
        screen("details-card", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, _, cx| w.toggle_details(cx));
        }),
        screen("new-thread", Base::Fixture, |r| {
            r.with(|w, _, cx| {
                w.model().clone().update(cx, |m, cx| m.new_thread("prj_athena", cx));
            });
        }),
        screen("composer-long", Base::Fixture, |r| {
            r.open("t1");
            r.write(&"A long message that goes over several lines of the box, so that it grows. ".repeat(12));
        }),
        screen("composer-model-picker", Base::Fixture, |r| {
            r.open("t1");
            r.menu(Menu::Model);
        }),
        screen("composer-mode-menu", Base::Fixture, |r| {
            r.open("t1");
            r.menu(Menu::Mode);
        }),
        screen("composer-slash-menu", Base::Fixture, |r| {
            r.open("t1");
            r.write("/");
        }),
        screen("composer-at-menu", Base::Fixture, |r| {
            r.open("t1");
            r.write("");
            // Typed, not set: the list opens on an edit of the box.
            r.cx
                .update_window(r.window, |_, window, cx| window.input("Look at @", cx))
                .expect("type");
            r.cx.advance_clock(std::time::Duration::from_secs(1));
            r.settle();
        }),
        screen("palette", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, window, cx| w.open_palette(Mode::All, window, cx));
        }),
        screen("palette-no-match", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, window, cx| w.open_palette(Mode::All, window, cx));
            r.cx
                .update_window(r.window, |_, window, cx| window.input("zzzz", cx))
                .expect("type");
            r.cx.advance_clock(std::time::Duration::from_secs(1));
            r.settle();
        }),
        screen("panel-files", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, _, cx| w.toggle_panel_tab(Tab::Files, cx));
        }),
        screen("panel-file", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, window, cx| {
                w.toggle_panel_tab(Tab::Files, cx);
                let file = OpenFileInPanel {
                    path: "src/main.rs".into(),
                    line: Some(5),
                };
                w.right_panel().clone().update(cx, |p, cx| p.open_file(&file, window, cx));
            });
        }),
        screen("panel-finder", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, window, cx| w.open_finder(window, cx));
        }),
        screen("panel-subagents", Base::Fixture, |r| {
            r.turn(1000);
            r.with(|w, _, cx| w.list_subagents(cx));
        }),
        screen("toasts", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, _, cx| {
                let day = std::time::Duration::from_secs(86_400);
                w.push_toast(
                    toast::ToastSpec::new(toast::Kind::Success, "Review finished: memory updated").ttl(day),
                    cx,
                );
                w.push_toast(
                    toast::ToastSpec::new(toast::Kind::Error, "The queued message could not be sent")
                        .description("429: rate limit reached for this key. Wait a minute, or pick another model.")
                        .action("Open thread")
                        .ttl(day),
                    cx,
                );
            });
        }),
        screen("sidebar-many", Base::Many, |_| {}),
        screen("sidebar-delete-question", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, _, cx| {
                w.sidebar_view().clone().update(cx, |s, cx| s.request_delete("t4", cx));
            });
        }),
        screen("sidebar-project-dialog", Base::Fixture, |r| {
            r.open("t1");
            r.with(|w, window, cx| {
                w.sidebar_view()
                    .clone()
                    .update(cx, |s, cx| s.open_edit_project("prj_athena", window, cx));
            });
        }),
    ];
    for section in Section::ALL {
        let name = format!("settings-{}", format!("{section:?}").to_lowercase());
        list.push(screen(&name, Base::Fixture, move |r| {
            r.open("t1");
            r.settings(section);
        }));
    }
    list
}

/// A window of `size` with the app drawn over the screen's base, set up, at `scale`.
fn render_screen(
    cx: &mut HeadlessAppContext,
    screen: &Screen,
    theme: ThemeChoice,
    (width, height): (f32, f32),
    text: u32,
    scale: f32,
    pictures: bool,
) -> (RgbaImage, Layout) {
    let prefs = match text {
        14 => TextPrefs::default(),
        _ => TextPrefs {
            ui: text,
            chat: text,
            code: text,
            density: TextPrefs::default().density,
        },
    };
    prefs.apply();
    cx.update(|cx| {
        crate::theme::apply_theme(theme, cx);
        crate::keymap::bind_all(cx);
    });
    let snapshot = match screen.base {
        Base::Empty | Base::FirstRun => fixture::empty(),
        Base::Many => fixture::many(40),
        _ => fixture::snapshot(),
    };
    let backend = FixtureBackend::new(snapshot.clone());
    if screen.base == Base::FirstRun {
        backend.settings_fixture().without_endpoints();
    }
    let base = screen.base;
    let shared = Arc::clone(&backend);
    let mut made = None;
    let window: AnyWindowHandle = cx
        .open_window(size(px(width), px(height)), |window, cx| {
            let model = cx.new(|cx| match base {
                Base::Starting => AppModel::starting(),
                Base::Failed => {
                    let mut model = AppModel::starting();
                    model.fail(
                        "sessions.db could not be opened: the database disk image is malformed"
                            .into(),
                        cx,
                    );
                    model
                }
                _ => AppModel::with_snapshot(shared as _, snapshot, cx).with_clock(|| NOW_MS),
            });
            let state = UiState {
                text: prefs,
                ..UiState::default()
            };
            let workspace =
                cx.new(|cx| Workspace::with_model(state, None, model, window, cx));
            if base != Base::FirstRun {
                workspace.update(cx, |w, _| w.skip_welcome());
            }
            if base == Base::Starting {
                workspace.update(cx, |w, cx| w.say_starting(cx));
            }
            if base == Base::Failed {
                workspace.update(cx, |w, _| {
                    w.name_data_folder(r"C:\Users\you\AppData\Roaming\athena".into())
                });
            }
            made = Some(workspace.clone());
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .expect("open a window")
        .into();
    let mut rig = Rig {
        cx,
        window,
        workspace: made.expect("the workspace"),
        backend,
    };
    rig.settle();
    (screen.setup)(&mut rig);
    rig.cx
        .update_window(window, |_, window, _| window.set_scale_factor(scale))
        .expect("scale the window");
    rig.settle();
    let (image, frame) = rig
        .cx
        .update_window(window, |_, window, _| {
            let image = pictures.then(|| window.render_to_image());
            (image, Layout::of(window))
        })
        .expect("read the window");
    let image = image.map_or_else(|| RgbaImage::new(2, 2), |i| i.expect("render off-screen"));
    let bounds = gpui_kit::Bounds {
        origin: Default::default(),
        size: size(px(width), px(height)),
    };
    let image = crop(&image, bounds, scale);
    rig.cx
        .update_window(window, |_, window, _| window.remove_window())
        .expect("close the window");
    rig.cx.run_until_parked();
    TextPrefs::default().apply();
    (image, frame)
}

/// Writes PNGs on threads of their own: a debug build spends more on the files than on the
/// drawing.
struct Writers {
    send: Option<SyncSender<(PathBuf, RgbaImage)>>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Writers {
    fn new(processes: usize) -> Self {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let count = (cores / processes).clamp(2, 12);
        let (send, take) = mpsc::sync_channel::<(PathBuf, RgbaImage)>(count * 2);
        let take = Arc::new(std::sync::Mutex::new(take));
        let threads = (0..count)
            .map(|_| {
                let take = take.clone();
                std::thread::spawn(move || {
                    loop {
                        let next = take.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok((path, image)) = next else { break };
                        save(&path, &image);
                    }
                })
            })
            .collect();
        Self {
            send: Some(send),
            threads,
        }
    }

    fn write(&self, path: PathBuf, image: RgbaImage) {
        self.send
            .as_ref()
            .expect("open")
            .send((path, image))
            .expect("a writer");
    }

    fn finish(mut self) {
        self.send = None;
        for thread in self.threads.drain(..) {
            thread.join().expect("a writer");
        }
    }
}

fn save(path: &Path, image: &RgbaImage) {
    use image::ImageEncoder as _;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("create the folder");
    let file = std::io::BufWriter::new(std::fs::File::create(path).expect("create the picture"));
    PngEncoder::new_with_quality(file, CompressionType::Fast, FilterType::Sub)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("write the picture");
}

/// `rows` of pictures as one, [`GAP`] apart, at the top left of their cells.
fn sheet(rows: &[Vec<RgbaImage>]) -> RgbaImage {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<u32> = (0..columns)
        .map(|c| rows.iter().filter_map(|r| r.get(c)).map(RgbaImage::width).max().unwrap_or(0))
        .collect();
    let heights: Vec<u32> = rows
        .iter()
        .map(|r| r.iter().map(RgbaImage::height).max().unwrap_or(0))
        .collect();
    let width = widths.iter().sum::<u32>() + GAP * (columns as u32).saturating_sub(1);
    let height = heights.iter().sum::<u32>() + GAP * (rows.len() as u32).saturating_sub(1);
    let mut all = RgbaImage::from_pixel(width.max(1), height.max(1), GAP_COLOR);
    let mut y = 0;
    for (row, h) in rows.iter().zip(&heights) {
        let mut x = 0;
        for (picture, w) in row.iter().zip(&widths) {
            imageops::replace(&mut all, picture, i64::from(x), i64::from(y));
            x += w + GAP;
        }
        y += h + GAP;
    }
    all
}

/// What is wrong in a frame: labels wider than their element, and what is out of line.
fn findings(frame: &Layout) -> Vec<String> {
    let dump = frame.dump();
    let mut found: BTreeSet<String> = dump
        .entries
        .iter()
        .filter(|e| {
            // The dump has the width of the text on one line: a box two lines high wraps it,
            // which is not a cut.
            e.visible
                && e.bounds.size.height < px(31.)
                && e.text_width
                    .is_some_and(|needed| needed > e.bounds.size.width + px(0.75))
        })
        .map(|e| {
            format!(
                "cut: {} ({:?}, needs {:.0}, has {:.0})",
                e.name(),
                e.text.as_deref().unwrap_or_default(),
                e.text_width.unwrap_or_default().as_f32(),
                e.bounds.size.width.as_f32()
            )
        })
        .collect();
    let mut keys = BTreeSet::new();
    for finding in align::findings(dump) {
        if keys.insert(finding.key()) {
            found.insert(finding.line());
        }
    }
    found.into_iter().collect()
}

/// Findings with the places they were seen: the same one reads once.
#[derive(Default)]
struct Report(BTreeMap<String, BTreeSet<String>>);

impl Report {
    fn add(&mut self, place: &str, frame: &Layout) {
        for line in findings(frame) {
            self.0.entry(line).or_default().insert(place.to_string());
        }
    }

    /// One `finding<TAB>place` line each.
    fn tsv(&self) -> String {
        self.0
            .iter()
            .flat_map(|(line, places)| places.iter().map(move |place| format!("{line}\t{place}\n")))
            .collect()
    }
}

fn root() -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary's path");
    let target = exe
        .ancestors()
        .nth(3)
        .expect("the test binary lives under <target>/<profile>/deps");
    target.join("renders")
}

fn progress(name: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "render: {name}");
}

#[core::prelude::v1::test]
#[ignore = "writes pictures to look at (scripts/native/renders.ps1); takes many minutes"]
fn renders_for_review() {
    let out = root();
    let only = std::env::var("RENDERS_ONLY").unwrap_or_default();
    let part = std::env::var("RENDERS_PART").unwrap_or_default();
    let (shard, shards) = std::env::var("RENDERS_SHARD")
        .ok()
        .and_then(|v| {
            let (i, n) = v.split_once('/')?;
            Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?.max(1)))
        })
        .unwrap_or((0, 1));
    let mut cx = rendering_app();
    let writers = Writers::new(shards);
    let mut report = Report::default();
    let (mut pictures, mut sheets, mut story_sheets, mut story_states) = (0, 0, 0, 0);
    let mut names = Vec::new();
    // Only what is wrong: the dark theme at 100%, nothing drawn to a file.
    let pictures_wanted = part != "findings";
    let scales: &[f32] = if pictures_wanted { &SCALES } else { &[1.] };
    let themes: &[ThemeChoice] = match pictures_wanted {
        true => &THEMES,
        false => &[ThemeChoice::T3Dark],
    };

    if part != "stories" {
        let wanted = screens();
        let wanted = wanted.iter().filter(|s| s.name.contains(&only));
        for screen in wanted.skip(shard).step_by(shards) {
            progress(&screen.name);
            names.push(screen.name.clone());
            for &theme in themes {
                for &scale in scales {
                    let percent = (scale * 100.) as u32;
                    let mut rows = Vec::new();
                    for text in TEXTS {
                        let mut row = Vec::new();
                        for window in SIZES {
                            let (image, frame) = render_screen(
                                &mut cx,
                                screen,
                                theme,
                                window,
                                text,
                                scale,
                                pictures_wanted,
                            );
                            let id = format!(
                                "{}-w{}-t{text}-s{percent}",
                                theme.slug(),
                                window.0
                            );
                            if theme == ThemeChoice::T3Dark && scale == 1. {
                                report.add(
                                    &format!("{} w{} t{text}", screen.name, window.0),
                                    &frame,
                                );
                            }
                            if !pictures_wanted {
                                continue;
                            }
                            row.push(imageops::thumbnail(
                                &image,
                                image.width() / 2,
                                image.height() / 2,
                            ));
                            if window.0 == 1280. && text == 14 && scale == 1. {
                                writers.write(
                                    out.join("base").join(format!(
                                        "{}--{}.png",
                                        screen.name,
                                        theme.slug()
                                    )),
                                    image.clone(),
                                );
                            }
                            writers.write(
                                out.join("all").join(&screen.name).join(format!("{id}.png")),
                                image,
                            );
                            pictures += 1;
                        }
                        rows.push(row);
                    }
                    if !pictures_wanted {
                        continue;
                    }
                    writers.write(
                        out.join("sheets").join(format!(
                            "{}--{}--s{percent}.png",
                            screen.name,
                            theme.slug()
                        )),
                        sheet(&rows),
                    );
                    sheets += 1;
                }
            }
        }
    }

    if part != "screens" {
        let wanted = all().iter().filter(|s| s.name.contains(&only));
        for story in wanted.skip(shard).step_by(shards) {
            progress(story.name);
            story_states += story.states.len();
            for &theme in themes {
                for (text, scale) in [(14, 1.), (12, 1.), (18, 1.), (14, 1.5)] {
                    if !pictures_wanted && scale != 1. {
                        continue;
                    }
                    let percent = (scale * 100.) as u32;
                    let pictures_of_story = render_story(
                        &mut cx,
                        story,
                        theme,
                        text,
                        scale,
                        &mut report,
                        pictures_wanted,
                    );
                    if !pictures_wanted {
                        continue;
                    }
                    pictures += pictures_of_story.len();
                    writers.write(
                        out.join("stories").join(format!(
                            "{}--{}--t{text}-s{percent}.png",
                            story.name,
                            theme.slug()
                        )),
                        sheet(&wrap(pictures_of_story, 2400)),
                    );
                    story_sheets += 1;
                }
            }
        }
    }
    writers.finish();

    std::fs::create_dir_all(&out).expect("create the output folder");
    std::fs::write(out.join(format!("findings-{shard}.tsv")), report.tsv())
        .expect("write the findings");
    std::fs::write(
        out.join(format!("index-{shard}.txt")),
        format!(
            "counts {pictures} {} {sheets} {story_states} {story_sheets}\n{}\n",
            names.len(),
            names.join("\n")
        ),
    )
    .expect("write the index");
    progress(&format!(
        "{pictures} renders, {sheets} screen sheets, {story_sheets} story sheets in {}",
        out.display()
    ));
}

/// Pictures in rows no wider than `width` (one wider picture has a row of its own).
fn wrap(pictures: Vec<RgbaImage>, width: u32) -> Vec<Vec<RgbaImage>> {
    let mut rows: Vec<Vec<RgbaImage>> = Vec::new();
    let mut used = 0;
    for picture in pictures {
        if rows.is_empty() || used + GAP + picture.width() > width {
            used = picture.width();
            rows.push(vec![picture]);
        } else {
            used += GAP + picture.width();
            rows.last_mut().expect("a row").push(picture);
        }
    }
    rows
}

/// Every state of `story`, each cropped to the story's element.
fn render_story(
    cx: &mut HeadlessAppContext,
    story: &'static Story,
    theme: ThemeChoice,
    text: u32,
    scale: f32,
    report: &mut Report,
    pictures: bool,
) -> Vec<RgbaImage> {
    let prefs = match text {
        14 => TextPrefs::default(),
        _ => TextPrefs {
            ui: text,
            chat: text,
            code: text,
            density: TextPrefs::default().density,
        },
    };
    (0..story.states.len())
        .map(|state| {
            let window = open_story_with(cx, story, state, theme, prefs);
            cx.update_window(window, |_, window, _| window.set_scale_factor(scale))
                .expect("scale the story window");
            for _ in 0..2 {
                cx.run_until_parked();
                draw(cx, window);
            }
            let (image, frame) = cx
                .update_window(window, |_, window, _| {
                    let image = pictures.then(|| window.render_to_image());
                    (image, Layout::of(window))
                })
                .expect("read the story window");
            if theme == ThemeChoice::T3Dark && scale == 1. {
                report.add(
                    &format!("story {} / {} t{text}", story.name, story.states[state].name),
                    &frame,
                );
            }
            cx.update_window(window, |_, window, _| window.remove_window())
                .expect("close the story window");
            cx.run_until_parked();
            TextPrefs::default().apply();
            match image {
                Some(image) => crop(
                    &image.expect("render the story off-screen"),
                    frame.bounds("story"),
                    scale,
                ),
                None => RgbaImage::new(2, 2),
            }
        })
        .collect()
}
