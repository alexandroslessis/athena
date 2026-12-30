//! The frame, headless: the sizing rules without a window, then the rendered frame at three
//! window sizes (small near the minimum, medium, large) with collapse, resize, the palette, the
//! toasts and the persistence round trip.

use gpui_kit::{
    AnyWindowHandle, HeadlessAppContext, Point,
    test::{TestEventExt as _, TestWindowExt as _},
};
use athena_testdir::tempdir;

use super::*;
use athena_core::events::CoreEvent;
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state;

const SMALL: (f32, f32) = (640., 480.);
const MEDIUM: (f32, f32) = (1100., 700.);
const LARGE: (f32, f32) = (1920., 1080.);
const SIZES: [(f32, f32); 3] = [SMALL, MEDIUM, LARGE];

fn win(size: (f32, f32)) -> Size<Pixels> {
    gpui_kit::size(px(size.0), px(size.1))
}

fn open(cx: &mut HeadlessAppContext, window: (f32, f32), state: UiState) -> AnyWindowHandle {
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        keymap::bind(cx);
        palette::bind(cx);
    });
    let handle = open_window(cx, win(window), move |window, cx| {
        cx.new(|cx| Workspace::new(state, None, window, cx))
    });
    let any: AnyWindowHandle = handle.into();
    with(cx, any, |ws, window, cx| ws.focus(window, cx));
    draw(cx, any);
    any
}

/// [`open`] over a model of the test's own.
fn open_over(
    cx: &mut HeadlessAppContext,
    window: (f32, f32),
    state: UiState,
    data: Option<std::path::PathBuf>,
    model: impl FnOnce(&mut gpui_kit::Context<AppModel>) -> AppModel + 'static,
) -> AnyWindowHandle {
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        keymap::bind(cx);
        palette::bind(cx);
    });
    let handle = open_window(cx, win(window), move |window, cx| {
        let model = cx.new(model);
        cx.new(|cx| Workspace::with_model(state, data, model, window, cx))
    });
    let any: AnyWindowHandle = handle.into();
    with(cx, any, |ws, _, _| ws.skip_welcome());
    cx.run_until_parked();
    draw(cx, any);
    any
}

/// A data folder that would not open: the screen names what to do and offers the folder
/// (CP12.14). The button is not pressed: it would open Explorer.
#[core::prelude::v1::test]
fn the_failure_screen_offers_the_data_folder() {
    let data = athena_testdir::tempdir().unwrap();
    for (folder, offered) in [(Some(data.path().to_path_buf()), true), (None, false)] {
        let mut cx = headless_app();
        let handle = open_over(&mut cx, SMALL, UiState::default(), folder, |cx| {
            let mut model = AppModel::starting();
            model.fail("the database is locked".into(), cx);
            model
        });
        let l = layout(&mut cx, handle);
        assert_eq!(l.get("open-failed-folder").is_ok(), offered);
        if offered {
            let mut check = l.check();
            check.inside("open-failed-folder", "open-failed");
            check.assert();
        }
    }
}

/// [`open`] with a data folder, so the frame writes `native-ui.json` there.
fn open_in(
    cx: &mut HeadlessAppContext,
    window: (f32, f32),
    state: UiState,
    data: &std::path::Path,
) -> AnyWindowHandle {
    let data = data.to_path_buf();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        keymap::bind(cx);
        palette::bind(cx);
    });
    let handle = open_window(cx, win(window), move |window, cx| {
        cx.new(|cx| Workspace::new(state, Some(data), window, cx))
    });
    let any: AnyWindowHandle = handle.into();
    with(cx, any, |ws, window, cx| ws.focus(window, cx));
    draw(cx, any);
    any
}

fn with<R>(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
) -> R {
    cx.update_window(window, |root, window, cx| {
        let ws: Entity<Workspace> = root.downcast().expect("the root is the workspace");
        ws.update(cx, |ws, cx| f(ws, window, cx))
    })
    .expect("update the workspace")
}

fn press(cx: &mut HeadlessAppContext, window: AnyWindowHandle, keys: &str) {
    cx.update_window(window, |_, window, cx| window.press(keys, cx))
        .unwrap();
    cx.run_until_parked();
    draw(cx, window);
}

fn type_text(cx: &mut HeadlessAppContext, window: AnyWindowHandle, text: &str) {
    cx.update_window(window, |_, window, cx| window.input(text, cx))
        .unwrap();
    cx.run_until_parked();
    draw(cx, window);
}

fn drag(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    cx.update_window(window, |_, window, cx| window.drag(from, to, cx))
        .unwrap();
    cx.run_until_parked();
    draw(cx, window);
}

fn width(layout: &Layout, name: &str) -> f32 {
    layout.bounds(name).size.width.as_f32()
}

fn state_with(right: bool, sidebar: bool) -> UiState {
    let mut s = UiState::default();
    s.right_panel.open = right;
    s.sidebar.open = sidebar;
    s
}

fn grab(layout: &Layout, handle: &str) -> Point<Pixels> {
    layout.bounds(handle).center()
}

// --- the sizing rules (no window) ---------------------------------------------------------

#[core::prelude::v1::test]
fn the_regions_always_fill_the_window_and_respect_their_limits() {
    for window in SIZES {
        for (right, sidebar) in [(false, true), (true, true), (true, false), (false, false)] {
            // Stored sizes far outside the limits must not matter.
            for stored in [1., 50., 256., 5000.] {
                let mut state = state_with(right, sidebar);
                state.sidebar.size = stored;
                state.right_panel.size = stored;
                let state = state.sanitized();
                let f = frame_layout(win(window), &state);
                let ctx =
                    format!("{window:?} r{right} s{sidebar} stored {stored}: {f:?}");
                assert!(
                    (f.sidebar + f.right + f.main - window.0).abs() < 0.01,
                    "fill: {ctx}"
                );
                assert!(f.main >= MAIN_MIN_WIDTH, "middle minimum: {ctx}");
                assert!(
                    f.sidebar == 0.
                        || (ui_state::sidebar::MIN..=ui_state::sidebar::MAX).contains(&f.sidebar),
                    "sidebar: {ctx}"
                );
                assert!(
                    f.right == 0.
                        || (ui_state::right_panel::MIN..=ui_state::right_panel::MAX)
                            .contains(&f.right),
                    "right: {ctx}"
                );
                assert_eq!(f.sidebar == 0., !sidebar, "a collapsed sidebar is 0: {ctx}");
            }
        }
    }
}

#[core::prelude::v1::test]
fn a_narrow_window_takes_width_from_the_sidebar_first_then_hides_the_right_panel() {
    let state = state_with(true, true);
    let f = frame_layout(win(LARGE), &state);
    assert_eq!((f.sidebar, f.right), (256., 420.));
    // Medium has room for both at their sizes: 256 + 420 + 320 <= 1100.
    let f = frame_layout(win(MEDIUM), &state);
    assert_eq!((f.sidebar, f.right), (256., 420.));
    // 640 wide: not even 208 + 280 + 320 fits, so the panel hides and the sidebar keeps its
    // width (the middle is 384).
    let f = frame_layout(win(SMALL), &state);
    assert_eq!((f.sidebar, f.right, f.main), (256., 0., 384.));
    // 820: the panel's minimum fits once the sidebar gives up width.
    let f = frame_layout(win((820., 700.)), &state);
    assert_eq!((f.sidebar, f.right, f.main), (220., 280., 320.));
    // The state is untouched: the panel is still "open" and comes back with its width.
    assert!(state.right_panel.open);
}

#[core::prelude::v1::test]
fn the_saved_window_is_restored_where_it_was_and_never_off_screen() {
    let screen = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)));
    let second = Bounds::new(point(px(1920.), px(0.)), size(px(1280.), px(1024.)));
    let saved = ui_state::WindowState {
        x: Some(100.),
        y: Some(50.),
        width: 1000.,
        height: 700.,
        maximized: false,
    };
    let WindowBounds::Windowed(b) = restore_window(&saved, &[screen]) else {
        panic!("windowed")
    };
    assert_eq!(
        (b.origin.x, b.origin.y, b.size.width),
        (px(100.), px(50.), px(1000.))
    );
    // On the second monitor: fine while it is there ...
    let on_second = ui_state::WindowState {
        x: Some(2200.),
        ..saved
    };
    let WindowBounds::Windowed(b) = restore_window(&on_second, &[screen, second]) else {
        panic!("windowed")
    };
    assert_eq!(b.origin.x, px(2200.));
    // ... and centred on the primary one when it was unplugged.
    let WindowBounds::Windowed(b) = restore_window(&on_second, &[screen]) else {
        panic!("windowed")
    };
    assert_eq!((b.origin.x, b.origin.y), (px(460.), px(190.)));
    // No saved position: centred. Maximised: the restore bounds are kept.
    let fresh = ui_state::WindowState::default();
    let WindowBounds::Windowed(b) = restore_window(&fresh, &[screen]) else {
        panic!("windowed")
    };
    assert_eq!(b.center(), screen.center());
    let maximised = ui_state::WindowState {
        maximized: true,
        ..saved
    };
    assert!(matches!(
        restore_window(&maximised, &[screen]),
        WindowBounds::Maximized(b) if b.size.width == px(1000.)
    ));
    // A window bigger than the screen is cut to it.
    let huge = ui_state::WindowState {
        width: 5000.,
        height: 5000.,
        ..fresh
    };
    let WindowBounds::Windowed(b) = restore_window(&huge, &[screen]) else {
        panic!("windowed")
    };
    assert_eq!(b.size, screen.size);
}

// --- the rendered frame at three sizes ------------------------------------------------------

#[core::prelude::v1::test]
fn the_frame_lays_out_at_small_medium_and_large_sizes() {
    let mut cx = headless_app();
    for window in SIZES {
        for right in [false, true] {
            let state = state_with(right, true);
            let handle = open(&mut cx, window, state.clone());
            let f = frame_layout(win(window), &state);
            let ctx = format!("{window:?} right {right}");
            if right && f.right == 0. {
                // Left open in a wider window, it does not cover the conversation in a narrow one
                // until it is asked for.
                assert!(layout(&mut cx, handle).get("right-panel").is_err(), "{ctx}");
                press(&mut cx, handle, "ctrl-alt-b");
            }
            let layout = layout(&mut cx, handle);
            let mut check = layout.check();
            check
                .same_row("sidebar", "content")
                .no_overflow("sidebar")
                .no_overflow("content")
                .no_overflow("titlebar")
                .inside("titlebar", "content")
                .inside("titlebar", "content")
                .inside("caption-buttons", "titlebar")
                .inside("panel-toggles", "titlebar")
                .same_row("caption-buttons", "titlebar")
                .same_height(&["minimize", "maximize", "close"]);
            check.assert();
            assert_eq!(width(&layout, "sidebar"), f.sidebar, "sidebar: {ctx}");
            assert!(
                width(&layout, "main") >= MAIN_MIN_WIDTH,
                "main minimum: {ctx}"
            );
            assert_eq!(layout.bounds("titlebar").size.height.as_f32(), 40., "{ctx}");
            assert_eq!(layout.bounds("titlebar").origin.y.as_f32(), 0., "{ctx}");
            // The caption buttons end at the window's right edge, 46 px each.
            assert_eq!(
                layout.bounds("caption-buttons").right().as_f32(),
                window.0,
                "{ctx}"
            );
            assert_eq!(width(&layout, "close"), 46., "{ctx}");
            // The sidebar's header row is as high as the title bar: one line across the top.
            assert_eq!(
                layout.bounds("sidebar-header").size.height.as_f32(),
                40.,
                "{ctx}"
            );
            if right {
                // With no room beside the conversation it lies over it, against the right edge.
                assert!(layout.get("right-panel").is_ok(), "{ctx}");
                assert_eq!(layout.get("right-panel-over").is_ok(), f.right == 0., "{ctx}");
                if f.right == 0. {
                    assert_eq!(
                        layout.bounds("right-panel").right().as_f32(),
                        window.0,
                        "{ctx}"
                    );
                    assert!(
                        layout.bounds("right-panel").left().as_f32() >= f.sidebar - 0.5,
                        "{ctx}"
                    );
                }
                if f.right > 0. {
                    assert_eq!(width(&layout, "right-panel"), f.right, "{ctx}");
                    assert_eq!(
                        layout.bounds("right-panel").right().as_f32(),
                        window.0,
                        "{ctx}"
                    );
                    // Under the title bar, down to the window's bottom.
                    assert_eq!(layout.bounds("right-panel").origin.y.as_f32(), 40., "{ctx}");
                    assert_eq!(
                        layout.bounds("right-panel").bottom().as_f32(),
                        window.1,
                        "{ctx}"
                    );
                }
            } else {
                assert!(
                    layout.get("right-panel").is_err(),
                    "closed by default: {ctx}"
                );
            }
        }
    }
}

#[core::prelude::v1::test]
fn the_sidebar_collapses_and_its_toggle_moves_to_the_title_bar() {
    let mut cx = headless_app();
    for window in SIZES {
        let handle = open(&mut cx, window, UiState::default());
        let l = layout(&mut cx, handle);
        assert!(l.get("sidebar").is_ok());
        assert!(
            l.get("titlebar/toggle-sidebar").is_err(),
            "{window:?}: no toggle in the title bar yet"
        );
        let open_main = width(&l, "main");
        press(&mut cx, handle, "ctrl-b");
        let l = layout(&mut cx, handle);
        assert!(l.get("sidebar").is_err(), "{window:?}: collapsed");
        assert_eq!(
            width(&l, "main"),
            window.0,
            "{window:?}: main takes the whole width"
        );
        assert!(open_main < window.0);
        // The toggle is now in the title bar, left of the title.
        let mut check = l.check();
        check
            .inside("toggle-sidebar", "titlebar")
            .same_row("toggle-sidebar", "drag/title");
        check.assert();
        assert!(l.bounds("toggle-sidebar").right() <= l.bounds("drag/title").left());
        // The left block (the toggle alone, no name since v0.5.16) fits the width the header's room
        // reserves.
        let block = width(&l, "topbar-left");
        assert!(
            block <= TOGGLE_BLOCK && block > TOGGLE_BLOCK - 4.,
            "{window:?}: the left block is {block} px, TOGGLE_BLOCK is {TOGGLE_BLOCK}"
        );
        with(&mut cx, handle, |ws, _, _| {
            assert!(!ws.state().sidebar.open)
        });
        press(&mut cx, handle, "ctrl-b");
        assert_eq!(width(&layout(&mut cx, handle), "sidebar"), 256.);
    }
}

#[core::prelude::v1::test]
fn the_shortcut_toggles_the_right_panel_and_the_old_terminal_keys_do_nothing() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    assert!(layout(&mut cx, handle).get("right-panel").is_err());
    press(&mut cx, handle, "ctrl-alt-b");
    assert!(layout(&mut cx, handle).get("right-panel").is_ok());
    with(&mut cx, handle, |ws, _, _| assert!(ws.state().right_panel.open));
    press(&mut cx, handle, "ctrl-alt-b");
    assert!(layout(&mut cx, handle).get("right-panel").is_err());
    // The terminal pane is gone (CP11.6): its keys are free.
    let before = with(&mut cx, handle, |ws, _, _| ws.state().clone());
    for key in ["ctrl-`", "alt-f12", "ctrl-j"] {
        press(&mut cx, handle, key);
        assert!(layout(&mut cx, handle).get("drawer").is_err(), "{key}");
        assert_eq!(with(&mut cx, handle, |ws, _, _| ws.state().clone()), before, "{key}");
    }
}

// --- dragging the borders (the CP0.1 pane test, for this frame) ------------------------------

/// A border dragged well past its limits moves only its own pane, within its range; nothing else
/// changes size (the user's CP0.1 report: the far pane grew).
#[core::prelude::v1::test]
fn dragging_a_border_past_its_limit_leaves_the_other_panes_alone() {
    let mut cx = headless_app();
    for window in [MEDIUM, LARGE] {
        let handle = open(&mut cx, window, state_with(true, true));
        let sizes = |cx: &mut HeadlessAppContext| {
            let l = layout(cx, handle);
            (
                width(&l, "sidebar"),
                width(&l, "main"),
                width(&l, "right-panel"),
                l,
            )
        };
        let (sidebar0, _, right0, l) = sizes(&mut cx);
        assert_eq!((sidebar0, right0), (256., 420.), "{window:?}");

        // The right panel's border far to the left: only the panel grows, to its maximum or what
        // the middle's minimum allows.
        drag(
            &mut cx,
            handle,
            grab(&l, "right-handle"),
            point(px(0.), px(300.)),
        );
        let (sidebar, main, right, l) = sizes(&mut cx);
        assert_eq!(sidebar, 256., "{window:?}: the sidebar did not move");
        let room = window.0 - 256. - MAIN_MIN_WIDTH;
        assert_eq!(right, ui_state::right_panel::MAX.min(room), "{window:?}");
        assert!(main >= MAIN_MIN_WIDTH);
        assert!((sidebar + main + right - window.0).abs() < 0.01);

        // ... and far to the right: down to its minimum, the middle takes the rest.
        drag(
            &mut cx,
            handle,
            grab(&l, "right-handle"),
            point(px(window.0 + 400.), px(300.)),
        );
        let (sidebar, main, right, l) = sizes(&mut cx);
        assert_eq!(
            (sidebar, right),
            (256., ui_state::right_panel::MIN),
            "{window:?}"
        );
        assert_eq!(main, window.0 - 256. - right);

        // The sidebar's border far to the right: its maximum or what leaves the middle 320.
        drag(
            &mut cx,
            handle,
            grab(&l, "sidebar-handle"),
            point(px(window.0 + 400.), px(300.)),
        );
        let (sidebar, main, right_after, l) = sizes(&mut cx);
        assert_eq!(
            right_after, right,
            "{window:?}: the right panel kept its width"
        );
        assert_eq!(
            sidebar,
            ui_state::sidebar::MAX.min(window.0 - right - MAIN_MIN_WIDTH)
        );
        assert!(main >= MAIN_MIN_WIDTH);

        // ... and far to the left: its minimum.
        drag(
            &mut cx,
            handle,
            grab(&l, "sidebar-handle"),
            point(px(-400.), px(300.)),
        );
        let (sidebar, _, right_after, _) = sizes(&mut cx);
        assert_eq!((sidebar, right_after), (ui_state::sidebar::MIN, right));
    }
}

#[core::prelude::v1::test]
fn resetting_a_border_restores_its_default() {
    let mut cx = headless_app();
    let mut state = state_with(true, true);
    state.sidebar.size = 400.;
    let handle = open(&mut cx, LARGE, state);
    assert_eq!(width(&layout(&mut cx, handle), "sidebar"), 400.);
    with(&mut cx, handle, |ws, _, cx| {
        ws.reset_border(Pane::Sidebar, cx)
    });
    draw(&mut cx, handle);
    assert_eq!(width(&layout(&mut cx, handle), "sidebar"), 256.);
}

// --- persistence ------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn what_the_frame_remembers_is_written_and_read_back() {
    let dir = tempdir().unwrap();
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    press(&mut cx, handle, "ctrl-b");
    press(&mut cx, handle, "ctrl-alt-b");
    let l = layout(&mut cx, handle);
    drag(
        &mut cx,
        handle,
        grab(&l, "right-handle"),
        point(px(700.), px(300.)),
    );
    let state = with(&mut cx, handle, |ws, _, _| ws.state().clone());
    assert!(!state.sidebar.open && state.right_panel.open);
    assert_eq!(state.right_panel.size, 400.);
    state.save(dir.path()).unwrap();

    // A new window started from the file looks the same.
    let loaded = UiState::load(dir.path());
    assert_eq!(loaded, state);
    let again = open(&mut cx, MEDIUM, loaded);
    let l = layout(&mut cx, again);
    assert!(l.get("sidebar").is_err());
    assert_eq!(width(&l, "right-panel"), 400.);
    // A corrupt file starts the defaults.
    std::fs::write(UiState::path(dir.path()), "{{{").unwrap();
    assert_eq!(UiState::load(dir.path()), UiState::default().sanitized());
}

/// A change is written to `native-ui.json` by itself, shortly after (not only at quit).
#[core::prelude::v1::test]
fn a_change_is_written_to_the_file_after_a_pause() {
    let dir = tempdir().unwrap();
    let mut cx = headless_app();
    let data = dir.path().to_path_buf();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        keymap::bind(cx);
    });
    let handle: AnyWindowHandle = open_window(&mut cx, win(MEDIUM), move |window, cx| {
        cx.new(|cx| Workspace::new(UiState::default(), Some(data), window, cx))
    })
    .into();
    with(&mut cx, handle, |ws, window, cx| ws.focus(window, cx));
    draw(&mut cx, handle);
    press(&mut cx, handle, "ctrl-b");
    let path = UiState::path(dir.path());
    // Not before the pause (a drag writes once, not on every move) ...
    cx.advance_clock(ui_state::SAVE_AFTER / 2);
    cx.run_until_parked();
    assert!(!path.exists(), "debounced");
    // ... but after it, on its own.
    cx.advance_clock(ui_state::SAVE_AFTER);
    cx.run_until_parked();
    assert!(path.exists(), "written without a quit");
    assert!(!UiState::load(dir.path()).sidebar.open);
}

// --- the palette -----------------------------------------------------------------------------

#[core::prelude::v1::test]
fn ctrl_k_opens_the_palette_over_everything_and_escape_closes_it() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    assert!(layout(&mut cx, handle).get("palette").is_err());
    press(&mut cx, handle, "ctrl-k");
    let l = layout(&mut cx, handle);
    let mut check = l.check();
    check.inside("palette", "workspace");
    check.assert();
    assert_eq!(width(&l, "palette"), 560.);
    // Horizontally centred, near the top.
    assert!((l.bounds("palette").center().x.as_f32() - MEDIUM.0 / 2.).abs() <= 1.);
    assert!(l.bounds("palette").origin.y.as_f32() < MEDIUM.1 / 3.);
    // All three kinds are listed, in groups: before anything is typed "New thread in ..." is
    // first and the recent threads come right under it (CP12.10).
    let kinds = with(&mut cx, handle, |ws, _, cx| {
        let p = ws.palette().unwrap().read(cx);
        let mut kinds: Vec<_> = p.results().iter().map(|i| i.kind).collect();
        kinds.dedup();
        kinds
    });
    assert_eq!(kinds, vec![Kind::Action, Kind::Thread, Kind::Action, Kind::Project]);
    let first = with(&mut cx, handle, |ws, _, cx| {
        ws.palette().unwrap().read(cx).results()[0].title.clone()
    });
    // (The newest thread is in "No project".)
    assert_eq!(first, "New thread in No project");
    // The line of keys is inside the palette, under the list.
    let l = layout(&mut cx, handle);
    assert!(l.bounds("palette-keys").top() >= l.bounds("results").bottom());
    let mut check = l.check();
    check.inside("palette-keys", "palette");
    check.assert();
    press(&mut cx, handle, "escape");
    assert!(layout(&mut cx, handle).get("palette").is_err());
    with(&mut cx, handle, |ws, _, _| assert!(!ws.palette_open()));
}

/// A turn of the wheel down at `at`.
fn wheel(cx: &mut HeadlessAppContext, window: AnyWindowHandle, at: Point<Pixels>, dy: f32) {
    use gpui_kit::InputEvent as _;
    cx.update_window(window, |_, window, cx| {
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(dy))),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    draw(cx, window);
}

/// The top of the first element drawn inside the sidebar's scrolling list.
fn first_in_threads(layout: &Layout) -> f32 {
    layout
        .dump()
        .entries
        .iter()
        .find(|e| e.path.iter().any(|p| p == "threads") && e.path.last().is_some_and(|p| p != "threads"))
        .map(|e| e.bounds.origin.y.as_f32())
        .expect("a row in the sidebar's list")
}

#[core::prelude::v1::test]
fn the_wheel_over_the_palette_never_scrolls_what_is_behind_it() {
    // The v0.5.1 report: the wheel in the palette scrolled the conversation behind it. The
    // sidebar's list stands in for it here (the fixture's frame has no thread open).
    let mut cx = headless_app();
    let handle = open(&mut cx, SMALL, UiState::default());
    let over = layout(&mut cx, handle).bounds("threads").center();
    let top = first_in_threads(&layout(&mut cx, handle));
    // Without the palette the list does scroll there (or the check below proves nothing).
    wheel(&mut cx, handle, over, -60.);
    assert!(first_in_threads(&layout(&mut cx, handle)) < top, "the list scrolls");
    wheel(&mut cx, handle, over, 600.);
    assert_eq!(first_in_threads(&layout(&mut cx, handle)), top, "back at the top");
    press(&mut cx, handle, "ctrl-k");
    let palette = layout(&mut cx, handle).bounds("palette").center();
    for at in [over, palette] {
        wheel(&mut cx, handle, at, -60.);
        assert_eq!(first_in_threads(&layout(&mut cx, handle)), top, "at {at:?}");
    }
}

/// Flaws 2 and 3 of Phase 12: with more results than fit, the rows were squeezed to 20 px and the
/// list did not follow the arrow keys.
#[core::prelude::v1::test]
fn the_palettes_rows_keep_their_height_and_the_list_follows_the_keys() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    press(&mut cx, handle, "ctrl-k");
    let items = |kind: Kind, n: usize| {
        (0..n).map(move |i| Item {
            kind,
            id: format!("{kind:?}{i}"),
            title: format!("{kind:?} number {i}"),
            subtitle: None,
            shortcut: None,
        })
    };
    let all: Vec<Item> = items(Kind::Action, 20)
        .chain(items(Kind::Thread, 20))
        .chain(items(Kind::Project, 20))
        .collect();
    with(&mut cx, handle, |ws, _, cx| {
        ws.palette().unwrap().clone().update(cx, |p, cx| p.set_items(all, cx))
    });
    let shown = |cx: &mut HeadlessAppContext| {
        let ix = with(cx, handle, |ws, _, cx| ws.palette().unwrap().read(cx).selected());
        let l = layout(cx, handle);
        let (row, list) = (l.bounds(&format!("result:{ix}")), l.bounds("results"));
        assert_eq!(row.size.height.as_f32(), palette::ROW_HEIGHT, "row {ix}");
        assert!(
            row.top() >= list.top() && row.bottom() <= list.bottom(),
            "row {ix} at {row:?}, the list at {list:?}"
        );
        ix
    };
    assert_eq!(shown(&mut cx), 0);
    let top = layout(&mut cx, handle).bounds("result:0");
    for n in 1..=30 {
        press(&mut cx, handle, "down");
        assert_eq!(shown(&mut cx), n);
    }
    // Back up, and round the end; the first row again shows its heading over it.
    for _ in 0..30 {
        press(&mut cx, handle, "up");
        shown(&mut cx);
    }
    assert_eq!(layout(&mut cx, handle).bounds("result:0"), top);
    press(&mut cx, handle, "up");
    // One action, the five recent threads, the other 19 actions and the 20 projects.
    assert_eq!(shown(&mut cx), 44);
    // Typing starts at the top.
    type_text(&mut cx, handle, "number");
    assert_eq!(shown(&mut cx), 0);
    assert_eq!(layout(&mut cx, handle).bounds("result:0"), top);
}

#[core::prelude::v1::test]
fn ctrl_shift_p_lists_only_actions() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    press(&mut cx, handle, "ctrl-shift-p");
    let kinds = with(&mut cx, handle, |ws, _, cx| {
        ws.palette()
            .unwrap()
            .read(cx)
            .results()
            .iter()
            .map(|i| i.kind)
            .collect::<Vec<_>>()
    });
    assert!(!kinds.is_empty() && kinds.iter().all(|k| *k == Kind::Action));
    // The same shortcut again closes it.
    press(&mut cx, handle, "ctrl-shift-p");
    with(&mut cx, handle, |ws, _, _| assert!(!ws.palette_open()));
}

#[core::prelude::v1::test]
fn typing_filters_arrows_move_and_enter_runs_the_command() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    press(&mut cx, handle, "ctrl-k");
    type_text(&mut cx, handle, "sidebar");
    let titles = |cx: &mut HeadlessAppContext| {
        with(cx, handle, |ws, _, cx| {
            let p = ws.palette().unwrap().read(cx);
            (
                p.results()
                    .iter()
                    .map(|i| i.title.clone())
                    .collect::<Vec<_>>(),
                p.selected(),
            )
        })
    };
    let (found, selected) = titles(&mut cx);
    assert_eq!(
        found.first().map(String::as_str),
        Some("Toggle sidebar"),
        "{found:?}"
    );
    assert_eq!(selected, 0);
    assert!(found.len() >= 2, "{found:?}");
    press(&mut cx, handle, "down");
    assert_eq!(titles(&mut cx).1, 1);
    press(&mut cx, handle, "up");
    assert_eq!(titles(&mut cx).1, 0);
    // Enter runs "Toggle sidebar": the palette closes and the sidebar collapses.
    press(&mut cx, handle, "enter");
    with(&mut cx, handle, |ws, _, _| {
        assert!(!ws.palette_open());
        assert!(!ws.state().sidebar.open);
    });
    assert!(layout(&mut cx, handle).get("sidebar").is_err());
}

#[core::prelude::v1::test]
fn a_thread_result_opens_the_thread_and_the_title_bar_names_it() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    press(&mut cx, handle, "ctrl-k");
    type_text(&mut cx, handle, "port the");
    press(&mut cx, handle, "enter");
    with(&mut cx, handle, |ws, _, cx| {
        assert!(!ws.palette_open());
        assert_eq!(
            ws.model().read(cx).selected(),
            &crate::model::Selection::Thread("t5".into())
        );
    });
    assert!(layout(&mut cx, handle).get("titlebar").is_ok());
}

// --- toasts ----------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn toasts_stack_top_right_newest_lowest_and_expire() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    let ids: Vec<_> = (0..4)
        .map(|i| {
            with(&mut cx, handle, |ws, _, cx| {
                ws.push_toast(ToastSpec::new(toast::Kind::Info, format!("Notice {i}")), cx)
            })
        })
        .collect();
    draw(&mut cx, handle);
    let l = layout(&mut cx, handle);
    // Three are visible: ids[1], ids[2], ids[3], the newest lowest.
    assert!(
        l.get(&format!("toast:{}", ids[0])).is_err(),
        "the oldest waits"
    );
    let boxes: Vec<_> = ids[1..]
        .iter()
        .map(|id| l.bounds(&format!("toast:{id}")))
        .collect();
    for pair in boxes.windows(2) {
        assert!(
            pair[0].bottom() <= pair[1].top(),
            "stacked, not overlapping"
        );
        assert_eq!((pair[1].top() - pair[0].bottom()).as_f32(), toast::GAP);
    }
    let last = boxes.last().unwrap();
    // Nothing at the right: at the window's edge.
    assert_eq!(last.right().as_f32(), MEDIUM.0 - toast::INSET);
    assert_eq!(boxes[0].top().as_f32(), crate::titlebar::HEIGHT + toast::TOP_GAP);
    assert!(boxes.iter().all(|b| b.size.width.as_f32() == toast::WIDTH));
    let mut check = l.check();
    check.inside("toasts", "workspace").no_overflow("toasts");
    check.assert();

    // Dismissing one by its button lets the waiting one in.
    let dismiss = l.bounds(&format!("toast:{}/dismiss", ids[2])).center();
    cx.update_window(handle, |_, window, cx| {
        window.pointer_down(dismiss, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(dismiss, gpui_kit::MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    draw(&mut cx, handle);
    with(&mut cx, handle, |ws, _, _| {
        let shown: Vec<_> = ws.toasts().visible().iter().map(|t| t.id).collect();
        assert_eq!(shown, vec![ids[0], ids[1], ids[3]]);
    });

    // The pointer is still over the stack, which holds every timer; moving it away releases them.
    with(&mut cx, handle, |ws, _, cx| {
        ws.tick_toasts(Duration::from_secs(3600), cx);
        assert_eq!(
            ws.toasts().visible().len(),
            3,
            "held while the pointer is over it"
        );
    });
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(point(px(5.), px(5.)), None, cx);
    })
    .unwrap();
    cx.run_until_parked();
    draw(&mut cx, handle);
    // Time passes: after the default 5 s everything has gone.
    with(&mut cx, handle, |ws, _, cx| {
        ws.tick_toasts(Duration::from_secs(3600), cx)
    });
    draw(&mut cx, handle);
    assert!(layout(&mut cx, handle).get("toasts").is_err());
}

/// A notice stands beside the right panel and the thread's card, not over their rows and tabs,
/// and never over the sidebar (CP12.14).
#[core::prelude::v1::test]
fn toasts_keep_clear_of_the_panel_the_card_and_the_sidebar() {
    for (window, panel) in [(SMALL, false), (MEDIUM, false), (LARGE, false), (LARGE, true)] {
        let mut cx = headless_app();
        let mut state = UiState::default();
        state.right_panel.open = panel;
        let handle = open(&mut cx, window, state);
        with(&mut cx, handle, |ws, _, cx| {
            let id = ws.model().read(cx).snapshot().threads[0].id.clone();
            ws.model().clone().update(cx, |m, cx| m.open(&id, cx));
            ws.push_toast(ToastSpec::new(toast::Kind::Info, "Notice"), cx);
        });
        cx.run_until_parked();
        draw(&mut cx, handle);
        draw(&mut cx, handle);
        let l = layout(&mut cx, handle);
        let toasts = l.bounds("toasts");
        let mut clear_of = vec!["sidebar"];
        if window == LARGE && !panel {
            clear_of.push("details-box");
        }
        if panel {
            clear_of.push("right-panel");
        }
        for other in clear_of {
            let bounds = l.bounds(other);
            assert!(
                !toasts.intersects(&bounds),
                "{window:?} panel {panel}: {toasts:?} lies over {other} {bounds:?}"
            );
        }
        assert!(toasts.right().as_f32() <= window.0, "{window:?}: {toasts:?}");
    }
}

/// A window made narrow shows the conversation, not the panel that was beside it; asked for
/// there, the panel lies over, and it and the details card never lie over each other (CP12.14).
#[core::prelude::v1::test]
fn the_panel_lies_over_the_conversation_only_when_asked_for() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, state_with(true, true));
    with(&mut cx, handle, |ws, _, cx| {
        let id = ws.model().read(cx).snapshot().threads[0].id.clone();
        ws.model().clone().update(cx, |m, cx| m.open(&id, cx));
    });
    cx.run_until_parked();
    let resize = |cx: &mut HeadlessAppContext, to: (f32, f32)| {
        with(cx, handle, |ws, _, cx| {
            ws.set_frame_size(Some(win(to)));
            cx.notify();
        });
        draw(cx, handle);
    };
    let there = |cx: &mut HeadlessAppContext, name: &str| layout(cx, handle).get(name).is_ok();
    draw(&mut cx, handle);
    assert!(there(&mut cx, "right-panel") && !there(&mut cx, "right-panel-over"));
    resize(&mut cx, SMALL);
    assert!(!there(&mut cx, "right-panel"), "the conversation is what is seen");
    press(&mut cx, handle, "ctrl-alt-b");
    assert!(there(&mut cx, "right-panel-over"));
    // The details card takes its place, and the other way round.
    with(&mut cx, handle, |ws, _, cx| ws.toggle_details(cx));
    draw(&mut cx, handle);
    assert!(there(&mut cx, "details-box") && !there(&mut cx, "right-panel"));
    press(&mut cx, handle, "ctrl-alt-b");
    assert!(there(&mut cx, "right-panel-over") && !there(&mut cx, "details-box"));
    // Another thread is picked: its conversation is seen.
    with(&mut cx, handle, |ws, _, cx| {
        let id = ws.model().read(cx).snapshot().threads[1].id.clone();
        ws.model().clone().update(cx, |m, cx| m.open(&id, cx));
    });
    cx.run_until_parked();
    draw(&mut cx, handle);
    assert!(!there(&mut cx, "right-panel"));
    // Wide again, it is back beside the text.
    resize(&mut cx, MEDIUM);
    assert!(there(&mut cx, "right-panel") && !there(&mut cx, "right-panel-over"));
}

/// What is pressed at the top right stays in reach under a notice: the settings' close button,
/// the find bar, the open tabs (CP12.14).
#[core::prelude::v1::test]
fn toasts_keep_clear_of_the_buttons_at_the_top_right() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut cx = headless_app();
        let mut state = UiState::default();
        state.thread_tabs = true;
        let handle = open(&mut cx, window, state);
        with(&mut cx, handle, |ws, _, cx| {
            let id = ws.model().read(cx).snapshot().threads[0].id.clone();
            ws.model().clone().update(cx, |m, cx| m.open(&id, cx));
            ws.push_toast(ToastSpec::new(toast::Kind::Info, "Notice"), cx);
        });
        cx.run_until_parked();
        draw(&mut cx, handle);
        let clear = |cx: &mut HeadlessAppContext, other: &str| {
            draw(cx, handle);
            draw(cx, handle);
            let l = layout(cx, handle);
            let (toasts, other_box) = (l.bounds("toasts"), l.bounds(other));
            assert!(
                !toasts.intersects(&other_box),
                "{window:?}: {toasts:?} lies over {other} {other_box:?}"
            );
        };
        clear(&mut cx, "tab-bar");
        with(&mut cx, handle, |ws, window, cx| ws.find_in_thread(window, cx));
        clear(&mut cx, "find-bar-box");
        with(&mut cx, handle, |ws, window, cx| ws.open_settings(None, window, cx));
        clear(&mut cx, "settings-close");
    }
}

/// An ordinary start is over before the page says that it is loading.
#[core::prelude::v1::test]
fn only_a_slow_start_says_so() {
    let mut cx = headless_app();
    let handle = open_over(&mut cx, SMALL, UiState::default(), None, |_| AppModel::starting());
    assert!(layout(&mut cx, handle).get("starting").is_err());
    cx.advance_clock(OPEN_HOLD * 2);
    cx.run_until_parked();
    draw(&mut cx, handle);
    assert!(layout(&mut cx, handle).get("starting").is_ok());
}

/// The first run's two buttons stay inside their column in a small window at a large text size:
/// they go one under the other (CP12.14).
#[core::prelude::v1::test]
fn the_first_runs_buttons_wrap_where_they_have_no_room() {
    use crate::design::tokens::scale::{self, Kind};
    let text = ui_state::TextPrefs::default().stepped(40);
    let mut cx = headless_app();
    let mut state = UiState::default();
    state.text = text;
    let handle = open_over(&mut cx, SMALL, state, None, |cx| {
        let empty = crate::model::fixture::empty();
        let backend = crate::model::FixtureBackend::new(empty.clone());
        AppModel::with_snapshot(backend as _, empty, cx)
    });
    assert_eq!(scale::size(Kind::Ui), text.get(Kind::Ui));
    let l = layout(&mut cx, handle);
    let mut check = l.check();
    check.inside("add-project-hero", "no-projects");
    check.inside("start-without-project", "no-projects");
    check.inside("no-projects", "main");
    check.assert();
}

#[core::prelude::v1::test]
fn the_fake_notices_become_toasts_of_every_kind() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    for spec in crate::fake::notices() {
        with(&mut cx, handle, |ws, _, cx| ws.push_toast(spec, cx));
    }
    draw(&mut cx, handle);
    with(&mut cx, handle, |ws, _, _| {
        assert_eq!(ws.toasts().visible().len(), 3);
    });
}

// --- themes ----------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn cycling_the_theme_repaints_and_is_remembered() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    // Install the list the app would have (built in and bundled themes).
    cx.update(|cx| Themes::new(Vec::new()).install(cx));
    let before = layout(&mut cx, handle).color_of("sidebar");
    press(&mut cx, handle, "ctrl-alt-shift-a");
    let name = with(&mut cx, handle, |ws, _, _| ws.state().theme.clone());
    assert!(name.is_some(), "the choice is remembered in native-ui.json");
    // The first press after t3code's dark goes to the next theme of the list; its sidebar differs
    // from t3code's black or the cycle came back to the same palette (a one-theme list).
    let after = layout(&mut cx, handle).color_of("sidebar");
    assert_ne!(before, after);
}

/// CP8.2, finding 21: Zed's JetBrains keymap. `Alt+1` is the files tool window and `Alt+0` the changes one (pressed again while
/// they show, they close the panel); `Ctrl+Shift+A` and `Ctrl+Shift+P` open the actions; `Ctrl+E`
/// and `Ctrl+Shift+N` the file finder (there is no thread open in this frame: it opens nothing but
/// the key is bound); `Ctrl+Alt+S` the settings.
#[core::prelude::v1::test]
fn the_jetbrains_keys_work_the_tool_windows_the_actions_and_the_settings() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    // The files tool window: opens the panel on Files, closes it when pressed again; the changes
    // window likewise; from one to the other the panel stays open.
    let tab = |cx: &mut HeadlessAppContext| {
        with(cx, handle, |ws, _, cx| {
            (ws.state().right_panel.open, ws.right_panel().read(cx).active_tab())
        })
    };
    press(&mut cx, handle, "alt-1");
    assert_eq!(tab(&mut cx), (true, crate::panel::Tab::Files));
    press(&mut cx, handle, "alt-0");
    assert_eq!(tab(&mut cx), (true, crate::panel::Tab::Diff));
    press(&mut cx, handle, "alt-0");
    assert!(!tab(&mut cx).0, "alt-0 again closes it");
    press(&mut cx, handle, "ctrl-shift-e");
    assert_eq!(tab(&mut cx), (true, crate::panel::Tab::Files));
    press(&mut cx, handle, "ctrl-shift-e");
    assert!(!tab(&mut cx).0);
    press(&mut cx, handle, "ctrl-shift-g");
    assert_eq!(tab(&mut cx), (true, crate::panel::Tab::Diff));
    press(&mut cx, handle, "ctrl-shift-g");
    // The actions palette: both keys, and the same one again closes it.
    for key in ["ctrl-shift-a", "ctrl-shift-p"] {
        press(&mut cx, handle, key);
        assert!(with(&mut cx, handle, |ws, _, _| ws.palette_open()), "{key}");
        press(&mut cx, handle, key);
        assert!(!with(&mut cx, handle, |ws, _, _| ws.palette_open()), "{key} closes");
    }
    // The settings.
    press(&mut cx, handle, "ctrl-alt-s");
    assert!(with(&mut cx, handle, |ws, _, _| ws.settings().is_some()));
}

/// CP8.2, finding 22: the pointer over a pane's border changes nothing about how the border looks;
/// it still drags and its cursor still shows.
#[core::prelude::v1::test]
fn a_border_is_not_highlighted_when_the_pointer_is_over_it_and_still_drags() {
    let mut cx = headless_app();
    let handle = open(&mut cx, LARGE, state_with(true, true));
    let l = layout(&mut cx, handle);
    for name in ["sidebar-handle", "right-handle"] {
        let before = l.color_of(name);
        let at = grab(&l, name);
        cx.update_window(handle, |_, window, cx| window.pointer_move(at, None, cx))
            .unwrap();
        cx.run_until_parked();
        draw(&mut cx, handle);
        let over = layout(&mut cx, handle);
        assert_eq!(over.color_of(name), before, "{name}: no hover fill");
        assert_eq!(over.color_of(name), None, "{name} has no fill of its own");
    }
    // Dragging works as before: the right panel's border to the left grows it.
    let (right0, main0) = (width(&l, "right-panel"), width(&l, "main"));
    drag(&mut cx, handle, grab(&l, "right-handle"), point(px(1300.), px(300.)));
    let l = layout(&mut cx, handle);
    assert!(width(&l, "right-panel") > right0 && width(&l, "main") < main0);
}

/// CP10.9: Settings and Usage are the title bar's, at the right, after a divider and before the
/// panel toggles; the sidebar has no bottom bar any more; the theme picker is still gone (the
/// theme stays in Settings > Appearance and `Ctrl+Alt+Shift+A`). No thread is open here: the
/// buttons are there all the same, so Settings stays reachable (the empty window, the new-thread
/// page and the welcome page are this case).
#[core::prelude::v1::test]
fn settings_and_usage_are_in_the_title_bar_not_the_sidebar() {
    let mut cx = headless_app();
    for window in SIZES {
        for sidebar in [true, false] {
            let handle = open(&mut cx, window, state_with(false, sidebar));
            let l = layout(&mut cx, handle);
            let ctx = format!("{window:?} sidebar {sidebar}");
            assert!(l.get("sidebar-footer").is_err(), "{ctx}: no bottom bar");
            assert!(l.get("theme").is_err(), "{ctx}: no theme button");
            let mut check = l.check();
            check
                .inside("open-settings", "panel-toggles")
                .inside("open-usage", "panel-toggles")
                .inside("toggles-divider", "panel-toggles")
                .inside("panel-toggles", "titlebar")
                .same_row("open-settings", "toggle-right")
                .same_row("open-usage", "toggle-right");
            check.assert();
            let b = |name: &str| l.bounds(name);
            // Left to right: Settings, Usage, the divider, the right panel.
            assert!(b("open-settings").right() <= b("open-usage").left(), "{ctx}");
            assert!(b("open-usage").right() <= b("toggles-divider").left(), "{ctx}");
            assert!(b("toggles-divider").right() <= b("toggle-right").left(), "{ctx}");
            assert_eq!(b("toggles-divider").size.width.as_f32(), 1., "{ctx}");
            // The block is as wide as the frame budgets for it (a thread's header reads this).
            assert_eq!(width(&l, "panel-toggles"), TOGGLES_WIDTH, "{ctx}");
            assert!(
                b("panel-toggles").right() <= b("caption-buttons").left() + px(0.5),
                "{ctx}"
            );
        }
    }
}

/// CP8.9, finding 8: the frame with a thread and the right panel open fits at the
/// smallest and the largest text sizes (v0.5.1: each kind's bounds), in both densities, and the
/// text really is that size.
#[core::prelude::v1::test]
fn the_frame_fits_at_the_smallest_and_the_largest_text_size() {
    use crate::design::tokens::scale::{self, Kind};
    let smallest = ui_state::TextPrefs::default().stepped(-40);
    let largest = ui_state::TextPrefs::default().stepped(40);
    for sizes in [smallest, largest] {
        for density in [scale::Density::Comfortable, scale::Density::Compact] {
            for window in [MEDIUM, LARGE] {
                let mut cx = headless_app();
                let mut state = UiState::default();
                state.right_panel.open = true;
                state.text = ui_state::TextPrefs { density, ..sizes };
                let handle = open(&mut cx, window, state);
                with(&mut cx, handle, |ws, _, cx| {
                    let id = ws.model().read(cx).snapshot().threads[0].id.clone();
                    ws.model().clone().update(cx, |m, cx| m.open(&id, cx));
                });
                cx.run_until_parked();
                draw(&mut cx, handle);
                draw(&mut cx, handle);
                for kind in Kind::ALL {
                    assert_eq!(scale::size(kind), sizes.get(kind), "the workspace put {kind:?} in force");
                }
                let l = layout(&mut cx, handle);
                let mut check = l.check();
                check.inside("sidebar", "workspace");
                check.inside("main", "workspace");
                check.inside("composer", "main");
                check.inside("titlebar", "workspace");
                check.no_overflow("titlebar");
                check.no_overflow("sidebar");
                check.assert();
            }
        }
    }
}

/// The text sizes and the remembered section come back from `native-ui.json`; a file from
/// before v0.5.1 (percentages) comes back as the sizes it drew with.
#[core::prelude::v1::test]
fn the_text_size_and_settings_section_survive_a_restart() {
    let dir = tempdir().unwrap();
    let mut state = UiState::default();
    state.text = ui_state::TextPrefs {
        ui: 17,
        chat: 18,
        code: 12,
        density: crate::design::tokens::scale::Density::Compact,
    };
    state.settings_section = Some("usage".into());
    state.save(dir.path()).unwrap();
    let loaded = UiState::load(dir.path());
    assert_eq!(loaded.text, state.text);
    assert_eq!(loaded.settings_section.as_deref(), Some("usage"));
    std::fs::write(
        UiState::path(dir.path()),
        r#"{"text":{"ui":125,"code":90,"density":"compact"}}"#,
    )
    .unwrap();
    let loaded = UiState::load(dir.path());
    assert_eq!((loaded.text.ui, loaded.text.chat, loaded.text.code), (18, 18, 12));
    std::fs::write(UiState::path(dir.path()), r#"{"text":{"ui_px":"big"}}"#).unwrap();
    let loaded = UiState::load(dir.path());
    assert_eq!(loaded.text, ui_state::TextPrefs::default());
}

/// v0.5.1: `Ctrl+=` (and `Ctrl++`) and `Ctrl+-` move every text size by a pixel, `Ctrl+0` puts
/// the defaults back, as Zed's keys do; the sizes are in force at once, kept in `native-ui.json`
/// and shown by an open Settings > Appearance.
#[core::prelude::v1::test]
fn the_text_size_keys_change_every_size_and_are_kept() {
    use crate::design::tokens::scale::{self, Kind};
    let dir = tempdir().unwrap();
    let mut cx = headless_app();
    let handle = open_in(&mut cx, MEDIUM, UiState::default(), dir.path());
    let sizes = |cx: &mut HeadlessAppContext| {
        let mut text = ui_state::TextPrefs::default();
        with(cx, handle, |ws, _, _| text = ws.state().text);
        (text.ui, text.chat, text.code)
    };
    press(&mut cx, handle, "ctrl-=");
    assert_eq!(sizes(&mut cx), (15, 15, 14));
    press(&mut cx, handle, "ctrl-+");
    assert_eq!(sizes(&mut cx), (16, 16, 15));
    draw(&mut cx, handle);
    assert_eq!(Kind::ALL.map(scale::size), [16, 16, 15], "in force at once");
    press(&mut cx, handle, "ctrl--");
    assert_eq!(sizes(&mut cx), (15, 15, 14));
    // Held at the bounds: the interface stops at its largest, the conversation goes on.
    for _ in 0..20 {
        press(&mut cx, handle, "ctrl-=");
    }
    assert_eq!(
        sizes(&mut cx),
        (Kind::Ui.bounds().max, Kind::Chat.bounds().max, Kind::Code.bounds().max)
    );
    // An open settings screen shows the sizes the keys set.
    press(&mut cx, handle, "ctrl-0");
    assert_eq!(sizes(&mut cx), (14, 14, 13));
    with(&mut cx, handle, |ws, window, cx| {
        ws.open_settings(Some(crate::settings::Section::Appearance), window, cx)
    });
    press(&mut cx, handle, "ctrl-=");
    with(&mut cx, handle, |ws, _, cx| {
        let shown = ws.settings().expect("open").read(cx).native().text;
        assert_eq!((shown.ui, shown.chat, shown.code), (15, 15, 14));
    });
    // Kept: the debounced write lands, and a restart reads it.
    cx.advance_clock(ui_state::SAVE_AFTER * 2);
    cx.run_until_parked();
    let text = UiState::load(dir.path()).text;
    assert_eq!((text.ui, text.chat, text.code), (15, 15, 14));
}

// --- CP12.13: find your way, undo a slip -------------------------------------------------------

/// The toast that offers "Undo" for `title`, if one is up.
fn offered(cx: &mut HeadlessAppContext, window: AnyWindowHandle, title: &str) -> Option<u64> {
    with(cx, window, |ws, _, _| {
        ws.toasts()
            .visible()
            .iter()
            .find(|t| t.spec.title == title && t.spec.action.as_deref() == Some("Undo"))
            .map(|t| t.id)
    })
}

fn settle(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    cx.run_until_parked();
    draw(cx, window);
}

fn undo_toast(cx: &mut HeadlessAppContext, window: AnyWindowHandle, title: &str) {
    let id = offered(cx, window, title).unwrap_or_else(|| panic!("no Undo for {title}"));
    with(cx, window, |ws, window, cx| ws.run_toast_action(id, window, cx));
    settle(cx, window);
}

fn selected(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> Selection {
    with(cx, window, |ws, _, cx| ws.model().read(cx).selected().clone())
}

fn listed(cx: &mut HeadlessAppContext, window: AnyWindowHandle, id: &str) -> bool {
    with(cx, window, |ws, _, cx| {
        ws.model().read(cx).snapshot().thread(id).is_some()
    })
}

fn archive(cx: &mut HeadlessAppContext, window: AnyWindowHandle, id: &str) {
    with(cx, window, |ws, _, cx| {
        let sidebar = ws.sidebar.clone();
        sidebar.update(cx, |s, cx| s.archive(id, cx));
    });
    settle(cx, window);
}

/// Archiving asks nothing and offers "Undo"; a second one does not take the first's offer, and an
/// old draft of an archived thread is still there when it comes back.
#[core::prelude::v1::test]
fn an_archive_is_undone_with_its_draft_whatever_was_done_next() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    with(&mut cx, handle, |ws, _, cx| {
        ws.state.drafts.set("t4", "half a thought", 0);
        ws.model.update(cx, |m, cx| m.open("t4", cx));
    });
    settle(&mut cx, handle);
    archive(&mut cx, handle, "t4");
    assert!(!listed(&mut cx, handle, "t4"));
    let first = offered(&mut cx, handle, "Thread archived").expect("an Undo");
    archive(&mut cx, handle, "t5");
    with(&mut cx, handle, |ws, window, cx| {
        assert!(ws.state.drafts.get("t4").is_some(), "kept while Undo can bring it back");
        ws.run_toast_action(first, window, cx);
    });
    settle(&mut cx, handle);
    assert!(listed(&mut cx, handle, "t4"));
    assert!(!listed(&mut cx, handle, "t5"), "only what its own toast names");
    assert_eq!(selected(&mut cx, handle), Selection::Thread("t4".into()));
    with(&mut cx, handle, |ws, _, _| {
        assert!(ws.state.drafts.get("t4").is_some())
    });
    assert!(offered(&mut cx, handle, "Thread archived").is_some(), "t5's own");
}

/// The user went elsewhere before pressing "Undo": the thread comes back, what is open stays.
#[core::prelude::v1::test]
fn undo_does_not_take_the_user_away_from_where_they_went() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    with(&mut cx, handle, |ws, _, cx| {
        ws.model.update(cx, |m, cx| m.open("t4", cx))
    });
    settle(&mut cx, handle);
    archive(&mut cx, handle, "t4");
    with(&mut cx, handle, |ws, _, cx| {
        ws.model.update(cx, |m, cx| m.open("t2", cx))
    });
    settle(&mut cx, handle);
    undo_toast(&mut cx, handle, "Thread archived");
    assert!(listed(&mut cx, handle, "t4"));
    assert_eq!(selected(&mut cx, handle), Selection::Thread("t2".into()));
}

/// The offer stands for eight seconds.
#[core::prelude::v1::test]
fn the_undo_offer_goes_after_eight_seconds() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    archive(&mut cx, handle, "t4");
    let (start, id) = with(&mut cx, handle, |ws, _, _| {
        let live = &ws.toasts().visible()[0];
        (live.expires.unwrap() - crate::model::UNDO_TTL, live.id)
    });
    with(&mut cx, handle, |ws, _, cx| {
        ws.tick_toasts(start + Duration::from_secs(7), cx);
        assert_eq!(ws.toasts().visible().len(), 1);
        ws.tick_toasts(start + Duration::from_secs(9), cx);
        assert!(ws.toasts().visible().is_empty(), "{id}");
    });
}

#[core::prelude::v1::test]
fn a_removed_project_is_undone_with_its_threads() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    with(&mut cx, handle, |ws, _, cx| {
        ws.model.update(cx, |m, cx| m.open("t4", cx));
        ws.state.drafts.set("new:prj_athena", "for later", 0);
    });
    settle(&mut cx, handle);
    with(&mut cx, handle, |ws, _, cx| {
        let sidebar = ws.sidebar.clone();
        sidebar.update(cx, |s, cx| s.request_remove_project("prj_athena", cx));
    });
    settle(&mut cx, handle);
    assert!(!listed(&mut cx, handle, "t4"));
    undo_toast(&mut cx, handle, "Project removed");
    for id in ["t3", "t4", "t5"] {
        assert!(listed(&mut cx, handle, id), "{id}");
    }
    assert_eq!(selected(&mut cx, handle), Selection::Thread("t4".into()));
    with(&mut cx, handle, |ws, _, cx| {
        assert!(ws.model().read(cx).snapshot().project("prj_athena").is_some());
        assert!(ws.state.drafts.get("new:prj_athena").is_some());
    });
}

#[core::prelude::v1::test]
fn an_archived_skill_is_brought_back_by_undo() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    let api = with(&mut cx, handle, |ws, _, cx| {
        ws.model().read(cx).backend().and_then(|b| b.settings()).unwrap()
    });
    let name = "release-checklist";
    let installed = || api.skills().unwrap().skills.iter().any(|s| s.info.name == name);
    assert!(installed());
    api.apply(&SettingsOp::SkillArchive(name.into())).unwrap();
    assert!(!installed());
    with(&mut cx, handle, |ws, _, cx| {
        let undo = Undo::Skill {
            name: name.into(),
            folder: name.into(),
        };
        ws.offer_undo("Skill archived", name.into(), undo, cx)
    });
    undo_toast(&mut cx, handle, "Skill archived");
    assert!(offered(&mut cx, handle, "Skill archived").is_none());
    assert!(installed());
}

/// F8, the palette's action and the number on the sidebar go to the threads that need the user:
/// those that ask first, then failed, then finished.
#[core::prelude::v1::test]
fn f8_and_the_sidebar_go_to_the_next_thread_that_needs_you() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    assert!(layout(&mut cx, handle).get("need-you").is_err());
    with(&mut cx, handle, |ws, _, cx| {
        ws.model.update(cx, |m, cx| {
            m.set_unread("t5", true, cx);
            m.set_failed("t2", true, cx);
            m.on_event(
                CoreEvent::ApprovalRequested {
                    session_id: "t3".into(),
                    prompt_id: "p".into(),
                    command: "rm".into(),
                    description: String::new(),
                    choices: vec![],
                    asker: None,
                },
                cx,
            );
        })
    });
    settle(&mut cx, handle);
    let l = layout(&mut cx, handle);
    assert!(l.get("need-you").is_ok());
    let mut check = l.check();
    check.inside("need-you", "sidebar").no_overflow("sidebar");
    check.assert();
    // t3 keeps waiting, so it is come back to between the others.
    for expected in ["t3", "t2", "t3", "t5", "t3"] {
        press(&mut cx, handle, "f8");
        assert_eq!(selected(&mut cx, handle), Selection::Thread(expected.into()));
    }
    with(&mut cx, handle, |ws, _, cx| {
        ws.model.update(cx, |m, cx| m.open("t1", cx))
    });
    settle(&mut cx, handle);
    let at = layout(&mut cx, handle).bounds("need-you").center();
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, None, cx);
        window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(at, gpui_kit::MouseButton::Left, cx);
    })
    .unwrap();
    settle(&mut cx, handle);
    assert_eq!(selected(&mut cx, handle), Selection::Thread("t3".into()));
}

/// With no thread open: "New thread" and the five newest threads.
#[core::prelude::v1::test]
fn the_start_page_lists_the_newest_threads() {
    for window in SIZES {
        let mut cx = headless_app();
        let handle = open(&mut cx, window, UiState::default());
        with(&mut cx, handle, |ws, _, cx| {
            ws.model.update(cx, |m, cx| m.clear_selection(cx))
        });
        settle(&mut cx, handle);
        let l = layout(&mut cx, handle);
        let mut check = l.check();
        check.no_overflow("no-active-thread");
        for n in 0..crate::sidebar::empty::RECENT {
            check.inside(&format!("recent:{n}"), "start-column");
        }
        check.assert();
        assert!(l.get("recent:5").is_err());
    }
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    let click = |cx: &mut HeadlessAppContext, name: &str| {
        with(cx, handle, |ws, _, cx| {
            ws.model.update(cx, |m, cx| m.clear_selection(cx))
        });
        settle(cx, handle);
        let at = layout(cx, handle).bounds(name).center();
        cx.update_window(handle, |_, window, cx| {
            window.pointer_move(at, None, cx);
            window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
            window.pointer_up(at, gpui_kit::MouseButton::Left, cx);
        })
        .unwrap();
        settle(cx, handle);
    };
    click(&mut cx, "recent:0");
    assert_eq!(selected(&mut cx, handle), Selection::Thread("t6".into()));
    click(&mut cx, "start-new-thread");
    assert!(matches!(selected(&mut cx, handle), Selection::Draft(_)));
}

/// What was said is listed under "In threads" after a pause, and a pick opens the thread with
/// its find on the line.
#[core::prelude::v1::test]
fn the_palette_finds_what_was_said_and_opens_the_thread_there() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    press(&mut cx, handle, "ctrl-k");
    type_text(&mut cx, handle, "primes");
    assert!(layout(&mut cx, handle).get("result:0").is_err(), "not before the pause");
    cx.advance_clock(palette::SEARCH_PAUSE);
    settle(&mut cx, handle);
    let l = layout(&mut cx, handle);
    assert!(l.get("result:0").is_ok(), "{}", l.dump().to_text());
    let mut check = l.check();
    check.inside("result:0", "palette").no_overflow("palette");
    check.assert();
    press(&mut cx, handle, "enter");
    settle(&mut cx, handle);
    assert_eq!(selected(&mut cx, handle), Selection::Thread("t2".into()));
    with(&mut cx, handle, |ws, _, _| assert!(!ws.palette_open()));
    let l = layout(&mut cx, handle);
    assert!(l.get("find-bar").is_ok(), "{}", l.dump().to_text());
}

/// The palette's search of what was said, state by state: "Searching..." then "No matches"; an
/// answer to older text is dropped; Enter does not open a line found for older text; what the user
/// chose stays chosen when the answer comes.
#[core::prelude::v1::test]
fn the_palettes_search_answers_for_what_is_typed_now() {
    let mut cx = headless_app();
    let handle = open(&mut cx, MEDIUM, UiState::default());
    let shows = |cx: &mut HeadlessAppContext, text: &str| {
        let layout = layout(cx, handle);
        layout.dump().entries.iter().any(|e| e.text.as_deref() == Some(text))
    };
    press(&mut cx, handle, "ctrl-k");
    type_text(&mut cx, handle, "zzzz");
    assert!(shows(&mut cx, "Searching..."));
    cx.advance_clock(palette::SEARCH_PAUSE);
    settle(&mut cx, handle);
    assert!(shows(&mut cx, "No matches"));

    press(&mut cx, handle, "escape");
    press(&mut cx, handle, "ctrl-k");
    type_text(&mut cx, handle, "primes");
    cx.advance_clock(palette::SEARCH_PAUSE);
    settle(&mut cx, handle);
    let palette = with(&mut cx, handle, |ws, _, _| ws.palette.clone().unwrap());
    let rows = |cx: &mut HeadlessAppContext| cx.update(|cx| palette.read(cx).results().len());
    assert_eq!(rows(&mut cx), 1);
    // Typed on: the line stays until the answer, and Enter does not take it.
    type_text(&mut cx, handle, "qqq");
    assert_eq!(rows(&mut cx), 1);
    press(&mut cx, handle, "enter");
    with(&mut cx, handle, |ws, _, _| assert!(ws.palette_open(), "nothing was opened"));
    // An answer for the older text comes late.
    cx.update(|cx| palette.update(cx, |p, cx| p.set_found("primes", Vec::new(), cx)));
    assert_eq!(rows(&mut cx), 1);
    cx.advance_clock(palette::SEARCH_PAUSE);
    settle(&mut cx, handle);
    assert_eq!(rows(&mut cx), 0);

    // An action chosen with the arrows stays chosen when what was said is listed under it.
    press(&mut cx, handle, "escape");
    press(&mut cx, handle, "ctrl-k");
    type_text(&mut cx, handle, "th");
    for _ in 0..3 {
        press(&mut cx, handle, "down");
    }
    let palette = with(&mut cx, handle, |ws, _, _| ws.palette.clone().unwrap());
    let chosen = |cx: &mut HeadlessAppContext| {
        cx.update(|cx| {
            let palette = palette.read(cx);
            palette.results()[palette.selected()].id.clone()
        })
    };
    let before = chosen(&mut cx);
    cx.advance_clock(palette::SEARCH_PAUSE);
    settle(&mut cx, handle);
    assert_eq!(chosen(&mut cx), before);
}
