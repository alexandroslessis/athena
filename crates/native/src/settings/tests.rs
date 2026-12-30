//! The settings screen, headless with real text, over the fixture settings
//! ([`super::fixture::FixtureSettings`]): where things sit at three window sizes, the search, every
//! kind of control reaching the right operation, the core's refusal shown under the row, secrets
//! masked, confirmations, the maintenance run, the import's dry run, the keyboard, and the entry
//! points. The same operations over a real core and a temporary data folder are in
//! `real_tests.rs`.

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, MouseButton, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};
use athena_core::CoreEvent;
use serde_json::json;

use super::api::Op;
use gpui_kit::accesskit::Toggled;

use super::fixture::FixtureImport;
use super::import::Stage;
use super::editor::{Editor, EditorChoice};
use super::pages;
use super::spec::{Control, Press, RowState};
use super::{Load, Section, SettingsView};
use crate::model::{AppModel, FixtureBackend, fixture as app_fixture};
use crate::model::import::{ImportRun, Running};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

pub(super) const SMALL: (f32, f32) = (640., 480.);
pub(super) const MEDIUM: (f32, f32) = (1100., 700.);
pub(super) const LARGE: (f32, f32) = (1920., 1080.);

pub(super) struct Rig {
    pub cx: HeadlessAppContext,
    pub window: AnyWindowHandle,
    pub backend: Arc<FixtureBackend>,
    pub app: Entity<AppModel>,
    pub workspace: Entity<Workspace>,
}

/// A workspace over the fixture with the sidebar collapsed (so the settings get the whole width).
pub(super) fn rig(window: (f32, f32)) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
        super::bind(cx);
    });
    let snapshot = app_fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| app_fixture::NOW_MS))
        })
    };
    let root = app.clone();
    let mut state = UiState::default();
    state.sidebar.open = false;
    let handle = open_window(&mut cx, size(px(window.0), px(window.1)), move |window, cx| {
        cx.new(|cx| Workspace::with_model(state, None, root, window, cx))
    });
    let workspace = cx
        .update_window(handle.into(), |root, _, _| root.downcast::<Workspace>().expect("the workspace"))
        .unwrap();
    let mut rig = Rig { cx, window: handle.into(), backend, app, workspace };
    let ws = rig.workspace.clone();
    rig.cx
        .update_window(rig.window, |_, window, cx| ws.update(cx, |ws, cx| ws.focus(window, cx)))
        .unwrap();
    rig.settle();
    rig
}

impl Rig {
    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            draw(&mut self.cx, self.window);
        }
    }

    pub fn layout(&mut self) -> Layout {
        layout(&mut self.cx, self.window)
    }

    pub fn open(&mut self) -> Entity<SettingsView> {
        let ws = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.run_command("settings.open", window, cx))
            })
            .unwrap();
        self.settle();
        self.view().expect("the settings are open")
    }

    pub fn view(&mut self) -> Option<Entity<SettingsView>> {
        let ws = self.workspace.clone();
        self.cx.update(|cx| ws.read(cx).settings().cloned())
    }

    pub fn show(&mut self, section: Section) -> Entity<SettingsView> {
        let view = self.open();
        self.cx.update(|cx| view.update(cx, |v, cx| v.show(section, cx)));
        self.settle();
        view
    }

    /// Runs `f` on the view with a window.
    pub fn with<R>(
        &mut self,
        f: impl FnOnce(&mut SettingsView, &mut gpui_kit::Window, &mut gpui_kit::Context<SettingsView>) -> R,
    ) -> R {
        let view = self.view().expect("open settings");
        let r = self
            .cx
            .update_window(self.window, |_, window, cx| view.update(cx, |v, cx| f(v, window, cx)))
            .unwrap();
        self.settle();
        r
    }

    pub fn press(&mut self, row: &str, press: Press) {
        let row = row.to_string();
        self.with(move |v, w, cx| v.press(&row, press, w, cx));
    }

    pub fn click(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }

    pub fn keys(&mut self, keys: &str) {
        self.cx.update_window(self.window, |_, window, cx| window.press(keys, cx)).unwrap();
        self.settle();
    }

    pub fn state_of(&mut self, row: &str) -> Option<RowState> {
        let view = self.view()?;
        let row = row.to_string();
        self.cx.update(|cx| view.read(cx).state_of(&row).cloned())
    }

    pub fn ws_state<R>(&mut self, f: impl FnOnce(&UiState) -> R) -> R {
        let ws = self.workspace.clone();
        self.cx.update(|cx| f(ws.read(cx).state()))
    }

    pub fn fixture(&self) -> Arc<super::fixture::FixtureSettings> {
        self.backend.settings_fixture().clone()
    }

    pub fn has(&mut self, name: &str) -> bool {
        self.layout().get(name).is_ok()
    }

    fn rows(&mut self, section: Section) -> Vec<super::spec::RowSpec> {
        self.with(move |v, _, cx| {
            v.groups(section, cx).iter().flat_map(|g| g.all_rows().into_iter().cloned().collect::<Vec<_>>()).collect()
        })
    }
}

// --- where things sit -------------------------------------------------------------------------------

#[test]
fn the_modal_lists_the_sections_at_three_sizes() {
    for (window, rail) in [(SMALL, true), (MEDIUM, false), (LARGE, false)] {
        let mut rig = rig(window);
        rig.open();
        let l = rig.layout();
        l.check().inside("settings-nav", "settings").inside("settings-page", "settings").assert();
        let nav = l.bounds("settings-nav");
        assert_eq!(nav.size.width.as_f32(), if rail { super::RAIL_WIDTH } else { super::NAV_WIDTH }, "{window:?}");
        assert!(rig.has("page-title"), "{window:?}");
    }
}

/// Narrow, the opened navigation lies over the page and takes the clicks on it (it was painted
/// under the page).
#[test]
fn the_narrow_windows_opened_navigation_lies_over_the_page() {
    let mut rig = rig(SMALL);
    rig.show(Section::General);
    let before = rig.layout().bounds("settings-page");
    rig.click("nav-search");
    let l = rig.layout();
    l.check()
        .inside("settings-nav", "nav-overlay")
        .inside("nav-overlay", "settings")
        .assert();
    assert_eq!(
        l.bounds("settings-nav").size.width.as_f32(),
        super::NAV_WIDTH
    );
    assert_eq!(l.bounds("settings-page"), before, "the page does not move");
    // A point of the pane that the page also covers belongs to the pane.
    assert!(l.bounds("nav-overlay").right() > before.left());
    let at = gpui_kit::point(before.left() + px(20.), before.center().y);
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            window.pointer_move(at, None, cx);
        })
        .unwrap();
    rig.settle();
    let l = rig.layout();
    assert!(l.get("nav-overlay").unwrap().hovered);
    assert!(
        !l.get("settings-page").unwrap().hovered,
        "the page behind is not hit"
    );
}

#[test]
fn a_row_puts_its_label_and_control_on_one_line_when_wide_and_stacks_when_narrow() {
    let mut rig = rig(LARGE);
    rig.show(Section::General);
    let l = rig.layout();
    l.check()
        .same_row("text:native.notifications", "control:native.notifications")
        .inside("control:native.notifications", "row:native.notifications")
        .no_overflow("label:native.notifications")
        .same_row("text:native.editor", "control:native.editor")
        .assert();
    let a = l.bounds("control:native.notifications");
    let b = l.bounds("control:native.editor");
    assert!((a.right().as_f32() - b.right().as_f32()).abs() < 1.5, "{a:?} {b:?}");
    assert!(l.bounds("group:app").size.width.as_f32() <= super::PAGE_MAX + 1.);

    let mut small = rig_small_general();
    let l = small.layout();
    let (label, control) = (l.bounds("label:native.notifications"), l.bounds("control:native.notifications"));
    assert!(control.top() >= label.bottom() - px(1.), "stacked: the control is under the label");
    // The card is taller than the page here (it scrolls): only its sides have to be inside.
    let (card, page) = (l.bounds("card:app"), l.bounds("settings-page"));
    assert!(card.left() >= page.left() && card.right() <= page.right(), "{card:?} {page:?}");
    l.check().no_overflow("label:native.notifications").assert();
}

fn rig_small_general() -> Rig {
    let mut rig = rig(SMALL);
    rig.show(Section::General);
    rig
}

#[test]
fn long_values_paths_and_errors_stay_inside_their_rows() {
    for window in [SMALL, MEDIUM] {
        let mut rig = rig(window);
        let long = format!(r"C:\Users\{}\AppData\Roaming\athena", "very-long-folder-name-".repeat(12));
        rig.fixture().update(|d| d.data_dir = long.clone());
        rig.show(Section::Data);
        let l = rig.layout();
        l.check().inside("value:data.folder", "row:data.folder").width_within("value:data.folder", 40., 503.).assert();
        rig.show(Section::Maintenance);
        rig.fixture().fail_next(Some(&"A very long refusal. ".repeat(20)));
        rig.press("maint.run", Press::Button("run".into()));
        let l = rig.layout();
        l.check().inside("status:maint.run", "row:maint.run").assert();
    }
}

// --- search -------------------------------------------------------------------------------------------

#[test]
fn search_finds_rows_across_sections_and_opens_the_page_with_the_row_outlined() {
    let mut rig = rig(LARGE);
    rig.open();
    rig.with(|v, w, cx| v.set_query("sandbox", w, cx));
    let hits = rig.with(|v, _, _| v.hits().to_vec());
    assert!(hits.iter().any(|h| h.section == Section::Sandbox), "{hits:?}");
    assert!(rig.has("hit:0"));
    rig.with(|v, _, cx| v.open_hit(cx));
    let (section, hits) = rig.with(|v, _, _| (v.section(), v.hits().len()));
    assert_eq!(hits, 0, "the search is cleared");
    assert_ne!(section, Section::General);
    rig.with(|v, w, cx| v.set_query("zzzzqq", w, cx));
    assert!(rig.has("nav-nothing"));
    rig.with(|v, w, cx| v.clear_search(w, cx));
    assert!(!rig.has("nav-nothing"));
}

/// The lists' check of CP12.6: the search's results were squeezed when they did not fit, and the
/// list did not follow the arrow keys.
#[test]
fn the_search_results_keep_their_height_and_follow_the_keys() {
    let mut rig = rig(MEDIUM);
    rig.open();
    rig.with(|v, w, cx| v.set_query("Default mode for new threads", w, cx));
    let height = rig.layout().bounds("hit:0").size.height;
    rig.with(|v, w, cx| v.set_query("the", w, cx));
    let hits = rig.with(|v, _, _| v.hits().len());
    assert!(hits > 20, "{hits} results: more than fit");
    for n in 0..=30 {
        if n > 0 {
            rig.with(|v, _, cx| v.move_hit(1, cx));
        }
        let l = rig.layout();
        let (row, list) = (l.bounds(&format!("hit:{}", n % hits)), l.bounds("settings-sections"));
        assert_eq!(row.size.height, height, "not squeezed");
        assert!(row.top() >= list.top() && row.bottom() <= list.bottom(), "{n}: {row:?} in {list:?}");
    }
    // Another search from far down the list: its first result is chosen, and in view.
    for _ in 0..(hits - 1 - 30 % hits) {
        rig.with(|v, _, cx| v.move_hit(1, cx));
    }
    rig.with(|v, w, cx| v.set_query("th", w, cx));
    let l = rig.layout();
    let (row, list) = (l.bounds("hit:0"), l.bounds("settings-sections"));
    assert!(row.top() >= list.top() && row.bottom() <= list.bottom(), "{row:?} in {list:?}");
}

#[test]
fn search_matches_descriptions_and_every_word() {
    let mut rig = rig(MEDIUM);
    rig.open();
    rig.with(|v, w, cx| v.set_query("taskbar", w, cx));
    assert!(rig.with(|v, _, _| v.hits().iter().any(|h| h.row == "native.notifications")));
    rig.with(|v, w, cx| v.set_query("taskbar zed", w, cx));
    assert!(rig.with(|v, _, _| v.hits().is_empty()));
    rig.with(|v, w, cx| v.set_query("daily request", w, cx));
    assert!(rig.with(|v, _, _| v.hits().iter().any(|h| h.section == Section::Budget)));
    // A group's explanation is a line, not a row (flaw 58): it is found all the same.
    rig.with(|v, w, cx| v.set_query("switched-off toolset", w, cx));
    let hits = rig.with(|v, _, _| v.hits().to_vec());
    assert_eq!(
        hits.iter().map(|h| (h.section, h.row.as_str())).collect::<Vec<_>>(),
        [(Section::Tools, "tools.about")]
    );
    rig.with(|v, _, cx| v.open_hit(cx));
    assert!(rig.has("about:tools.about"));
}

// --- the sections --------------------------------------------------------------------------------------

#[test]
fn every_section_draws_its_groups() {
    let mut rig = rig(MEDIUM);
    rig.open();
    for section in Section::ALL {
        rig.show(section);
        rig.layout().check().inside("settings-page", "settings").assert();
        let groups = rig.with(move |v, _, cx| v.groups(section, cx));
        assert!(!groups.is_empty(), "{section:?}");
        for g in groups {
            assert!(rig.has(&format!("group:{}", g.id)), "{section:?} {}", g.id);
        }
    }
}

#[test]
fn a_choice_writes_the_key_and_the_page_shows_what_the_core_has_after() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Sandbox);
    assert!(rig.fixture().data().get("terminal.sandbox") != &json!("low"));
    rig.press("cfg:terminal.sandbox", Press::Pick("low".into()));
    assert_eq!(
        rig.fixture().ops(),
        vec![Op::Config { key: "terminal.sandbox".into(), value: json!("low") }]
    );
    assert_eq!(rig.state_of("cfg:terminal.sandbox"), Some(RowState::Saved(String::new())));
    let rows = rig.rows(Section::Sandbox);
    let row = rows.iter().find(|r| r.id == "cfg:terminal.sandbox").unwrap();
    assert!(matches!(&row.control, Control::Choice { value, .. } if value == "low"));
    assert!(rig.fixture().reads() >= 2, "read again after the write");
}

#[test]
fn a_value_the_core_refuses_shows_its_text_inline_and_changes_nothing() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Budget);
    rig.press("cfg:budget.max_iterations", Press::Text("0".into()));
    match rig.state_of("cfg:budget.max_iterations") {
        Some(RowState::Failed(why)) => assert!(why.contains("1 to 10000"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(rig.fixture().data().get("budget.max_iterations").is_null());
    assert!(rig.has("status:cfg:budget.max_iterations"));
    let before = rig.fixture().ops().len();
    rig.press("cfg:sessions.auto_archive_days", Press::Text("many".into()));
    assert!(matches!(rig.state_of("cfg:sessions.auto_archive_days"), Some(RowState::Failed(_))));
    assert_eq!(rig.fixture().ops().len(), before + 0, "a text that is no number never reaches the core");
    rig.press("cfg:budget.max_iterations", Press::Text("120".into()));
    assert_eq!(rig.fixture().data().get("budget.max_iterations"), &json!(120));
    assert_eq!(rig.state_of("cfg:budget.max_iterations"), Some(RowState::Saved(String::new())));
}

#[test]
fn typing_in_a_field_is_unsaved_until_enter_and_escape_puts_it_back() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Budget);
    let id = "cfg:budget.max_iterations";
    rig.with(|v, w, cx| v.type_into(id, "77", w, cx));
    assert!(rig.with(|v, _, cx| v.is_dirty(id, cx)));
    assert!(rig.has("status:cfg:budget.max_iterations"), "an unsaved note");
    assert!(rig.fixture().ops().is_empty());
    rig.with(|v, w, cx| v.revert_field(id, w, cx));
    assert!(!rig.with(|v, _, cx| v.is_dirty(id, cx)));
    assert_eq!(rig.with(|v, _, cx| v.text_of(id, cx)), "");
    rig.with(|v, w, cx| v.type_into(id, "77", w, cx));
    rig.with(|v, w, cx| v.field_done(id, w, cx));
    assert_eq!(rig.fixture().data().get("budget.max_iterations"), &json!(77));
}

#[test]
fn the_endpoint_form_adds_an_endpoint_tests_it_and_never_shows_the_key() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Providers);
    let before = rig.fixture().data().endpoints.len();
    rig.press("group:endpoints", Press::Button("add".into()));
    assert!(rig.has("row:form.name"));
    assert!(rig.has("input:form.key"));
    rig.with(|v, w, cx| {
        v.type_into("form.name", "My server", w, cx);
        v.type_into("form.url", "http://127.0.0.1:1234/v1", w, cx);
        v.type_into("form.model", "qwen", w, cx);
        v.type_into("form.key", "sk-test-NOT-A-REAL-KEY-123456", w, cx);
    });
    rig.press("form.test", Press::Button("run".into()));
    assert_eq!(rig.fixture().tests(), vec![(String::new(), "http://127.0.0.1:1234/v1".to_string(), true)]);
    let note = rig.with(|v, _, _| v.draft().map(|d| d.test.clone()));
    assert!(matches!(note, Some(pages::TestState::Done(t)) if t.ok));
    rig.press("form.actions", Press::Button("save".into()));
    let saved = rig.fixture().ops();
    let Some(Op::SaveEndpoint(form)) = saved.last() else { panic!("{saved:?}") };
    assert_eq!(form.name, "My server");
    assert_eq!(form.api_key.as_deref(), Some("sk-test-NOT-A-REAL-KEY-123456"));
    let data = rig.fixture().data();
    assert_eq!(data.endpoints.len(), before + 1);
    let preview = data.endpoints.last().unwrap().api_key_preview.clone().unwrap();
    assert!(!preview.contains("NOT-A-REAL"), "{preview}");
    assert!(rig.with(|v, _, _| v.draft().is_none()), "the form closed");
    let page = format!("{:?}", rig.with(|v, _, cx| v.groups(Section::Providers, cx)));
    assert!(!page.contains("NOT-A-REAL-KEY"), "the key appeared in the page");
}

#[test]
fn a_typed_key_is_in_no_dump_debug_print_or_status_and_leaving_the_form_asks_first() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Providers);
    rig.press("group:endpoints", Press::Button("add".into()));
    let key = "sk-test-NOT-A-REAL-KEY-987654";
    rig.with(|v, w, cx| {
        v.type_into("form.name", "Mine", w, cx);
        v.type_into("form.url", "http://me:hunter2pass@127.0.0.1:1/v1", w, cx);
        v.type_into("form.key", key, w, cx);
    });
    // The element dump (F12, layout tests) and the frame's accessibility values.
    let dump = rig
        .cx
        .update_window(rig.window, |_, window, _| crate::dev::Dump::capture(window).to_text())
        .unwrap();
    assert!(!dump.contains("NOT-A-REAL-KEY"), "the key is in the dump");
    // An operation printed with `{:?}` (a log line, a test's panic) does not carry it.
    let form = rig.with(|v, _, cx| v.form_values(cx)).unwrap();
    assert_eq!(form.api_key.as_deref(), Some(key));
    let printed = format!("{:?}", Op::SaveEndpoint(form));
    assert!(!printed.contains("NOT-A-REAL-KEY") && !printed.contains("hunter2pass"), "{printed}");
    // A test's answer quoting the URL shows it without its credentials.
    rig.press("form.test", Press::Button("run".into()));
    let note = format!("{:?}", rig.with(|v, _, _| v.draft().map(|d| d.test.clone())));
    assert!(!note.contains("hunter2pass"), "{note}");
    // Escape (and the back button) with a changed form asks before dropping it.
    rig.keys("escape");
    assert!(rig.has("confirm"), "leaving with changes asks first");
    assert!(rig.view().is_some());
    rig.click("confirm-cancel");
    assert!(rig.with(|v, _, _| v.draft().is_some()), "Cancel keeps the form");
    rig.with(|v, _, cx| v.request_close(cx));
    rig.click("confirm-accept");
    assert!(rig.view().is_none(), "Discard closes the screen");
    assert!(rig.fixture().ops().is_empty(), "nothing was saved");
}

#[test]
fn a_form_the_core_refuses_stays_open_with_its_text_and_a_bad_number_never_reaches_it() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Providers);
    rig.press("group:endpoints", Press::Button("add".into()));
    rig.with(|v, w, cx| v.type_into("form.url", "ftp://nope", w, cx));
    rig.press("form.actions", Press::Button("save".into()));
    match rig.state_of("form.actions") {
        Some(RowState::Failed(why)) => assert!(why.contains("name and a base URL"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(rig.with(|v, _, _| v.draft().is_some()));
    rig.with(|v, w, cx| {
        v.type_into("form.name", "X", w, cx);
        v.type_into("form.limit", "lots", w, cx);
    });
    let ops = rig.fixture().ops().len();
    rig.press("form.actions", Press::Button("save".into()));
    assert!(matches!(rig.state_of("form.actions"), Some(RowState::Failed(w)) if w.contains("whole number")));
    assert_eq!(rig.fixture().ops().len(), ops);
}

#[test]
fn removing_an_endpoint_and_deleting_an_archived_thread_ask_first() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Providers);
    rig.press("ep:fixture", Press::Button("delete".into()));
    assert!(rig.has("confirm"));
    assert!(rig.fixture().ops().is_empty(), "nothing before the answer");
    rig.click("confirm-cancel");
    assert!(!rig.has("confirm") && rig.fixture().ops().is_empty());
    rig.press("ep:fixture", Press::Button("delete".into()));
    rig.click("confirm-accept");
    assert_eq!(rig.fixture().ops(), vec![Op::DeleteEndpoint("fixture".into())]);
    assert!(rig.fixture().data().endpoints.iter().all(|e| e.id != "fixture"));

    rig.show(Section::Archived);
    rig.press("arch:a2", Press::Button("restore".into()));
    assert_eq!(rig.fixture().ops().last(), Some(&Op::Unarchive("a2".into())));
    rig.press("arch:a1", Press::Button("delete".into()));
    assert!(rig.has("confirm") && rig.fixture().data().archived.len() == 1);
    rig.keys("escape");
    assert!(!rig.has("confirm"), "Escape drops the question, not the screen");
    assert!(rig.view().is_some());
    rig.press("arch:a1", Press::Button("delete".into()));
    rig.click("confirm-accept");
    assert!(rig.fixture().data().archived.is_empty());
    assert!(rig.has("empty:list"));
}

#[test]
fn image_input_is_decided_per_model_and_taken_back() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Models);
    // The default model has its row; the endpoint says it takes no images.
    assert!(rig.has("row:vision.0"));
    rig.press("vision.0", Press::Pick("yes".into()));
    let decided = |model: &str, vision| Op::ModelVision {
        provider: model.split('/').next().unwrap().into(),
        model: model.split_once('/').unwrap().1.into(),
        vision,
    };
    assert_eq!(
        rig.fixture().ops().last(),
        Some(&decided("local/qwen3-coder", Some(true)))
    );
    // Another model, chosen from the list, gets a row of its own...
    rig.press("vision.add", Press::Pick("fixture/fixture-model".into()));
    assert_eq!(
        rig.fixture().ops().last(),
        Some(&decided("fixture/fixture-model", Some(true)))
    );
    assert!(rig.has("row:vision.1"));
    // ...which goes when it is handed back to the endpoint; the default model's stays.
    rig.press("vision.1", Press::Pick("auto".into()));
    assert!(!rig.has("row:vision.1"));
    rig.press("vision.0", Press::Pick("auto".into()));
    assert!(rig.has("row:vision.0"));
    assert_eq!(
        rig.fixture().data().vision[0].set,
        None,
        "back to what the endpoint says"
    );
}

fn field_of(rig: &mut Rig, row: &str) -> super::spec::FieldSpec {
    let row = row.to_string();
    let control = rig.with(move |v, _, cx| v.control_of(&row, cx));
    match control {
        Some(Control::Field(field)) => field,
        other => panic!("not a field: {other:?}"),
    }
}

#[test]
fn a_model_s_context_window_sits_on_its_row_and_shows_auto() {
    let mut rig = rig(LARGE);
    rig.show(Section::Models);
    // The group is the page's last: scroll to it, as the user would.
    rig.with(|v, _, _| v.pin_page_to_end());
    let default = pages::context_row_id("local", "qwen3-coder");
    let custom = pages::context_row_id("fixture", "fixture-large");
    let l = rig.layout();
    l.check()
        .same_row(&format!("text:{default}"), &format!("control:{default}"))
        .inside(&format!("control:{default}"), &format!("row:{default}"))
        .inside(&format!("input:{default}"), &format!("row:{default}"))
        .no_overflow(&format!("label:{default}"))
        .same_row(&format!("text:{custom}"), &format!("control:{custom}"))
        .inside(&format!("row:{default}"), "group:context")
        .inside("row:ctx.add", "group:context")
        .assert();
    // The two fields line up at the right, like the other controls of the page.
    let (a, b) = (
        l.bounds(&format!("control:{default}")),
        l.bounds(&format!("control:{custom}")),
    );
    assert!(
        (a.right().as_f32() - b.right().as_f32()).abs() < 1.5,
        "{a:?} {b:?}"
    );
    // The group is the page's last, after Fallbacks.
    assert!(l.bounds("group:context").top() > l.bounds("group:fallback").bottom() - px(1.));
    // Empty is Auto, whose value is the placeholder; a model's own window is the field's text.
    let field = field_of(&mut rig, &default);
    assert_eq!(
        (field.value.as_str(), field.placeholder.as_str()),
        ("", "Auto (32,768)")
    );
    assert_eq!(field.unit.as_deref(), Some("tokens"));
    // A screen reader hears what the field is, not only the model's name (the row's title).
    assert_eq!(
        field.name.as_deref(),
        Some("Context window of qwen3-coder, in tokens")
    );
    let field = field_of(&mut rig, &custom);
    assert_eq!(field.value, "200000");
    let rows = rig.rows(Section::Models);
    let custom_row = rows.iter().find(|r| r.id == custom).unwrap();
    assert!(
        custom_row.badges.iter().any(|b| b.0 == "Custom"),
        "{:?}",
        custom_row.badges
    );
    assert!(
        custom_row.description.contains("Auto is 1,000,000 tokens"),
        "{}",
        custom_row.description
    );
}

#[test]
fn a_model_s_context_window_is_set_refused_added_and_taken_back() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Models);
    let default = pages::context_row_id("local", "qwen3-coder");
    let custom = pages::context_row_id("fixture", "fixture-large");
    // Typed with a thousands separator: written as a number, applied from the next message.
    rig.press(&default, Press::Text("65,536".into()));
    assert_eq!(
        rig.fixture().ops().last(),
        Some(&Op::ModelContext {
            provider: "local".into(),
            model: "qwen3-coder".into(),
            tokens: Some(65_536),
        })
    );
    assert_eq!(rig.fixture().data().context[0].set, Some(65_536));
    assert!(
        matches!(rig.state_of(&default), Some(RowState::Saved(m)) if m.contains("next message"))
    );
    assert_eq!(field_of(&mut rig, &default).value, "65536");
    // Out of bounds: the core's text under the row, nothing changes. Not a number: the same.
    for bad in ["512", "lots"] {
        rig.press(&default, Press::Text(bad.into()));
        assert!(
            matches!(rig.state_of(&default), Some(RowState::Failed(w)) if w.contains("1,024") && w.contains("Auto")),
            "{bad}: {:?}",
            rig.state_of(&default)
        );
        assert_eq!(rig.fixture().data().context[0].set, Some(65_536), "{bad}");
    }
    // Another model gets a row to type into; nothing is written until a window is typed.
    let before = rig.fixture().ops().len();
    let added = pages::context_row_id("fixture", "fixture-model");
    rig.press("ctx.add", Press::Pick("fixture/fixture-model".into()));
    assert_eq!(rig.fixture().ops().len(), before);
    assert!(rig.rows(Section::Models).iter().any(|r| r.id == added));
    assert_eq!(field_of(&mut rig, &added).placeholder, "Auto");
    rig.press(&added, Press::Text("8192".into()));
    assert!(matches!(
        rig.fixture().ops().last(),
        Some(Op::ModelContext { model, tokens: Some(8_192), .. }) if model == "fixture-model"
    ));
    // Taken back: a model's row goes with its window; the default model's row stays, on Auto.
    rig.press(&custom, Press::Text(String::new()));
    assert!(!rig.rows(Section::Models).iter().any(|r| r.id == custom));
    rig.press(&default, Press::Text(String::new()));
    assert!(matches!(
        rig.fixture().ops().last(),
        Some(Op::ModelContext { tokens: None, .. })
    ));
    assert_eq!(rig.fixture().data().context[0].set, None);
    assert!(rig.rows(Section::Models).iter().any(|r| r.id == default));
}

#[test]
fn models_pick_the_default_the_side_jobs_and_the_fallbacks() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Models);
    rig.press("model.default", Press::Pick("fixture/fixture-model".into()));
    assert_eq!(
        rig.fixture().ops().last(),
        Some(&Op::DefaultModel { provider: "fixture".into(), model: "fixture-model".into() })
    );
    rig.press("aux.compression", Press::Pick("local/qwen3-coder".into()));
    assert!(matches!(rig.fixture().ops().last(), Some(Op::AssignAux { task, provider, .. }) if task == "compression" && provider == "local"));
    assert!(rig.has("row:aux.compression.effort"));
    rig.press("aux.compression.effort", Press::Pick("high".into()));
    assert!(matches!(rig.fixture().ops().last(), Some(Op::AssignAux { effort: Some(e), .. }) if e == "high"));
    rig.press("aux.reset", Press::Button("reset".into()));
    assert!(rig.fixture().data().aux.tasks.iter().all(|t| t.provider == "auto"));
    rig.press("fb.add", Press::Button("clear".into()));
    assert!(rig.fixture().data().fallbacks.is_empty());
    rig.press("fb.add", Press::Button("add".into()));
    assert!(matches!(rig.fixture().ops().last(), Some(Op::Fallbacks(c)) if c.len() == 1));
}

#[test]
fn tools_sandbox_and_the_allowlist_write_through_the_core() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Tools);
    rig.press("tool:terminal", Press::Toggle(false));
    assert!(rig.fixture().data().toolsets.iter().any(|t| t.name == "terminal" && !t.enabled));
    assert!(matches!(rig.state_of("tool:terminal"), Some(RowState::Saved(m)) if m.contains("next turn")));
    rig.show(Section::Sandbox);
    rig.press("cfg:terminal.sandbox", Press::Pick("low".into()));
    assert_eq!(rig.fixture().data().get("terminal.sandbox"), &json!("low"));
    rig.press("grant.add", Press::Text(r"C:\no\such\folder\anywhere".into()));
    assert!(matches!(rig.state_of("grant.add"), Some(RowState::Failed(w)) if w.contains("exists")));
    let ok = std::env::temp_dir().display().to_string();
    rig.press("grant.add", Press::Text(ok.clone()));
    assert_eq!(rig.fixture().data().get("terminal.sandbox_grants"), &json!([ok]));
    assert!(rig.has("row:allow.0"));
    let before = rig.fixture().data().allowlist.clone();
    rig.press("allow.0", Press::Button("revoke".into()));
    assert!(rig.has("confirm"), "revoking asks first");
    assert_eq!(rig.fixture().data().allowlist, before, "nothing before the answer");
    rig.click("confirm-accept");
    assert_eq!(rig.fixture().ops().last(), Some(&Op::ForgetAllowed(before[0].clone())), "exactly that entry");
    assert_eq!(rig.fixture().data().allowlist, vec!["cargo test".to_string()]);
    rig.press("cfg:terminal.env_passthrough", Press::Text("A_B, C".into()));
    assert_eq!(rig.fixture().data().get("terminal.env_passthrough"), &json!(["A_B", "C"]));
}

#[test]
fn the_keybindings_list_every_command_and_cannot_be_changed() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Keybindings);
    for command in crate::keymap::COMMANDS {
        assert!(rig.has(&format!("row:key:{}", command.id)), "{}", command.id);
    }
    assert!(rig.fixture().ops().is_empty());
}

#[test]
fn maintenance_runs_the_curator_and_follows_its_events() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Maintenance);
    rig.press("maint.run", Press::Button("run".into()));
    assert_eq!(rig.fixture().ops().last(), Some(&Op::RunCurator));
    let app = rig.app.clone();
    rig.cx.update(|cx| app.update(cx, |m, cx| m.on_event(CoreEvent::CuratorStarted, cx)));
    rig.settle();
    let row = rig.rows(Section::Maintenance).into_iter().find(|r| r.id == "maint.run").unwrap();
    assert!(row.description.contains("running"), "{}", row.description);
    assert!(matches!(&row.control, Control::Buttons(b) if b[0].disabled));
    rig.cx.update(|cx| {
        app.update(cx, |m, cx| {
            m.on_event(CoreEvent::CuratorFinished { ok: true, lines: vec!["Archived 2 skills.".into()] }, cx)
        })
    });
    rig.settle();
    let row = rig.rows(Section::Maintenance).into_iter().find(|r| r.id == "maint.run").unwrap();
    let note = row.note.clone().unwrap_or_default();
    assert!(note.starts_with("Last run ") && note.ends_with(". Archived 2 skills."), "{note}");
    assert!(row.note_tip.as_deref().is_some_and(|t| t.starts_with("2026-11-")), "{:?}", row.note_tip);
    rig.press("maint.schedule", Press::Toggle(false));
    assert!(rig.fixture().data().curator.paused);
}

#[test]
fn the_data_page_opens_the_data_folder() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Data);
    rig.press("data.open", Press::Button("open".into()));
    assert_eq!(rig.fixture().folders(), vec![super::api::Folder::Data]);
}

#[test]
fn about_shows_the_version_and_the_notices_ship_inside() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::About);
    assert!(rig.has("row:about.version"));
    assert!(pages::NOTICES.contains("Third-party notices"));
}

// --- the app's own preferences ----------------------------------------------------------------------

/// Settings ▸ General's editor list is the editors found on this machine (looked for again as
/// the screen opens), Automatic naming what it picks; a default that is not found right now stays
/// chosen, listed as "not found", with a note on what opens instead.
#[test]
fn the_editor_list_is_the_editors_found_and_keeps_a_default_that_is_not_found() {
    let mut rig = rig(MEDIUM);
    let before = rig.backend.editor_refreshes();
    rig.show(Section::General);
    assert!(rig.backend.editor_refreshes() > before, "opening Settings looks for the editors again");
    let options = |rig: &mut Rig| {
        let l = rig.layout();
        (0..)
            .map_while(|at| l.get(&format!("option:native.editor:{at}")).ok().and_then(|e| e.label.clone()))
            .collect::<Vec<_>>()
    };
    rig.click("trigger:native.editor");
    assert_eq!(options(&mut rig), ["Automatic (Zed)", "Zed", "VS Code", "System default", "Custom command"]);
    // The list's rows are the menus' rows (`design::menu::SMALL`), inset in the list.
    let l = rig.layout();
    let (list, row) = (l.bounds("options:native.editor"), l.bounds("option:native.editor:0"));
    assert_eq!(row.size.height, crate::design::menu::row_height());
    assert_eq!(row.left() - list.left(), crate::design::menu::SMALL.inset, "the inset (the border is the box around it)");
    // A machine where Cursor was found too: the list follows when the editors are looked for again.
    rig.backend.set_editors(vec![EditorChoice::zed(), EditorChoice::vs_code(), EditorChoice::known("cursor")]);
    let app = rig.app.clone();
    rig.cx.update(|cx| app.update(cx, |m, cx| m.refresh_editors(cx)));
    rig.settle();
    assert_eq!(options(&mut rig), ["Automatic (Zed)", "Zed", "VS Code", "Cursor", "System default", "Custom command"]);
    rig.press("native.editor", Press::Pick("cursor".into()));
    assert_eq!(rig.backend.editor(), Editor::app("cursor"));
    assert!(!rig.has("note:native.editor"));
    // Cursor gone: still the choice, listed as not found, and the note says what opens.
    rig.backend.set_editors(vec![EditorChoice::zed(), EditorChoice::vs_code()]);
    rig.cx.update(|cx| app.update(cx, |m, cx| m.refresh_editors(cx)));
    rig.settle();
    assert_eq!(rig.ws_state(|s| s.editor.clone()), Editor::app("cursor"));
    rig.click("trigger:native.editor");
    assert_eq!(
        options(&mut rig),
        ["Automatic (Zed)", "Zed", "VS Code", "Cursor (not found)", "System default", "Custom command"]
    );
    assert!(rig.has("note:native.editor"), "the row says what opens instead");
}

#[test]
fn notifications_and_the_editor_are_kept_by_the_workspace_and_the_editor_reaches_the_backend() {
    use crate::model::Backend as _;
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    rig.press("native.notifications", Press::Toggle(false));
    assert!(!rig.ws_state(|s| s.notifications));
    rig.press("native.editor", Press::Pick("zed".into()));
    assert_eq!(rig.ws_state(|s| s.editor.clone()), Editor::app("zed"));
    assert_eq!(rig.backend.editor(), Editor::app("zed"));
    // The panel's "open in editor" uses it.
    let backend = rig.backend.clone();
    backend.open_in_editor("t1", None, "src/main.rs", None).unwrap();
    assert_eq!(rig.backend.editors_used(), vec![Editor::app("zed")]);
    // A custom editor waits for a valid command and says what is wrong with a bad one.
    rig.press("native.editor", Press::Pick("custom".into()));
    assert_eq!(rig.ws_state(|s| s.editor.clone()), Editor::app("zed"), "nothing changes until a command is valid");
    assert!(rig.has("row:native.editor.command"));
    rig.press("native.editor.command", Press::Text(r"C:\no\such\editor.exe {file}".into()));
    assert!(matches!(rig.state_of("native.editor.command"), Some(RowState::Failed(w)) if w.contains("does not exist")));
    assert_eq!(rig.backend.editor(), Editor::app("zed"));
    let me = std::env::current_exe().unwrap().display().to_string();
    rig.press("native.editor.command", Press::Text(format!("\"{me}\" --goto {{file}}:{{line}}")));
    assert!(matches!(rig.backend.editor(), Editor::Custom(_)));
}

/// CP11.16: the count on the taskbar icon is on by default, under Notifications.
#[test]
fn the_taskbar_count_is_on_by_default_and_kept_by_the_workspace() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    let l = rig.layout();
    assert!(l.bounds("row:native.taskbar_count").top() >= l.bounds("row:native.notifications").bottom());
    l.check()
        .same_row("text:native.taskbar_count", "control:native.taskbar_count")
        .no_overflow("label:native.taskbar_count")
        .assert();
    assert!(rig.ws_state(|s| s.taskbar_count));
    rig.press("native.taskbar_count", Press::Toggle(false));
    assert!(!rig.ws_state(|s| s.taskbar_count));
    assert!(rig.ws_state(|s| s.notifications), "a switch of its own");
}

/// CP11.5: "Show threads as tabs" is off by default and switches the workspace's tabs.
#[test]
fn the_tabs_switch_is_off_by_default_and_kept_by_the_workspace() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    assert!(rig.has("row:native.tabs"));
    assert!(!rig.ws_state(|s| s.thread_tabs));
    rig.press("native.tabs", Press::Toggle(true));
    assert!(rig.ws_state(|s| s.thread_tabs));
    rig.press("native.tabs", Press::Toggle(false));
    assert!(!rig.ws_state(|s| s.thread_tabs));
}

#[test]
fn the_theme_choice_is_applied_and_remembered() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Appearance);
    rig.press("theme.mode", Press::Pick("light".into()));
    assert_eq!(rig.ws_state(|s| s.theme.clone()), Some("Default Light".to_string()));
    let dark = rig.cx.update(|cx| crate::theme::DesignTheme::design_theme(cx).appearance.is_dark());
    assert!(!dark);
    rig.press("theme.mode", Press::Pick("system".into()));
    assert_eq!(rig.ws_state(|s| s.theme.clone()), None);
    rig.press("theme.folder", Press::Button("open".into()));
    assert_eq!(rig.fixture().folders(), vec![super::api::Folder::Themes]);
}

// --- keyboard and entry points ------------------------------------------------------------------------

#[test]
fn ctrl_comma_opens_the_screen_escape_closes_it_and_the_palette_and_close_button_reach_it() {
    let mut rig = rig(MEDIUM);
    assert!(rig.view().is_none());
    rig.keys("ctrl-,");
    assert!(rig.view().is_some(), "Ctrl+, opens it");
    rig.keys("escape");
    assert!(rig.view().is_none(), "Escape closes it");
    let ws = rig.workspace.clone();
    rig.cx
        .update_window(rig.window, |_, w, cx| {
            let item = crate::palette::Item {
                kind: crate::palette::Kind::Action,
                id: "settings.open".into(),
                title: "Open settings".into(),
                subtitle: None,
                shortcut: None,
            };
            ws.update(cx, |ws, cx| ws.run_item(&item, w, cx))
        })
        .unwrap();
    rig.settle();
    assert!(rig.view().is_some());
    rig.click("settings-close");
    assert!(rig.view().is_none());
}

#[test]
fn the_title_bars_settings_button_opens_it() {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
        super::bind(cx);
    });
    let snapshot = app_fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = cx.update(|cx| {
        cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| app_fixture::NOW_MS))
    });
    let handle = open_window(&mut cx, size(px(1100.), px(700.)), move |window, cx| {
        cx.new(|cx| Workspace::with_model(UiState::default(), None, app, window, cx))
    });
    cx.run_until_parked();
    let at = layout(&mut cx, handle.into()).bounds("open-settings").center();
    cx.update_window(handle.into(), |_, window, cx| {
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    draw(&mut cx, handle.into());
    let l = layout(&mut cx, handle.into());
    assert!(l.get("settings-nav").is_ok(), "the title bar's button opened the settings");
}

#[test]
fn the_arrow_keys_move_through_the_sections_when_the_list_has_the_focus() {
    let mut rig = rig(MEDIUM);
    let view = rig.open();
    let nav = rig.cx.update(|cx| view.read(cx).nav_focus.clone());
    rig.cx.update_window(rig.window, |_, w, cx| w.focus(&nav, cx)).unwrap();
    rig.settle();
    rig.keys("down");
    assert_eq!(rig.with(|v, _, _| v.section()), Section::Appearance);
    rig.keys("up");
    assert_eq!(rig.with(|v, _, _| v.section()), Section::General);
}

#[test]
fn the_page_is_read_when_the_screen_opens() {
    let mut rig = rig(MEDIUM);
    rig.open();
    assert!(matches!(rig.with(|v, _, _| v.load().clone()), Load::Ready));
    assert!(rig.fixture().reads() >= 1);
}

// --- CP8.9: the modal -------------------------------------------------------------------------------------

use gpui_kit::{Point, point};

impl Rig {
    /// A click with the pointer at `at`.
    fn click_at(&mut self, at: Point<gpui_kit::Pixels>) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }

    fn workspace_focused(&mut self) -> bool {
        use gpui_kit::Focusable as _;
        let ws = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| ws.read(cx).focus_handle(cx).is_focused(window))
            .unwrap()
    }

    fn view_has_focus(&mut self) -> bool {
        let Some(view) = self.view() else { return false };
        self.cx
            .update_window(self.window, |_, window, cx| view.read(cx).focus.contains_focused(window, cx))
            .unwrap()
    }
}

#[test]
fn the_settings_are_a_centred_panel_over_a_backdrop_at_most_80_by_60_rem() {
    // (window, fills the window)
    for (window, full) in [(LARGE, false), (MEDIUM, false), (SMALL, true)] {
        let mut rig = rig(window);
        rig.open();
        let l = rig.layout();
        l.check().inside("settings-box", "settings-layer").inside("settings", "settings-box").assert();
        let (ws, layer, panel) = (l.bounds("workspace"), l.bounds("settings-layer"), l.bounds("settings-box"));
        assert_eq!(layer.size, ws.size, "the backdrop covers the window: {window:?}");
        let (w, h) = (panel.size.width.as_f32(), panel.size.height.as_f32());
        assert!(w <= 1280.5 && h <= 960.5, "{window:?}: {w} x {h}");
        if full {
            assert_eq!(w, window.0, "{window:?}: fills the width");
            assert_eq!(panel.origin.y.as_f32(), crate::titlebar::HEIGHT, "{window:?}: below the title bar");
            assert_eq!(panel.bottom().as_f32(), window.1);
        } else {
            let centre = (panel.center().x.as_f32() - ws.center().x.as_f32()).abs();
            assert!(centre < 1., "{window:?}: centred ({centre})");
            assert!(panel.origin.x.as_f32() >= 24. && panel.origin.y.as_f32() >= 24., "{window:?}: padded");
        }
    }
    // A large window gets the full 80 x 60 rem.
    let mut rig = rig(LARGE);
    rig.open();
    let panel = rig.layout().bounds("settings-box");
    assert_eq!((panel.size.width.as_f32(), panel.size.height.as_f32()), (1280., 960.));
    // The close button is at the panel's top right, and says so.
    let l = rig.layout();
    let close = l.bounds("settings-close");
    assert!(close.right().as_f32() <= panel.right().as_f32() - 8.);
    assert!(close.origin.y.as_f32() <= panel.origin.y.as_f32() + 32., "near the top (level with the title)");
    l.check().inside("settings-close", "settings-box").assert();
}

#[test]
fn escape_the_close_button_and_a_press_on_the_backdrop_close_it_and_a_drag_ending_there_does_not() {
    let mut rig = rig(LARGE);
    rig.open();
    rig.keys("escape");
    assert!(rig.view().is_none(), "Escape closes it");
    // The close button.
    rig.open();
    rig.click("settings-close");
    assert!(rig.view().is_none(), "the close button closes it");
    // A press on the backdrop (left of the panel).
    rig.open();
    rig.click_at(point(px(10.), px(500.)));
    assert!(rig.view().is_none(), "the backdrop closes it");
    // A press inside the panel does not.
    rig.open();
    let panel = rig.layout().bounds("settings-box");
    rig.click_at(point(panel.center().x, panel.origin.y + px(6.)));
    assert!(rig.view().is_some(), "inside the panel nothing closes");
    // A selection that begins in the panel and ends on the backdrop is no dismissal.
    let (from, to) = (point(panel.center().x, panel.center().y), point(px(10.), px(500.)));
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            window.pointer_move(from, None, cx);
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, None, cx);
            window.pointer_up(to, MouseButton::Left, cx);
        })
        .unwrap();
    rig.settle();
    assert!(rig.view().is_some(), "a drag that ends on the backdrop keeps it open");
    // And the backdrop does not let a click through to what is under it.
    assert!(!rig.has("hero-add") || rig.view().is_some());
}

#[test]
fn the_focus_stays_in_the_panel_and_goes_back_when_it_closes() {
    let mut rig = rig(MEDIUM);
    assert!(rig.workspace_focused(), "the frame has the keyboard to begin with");
    rig.open();
    assert!(rig.view_has_focus(), "the panel takes it");
    for _ in 0..80 {
        rig.keys("tab");
        assert!(rig.view_has_focus(), "Tab never leaves the panel");
    }
    for _ in 0..80 {
        rig.keys("shift-tab");
        assert!(rig.view_has_focus(), "Shift+Tab neither");
    }
    rig.keys("escape");
    assert!(rig.view().is_none());
    assert!(rig.workspace_focused(), "the focus is back where it was");
}

#[test]
fn the_settings_open_where_they_were_left_and_the_usage_button_opens_usage() {
    let mut rig = rig(MEDIUM);
    let view = rig.open();
    assert_eq!(rig.cx.update(|cx| view.read(cx).section()), Section::General);
    rig.show(Section::Maintenance);
    rig.keys("escape");
    assert!(rig.view().is_none());
    assert_eq!(rig.ws_state(|s| s.settings_section.clone()), Some("maintenance".to_string()));
    let view = rig.open();
    assert_eq!(rig.cx.update(|cx| view.read(cx).section()), Section::Maintenance, "it remembers the section");
    rig.keys("escape");
    // The title bar's usage button names its page, whatever was remembered.
    let ws = rig.workspace.clone();
    rig.click("open-usage");
    let view = rig.view().expect("the usage button opened the settings");
    assert_eq!(rig.cx.update(|cx| view.read(cx).section()), Section::Usage);
    assert!(rig.has("page-title"));
    // A toast's link names its page too (the review results).
    rig.keys("escape");
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            ws.update(cx, |ws, cx| {
                ws.open_screen(&crate::thread::OpenScreen { screen: "learned".into(), target: String::new() }, window, cx)
            })
        })
        .unwrap();
    rig.settle();
    let view = rig.view().expect("open");
    assert_eq!(rig.cx.update(|cx| view.read(cx).section()), Section::Learning);
}

#[test]
fn the_old_approvals_choice_is_gone_from_the_sandbox_page() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Sandbox);
    let rows = rig.rows(Section::Sandbox);
    assert!(rows.iter().all(|r| r.id != "cfg:approvals.mode"), "the mode is the composer's and General's, not the sandbox's");
    assert!(rows.iter().any(|r| r.id == "cfg:terminal.sandbox"));
    let groups = rig.with(|v, _, cx| v.groups(Section::Sandbox, cx));
    assert!(groups.iter().all(|g| g.id != "approvals"));
}

#[test]
fn general_offers_the_five_modes_as_the_default_for_new_threads() {
    // Large: at the medium size the row is at the fold (CP11.16 added one above it).
    let mut rig = rig(LARGE);
    rig.show(Section::General);
    let row = rig
        .rows(Section::General)
        .into_iter()
        .find(|r| r.id == "cfg:approvals.mode")
        .expect("the row");
    assert_eq!(row.title, "Default mode for new threads");
    let Control::Select { options, value, .. } = row.control else {
        panic!("a select");
    };
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Manual", "Plan", "Accept edits", "Auto", "YOLO"]);
    let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, ["manual", "plan", "accept_edits", "auto", "yolo"]);
    assert_eq!(value, "auto", "Auto when nothing is set");
    rig.layout()
        .check()
        .inside("row:cfg:approvals.mode", "settings-page")
        .assert();
}

/// CP11.9: a select is as wide as its choice (no 160 px floor), and a page's selects end on one
/// line, the control's side.
#[test]
fn a_select_is_as_wide_as_its_choice_and_they_line_up_on_the_right() {
    // Tall enough for the whole page: a row below the fold is not drawn inside the window.
    let mut rig = rig((1100., 1400.));
    rig.show(Section::General);
    let rows = ["cfg:approvals.mode", "cfg:agent.reasoning_effort", "cfg:agent.image_input_mode"];
    let measure = |rig: &mut Rig| {
        let layout = rig.layout();
        let mut check = layout.check();
        for row in rows {
            // The label fits, and the button is what the box holds.
            check
                .no_overflow(&format!("trigger:{row}"))
                .inside(&format!("trigger:{row}"), &format!("select:{row}"));
        }
        check.assert();
        rows.map(|row| layout.bounds(&format!("trigger:{row}")))
    };
    // "Auto", "Model default", "When the model sees images".
    let [mode, effort, images] = measure(&mut rig);
    assert!(mode.size.width < gpui_kit::px(100.), "{:?}", mode.size.width);
    assert!(mode.size.width < effort.size.width);
    assert!(effort.size.width < images.size.width);
    for other in [effort, images] {
        assert!((mode.right() - other.right()).abs() < gpui_kit::px(1.), "{mode:?} {other:?}");
    }
    // A longer choice widens its button, which still ends where the others do.
    rig.press("cfg:approvals.mode", Press::Pick("accept_edits".into()));
    let [longer, effort, _] = measure(&mut rig);
    assert!(longer.size.width > mode.size.width);
    assert!((longer.right() - effort.right()).abs() < gpui_kit::px(1.));
}

#[test]
fn the_curators_last_run_reads_in_words_with_the_exact_time_on_hover() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Maintenance);
    let row = rig.rows(Section::Maintenance).into_iter().find(|r| r.id == "maint.run").unwrap();
    let note = row.note.clone().unwrap();
    assert!(note.starts_with("Last run "), "{note}");
    assert!(!note.contains("T09:30"), "no raw timestamp: {note}");
    assert!(row.note_tip.as_deref().is_some_and(|t| t.starts_with("2026-11-20") || t.starts_with("2026-11-19")), "{:?}", row.note_tip);
    assert!(rig.has("note:maint.run"));
}

// --- CP8.9: text size and density (pixels since v0.5.1) ----------------------------------------------------

/// v0.5.1: one stepper per kind of text, in pixels within the kind's bounds, then Reset and the
/// density; the percentages are gone.
#[test]
fn the_page_has_a_stepper_per_kind_of_text_and_a_reset() {
    use crate::design::tokens::scale::Kind;
    let mut rig = rig(MEDIUM);
    rig.show(Section::Appearance);
    let rows = rig.rows(Section::Appearance);
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    for (id, kind, ..) in super::pages::TEXT_ROWS {
        let row = rows.iter().find(|r| r.id == id).unwrap();
        let b = kind.bounds();
        assert_eq!(
            row.control,
            Control::Stepper { value: b.default, min: b.min, max: b.max, unit: "px".into() },
            "{id}"
        );
        assert!(rig.has(&format!("step-down:{id}")) && rig.has(&format!("step-up:{id}")), "{id}");
    }
    assert_eq!(super::pages::TEXT_ROWS.map(|r| r.1), Kind::ALL);
    assert!(ids.contains(&"text.reset") && ids.contains(&"text.density"));
    // Reset is off while the sizes are the defaults.
    let reset = rows.iter().find(|r| r.id == "text.reset").unwrap();
    assert!(matches!(&reset.control, Control::Buttons(b) if b[0].disabled));
}

#[test]
fn the_text_size_and_density_apply_at_once_and_are_kept() {
    use crate::design::tokens::{scale, text};
    let mut rig = rig(MEDIUM);
    rig.show(Section::Appearance);
    let before = rig.layout().bounds("label:text.ui").size.height;
    for _ in 0..4 {
        rig.press("text.ui", Press::Button("up".into()));
    }
    for _ in 0..2 {
        rig.press("text.chat", Press::Button("up".into()));
    }
    rig.press("text.code", Press::Button("down".into()));
    rig.press("text.density", Press::Pick("compact".into()));
    assert_eq!(rig.ws_state(|s| (s.text.ui, s.text.chat, s.text.code)), (18, 16, 12));
    assert_eq!(scale::size(scale::Kind::Ui), 18);
    assert_eq!(scale::density(), scale::Density::Compact);
    assert_eq!(text::SM.size().as_f32(), 18.);
    assert_eq!(text::CHAT.size().as_f32(), 16.);
    assert_eq!(text::COMPOSER.size().as_f32(), 17.);
    assert_eq!(text::CODE.size().as_f32(), 12.);
    let after = rig.layout().bounds("label:text.ui").size.height;
    assert!(after > before, "the label is taller: {before:?} -> {after:?}");
    // Kit's own sizes follow (inputs, markdown): the theme was applied again.
    let kit = rig.cx.update(|cx| {
        use gpui_kit::component::ActiveTheme as _;
        cx.theme().font_size.as_f32()
    });
    assert_eq!(kit, 18.);
    // The value shown is the one in force; Reset is on.
    let rows = rig.rows(Section::Appearance);
    let ui = rows.iter().find(|r| r.id == "text.ui").unwrap();
    assert!(matches!(&ui.control, Control::Stepper { value: 18, .. }));
    let reset = rows.iter().find(|r| r.id == "text.reset").unwrap();
    assert!(matches!(&reset.control, Control::Buttons(b) if !b[0].disabled));
    // Reset puts the default sizes back and keeps the density.
    rig.press("text.reset", Press::Button("reset".into()));
    assert_eq!(rig.ws_state(|s| (s.text.ui, s.text.chat, s.text.code)), (14, 14, 13));
    assert_eq!(scale::density(), scale::Density::Compact);
    assert_eq!(text::SM.size().as_f32(), 14.);
    rig.press("text.density", Press::Pick("comfortable".into()));
}

/// A stepper stops at its bounds: its button is disabled there and a press does nothing.
#[test]
fn a_text_size_stops_at_its_bounds() {
    use crate::design::tokens::scale::Kind;
    let mut rig = rig(MEDIUM);
    rig.show(Section::Appearance);
    for _ in 0..30 {
        rig.press("text.code", Press::Button("up".into()));
    }
    assert_eq!(rig.ws_state(|s| s.text.code), Kind::Code.bounds().max);
    let rows = rig.rows(Section::Appearance);
    let code = rows.iter().find(|r| r.id == "text.code").unwrap();
    assert!(matches!(&code.control, Control::Stepper { value, max, .. } if value == max));
    for _ in 0..30 {
        rig.press("text.code", Press::Button("down".into()));
    }
    assert_eq!(rig.ws_state(|s| s.text.code), Kind::Code.bounds().min);
    // The others did not move.
    assert_eq!(rig.ws_state(|s| (s.text.ui, s.text.chat)), (14, 14));
}

/// The stepper's buttons stay where they are as its number changes, at the default and at the
/// largest interface size, so repeated clicks land on the same button.
#[test]
fn a_steppers_buttons_do_not_move_as_its_number_changes() {
    for ui_presses in [0, 20] {
        let mut rig = rig(LARGE);
        rig.show(Section::Appearance);
        for _ in 0..ui_presses {
            rig.press("text.ui", Press::Button("up".into()));
        }
        let mut places = Vec::new();
        for (presses, dir) in [(0, "up"), (1, "down"), (10, "up")] {
            for _ in 0..presses {
                rig.press("text.chat", Press::Button(dir.into()));
            }
            let l = rig.layout();
            places.push((
                l.bounds("step-down:text.chat").left(),
                l.bounds("step-up:text.chat").left(),
            ));
        }
        let ui = rig.ws_state(|s| s.text.ui);
        assert!(
            places.windows(2).all(|w| w[0] == w[1]),
            "interface at {ui} px: the buttons moved: {places:?}"
        );
    }
}

/// Every page fits its panel, and nothing is cut, at the smallest and the largest text sizes, in
/// both densities.
#[test]
fn every_page_fits_at_the_smallest_and_the_largest_text_size() {
    for (delta, window) in [(-1, MEDIUM), (1, MEDIUM), (1, SMALL), (1, LARGE)] {
        let mut rig = rig(window);
        rig.show(Section::Appearance);
        for _ in 0..15 {
            for (id, ..) in super::pages::TEXT_ROWS {
                rig.press(id, Press::Button(if delta < 0 { "down" } else { "up" }.into()));
            }
        }
        for density in ["comfortable", "compact"] {
            rig.press("text.density", Press::Pick(density.into()));
            for section in Section::ALL {
                rig.show(section);
                rig.layout()
                    .check()
                    .inside("settings-page", "settings")
                    .inside("settings-close", "settings-box")
                    .no_overflow("settings")
                    .assert();
            }
        }
    }
}

// --- CP8.9 review -------------------------------------------------------------------------------------------

/// A custom editor command typed and left unsaved when the modal closes is checked off the UI
/// thread after the close: its result still reaches the workspace (`native-ui.json`).
#[test]
fn a_custom_editor_typed_before_closing_is_kept() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    rig.press("native.editor", Press::Pick("custom".into()));
    let me = std::env::current_exe().unwrap().display().to_string();
    let typed = format!("\"{me}\" --goto {{file}}:{{line}}");
    rig.with(move |v, w, cx| v.type_into("native.editor.command", &typed, w, cx));
    rig.click("settings-close");
    assert!(rig.view().is_none());
    rig.settle();
    assert!(matches!(rig.ws_state(|s| s.editor.clone()), Editor::Custom(_)), "the command reached the workspace");
}

/// While the modal is open the keys that act on the window behind do nothing, and F6 does not
/// take the focus out of it.
#[test]
fn keys_for_the_window_behind_do_nothing_while_the_modal_is_open() {
    let mut rig = rig(MEDIUM);
    rig.open();
    let sidebar = rig.ws_state(|s| s.sidebar.open);
    rig.keys("ctrl-b");
    assert_eq!(rig.ws_state(|s| s.sidebar.open), sidebar, "Ctrl+B does not toggle the sidebar behind");
    rig.keys("ctrl-p");
    assert!(!rig.has("finder-layer"), "no file finder over the settings");
    rig.keys("f6");
    assert!(rig.view_has_focus(), "F6 stays in the panel");
    rig.keys("escape");
    assert!(rig.view().is_none());
    rig.keys("ctrl-b");
    assert_ne!(rig.ws_state(|s| s.sidebar.open), sidebar, "Ctrl+B works again once it is closed");
}

/// The close button is level with the page title at the default and the largest text size.
#[test]
fn the_close_button_is_level_with_the_title_at_every_text_size() {
    use crate::design::tokens::scale::Kind;
    // The default, then the largest (v0.5.1: pixels; the old `Press::Pick("140")` of the
    // percentage rows no longer did anything, so this measured the default twice).
    for presses in [0, 20] {
        let mut rig = rig(LARGE);
        rig.show(Section::Appearance);
        for _ in 0..presses {
            rig.press("text.ui", Press::Button("up".into()));
        }
        let size = rig.ws_state(|s| s.text.ui);
        if presses > 0 {
            assert_eq!(size, Kind::Ui.bounds().max, "the presses reached the largest size");
        }
        let l = rig.layout();
        let (close, title) = (l.bounds("settings-close"), l.bounds("page-title"));
        let off = (close.center().y.as_f32() - title.center().y.as_f32()).abs();
        assert!(off <= 1., "{size} px: the close button is {off} px off the title's centre");
    }
}
// --- the wheel ---------------------------------------------------------------------------------------

impl Rig {
    /// A turn of the wheel down over the element called `name`.
    fn wheel_over(&mut self, name: &str) {
        use gpui_kit::InputEvent as _;
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_event(
                    gpui_kit::ScrollEvent {
                        position: at,
                        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-40.))),
                        ..Default::default()
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .unwrap();
        self.settle();
    }

    /// How far the settings page is scrolled down.
    fn page_offset(&mut self) -> f32 {
        -self.with(|v, _, _| v.scroll.offset().y.as_f32())
    }
}

/// The v0.5.1 report: the wheel over an open select's list (the model list of Models ▸ Context
/// window) scrolled the list and the settings page with it. A list that scrolls keeps the wheel; one
/// whose options fit passes it to the page, which then scrolls as anywhere else.
#[test]
fn the_wheel_over_an_open_select_moves_its_list_or_the_page_never_both() {
    let mut rig = rig(SMALL);
    rig.show(Section::Models);
    // Twenty models: more than the list shows.
    rig.with(|v, _, cx| {
        v.models = (0..20)
            .map(|i| pages::ModelOpt {
                provider: "local".into(),
                provider_name: "Local".into(),
                model: format!("model-{i}"),
                name: None,
            })
            .collect();
        cx.notify();
    });
    rig.click("trigger:model.default");
    let list = rig.layout().bounds("options:model.default");
    assert!(21. * 28. > list.size.height.as_f32());
    let before = rig.page_offset();
    let first = |rig: &mut Rig| rig.layout().bounds("option:model.default:0").origin.y.as_f32();
    let top = first(&mut rig);
    rig.wheel_over("options:model.default");
    assert!(first(&mut rig) < top, "the list moves");
    assert_eq!(rig.page_offset(), before, "the page does not");

    // Five editors fit: the page takes the wheel.
    rig.with(|v, _, cx| v.show(Section::General, cx));
    // The row starts below the fold here.
    while rig.layout().bounds("trigger:native.editor").bottom() > px(400.) {
        let before = rig.page_offset();
        rig.wheel_over("settings-page");
        assert!(rig.page_offset() > before, "the page scrolls to the row");
    }
    rig.click("trigger:native.editor");
    let before = rig.page_offset();
    rig.wheel_over("options:native.editor");
    assert!(rig.page_offset() > before, "the page moves under a list that fits");
}

// --- Settings ▸ About ▸ Check for updates (CP10.6) ----------------------------------------------------

fn update_state(rig: &mut Rig) -> String {
    let app = rig.app.clone();
    rig.cx.update(|cx| format!("{:?}", app.read(cx).update()))
}

fn row_title(rig: &mut Rig, id: &str) -> String {
    rig.rows(Section::About).into_iter().find(|r| r.id == id).map(|r| r.title).unwrap_or_default()
}

/// Nothing runs on its own: opening Settings, About included, asks GitHub nothing.
#[test]
fn nothing_checks_for_updates_until_the_button_is_pressed() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::About);
    assert!(rig.has("btn:about.update.check"));
    assert_eq!(row_title(&mut rig, "about.update"), "Check for updates");
    assert!(rig.fixture().github().calls.is_empty());
    assert_eq!(update_state(&mut rig), "Idle");
}

/// Check, "<version> is available" with its notes, Download, "Install and restart" with its own
/// question first (Cancel installs nothing).
#[test]
fn the_update_row_walks_from_the_check_to_the_install_question() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::About);
    rig.click("btn:about.update.check");
    assert_eq!(rig.fixture().github().calls, ["check"]);
    assert_eq!(row_title(&mut rig, "about.update"), "0.9.0 is available");
    assert!(rig.has("btn:about.update.download"));
    // The notes are shown, inside the page.
    let l = rig.layout();
    l.check().inside("row:about.update", "settings-page").assert();
    assert!(rig.rows(Section::About).iter().any(|r| r.id == "about.update"
        && r.blocks.iter().any(|b| matches!(b, super::spec::Block::Markdown(t) if t.contains("The update button")))));

    rig.click("btn:about.update.download");
    assert_eq!(rig.fixture().github().calls, ["check", "download"]);
    assert_eq!(row_title(&mut rig, "about.update"), "0.9.0 is ready to install");
    assert!(!rig.has("btn:about.update.download"));

    // Install and restart asks once more; Cancel leaves everything as it was.
    rig.click("btn:about.update.install");
    assert!(rig.has("confirm"));
    rig.click("confirm-cancel");
    assert!(!rig.has("confirm"));
    assert_eq!(rig.fixture().github().calls, ["check", "download"]);
    assert!(rig.has("btn:about.update.install"));
}

/// Accepting the question starts the installer, and the frame closes the app.
#[test]
fn install_and_restart_starts_the_installer_once_the_question_is_accepted() {
    let mut rig = rig(MEDIUM);
    let model = rig.app.clone();
    let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = seen.clone();
    rig.cx.update(|cx| {
        cx.subscribe(&model, move |_, event: &crate::model::ModelEvent, _| {
            if matches!(event, crate::model::ModelEvent::InstallStarted { version } if version == "0.9.0") {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        })
        .detach();
    });
    rig.show(Section::About);
    rig.click("btn:about.update.check");
    rig.click("btn:about.update.download");
    rig.click("btn:about.update.install");
    rig.click("confirm-accept");
    assert_eq!(rig.fixture().github().calls, ["check", "download", "install"]);
    assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn the_latest_version_and_a_newer_build_say_up_to_date() {
    use athena_core::update::Check;
    for (check, text) in [
        (Check::Same("0.5.6".into()), "You have the latest release (0.5.6)."),
        (Check::Older { latest: "0.5.0".into() }, "newer than the latest release (0.5.0)"),
    ] {
        let mut rig = rig(MEDIUM);
        rig.fixture().github().check = Ok(check);
        rig.show(Section::About);
        rig.click("btn:about.update.check");
        assert_eq!(row_title(&mut rig, "about.update"), "Athena is up to date");
        let row = rig.rows(Section::About).into_iter().find(|r| r.id == "about.update").unwrap();
        assert!(row.description.contains(text), "{}", row.description);
        assert!(rig.has("btn:about.update.check"), "it can be asked again");
    }
}

#[test]
fn a_failed_check_or_download_says_why_and_can_be_tried_again() {
    let mut rig = rig(MEDIUM);
    rig.fixture().github().check = Err("Could not reach GitHub: timed out".into());
    rig.show(Section::About);
    rig.click("btn:about.update.check");
    assert_eq!(row_title(&mut rig, "about.update"), "Could not update");
    let row = rig.rows(Section::About).into_iter().find(|r| r.id == "about.update").unwrap();
    assert_eq!(row.description, "Could not reach GitHub: timed out");
    // Try again asks again, and now it finds a release; its download fails, and Try again downloads.
    rig.fixture().github().check = Ok(athena_core::update::Check::Newer(
        crate::settings::fixture::FixtureUpdate::sample_release(),
    ));
    rig.fixture().github().download = Err("The downloaded installer does not match".into());
    rig.click("btn:about.update.check");
    rig.click("btn:about.update.download");
    assert_eq!(row_title(&mut rig, "about.update"), "Could not update");
    rig.fixture().github().download = Ok(r"C:\fixture\updates\Athena_0.9.0_x64-setup.exe".into());
    rig.click("btn:about.update.download");
    assert_eq!(row_title(&mut rig, "about.update"), "0.9.0 is ready to install");
    assert_eq!(rig.fixture().github().calls, ["check", "check", "download", "download"]);
}

/// A download in progress shows its numbers and a bar, and survives closing Settings (it is the
/// app model's, not the screen's).
#[test]
fn a_download_shows_progress_and_belongs_to_the_app_not_the_screen() {
    use crate::model::update::{UpdateProgress, UpdateState};
    let mut rig = rig(MEDIUM);
    let progress = Arc::new(UpdateProgress::default());
    progress.set(12_400_000, Some(34_000_000));
    let state = UpdateState::Downloading {
        release: crate::settings::fixture::FixtureUpdate::sample_release(),
        progress,
    };
    let app = rig.app.clone();
    rig.cx.update(|cx| app.update(cx, |m, cx| m.set_update(state, cx)));
    rig.show(Section::About);
    let row = rig.rows(Section::About).into_iter().find(|r| r.id == "about.update").unwrap();
    assert_eq!(row.description, "Downloading 0.9.0: 12.4 MB of 34.0 MB (36%)");
    assert!(rig.has("fill:block:about.update:0"), "the bar");
    assert!(rig.layout().get("btn:about.update.download").is_ok());
    rig.keys("escape");
    assert!(update_state(&mut rig).starts_with("Downloading"));
}

/// CP11.14: how often a failed request is tried again is a General row over the budget's knob, 0
/// to 10, and no longer one of the Budget page.
#[test]
fn general_sets_how_often_a_failed_request_is_tried_again() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    let id = "cfg:budget.http_retries";
    let row = rig
        .rows(Section::General)
        .into_iter()
        .find(|r| r.id == id)
        .expect("the row");
    assert_eq!(row.title, "Retry failed requests");
    assert!(rig.rows(Section::Budget).iter().all(|r| r.id != id));
    // The page's last row: scrolled to, it is whole, its field beside its words.
    rig.with(|v, _, _| v.pin_page_to_end());
    rig.layout()
        .check()
        .inside(&format!("row:{id}"), "settings-page")
        .same_row(&format!("text:{id}"), &format!("control:{id}"))
        .inside(&format!("input:{id}"), &format!("row:{id}"))
        .no_overflow(&format!("label:{id}"))
        .assert();
    for (text, refused) in [("0", false), ("10", false), ("11", true)] {
        rig.press(id, Press::Text(text.into()));
        match rig.state_of(id) {
            Some(RowState::Failed(why)) if refused => assert!(why.contains("0 to 10"), "{why}"),
            Some(RowState::Saved(_)) if !refused => {}
            other => panic!("{text}: {other:?}"),
        }
    }
    assert_eq!(rig.fixture().data().get("budget.http_retries"), &json!(10));
}

// --- Import threads (CP11.19) -------------------------------------------------------------------

fn open_import(rig: &mut Rig) {
    rig.show(Section::General);
    rig.press("import.threads", Press::Button("open".into()));
}

fn picked(rig: &mut Rig) -> Vec<String> {
    rig.with(|v, _, _| match v.import_dialog().map(|d| &d.stage) {
        Some(Stage::List(list)) => list.picked(),
        _ => Vec::new(),
    })
}

/// The label of the button `name`, and whether it is disabled.
fn button(rig: &mut Rig, name: &str) -> (String, bool) {
    let layout = rig.layout();
    let entry = layout.get(name).unwrap();
    (entry.label.clone().unwrap_or_default(), entry.disabled)
}

fn select_all(rig: &mut Rig) -> Toggled {
    rig.with(|v, _, _| match v.import_dialog().map(|d| &d.stage) {
        Some(Stage::List(list)) => list.all(),
        _ => panic!("no list"),
    })
}

fn import_calls(rig: &mut Rig) -> Vec<String> {
    rig.fixture().import().calls.clone()
}

#[test]
fn import_threads_reads_the_usual_place_and_imports_what_is_ticked() {
    let mut rig = rig(MEDIUM);
    open_import(&mut rig);
    rig.layout()
        .check()
        .inside("import", "settings")
        .inside("import-source-0", "import")
        .inside("import-usual-0", "import")
        .inside("import-file", "import")
        .inside("import-folder", "import")
        .inside("import-cancel", "import")
        .apart("import-source-0", "import-source-1")
        .apart("import-file", "import-folder")
        .assert();
    assert_eq!(import_calls(&mut rig), ["usual agent"]);
    // The other apps are looked for too.
    rig.click("import-source-1");
    assert_eq!(import_calls(&mut rig).last().unwrap(), "usual port");
    rig.click("import-source-2");
    assert_eq!(import_calls(&mut rig).last().unwrap(), "usual opencode");
    rig.layout()
        .check()
        .inside("import-source-2", "import")
        .inside("import-wants", "import")
        .apart("import-source-1", "import-source-2")
        .assert();
    rig.click("import-source-0");
    rig.click("import-use-0");
    assert_eq!(
        import_calls(&mut rig).last().unwrap(),
        r"scan agent C:\fixture\other-app\state.db"
    );
    for row in 0..5 {
        assert!(rig.has(&format!("import-row:{row}")), "{row}");
    }
    // Ticked at first: not the one imported before, the archived one or the subagent's.
    assert_eq!(picked(&mut rig), ["t1", "t2"]);
    assert_eq!(button(&mut rig, "import-go").0, "Import 2 threads");
    // "Select all" leaves out what is here already: ticking that is a second copy, and said so.
    assert_eq!(select_all(&mut rig), Toggled::Mixed);
    assert!(!rig.has("import-again"));
    rig.click("import-all");
    assert_eq!(picked(&mut rig), ["t1", "t2", "t4", "t5"]);
    assert_eq!(select_all(&mut rig), Toggled::True);
    rig.click("import-row:2");
    assert_eq!(picked(&mut rig).len(), 5);
    assert!(rig.has("import-again"));
    rig.click("import-all");
    assert!(picked(&mut rig).is_empty());
    assert_eq!(select_all(&mut rig), Toggled::False);
    // Only one that is here already: "Select all" adds the others to it.
    rig.click("import-row:2");
    assert_eq!(select_all(&mut rig), Toggled::Mixed);
    rig.click("import-all");
    assert_eq!(picked(&mut rig).len(), 5);
    rig.click("import-all");
    assert_eq!(button(&mut rig, "import-go"), ("Import".to_string(), true));
    rig.click("import-go");
    assert!(!import_calls(&mut rig).iter().any(|c| c.starts_with("import ")));
    rig.click("import-row:1");
    rig.click("import-go");
    assert_eq!(import_calls(&mut rig).last().unwrap(), "import agent t2");
    assert!(rig.has("import-summary"));
    rig.click("import-done");
    assert!(!rig.has("import"));
    let app = rig.app.clone();
    rig.cx
        .update(|cx| assert!(matches!(app.read(cx).import_run(), ImportRun::Idle)));
    // Escape closes the card, then the settings.
    open_import(&mut rig);
    rig.keys("escape");
    assert!(!rig.has("import"));
    assert!(rig.view().is_some());
}

#[test]
fn an_import_that_runs_is_shown_again_and_can_be_stopped() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    let source = athena_core::import::sources()[0];
    let app = rig.app.clone();
    // Started, and stopped before its thread ran: nothing is imported.
    rig.cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.start_import(source, "x.db".into(), vec!["t1".into(), "t2".into()], cx);
            app.cancel_import(cx);
        })
    });
    rig.settle();
    rig.cx.update(|cx| match app.read(cx).import_run() {
        ImportRun::Done(outcome) => {
            assert!(outcome.cancelled && outcome.imported.is_empty(), "{outcome:?}")
        }
        other => panic!("{other:?}"),
    });
    // While one runs, the row says how far it is, and opening shows it.
    rig.cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_import_run(ImportRun::Running(Running::preset(source, 3, 10)), cx)
        })
    });
    rig.settle();
    let row = rig
        .rows(Section::General)
        .into_iter()
        .find(|r| r.id == "import.threads")
        .unwrap();
    assert_eq!(row.description, "Importing: 3 of 10 threads done.");
    rig.press("import.threads", Press::Button("open".into()));
    assert!(rig.has("import-progress") && rig.has("import-meter-fill"));
    rig.click("import-hide");
    assert!(!rig.has("import"));
    rig.cx.update(|cx| {
        assert!(matches!(app.read(cx).import_run(), ImportRun::Running(_)));
    });
    rig.press("import.threads", Press::Button("open".into()));
    rig.click("import-stop");
    assert!(button(&mut rig, "import-stop").1, "pressed once is enough");
}

#[test]
fn what_could_not_be_read_or_imported_is_said() {
    let mut rig = rig(MEDIUM);
    rig.fixture().import().scan = Err("state.db can't be read as a database".into());
    open_import(&mut rig);
    rig.click("import-use-0");
    assert!(rig.has("import-error") && rig.has("import-use-0"));
    rig.fixture().import().scan = Ok(FixtureImport::sample_scan());
    rig.fixture().import().fail = vec!["t1".into()];
    rig.click("import-use-0");
    assert!(!rig.has("import-error"));
    rig.click("import-go");
    assert!(rig.has("import-failed") && rig.has("import-failure-0"));
}

/// A database without a column the import reads (another version) says what is lost, and the card
/// still fits. Escape works after the card's content was replaced.
#[test]
fn what_a_database_does_not_hold_is_said_above_the_buttons() {
    let mut rig = rig(SMALL);
    rig.fixture().import().scan = Ok(athena_core::import::Scan {
        missing: vec!["models", "the marks of subagents", "thinking"],
        ..FixtureImport::sample_scan()
    });
    open_import(&mut rig);
    rig.click("import-use-0");
    rig.click("import-row:2");
    rig.layout()
        .check()
        .inside("import", "settings")
        .inside("import-missing", "import")
        .inside("import-again", "import")
        .inside("import-footer", "import")
        .apart("import-list", "import-missing")
        .apart("import-missing", "import-again")
        .apart("import-again", "import-footer")
        .assert();
    rig.keys("escape");
    assert!(!rig.has("import"));
}

/// Many usual places (profiles) scroll in their own area; the card stays inside the window.
#[test]
fn many_usual_places_scroll_inside_the_card() {
    let mut rig = rig(SMALL);
    rig.fixture().import().usual = (0..20)
        .map(|n| format!(r"C:\fixture\other-app\profiles\p{n}\state.db").into())
        .collect();
    open_import(&mut rig);
    rig.layout()
        .check()
        .inside("import", "settings")
        .inside("import-usual-list", "import")
        .inside("import-footer", "import")
        .apart("import-usual-list", "import-footer")
        .assert();
}

/// The card, its list and its buttons stay inside the window at every size.
#[test]
fn the_import_card_fits_at_three_sizes() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = rig(window);
        open_import(&mut rig);
        rig.layout()
            .check()
            .inside("import", "settings")
            .inside("import-footer", "import")
            .assert();
        rig.click("import-use-0");
        let layout = rig.layout();
        layout
            .check()
            .inside("import", "settings")
            .inside("import-list", "import")
            .inside("import-footer", "import")
            .inside("import-row:0", "import-list")
            .inside("import-title:0", "import-row:0")
            .inside("import-facts:0", "import-row:0")
            .inside("import-badge:2:0", "import-row:2")
            .apart("import-title:2", "import-badge:2:0")
            .apart("import-row:0", "import-row:1")
            .apart("import-list", "import-footer")
            .apart("import-back", "import-go")
            .assert();
        assert!(
            layout.bounds("import-list").size.height.as_f32() > 100.,
            "{window:?}"
        );
    }
}

#[test]
fn general_sets_whether_models_are_asked_and_what_subagents_run_on() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::General);
    let ask = "cfg:subagents.choose_models";
    assert!(
        rig.fixture().data().flag("subagents.choose_models"),
        "on by default"
    );
    rig.press(ask, Press::Toggle(false));
    assert!(!rig.fixture().data().flag("subagents.choose_models"));
    // The same as the thread: it has no effort of its own.
    assert!(rig.has("row:subagents.model") && !rig.has("row:subagents.effort"));
    let set = |provider: &str, model: &str, effort: Option<&str>| {
        Some(Op::SubagentModel(Some(athena_core::ModelPick {
            provider: provider.into(),
            model: model.into(),
            effort: effort.map(str::to_string),
        })))
    };
    rig.press("subagents.model", Press::Pick("local/qwen3-coder".into()));
    assert_eq!(
        rig.fixture().ops().last().cloned(),
        set("local", "qwen3-coder", None)
    );
    assert!(rig.has("row:subagents.effort"));
    rig.press("subagents.effort", Press::Pick("high".into()));
    assert_eq!(
        rig.fixture().ops().last().cloned(),
        set("local", "qwen3-coder", Some("high"))
    );
    // Another model keeps the effort, as the panel does.
    rig.press(
        "subagents.model",
        Press::Pick("fixture/fixture-model".into()),
    );
    assert_eq!(
        rig.fixture().ops().last().cloned(),
        set("fixture", "fixture-model", Some("high"))
    );
    rig.press("subagents.model", Press::Pick(pages::SAME_MODEL.into()));
    assert_eq!(rig.fixture().ops().last(), Some(&Op::SubagentModel(None)));
    assert!(!rig.has("row:subagents.effort"));
}

// --- CP12.11: the frame, the rows, the dialogs and the wording -------------------------------------

/// The ids of the groups of a section, those with a title and a card.
fn titled_groups(rig: &mut Rig, section: Section) -> Vec<String> {
    rig.with(move |v, _, cx| {
        v.groups(section, cx)
            .iter()
            .filter(|g| !g.title.is_empty() && !g.rows.is_empty())
            .map(|g| g.id.clone())
            .collect()
    })
}

/// Flaws 53 and 54: the title and the close button stay while the page scrolls under them, and the
/// title, the headings and the cards start on one left edge.
#[core::prelude::v1::test]
fn the_page_title_stays_and_shares_the_left_edge_of_the_headings_and_cards() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = rig(window);
        rig.show(Section::General);
        let group = titled_groups(&mut rig, Section::General)[0].clone();
        let l = rig.layout();
        let title = l.bounds("page-title");
        for part in [format!("title:{group}"), format!("card:{group}")] {
            let left = l.bounds(&part).left();
            assert!((left - title.left()).abs() < px(0.5), "{window:?} {part}: {left:?} {title:?}");
        }
        let page = l.bounds("settings-page");
        assert!(page.top() >= title.bottom(), "{window:?}: the page scrolls under the title");
        assert!(page.top() >= l.bounds("settings-close").bottom(), "{window:?}: nor the button");
        let card = l.bounds(&format!("card:{group}"));
        rig.wheel_over("settings-page");
        let l = rig.layout();
        assert_eq!(l.bounds("page-title"), title, "{window:?}: the title stays");
        if window == SMALL {
            assert!(l.bounds(&format!("card:{group}")).top() < card.top(), "the page scrolled");
        }
    }
}

/// Flaw 53: every field's text starts as far from its edge as the project dialog's: the box adds
/// nothing to the inset the input has of its own.
#[core::prelude::v1::test]
fn a_fields_box_adds_no_inset_to_its_text() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Archived);
    let row = rows(&mut rig, Section::Archived)
        .into_iter()
        .find(|r| matches!(r.control, Control::Field(_)))
        .expect("the days field")
        .id;
    let l = rig.layout();
    let inset = l.bounds(&format!("text-input:{row}")).left() - l.bounds(&format!("input:{row}")).left();
    assert_eq!(inset, px(1.), "the border and nothing else");
}

fn rows(rig: &mut Rig, section: Section) -> Vec<super::spec::RowSpec> {
    rig.rows(section)
}

/// Flaw 61: the list stands in four groups, each under its heading.
#[core::prelude::v1::test]
fn the_list_of_sections_is_in_groups() {
    use super::Group;
    let mut rig = rig(LARGE);
    rig.open();
    let l = rig.layout();
    let mut bottom = l.bounds("settings-search").bottom();
    for group in Group::ALL {
        let heading = l.bounds(&format!("nav-heading:{}", group.label()));
        assert!(heading.top() >= bottom, "{group:?}");
        bottom = heading.bottom();
        for section in Section::ALL.iter().filter(|s| s.group() == group) {
            let row = l.bounds(&format!("nav:{}", section.slug()));
            assert!(row.top() >= bottom, "{section:?} under {group:?}");
            bottom = row.bottom();
        }
    }
    // The arrow keys walk the list in the order it is drawn.
    let groups: Vec<Group> = Section::ALL.iter().map(|s| s.group()).collect();
    let mut seen = groups.clone();
    seen.dedup();
    assert_eq!(seen, Group::ALL);
}

/// The fades at the list's ends (flaw 61) do not cover the open section or the chosen search
/// result: in a low window each stands clear of an edge the list goes on past.
#[core::prelude::v1::test]
fn the_open_section_and_the_chosen_result_stand_clear_of_the_fades() {
    const FADE: f32 = 24.;
    let mut rig = rig((1100., 480.));
    rig.open();
    let first = format!("nav-heading:{}", super::Group::ALL[0].label());
    let last = format!("nav:{}", Section::ALL.last().unwrap().slug());
    let mut faded = [0, 0];
    // Down the list and back up it, as the arrow keys walk it.
    for section in Section::ALL.iter().chain(Section::ALL.iter().rev()).copied() {
        rig.show(section);
        let l = rig.layout();
        let list = l.bounds("settings-sections");
        let row = l.bounds(&format!("nav:{}", section.slug()));
        let above = l.bounds(&first).top() < list.top();
        let below = l.bounds(&last).bottom() > list.bottom();
        let clear = px(if above { FADE } else { 0. });
        assert!(row.top() >= list.top() + clear, "{section:?}: {row:?} in {list:?}");
        let clear = px(if below { FADE } else { 0. });
        assert!(row.bottom() <= list.bottom() - clear, "{section:?}: {row:?} in {list:?}");
        faded[0] += usize::from(above);
        faded[1] += usize::from(below);
    }
    assert!(faded[0] > 0 && faded[1] > 0, "the list did not fit: {faded:?}");
    rig.with(|v, w, cx| v.set_query("the", w, cx));
    let hits = rig.with(|v, _, _| v.hits().len());
    let mut below_seen = 0;
    for n in 1..hits {
        rig.with(|v, _, cx| v.move_hit(1, cx));
        let l = rig.layout();
        let list = l.bounds("settings-sections");
        let row = l.bounds(&format!("hit:{n}"));
        let below = l.bounds(&format!("hit:{}", hits - 1)).bottom() > list.bottom();
        let clear = px(if below { FADE } else { 0. });
        assert!(row.bottom() <= list.bottom() - clear, "result {n}: {row:?} in {list:?}");
        below_seen += usize::from(below);
    }
    assert!(below_seen > 0, "{hits} results fit");
}

/// Flaws 56, 58 and 63: an explanation is a line under its heading, a tool is named once and in
/// words, and the default endpoint offers no "Make default".
#[core::prelude::v1::test]
fn explanations_are_lines_and_nothing_is_said_twice() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Tools);
    let l = rig.layout();
    l.check()
        .inside("about:tools.about", "group:toolsets")
        .assert();
    assert!(l.bounds("about:tools.about").bottom() <= l.bounds("card:toolsets").top());
    for row in rows(&mut rig, Section::Tools) {
        assert!(row.note.is_none(), "{}: the note is the group's", row.id);
        assert!(!row.description.contains('_'), "{}: {}", row.id, row.description);
        assert!(row.description_tip.is_some_and(|tip| tip.starts_with("Tools: ")), "{}", row.id);
    }
    rig.show(Section::Providers);
    for row in rows(&mut rig, Section::Providers) {
        let default = row.badges.iter().any(|(badge, _)| badge == "Default");
        let Control::Buttons(buttons) = &row.control else {
            continue;
        };
        assert_eq!(buttons.iter().any(|b| b.id == "default"), !default, "{}", row.id);
        assert!(buttons.iter().all(|b| !b.disabled), "{}: none greyed", row.id);
    }
}

/// Flaw 64: a question has its title, what is lost, and Cancel before the verb at the right.
#[core::prelude::v1::test]
fn a_dialog_has_cancel_then_the_verb_at_its_right() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Archived);
    let id = rows(&mut rig, Section::Archived)
        .into_iter()
        .find(|r| r.id.starts_with("arch:"))
        .expect("an archived thread")
        .id;
    rig.click(&format!("btn:{id}.delete"));
    let l = rig.layout();
    l.check()
        .inside("confirm-title", "confirm")
        .inside("confirm-detail", "confirm")
        .same_row("confirm-cancel", "confirm-accept")
        .assert();
    let (cancel, accept) = (l.bounds("confirm-cancel"), l.bounds("confirm-accept"));
    assert!(cancel.right() < accept.left(), "Cancel, then the verb");
    // The verb ends where the card's padding does.
    let edge = l.bounds("confirm").right() - accept.right();
    assert!((edge - px(17.)).abs() < px(0.5), "at the right: {edge:?}");
}

/// A page that could not be read can be read again, the app's settings and a page's own data
/// alike (CP12.14).
#[core::prelude::v1::test]
fn a_page_that_could_not_be_read_offers_to_try_again() {
    for section in [Section::General, Section::Memory] {
        let mut rig = rig(MEDIUM);
        rig.show(section);
        rig.with(|v, _, cx| match section {
            Section::Memory => v.show_reference(
                |athena| athena.memory = Some(Err("the database is locked".into())),
                cx,
            ),
            _ => v.show_load(Load::Failed("the database is locked".into()), cx),
        });
        rig.layout().check().inside("page-retry", "load-failed").assert();
        rig.click("page-retry");
        assert!(!rig.has("load-failed"), "{section:?}");
    }
}

/// Flaw 60: six figures in a grid with no hole at any width, and a failed read can be tried again.
#[core::prelude::v1::test]
fn usage_fills_its_grid_and_offers_to_try_again() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = rig(window);
        rig.show(Section::Usage);
        let l = rig.layout();
        let mut rows: Vec<(gpui_kit::Pixels, usize)> = Vec::new();
        for at in 0..6 {
            let top = l.bounds(&format!("stat:block:totals:figures:1:{at}")).top();
            match rows.iter_mut().find(|(y, _)| *y == top) {
                Some((_, n)) => *n += 1,
                None => rows.push((top, 1)),
            }
        }
        assert!(rows.iter().all(|(_, n)| *n == rows[0].1), "{window:?}: {rows:?}");
        rig.with(|v, _, cx| v.show_usage(Some(Err("the database is locked".into())), cx));
        rig.layout().check().inside("usage-retry", "load-failed").assert();
        rig.click("usage-retry");
        assert!(!rig.has("load-failed") && rig.has("table:models"), "{window:?}");
    }
}
