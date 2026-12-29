//! The right-click menus and the selection in tool content (CP8.6): what each target offers; a
//! drag that selects in a card's output (past its visible lines, while output arrives, without
//! opening or closing anything); Copy through the menu with the pointer and the keys; Copy
//! message; a text field's menu (and that it is not "leaving the field"); the file view's.
//!
//! These run in GPUI Kit's `TestAppContext` under a real `Root` (the menu layer is a root plugin,
//! and it follows the drag), with its fixed-width fake text; the clipboard is the test platform's,
//! never the user's.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use core::prelude::v1::test;
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, Context, Entity, IntoElement,
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    Render, Subscription, TestAppContext, VisualTestContext, Window, WindowBounds,
    WindowOptions,
    component::input::{Input, InputEvent, InputState},
    div, point, px, size,
    test::TestEventExt as _,
};
use athena_core::CoreEvent;
use serde_json::json;

use super::*;
use crate::model::{
    AppModel, FixtureBackend,
    fixture::{self, NOW_MS},
};
use crate::testing::Layout;
use crate::theme::ThemeChoice;
use crate::thread::ThreadView;
use crate::thread::data::{HistoryItem, PAGE};
use crate::thread::model::{RowKind, ThreadModel};
use crate::thread::recording::Recorded;

fn nothing() -> Run {
    Rc::new(|_, _| {})
}

fn item(text: &str) -> Option<gpui_kit::ClipboardItem> {
    Some(gpui_kit::ClipboardItem::new_string(text.to_string()))
}

fn labels(items: &[Item]) -> Vec<String> {
    items.iter().map(Item::describe).collect()
}

// --- what each target offers --------------------------------------------------------------------

#[test]
fn a_selection_offers_copy_and_nothing_selected_offers_nothing() {
    assert_eq!(labels(&selection_items(Some("x".into()))), ["Copy"]);
    assert!(selection_items(None).is_empty());
}

#[test]
fn a_message_offers_copy_message_and_copy_too_with_a_selection() {
    assert_eq!(
        labels(&message_items(None, item("**hi**"))),
        ["Copy message"]
    );
    assert_eq!(
        labels(&message_items(Some("hi".into()), item("**hi**"))),
        ["Copy", "Copy message"]
    );
    assert!(message_items(None, item("")).is_empty());
}

#[test]
fn the_file_view_offers_only_what_works_on_what_it_shows() {
    let source = file_items(FileMenu {
        selected: None,
        select_all: Some(nothing()),
        copy_path: Some(nothing()),
        open_in_editor: Some(nothing()),
    });
    assert_eq!(
        labels(&source),
        ["Copy (off)", "Select all", "---", "Copy path", "Open in editor"]
    );
    // A picture or a refused path: nothing to select, perhaps nothing to open.
    let refused = file_items(FileMenu {
        selected: None,
        select_all: None,
        copy_path: Some(nothing()),
        open_in_editor: None,
    });
    assert_eq!(labels(&refused), ["Copy (off)", "---", "Copy path"]);
    // A skill that is gone: no path either.
    let gone = file_items(FileMenu {
        selected: None,
        select_all: None,
        copy_path: None,
        open_in_editor: None,
    });
    assert_eq!(labels(&gone), ["Copy (off)"]);
}

fn tree_labels(target: TreeTarget, can_paste: bool, any_open: bool) -> Vec<String> {
    labels(&tree_items(TreeMenu {
        target,
        can_paste,
        any_open,
        can_mention: true,
        run: Rc::new(|_, _, _| {}),
    }))
}

#[test]
fn the_tree_offers_what_fits_the_entry_clicked() {
    // A file: it is opened, shown, moved about, copied and renamed; nothing is made in it.
    assert_eq!(
        tree_labels(TreeTarget::File, false, true),
        [
            "Open in editor",
            "Reveal in File Explorer",
            "Open in default app",
            "---",
            "Cut",
            "Copy",
            "Paste (off)",
            "Duplicate",
            "---",
            "Copy path",
            "Copy relative path",
            "---",
            "Mention in the message",
            "---",
            "Rename",
            "Delete"
        ]
    );
    // A folder: everything, with Paste on once something was cut or copied.
    assert_eq!(
        tree_labels(TreeTarget::Folder, true, true),
        [
            "New file",
            "New folder",
            "---",
            "Reveal in File Explorer",
            "Open in default app",
            "---",
            "Cut",
            "Copy",
            "Paste",
            "Duplicate",
            "---",
            "Copy path",
            "Copy relative path",
            "---",
            "Mention in the message",
            "---",
            "Rename",
            "Delete",
            "---",
            "Collapse all"
        ]
    );
    // Collapse all is off with nothing open.
    assert!(tree_labels(TreeTarget::Folder, false, false).contains(&"Collapse all (off)".to_string()));
    // The empty part of the list is the project's own folder: made in, pasted into, shown;
    // nothing of it is renamed, cut or deleted.
    assert_eq!(
        tree_labels(TreeTarget::Background, true, true),
        [
            "New file",
            "New folder",
            "---",
            "Reveal in File Explorer",
            "Open in default app",
            "---",
            "Paste",
            "---",
            "Collapse all"
        ]
    );
}

#[test]
fn an_ignored_entry_is_looked_at_renamed_and_deleted_but_nothing_is_made_in_or_taken_from_it() {
    assert_eq!(
        tree_labels(TreeTarget::Ignored { folder: true }, true, true),
        [
            "Reveal in File Explorer",
            "Open in default app",
            "---",
            "Copy path",
            "Copy relative path",
            "---",
            "Rename",
            "Delete",
            "---",
            "Collapse all"
        ]
    );
    assert_eq!(
        tree_labels(TreeTarget::Ignored { folder: false }, true, true),
        [
            "Open in editor",
            "Reveal in File Explorer",
            "Open in default app",
            "---",
            "Copy path",
            "Copy relative path",
            "---",
            "Rename",
            "Delete"
        ]
    );
    // What Zed offers that Athena cannot do is not there, for anything.
    for target in [
        TreeTarget::File,
        TreeTarget::Folder,
        TreeTarget::Background,
        TreeTarget::Ignored { folder: true },
    ] {
        let all = tree_labels(target, true, true).join("|");
        for missing in ["Find in folder", "Compare", "Stage", "Git"] {
            assert!(!all.contains(missing), "{target:?}: {missing}");
        }
    }
}

#[gpui_kit::test]
fn every_tree_item_runs_its_own_action(cx: &mut TestAppContext) {
    init(cx);
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Nothing)).unwrap()
    });
    let mut cx = VisualTestContext::from_window(window, cx);
    let ran: Rc<RefCell<Vec<TreeAction>>> = Rc::default();
    let sink = ran.clone();
    let items = tree_items(TreeMenu {
        target: TreeTarget::Folder,
        can_paste: true,
        any_open: true,
        can_mention: true,
        run: Rc::new(move |action, _, _| sink.borrow_mut().push(action)),
    });
    cx.update(|window, cx| {
        for item in &items {
            if let Item::Entry { run, .. } = item {
                run(window, cx);
            }
        }
    });
    assert_eq!(
        *ran.borrow(),
        [
            TreeAction::NewFile,
            TreeAction::NewFolder,
            TreeAction::Reveal,
            TreeAction::OpenDefault,
            TreeAction::Cut,
            TreeAction::Copy,
            TreeAction::Paste,
            TreeAction::Duplicate,
            TreeAction::CopyPath,
            TreeAction::CopyRelativePath,
            TreeAction::Mention,
            TreeAction::Rename,
            TreeAction::Delete,
            TreeAction::CollapseAll,
        ]
    );
}

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn a_text_field_offers_cut_copy_paste_and_select_all(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let focus = cx.focus_handle();
        assert_eq!(
            labels(&field_items(true, true, true, focus.clone())),
            ["Cut", "Copy", "Paste", "---", "Select all"]
        );
        // Nothing selected in an empty field; then a read-only one.
        assert_eq!(
            labels(&field_items(false, true, false, focus.clone())),
            ["Cut (off)", "Copy (off)", "Paste", "---", "Select all (off)"]
        );
        assert_eq!(
            labels(&field_items(true, false, true, focus)),
            ["Cut (off)", "Copy", "Paste (off)", "---", "Select all"]
        );
    });
}

// --- the rig ------------------------------------------------------------------------------------

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::menu::init(cx);
        crate::keymap::bind_all(cx);
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
    });
}

fn open<V: Render + 'static>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> Entity<V> + 'static,
) -> VisualTestContext {
    open_sized(cx, 700., build)
}

fn open_sized<V: Render + 'static>(
    cx: &mut TestAppContext,
    height: f32,
    build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> Entity<V> + 'static,
) -> VisualTestContext {
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(800.), px(height)),
                })),
                ..Default::default()
            },
            cx,
            build,
        )
        .unwrap()
    });
    let mut cx = VisualTestContext::from_window(window, cx);
    frame(&mut cx);
    frame(&mut cx);
    cx
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn bounds(cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
    cx.update(|window, _| Layout::of(window).bounds(name))
}

fn there(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| Layout::of(window).get(name).is_ok())
}

fn first(cx: &mut VisualTestContext, prefix: &str) -> String {
    cx.update(|window, _| {
        Layout::of(window)
            .dump()
            .entries
            .iter()
            .find_map(|e| e.path.last().filter(|n| n.starts_with(prefix)).cloned())
    })
    .unwrap_or_else(|| panic!("nothing called {prefix}... is painted"))
}

fn at_row(cx: &mut VisualTestContext, text: &str, byte: usize) -> Point<Pixels> {
    cx.update(|_, cx| crate::select::point_of(text, byte, cx))
        .unwrap_or_else(|| panic!("no selectable row {text:?} is painted"))
}

fn visible_row(cx: &mut VisualTestContext, text: &str) -> bool {
    cx.update(|_, cx| crate::select::point_of(text, 0, cx).is_some())
}

fn click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.update(|window, cx| {
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    frame(cx);
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(to, Some(MouseButton::Left), cx);
        window.pointer_up(to, MouseButton::Left, cx);
    });
    frame(cx);
}

fn right_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position: at,
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    frame(cx);
}

fn keys(cx: &mut VisualTestContext, keystrokes: &str) {
    cx.simulate_keystrokes(keystrokes);
    frame(cx);
}

fn menu_up(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| is_open(window, cx))
}

fn selected(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| crate::select::selected_text(cx))
}

fn set_clipboard(cx: &mut VisualTestContext, text: &str) {
    let text = text.to_string();
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
}

fn clipboard(cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        cx.read_from_clipboard()
            .and_then(|i| i.text())
            .unwrap_or_default()
    })
}

fn thread(
    cx: &mut TestAppContext,
    items: Vec<HistoryItem>,
) -> (VisualTestContext, Entity<ThreadModel>) {
    thread_sized(cx, items, 700.)
}

fn thread_sized(
    cx: &mut TestAppContext,
    items: Vec<HistoryItem>,
    height: f32,
) -> (VisualTestContext, Entity<ThreadModel>) {
    init(cx);
    let backend = FixtureBackend::new(fixture::snapshot());
    backend.set_history("s", items);
    let model = cx.update(|cx| {
        cx.new(|cx| ThreadModel::with_page_size("s", backend, PAGE, cx).with_clock(|| NOW_MS))
    });
    let root = model.clone();
    let cx = open_sized(cx, height, move |window, cx| {
        cx.new(|cx| ThreadView::new(root, None, window, cx))
    });
    (cx, model)
}

fn emit(cx: &mut VisualTestContext, model: &Entity<ThreadModel>, event: CoreEvent) {
    cx.update(|_, cx| model.update(cx, |m, cx| m.on_event(&event, cx)));
    frame(cx);
}

fn numbered(n: usize) -> String {
    (1..=n)
        .map(|i| format!("line {i:02}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn command_call(cx: &mut VisualTestContext, model: &Entity<ThreadModel>) {
    emit(
        cx,
        model,
        CoreEvent::TurnStarted {
            session_id: "s".into(),
            admission_id: "a".into(),
        },
    );
    emit(
        cx,
        model,
        CoreEvent::ToolStarted {
            session_id: "s".into(),
            tool_id: "t".into(),
            name: "terminal".into(),
            args: json!({"command": "make all"}),
        },
    );
}

fn output(cx: &mut VisualTestContext, model: &Entity<ThreadModel>, text: &str) {
    emit(
        cx,
        model,
        CoreEvent::ToolProgress {
            session_id: "s".into(),
            tool_id: "t".into(),
            name: "terminal".into(),
            progress: 0.,
            message: text.into(),
        },
    );
}

fn finished(cx: &mut VisualTestContext, model: &Entity<ThreadModel>, text: &str) {
    emit(
        cx,
        model,
        CoreEvent::ToolCompleted {
            session_id: "s".into(),
            tool_id: "t".into(),
            name: "terminal".into(),
            text: json!({"output": text, "exit_code": 0, "error": null}).to_string(),
            is_error: false,
        },
    );
}

// --- selecting in a card ------------------------------------------------------------------------

#[gpui_kit::test]
fn a_drag_in_an_opened_cards_output_selects_and_copies_without_closing_the_card(
    cx: &mut TestAppContext,
) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    finished(&mut cx, &model, &numbered(30));
    let head = first(&mut cx, "entry-head:");
    let at = bounds(&mut cx, &head).center();
    click(&mut cx, at);
    let body = head.replace("entry-head", "entry-body");
    assert!(there(&mut cx, &body), "the card opened");
    assert!(!visible_row(&mut cx, "line 10"), "folded to its last lines (CP12.12)");

    let from = at_row(&mut cx, "line 12", 0);
    let to = at_row(&mut cx, "line 14", 4);
    drag(&mut cx, from, to);
    assert_eq!(selected(&mut cx).as_deref(), Some("line 12\nline 13\nline"));
    assert!(there(&mut cx, &body), "a drag does not toggle the card");
    set_clipboard(&mut cx, "NOTHING COPIED");
    // Ctrl+C itself.
    keys(&mut cx, "ctrl-c");
    assert_eq!(clipboard(&mut cx), "line 12\nline 13\nline");

    // A press elsewhere drops it.
    click(&mut cx, point(px(780.), px(660.)));
    assert_eq!(selected(&mut cx), None);
}

/// A finished output has no scroll of its own (CP12.12): a drag held below the conversation
/// scrolls that, and what is copied includes lines that were never on screen together.
#[gpui_kit::test]
fn a_drag_held_below_a_long_finished_output_scrolls_the_conversation(cx: &mut TestAppContext) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    finished(&mut cx, &model, &numbered(90));
    let head = first(&mut cx, "entry-head:");
    let at = bounds(&mut cx, &head).center();
    click(&mut cx, at);
    let fold = head.replace("entry-head", "fold-button");
    let at = bounds(&mut cx, &fold).center();
    click(&mut cx, at);
    assert!(visible_row(&mut cx, "line 01") && !visible_row(&mut cx, "line 90"));

    let from = at_row(&mut cx, "line 01", 0);
    let below = point(from.x + px(300.), px(699.));
    cx.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(below, Some(MouseButton::Left), cx);
    });
    for _ in 0..120 {
        cx.executor().advance_clock(Duration::from_millis(70));
        frame(&mut cx);
    }
    cx.update(|window, cx| window.pointer_up(below, MouseButton::Left, cx));
    frame(&mut cx);
    assert_eq!(selected(&mut cx), Some(numbered(90)), "every line, once");
}

#[gpui_kit::test]
fn selected_live_output_is_held_in_the_card_that_is_open_by_itself(cx: &mut TestAppContext) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    output(&mut cx, &model, "line 01\nline 02\nline 03");
    let head = first(&mut cx, "entry-head:");
    let body = head.replace("entry-head", "entry-body");
    let held = head.replace("entry-head", "output-held");

    let from = at_row(&mut cx, "line 02", 0);
    let to = at_row(&mut cx, "line 03", 7);
    drag(&mut cx, from, to);
    assert_eq!(selected(&mut cx).as_deref(), Some("line 02\nline 03"));
    assert!(there(&mut cx, &body), "a running command is open on its output by itself");
    assert!(!there(&mut cx, &held), "nothing new has arrived");

    output(&mut cx, &model, &numbered(30));
    assert_eq!(selected(&mut cx).as_deref(), Some("line 02\nline 03"));
    assert!(visible_row(&mut cx, "line 02"), "the selected lines stay");
    assert!(!visible_row(&mut cx, "line 30"), "the new ones wait");
    assert!(there(&mut cx, &held), "and the card says so");

    click(&mut cx, point(px(780.), px(660.)));
    assert_eq!(selected(&mut cx), None);
    assert!(visible_row(&mut cx, "line 30"), "the newest lines are back");
    assert!(!there(&mut cx, &held));

    // Held above the list, it scrolls, and what is copied includes lines that were never on
    // screen together.
    let from = at_row(&mut cx, "line 30", 7);
    let list = bounds(&mut cx, &head.replace("entry-head", "output"));
    let above = point(list.left() + px(1.), list.top() - px(60.));
    cx.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(above, Some(MouseButton::Left), cx);
    });
    for _ in 0..60 {
        cx.executor().advance_clock(Duration::from_millis(70));
        frame(&mut cx);
    }
    cx.update(|window, cx| window.pointer_up(above, MouseButton::Left, cx));
    frame(&mut cx);
    let text = selected(&mut cx).expect("a selection");
    // Above the list the selection goes on into the command's own line.
    assert!(text.ends_with(&numbered(30)), "every line between, once: {text:?}");
}

#[gpui_kit::test]
fn a_selection_whose_text_is_gone_from_the_screen_is_dropped(cx: &mut TestAppContext) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    output(&mut cx, &model, "line 01\nline 02\nline 03");
    let from = at_row(&mut cx, "line 01", 0);
    let to = at_row(&mut cx, "line 02", 7);
    drag(&mut cx, from, to);
    assert_eq!(selected(&mut cx).as_deref(), Some("line 01\nline 02"));
    // The command ends: its open card (where the selection was) closes. Ctrl+C must
    // not copy text nobody sees any more.
    finished(&mut cx, &model, "line 01\nline 02\nline 03");
    frame(&mut cx);
    assert_eq!(selected(&mut cx), None);
    set_clipboard(&mut cx, "NOTHING COPIED");
    keys(&mut cx, "ctrl-c");
    assert_eq!(clipboard(&mut cx), "NOTHING COPIED");
}

// --- the menu -----------------------------------------------------------------------------------

#[gpui_kit::test]
fn the_menu_closes_on_the_wheel_and_when_the_focus_goes_elsewhere(cx: &mut TestAppContext) {
    let (mut cx, model) = thread(cx, Vec::new());
    // Focus events are sent in the active window only.
    cx.update(|window, _| window.activate_window());
    command_call(&mut cx, &model);
    output(&mut cx, &model, "line 01\nline 02\nline 03");
    let from = at_row(&mut cx, "line 01", 0);
    let to = at_row(&mut cx, "line 02", 7);
    drag(&mut cx, from, to);
    right_click(&mut cx, to);
    assert!(menu_up(&mut cx));
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: from,
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-30.))),
        modifiers: Modifiers::default(),
        touch_phase: gpui_kit::TouchPhase::Moved,
        source: Default::default(),
    });
    frame(&mut cx);
    assert!(!menu_up(&mut cx), "a turn of the wheel");

    right_click(&mut cx, to);
    assert!(menu_up(&mut cx));
    let in_menu = cx.update(|window, cx| {
        use gpui_kit::Focusable as _;
        open_menu(window, cx).map(|m| m.focus_handle(cx).contains_focused(window, cx))
    });
    assert_eq!(in_menu, Some(true), "the menu has the focus");
    // The thread view's own focus: what a key that switches the view would focus.
    let elsewhere = cx.update(|_, cx| model.read(cx).selection_home().expect("the view's focus"));
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    frame(&mut cx);
    assert!(!menu_up(&mut cx), "the focus went elsewhere (a key that opens the palette)");
    assert!(selected(&mut cx).is_some(), "the selection stays");
}

#[gpui_kit::test]
fn right_click_on_a_selection_offers_copy_with_the_pointer_and_the_keys(cx: &mut TestAppContext) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    output(&mut cx, &model, "line 01\nline 02\nline 03");
    // Nothing selected: Copy takes the whole card (CP11.10).
    let on = at_row(&mut cx, "line 02", 2);
    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, on);
    assert!(menu_up(&mut cx));
    keys(&mut cx, "down enter");
    assert_eq!(clipboard(&mut cx), "$ make all\nline 01\nline 02\nline 03");
    // Outside a body and with nothing selected there is no menu.
    right_click(&mut cx, point(px(780.), px(660.)));
    assert!(!menu_up(&mut cx));

    let from = at_row(&mut cx, "line 01", 0);
    let to = at_row(&mut cx, "line 02", 7);
    drag(&mut cx, from, to);
    right_click(&mut cx, on);
    assert!(menu_up(&mut cx));
    assert_eq!(selected(&mut cx).as_deref(), Some("line 01\nline 02"));
    // The menu opens at the pointer, whole, inside the window.
    let menu = bounds(&mut cx, "context-menu");
    assert!((menu.left() - on.x).abs() <= px(2.), "{menu:?} at {on:?}");
    assert!((menu.top() - on.y).abs() <= px(2.), "{menu:?} at {on:?}");
    assert!(menu.right() <= px(800.) && menu.bottom() <= px(700.));
    assert!(menu.size.width >= px(100.) && menu.size.height >= px(24.));

    set_clipboard(&mut cx, "NOTHING COPIED");
    keys(&mut cx, "escape");
    assert!(!menu_up(&mut cx));
    assert_eq!(clipboard(&mut cx), "NOTHING COPIED");
    assert!(selected(&mut cx).is_some(), "Esc keeps the selection");

    right_click(&mut cx, on);
    keys(&mut cx, "down enter");
    assert!(!menu_up(&mut cx));
    assert_eq!(clipboard(&mut cx), "line 01\nline 02");

    // The pointer: a press on the first item (Copy) copies what was selected.
    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, on);
    let menu = bounds(&mut cx, "context-menu");
    let item = point(menu.center().x, menu.top() + menu.size.height * 0.25);
    click(&mut cx, item);
    assert!(!menu_up(&mut cx));
    assert_eq!(clipboard(&mut cx), "line 01\nline 02");

    // At the window's corner it is moved to stay inside.
    let from = at_row(&mut cx, "line 01", 0);
    drag(&mut cx, from, to);
    right_click(&mut cx, point(px(798.), px(698.)));
    assert!(menu_up(&mut cx));
    let menu = bounds(&mut cx, "context-menu");
    assert!(menu.right() <= px(800.) && menu.bottom() <= px(700.), "{menu:?}");
}

#[gpui_kit::test]
fn right_click_on_a_message_offers_copy_message(cx: &mut TestAppContext) {
    let (mut cx, _) = thread(
        cx,
        vec![
            HistoryItem::User {
                text: "Say *it*, please.".into(),
                images: Vec::new(),
                files: Vec::new(),
                at_ms: NOW_MS,
                row: None,
                skills: Vec::new(),
            },
            HistoryItem::Assistant {
                text: "It **is** said.".into(),
                at_ms: NOW_MS,
            },
        ],
    );
    for (prefix, markdown) in [
        ("user-bubble:", "Say *it*, please."),
        ("assistant-body:", "It **is** said."),
    ] {
        let name = first(&mut cx, prefix);
        let at = bounds(&mut cx, &name).center();
        set_clipboard(&mut cx, "NOTHING COPIED");
        right_click(&mut cx, at);
        assert!(menu_up(&mut cx), "{prefix}");
        keys(&mut cx, "down enter");
        assert_eq!(clipboard(&mut cx), markdown, "{prefix}");
        assert!(!menu_up(&mut cx));
    }
}

#[gpui_kit::test]
fn a_message_selection_survives_a_scroll_that_keeps_its_row_on_screen(cx: &mut TestAppContext) {
    let mut items = Vec::new();
    for i in 0..30 {
        items.push(HistoryItem::User {
            text: format!("Question {i}"),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS,
            row: None,
            skills: Vec::new(),
        });
        items.push(HistoryItem::Assistant {
            text: format!("Answer number {i} with a few words to select in it."),
            at_ms: NOW_MS,
        });
    }
    let (mut cx, model) = thread(cx, items);
    let last = cx.update(|window, _| {
        Layout::of(window)
            .dump()
            .entries
            .iter()
            .filter_map(|e| e.path.last().filter(|n| n.starts_with("assistant-body:")).cloned())
            .next_back()
    });
    let name = last.expect("an assistant row");
    let body = bounds(&mut cx, &name);
    let y = body.top() + px(8.);
    drag(&mut cx, point(body.left() + px(2.), y), point(body.left() + px(120.), y));
    let got = |cx: &mut VisualTestContext| cx.update(|window, cx| selected_anywhere(window, cx));
    let before = got(&mut cx).expect("a selection in the message");
    let scroll = |cx: &mut VisualTestContext, by: f32| {
        cx.update(|_, cx| {
            let s = model.read(cx).scroller().clone();
            s.read(cx).list_state().scroll_by(px(by));
        });
        frame(cx);
        frame(cx);
    };
    scroll(&mut cx, -20.);
    assert!(there(&mut cx, &name), "the row is still on screen");
    assert_eq!(got(&mut cx).as_deref(), Some(before.as_str()), "after a small scroll");
    // Known limit (GPUI Kit): once the row with an end of the selection leaves the screen, Kit
    // drops the selection (its text is no longer painted). Written down in phase-8.md, CP8.6.
}

// --- a text field -------------------------------------------------------------------------------

/// A field as the app makes them, which notes whether a menu was up whenever it lost the focus.
struct Field {
    state: Entity<InputState>,
    blurred_with_menu: Rc<RefCell<Vec<bool>>>,
    _blur: Subscription,
}

impl Field {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| InputState::new(window, cx).context_menu(false));
        let blurred_with_menu: Rc<RefCell<Vec<bool>>> = Rc::default();
        let seen = blurred_with_menu.clone();
        let blur = cx.subscribe_in(&state, window, move |_, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Blur) {
                seen.borrow_mut().push(is_open(window, cx));
            }
        });
        state.update(cx, |s, cx| s.focus(window, cx));
        Self {
            state,
            blurred_with_menu,
            _blur: blur,
        }
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use crate::dev::ProbeExt as _;
        div().size_full().p(px(20.)).child(
            div()
                .id("field")
                .w(px(300.))
                .field_menu(&self.state)
                .child(Input::new(&self.state))
                .probe(),
        )
    }
}

#[gpui_kit::test]
fn a_fields_menu_is_ours_works_with_the_keys_and_is_not_leaving_the_field(cx: &mut TestAppContext) {
    init(cx);
    let made: Rc<RefCell<Option<Entity<Field>>>> = Rc::default();
    let keep = made.clone();
    let mut cx = open(cx, move |window, cx| {
        let field = cx.new(|cx| Field::new(window, cx));
        *keep.borrow_mut() = Some(field.clone());
        field
    });
    let field = made.borrow().clone().unwrap();
    let state = cx.update(|_, cx| field.read(cx).state.clone());
    cx.simulate_input("abc");
    frame(&mut cx);
    let at = bounds(&mut cx, "field").center();
    let value = |cx: &mut VisualTestContext| cx.update(|_, cx| state.read(cx).value().to_string());
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            use gpui_kit::Focusable as _;
            state.focus_handle(cx).is_focused(window)
        })
    };

    right_click(&mut cx, at);
    assert!(menu_up(&mut cx));
    keys(&mut cx, "escape");
    assert!(!menu_up(&mut cx));
    assert!(focused(&mut cx), "Esc gives the field its focus back");

    // Nothing is selected: Cut and Copy are greyed out and the keys pass over them to Paste.
    set_clipboard(&mut cx, "xyz");
    right_click(&mut cx, at);
    keys(&mut cx, "down enter");
    assert_eq!(value(&mut cx), "abcxyz");
    assert!(focused(&mut cx));
    // Select all is the last one; then Copy is the second.
    right_click(&mut cx, at);
    keys(&mut cx, "up enter");
    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, at);
    keys(&mut cx, "down down enter");
    assert_eq!(clipboard(&mut cx), "abcxyz");

    let blurred = cx.update(|_, cx| field.read(cx).blurred_with_menu.borrow().clone());
    assert!(
        blurred.iter().all(|menu| *menu),
        "every blur happened under the menu, which a field's blur handler ignores: {blurred:?}"
    );
}

// --- the file view ------------------------------------------------------------------------------

#[gpui_kit::test]
fn the_file_views_menu_selects_all_and_copies_and_copy_contents_copies_the_file(
    cx: &mut TestAppContext,
) {
    init(cx);
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS))
        })
    };
    let mut cx = open(cx, move |window, cx| {
        let view = cx.new(|_| crate::panel::viewer::FileView::new(app));
        view.update(cx, |v, cx| {
            v.set_place(Some(crate::panel::folders::Place::primary("t1")), None, cx);
            v.open("docs/notes.txt", None, window, cx);
        });
        view
    });
    frame(&mut cx);
    let whole = "Plain notes.\nA second line.\n";
    let at = bounds(&mut cx, "file-code").center();
    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, at);
    assert!(menu_up(&mut cx));
    // Copy is greyed out with nothing selected: the first the keys reach is Select all.
    keys(&mut cx, "down enter");
    assert_eq!(clipboard(&mut cx), "NOTHING COPIED");
    right_click(&mut cx, at);
    keys(&mut cx, "down enter");
    // What is drawn: without the newline the file ends with, which would be a numbered line of
    // its own (CP12.11). "Copy contents" gives the file whole.
    assert_eq!(clipboard(&mut cx), whole.trim_end());

    set_clipboard(&mut cx, "NOTHING COPIED");
    let button = bounds(&mut cx, "file-copy-contents").center();
    click(&mut cx, button);
    frame(&mut cx);
    assert_eq!(clipboard(&mut cx), whole);
    assert_eq!(
        backend.project().copied,
        [("t1".to_string(), "docs/notes.txt".to_string())]
    );
}

// --- renames, the approval panel ----------------------------------------------------

fn app_model(cx: &mut TestAppContext) -> (Entity<AppModel>, std::sync::Arc<FixtureBackend>) {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS))
        })
    };
    (app, backend)
}

#[gpui_kit::test]
fn a_rename_survives_its_fields_menu_and_is_kept_when_the_menu_is_left(cx: &mut TestAppContext) {
    init(cx);
    let (app, _) = app_model(cx);
    let made: Rc<RefCell<Option<Entity<crate::sidebar::Sidebar>>>> = Rc::default();
    let keep = made.clone();
    let mut cx = open(cx, move |_, cx| {
        let sidebar = cx.new(|cx| crate::sidebar::Sidebar::new(app, Default::default(), cx));
        *keep.borrow_mut() = Some(sidebar.clone());
        sidebar
    });
    let sidebar = made.borrow().clone().unwrap();
    cx.update(|window, cx| {
        // Blur commits only in the active window.
        window.activate_window();
        sidebar.update(cx, |s, cx| s.start_rename_thread("t1", window, cx))
    });
    frame(&mut cx);
    let field = "rename-t1".to_string();
    let at = bounds(&mut cx, &field).center();

    right_click(&mut cx, at);
    assert!(menu_up(&mut cx), "the field's menu, not the row's");
    assert!(there(&mut cx, &field), "still renaming under the menu");
    keys(&mut cx, "escape");
    assert!(there(&mut cx, &field), "and after it");

    right_click(&mut cx, at);
    click(&mut cx, point(px(780.), px(660.)));
    assert!(!menu_up(&mut cx));
    assert!(!there(&mut cx, &field), "a press elsewhere keeps the name");
}

struct Framed {
    app: Entity<AppModel>,
    backend: std::sync::Arc<FixtureBackend>,
}

/// The app's frame over the fixture, the side panels closed.
fn frame_of_the_app(cx: &mut TestAppContext) -> (VisualTestContext, Framed) {
    let (app, backend) = app_model(cx);
    let root = app.clone();
    let mut state = crate::ui_state::UiState::default();
    state.sidebar.open = false;
    state.right_panel.open = false;
    let cx = open(cx, move |window, cx| {
        cx.new(|cx| crate::workspace::Workspace::with_model(state, None, root, window, cx))
    });
    (cx, Framed { app, backend })
}

#[gpui_kit::test]
fn the_approval_panels_command_can_be_selected_and_copied(cx: &mut TestAppContext) {
    init(cx);
    let (mut cx, framed) = frame_of_the_app(cx);
    let Framed { app, backend } = framed;
    cx.update(|_, cx| app.update(cx, |m, cx| m.open("t1", cx)));
    frame(&mut cx);
    backend.ask(CoreEvent::ApprovalRequested {
        session_id: "t1".into(),
        prompt_id: "p".into(),
        command: "rm -r build".into(),
        description: "recursive delete".into(),
        choices: vec!["once", "deny"],
        asker: None,
    });
    frame(&mut cx);
    frame(&mut cx);
    // Painted with no place to break; what is selected and copied is the command as it is.
    let painted = crate::select::unbroken("rm -r build");
    let from = at_row(&mut cx, &painted, 0);
    let to = at_row(&mut cx, &painted, crate::select::unbroken("rm -r").len());
    drag(&mut cx, from, to);
    assert_eq!(selected(&mut cx).as_deref(), Some("rm -r"));
    set_clipboard(&mut cx, "NOTHING COPIED");
    keys(&mut cx, "ctrl-c");
    assert_eq!(clipboard(&mut cx), "rm -r");
    assert!(there(&mut cx, "approval-command"), "nothing was answered");

    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, from);
    keys(&mut cx, "down enter");
    assert_eq!(clipboard(&mut cx), "rm -r");
    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, from);
    keys(&mut cx, "down down enter");
    assert_eq!(clipboard(&mut cx), "rm -r build");
}

/// CP12.8: a path longer than a line breaks after its slashes only, and is copied as it is.
#[gpui_kit::test]
fn a_path_wider_than_its_line_breaks_after_slashes_and_is_copied_whole(cx: &mut TestAppContext) {
    init(cx);
    let (mut cx, framed) = frame_of_the_app(cx);
    let Framed { app, backend } = framed;
    cx.update(|_, cx| app.update(cx, |m, cx| m.open("t1", cx)));
    frame(&mut cx);
    let command = format!("cat C:/work/{}notes.md", "deeply/nested/".repeat(20));
    backend.ask(CoreEvent::ApprovalRequested {
        session_id: "t1".into(),
        prompt_id: "p".into(),
        command: command.clone(),
        description: "read".into(),
        choices: vec!["once", "deny"],
        asker: None,
    });
    frame(&mut cx);
    frame(&mut cx);
    let painted = crate::select::unbroken(&command);
    // Every line starts with a name (whose first letter's caret is at the end of the line above).
    let mut lines = 1;
    let places: Vec<(usize, char)> = painted.char_indices().collect();
    for pair in places.windows(2) {
        let (a, b) = (at_row(&mut cx, &painted, pair[0].0), at_row(&mut cx, &painted, pair[1].0));
        if b.y > a.y {
            lines += 1;
            let before = painted[..pair[0].0].trim_end_matches('\u{2060}');
            assert!(before.ends_with(['/', ' ']), "broken after {before:?}");
        }
    }
    assert!(lines > 2, "it wraps: {lines}");
    let (from, to) = (at_row(&mut cx, &painted, 0), at_row(&mut cx, &painted, painted.len()));
    drag(&mut cx, from, to);
    assert_eq!(selected(&mut cx).as_deref(), Some(command.as_str()));
    set_clipboard(&mut cx, "NOTHING COPIED");
    keys(&mut cx, "ctrl-c");
    assert_eq!(clipboard(&mut cx), command);
}

#[gpui_kit::test]
fn the_approval_panels_reason_note_and_details_have_copy_and_copy_all(cx: &mut TestAppContext) {
    init(cx);
    let (mut cx, framed) = frame_of_the_app(cx);
    let Framed { app, backend } = framed;
    cx.update(|_, cx| app.update(cx, |m, cx| m.open("t1", cx)));
    frame(&mut cx);
    let description = athena_tools::approval_text::explain(
        &["recursive delete", "force push"],
        Some("this turn read a web page"),
        Some("Removes the build folder"),
    );
    let said = athena_tools::approval_text::Explanation::parse(&description);
    backend.ask(CoreEvent::ApprovalRequested {
        session_id: "t1".into(),
        prompt_id: "p".into(),
        command: "rm -r build".into(),
        description,
        choices: vec!["once", "deny"],
        asker: None,
    });
    frame(&mut cx);
    frame(&mut cx);
    let toggle = bounds(&mut cx, "approval-details-toggle").center();
    click(&mut cx, toggle);
    frame(&mut cx);
    let details = said.details.clone().expect("more behind Details");
    for row in [said.reason.clone(), said.note.clone().expect("a note"), details] {
        let part = &row[..6];
        let (from, to) = across(&mut cx, &row, part);
        let (picked, whole) = copies(&mut cx, from, to);
        assert_eq!((picked.as_str(), whole.as_str()), (part, row.as_str()));
    }
    assert!(there(&mut cx, "approval-details"), "selecting closed nothing");
}

#[gpui_kit::test]
fn the_approval_panels_file_path_copies_whole(cx: &mut TestAppContext) {
    init(cx);
    let (mut cx, framed) = frame_of_the_app(cx);
    let Framed { app, backend } = framed;
    cx.update(|_, cx| app.update(cx, |m, cx| m.open("t1", cx)));
    frame(&mut cx);
    let path = format!("src/{}/lib.rs", "deep/".repeat(60));
    backend.ask(CoreEvent::ApprovalRequested {
        session_id: "t1".into(),
        prompt_id: "p".into(),
        command: format!("write_file {path}"),
        description: "file edit".into(),
        choices: vec!["once", "deny"],
        asker: None,
    });
    frame(&mut cx);
    frame(&mut cx);
    let at = bounds(&mut cx, "approval-path").center();
    set_clipboard(&mut cx, "NOTHING COPIED");
    right_click(&mut cx, at);
    keys(&mut cx, "down enter");
    assert_eq!(clipboard(&mut cx), path);
}

// --- every body (CP11.10) -----------------------------------------------------------------------

/// Drags from `from` to `to` over a body, copies what was selected with the menu's Copy, then the
/// whole block with Copy all, and with nothing selected Copy takes the whole block too. Returns
/// (the selection, the whole block).
#[track_caller]
fn copies(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) -> (String, String) {
    click(cx, point(px(795.), px(5.)));
    drag(cx, from, to);
    let picked = cx
        .update(|window, cx| selected_anywhere(window, cx))
        .unwrap_or_else(|| panic!("nothing selected from {from:?} to {to:?}"));

    set_clipboard(cx, "NOTHING COPIED");
    right_click(cx, from);
    assert!(menu_up(cx), "a menu at {from:?}");
    keys(cx, "down enter");
    assert_eq!(clipboard(cx), picked, "Copy takes the selection");

    set_clipboard(cx, "NOTHING COPIED");
    right_click(cx, from);
    keys(cx, "down down enter");
    let whole = clipboard(cx);

    click(cx, point(px(795.), px(5.)));
    set_clipboard(cx, "NOTHING COPIED");
    right_click(cx, from);
    keys(cx, "down enter");
    // A field or a markdown state may keep its selection over a press elsewhere.
    let after = clipboard(cx);
    assert!(after == whole || after == picked, "{after:?}");
    (picked, whole)
}

/// The two ends of the bytes `part` of the selectable row `row`.
#[track_caller]
fn across(cx: &mut VisualTestContext, row: &str, part: &str) -> (Point<Pixels>, Point<Pixels>) {
    let start = row.find(part).expect("the part is in the row");
    (at_row(cx, row, start), at_row(cx, row, start + part.len()))
}

#[gpui_kit::test]
fn every_body_of_the_thread_selects_and_has_copy_and_copy_all(cx: &mut TestAppContext) {
    let (mut cx, model) = thread_sized(cx, Vec::new(), 3000.);
    let session = || "s".to_string();
    let recorded = |event: Recorded| event.to_core("s");
    emit(
        &mut cx,
        &model,
        CoreEvent::TurnStarted {
            session_id: session(),
            admission_id: "a".into(),
        },
    );
    emit(
        &mut cx,
        &model,
        CoreEvent::ReasoningDelta {
            session_id: session(),
            text: "Weighing the options before acting".into(),
        },
    );
    let call = |cx: &mut VisualTestContext, id: &str, name: &str, args, result: String| {
        emit(
            cx,
            &model,
            CoreEvent::ToolStarted {
                session_id: session(),
                tool_id: id.into(),
                name: name.into(),
                args,
            },
        );
        emit(
            cx,
            &model,
            CoreEvent::ToolCompleted {
                session_id: session(),
                tool_id: id.into(),
                name: name.into(),
                text: result,
                is_error: false,
            },
        );
        // Words between the calls: each is a row of its own, not a line of one scrolling list.
        emit(
            cx,
            &model,
            CoreEvent::TextDelta {
                session_id: session(),
                text: "Next.".into(),
            },
        );
    };
    call(
        &mut cx,
        "g",
        "look_up",
        json!({"alpha": "first value"}),
        "plain result text".into(),
    );
    call(
        &mut cx,
        "c",
        "terminal",
        json!({"command": "make all"}),
        // As the terminal answers: its folder and a note come with the output.
        json!({"output": "line 01\nline 02", "exit_code": 0, "error": null, "cwd": "C:/w",
            "note": "Ran without a sandbox."})
        .to_string(),
    );
    call(
        &mut cx,
        "e",
        "patch",
        json!({"path": "notes.md", "old_string": "old words", "new_string": "new words"}),
        json!({"success": true, "diff": "--- a/notes.md\n+++ b/notes.md\n@@ -1 +1 @@\n-old words\n+new words\n"})
            .to_string(),
    );
    emit(
        &mut cx,
        &model,
        CoreEvent::Status {
            session_id: session(),
            kind: "fallback".into(),
            text: "Switched to the fallback model".into(),
        },
    );
    let mut taint = athena_tools::taint::Taint::default();
    taint.mark("a web page");
    emit(
        &mut cx,
        &model,
        CoreEvent::Status {
            session_id: session(),
            kind: athena_tools::taint::STATUS_KIND.into(),
            text: taint.notice(),
        },
    );
    cx.update(|_, cx| {
        model.update(cx, |m, cx| m.show_command_note("/usage", "Session usage so far", cx))
    });
    emit(
        &mut cx,
        &model,
        recorded(Recorded::TurnEnded {
            outcome: "error".into(),
            error: Some("The provider failed badly.".into()),
            text: String::new(),
            user_row: None,
            last_row: None,
            failure: None,
        }),
    );
    let (reasoning, note) = cx.update(|_, cx| {
        let mut found = (0, 0);
        model.update(cx, |m, cx| {
            m.expand_all(cx);
            for row in m.rows() {
                match row.kind {
                    RowKind::Reasoning { .. } => found.0 = row.key,
                    RowKind::Taint { .. } => found.1 = row.key,
                    _ => {}
                }
            }
            m.toggle_reasoning(found.0, cx);
            m.toggle_notice(found.1, cx);
        });
        found
    });
    frame(&mut cx);
    frame(&mut cx);
    let cards = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            Layout::of(window)
                .dump()
                .entries
                .iter()
                .filter_map(|e| e.path.last())
                .filter(|n| n.starts_with("entry-body:"))
                .count()
        })
    };
    let open = cards(&mut cx);
    assert_eq!(open, 3, "three cards are open");

    // A generic card: its arguments and its result.
    let args = "{\n  \"alpha\": \"first value\"\n}";
    let (from, to) = across(&mut cx, &crate::select::unbroken(args), "first value");
    let (picked, whole) = copies(&mut cx, from, to);
    assert_eq!(picked, "first value");
    assert!(whole.contains(args) && whole.ends_with("plain result text"), "{whole:?}");
    let (from, to) = across(&mut cx, "plain result text", "result");
    assert_eq!(copies(&mut cx, from, to).0, "result");
    // A command and its output.
    let (from, to) = across(&mut cx, "line 02", "line");
    let (picked, whole) = copies(&mut cx, from, to);
    assert_eq!(picked, "line");
    assert_eq!(whole, "$ make all\nline 01\nline 02");
    // A diff.
    let (from, to) = across(&mut cx, "new words", "new");
    let (picked, whole) = copies(&mut cx, from, to);
    assert_eq!(picked, "new");
    assert_eq!(whole, "notes.md\n@@ -1 +1 @@\n-old words\n+new words");
    // Thinking (markdown).
    let text = bounds(&mut cx, &format!("reasoning-content:{reasoning}"));
    let line = text.top() + px(10.);
    let (picked, whole) = copies(
        &mut cx,
        point(text.left() + px(1.), line),
        point(text.left() + px(90.), line),
    );
    assert!(
        "Weighing the options before acting".starts_with(&picked),
        "{picked:?}"
    );
    assert_eq!(whole, "Weighing the options before acting");
    // Notices, the error, a command's answer.
    for (row, part) in [
        ("Switched to the fallback model", "fallback"),
        ("The provider failed badly.", "failed"),
    ] {
        let (from, to) = across(&mut cx, row, part);
        // A failed turn says what Athena did under what happened (CP12.12).
        let whole = match row {
            "The provider failed badly." => {
                format!("{row}\nIt had switched to the fallback model.")
            }
            _ => row.to_string(),
        };
        assert_eq!(copies(&mut cx, from, to), (part.into(), whole));
    }
    let (from, to) = across(&mut cx, "Session usage so far", "usage");
    let (picked, whole) = copies(&mut cx, from, to);
    assert_eq!((picked.as_str(), whole.as_str()), ("usage", "Session usage so far"));
    // The notice about untrusted content: its line and what Details shows.
    let short = "Ran after untrusted content. Read a web page";
    let whole_note = format!("{short}\nWhat was read, newest first:\n- a web page");
    let (from, to) = across(&mut cx, short, "untrusted");
    assert_eq!(copies(&mut cx, from, to), ("untrusted".into(), whole_note.clone()));
    let details = "What was read, newest first:\n- a web page";
    let (from, to) = across(&mut cx, details, "newest");
    assert_eq!(copies(&mut cx, from, to), ("newest".into(), whole_note));
    assert!(there(&mut cx, &format!("taint-body:{note}")));

    assert_eq!(cards(&mut cx), open, "selecting toggled no card");
    assert!(there(&mut cx, &format!("reasoning-body:{reasoning}")), "nor thinking");
}

/// The timeline in the right panel's Subagents tab is one block of its own (CP12.1).
#[gpui_kit::test]
fn a_subagents_timeline_selects_and_has_copy_and_copy_all(cx: &mut TestAppContext) {
    init(cx);
    let (app, backend) = app_model(cx);
    let model = cx.update(|cx| cx.new(|cx| ThreadModel::new("s", backend, cx)));
    let thread = model.clone();
    let made = std::rc::Rc::new(std::cell::OnceCell::new());
    let sink = made.clone();
    let mut cx = open(cx, move |window, cx| {
        let panel = cx.new(|cx| {
            let mut panel = crate::panel::RightPanel::new(app, window, cx);
            panel.set_thread(Some(thread), cx);
            panel.set_visible(true, cx);
            panel
        });
        assert!(sink.set(panel.clone()).is_ok());
        panel
    });
    let session = || "s".to_string();
    let recorded = |event: Recorded| event.to_core("s");
    // A delegated task with a line of its own activity and its summary.
    emit(
        &mut cx,
        &model,
        CoreEvent::ToolStarted {
            session_id: session(),
            tool_id: "d".into(),
            name: "delegate_task".into(),
            args: json!({"tasks": [{"goal": "Find the deltas"}]}),
        },
    );
    let child = |phase: &str, extra: serde_json::Value| {
        let mut payload = json!({
            "goal": "Find the deltas", "task_count": 1, "task_index": 0,
            "subagent_id": "sa-0", "delegation_id": "d", "depth": 1, "tool_call_id": "d",
        });
        for (k, v) in extra.as_object().expect("an object") {
            payload[k] = v.clone();
        }
        recorded(Recorded::Subagent {
            phase: phase.into(),
            payload,
        })
    };
    emit(&mut cx, &model, child("subagent.start", json!({"status": "running"})));
    emit(
        &mut cx,
        &model,
        child(
            "subagent.tool",
            json!({"tool_name": "read_file", "tool_preview": "notes.md", "tool_count": 1}),
        ),
    );
    emit(
        &mut cx,
        &model,
        child(
            "subagent.complete",
            json!({"status": "completed", "summary": "They land in the view."}),
        ),
    );
    emit(
        &mut cx,
        &model,
        CoreEvent::ToolCompleted {
            session_id: session(),
            tool_id: "d".into(),
            name: "delegate_task".into(),
            text: json!({"results": [{"task_index": 0, "status": "completed",
                "summary": "They land in the view."}]})
            .to_string(),
            is_error: false,
        },
    );
    cx.update(|_, cx| {
        let open = crate::thread::OpenSubagent {
            call: "d".into(),
            index: 0,
            delegation: None,
        };
        made.get().expect("the panel").update(cx, |panel, cx| panel.open_subagent(&open, cx));
    });
    frame(&mut cx);
    frame(&mut cx);
    // A subagent's lines.
    let drawn = crate::select::unbroken("Read a file  notes.md");
    let (from, to) = across(&mut cx, &drawn, "Read a file");
    let (picked, whole) = copies(&mut cx, from, to);
    assert_eq!(picked, "Read a file");
    assert_eq!(whole, "Find the deltas\n\nRead a file  notes.md\n\nThey land in the view.");
    // Its answer (markdown).
    let text = bounds(&mut cx, "subagent-summary");
    let (left, line) = (text.left(), text.top() + px(10.));
    let (picked, answered) = copies(
        &mut cx,
        point(left + px(1.), line),
        point(left + px(90.), line),
    );
    assert!("They land in the view.".starts_with(&picked), "{picked:?}");
    assert_eq!(answered, whole);
}

// --- addresses (CP12.12) ------------------------------------------------------------------------

#[gpui_kit::test]
fn an_address_in_a_commands_output_opens_on_a_click_and_a_dangerous_one_is_text(
    cx: &mut TestAppContext,
) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    let safe = "Local: http://localhost:5173/";
    let bad = "see javascript:alert(1) file:///etc/passwd http://user@evil.example/";
    finished(&mut cx, &model, &format!("{safe}\n{bad}"));
    let head = first(&mut cx, "entry-head:");
    let at = bounds(&mut cx, &head).center();
    click(&mut cx, at);
    assert_eq!(cx.opened_url(), None, "nothing opens by itself");

    for part in ["javascript", "file:", "user@"] {
        let at = at_row(&mut cx, bad, bad.find(part).unwrap() + 2);
        click(&mut cx, at);
        assert_eq!(cx.opened_url(), None, "{part} is text");
    }

    // A drag across it selects and opens nothing.
    let from = at_row(&mut cx, safe, safe.find("http").unwrap() + 1);
    let to = at_row(&mut cx, safe, safe.len() - 1);
    drag(&mut cx, from, to);
    assert_eq!(cx.opened_url(), None);
    click(&mut cx, point(px(780.), px(660.)));

    let at = at_row(&mut cx, safe, safe.find("localhost").unwrap() + 2);
    click(&mut cx, at);
    assert_eq!(cx.opened_url().as_deref(), Some("http://localhost:5173/"));
}

#[gpui_kit::test]
fn an_address_that_was_pressed_and_left_does_not_open_on_a_later_release(cx: &mut TestAppContext) {
    let (mut cx, model) = thread(cx, Vec::new());
    command_call(&mut cx, &model);
    let line = "Local: http://localhost:5173/";
    finished(&mut cx, &model, line);
    let head = first(&mut cx, "entry-head:");
    let at = bounds(&mut cx, &head).center();
    click(&mut cx, at);
    let link = at_row(&mut cx, line, line.find("localhost").unwrap() + 2);
    let away = point(px(780.), px(660.));
    for (down, up) in [(link, away), (away, link)] {
        cx.update(|window, cx| {
            window.pointer_down(down, MouseButton::Left, cx);
            window.pointer_move(up, Some(MouseButton::Left), cx);
            window.pointer_up(up, MouseButton::Left, cx);
        });
        frame(&mut cx);
        assert_eq!(cx.opened_url(), None);
    }
    click(&mut cx, link);
    assert_eq!(cx.opened_url().as_deref(), Some("http://localhost:5173/"));
}
