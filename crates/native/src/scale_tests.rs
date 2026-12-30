//! Windows' display scaling (CP8.1): at 100%, 150% and 200%. Two things change with it, and each
//! has a check:
//!
//! - **Rounding**: GPUI snaps to device pixels, so a layout can differ by a fraction at another
//!   factor. Every gallery story is drawn at 100% and 150% and compared with 200% (what the
//!   approved snapshots are taken at): no label may be cut, and no element may leave its story,
//!   that was whole at 200%.
//! - **Room**: a 1920 x 1080 screen is 1920, 1280 and 960 logical pixels wide. The frame, with
//!   everything open, and each settings page are laid out in the area left of the taskbar at those
//!   sizes.
//!
//! The pictures themselves are artefacts for a person (or a subagent) to look at, not baselines:
//! `cargo test -p athena --features snapshots -- --ignored other_scales` writes them to
//! `<target>/snapshots/scale-100/` and `scale-150/`.

use std::collections::BTreeSet;

use gpui_kit::{AnyWindowHandle, AppContext as _, HeadlessAppContext, px, size};

use crate::gallery::{all, open_story};
use crate::settings::Section;
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

/// The factor test windows have, and the snapshots are taken at.
const APPROVED: f32 = 2.;
const OTHERS: [f32; 2] = [1., 1.5];

fn at_scale(cx: &mut HeadlessAppContext, window: AnyWindowHandle, scale: f32) {
    cx.update_window(window, |_, window, _| window.set_scale_factor(scale))
        .expect("scale the window");
    cx.run_until_parked();
    draw(cx, window);
    draw(cx, window);
}

/// What is cut in a frame: labels wider than their element, and elements leaving the story (the
/// rows of a scrolling list excepted, as in the layout checks).
fn cut(frame: &Layout) -> BTreeSet<String> {
    let dump = frame.dump();
    let mut found: BTreeSet<String> = dump
        .entries
        .iter()
        .filter(|e| {
            // A composer chip with no room for its label drops the whole label to a second,
            // clipped line (`composer/view.rs`), on purpose.
            e.visible
                && !(e.path.iter().any(|s| s.ends_with("-chip"))
                    && e.path.ends_with(&["label".into()]))
                && e.text_width
                    .is_some_and(|needed| needed > e.bounds.size.width + px(0.75))
        })
        .map(|e| format!("label cut: {}", e.name()))
        .collect();
    if let Some(story) = dump.entries.iter().find(|e| e.path == ["story"]) {
        let right = story.bounds.origin.x + story.bounds.size.width + px(1.);
        found.extend(
            dump.entries
                .iter()
                // A tab half scrolled out of the session tabs (CP11.5) is clipped by the list, as
                // the layout checks' scrolling lists are.
                // (Only what is inside it: the list itself must fit.)
                .filter(|e| !e.path[..e.path.len().saturating_sub(1)].iter().any(|s| s == "tab-scroll"))
                .filter(|e| e.visible && e.bounds.origin.x + e.bounds.size.width > right)
                .map(|e| format!("leaves the story: {}", e.name())),
        );
    }
    found
}

#[core::prelude::v1::test]
fn no_story_gets_a_cut_label_at_100_or_150_percent() {
    let mut cx = headless_app();
    let mut problems = Vec::new();
    for story in all() {
        for state in 0..story.states.len() {
            let window = open_story(&mut cx, story, state, ThemeChoice::T3Dark);
            draw(&mut cx, window);
            let approved = cut(&layout(&mut cx, window));
            for scale in OTHERS {
                at_scale(&mut cx, window, scale);
                let frame = layout(&mut cx, window);
                for problem in cut(&frame).difference(&approved) {
                    problems.push(format!(
                        "{} / {} at {}%: {problem}",
                        story.name,
                        story.states[state].name,
                        scale * 100.
                    ));
                }
            }
            cx.update_window(window, |_, window, _| window.remove_window())
                .expect("close the story window");
            cx.run_until_parked();
        }
    }
    assert!(
        problems.is_empty(),
        "{} problem(s) that 200% does not have:\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}

/// The logical size of a maximised window on a 1920 x 1080 screen (less the taskbar) at a factor.
fn maximised(scale: f32) -> (f32, f32) {
    (1920. / scale, (1080. - 48.) / scale)
}

#[core::prelude::v1::test]
fn the_frame_and_the_settings_fit_a_full_hd_screen_at_every_scale() {
    for scale in [1., 1.5, APPROVED] {
        let (width, height) = maximised(scale);
        let mut cx = headless_app();
        cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
        let mut state = UiState::default();
        state.right_panel.open = true;
        let window: AnyWindowHandle =
            open_window(&mut cx, size(px(width), px(height)), |window, cx| {
                cx.new(|cx| Workspace::new(state, None, window, cx))
            })
            .into();
        at_scale(&mut cx, window, scale);
        let ids = cx
            .update_window(window, |root, window, cx| {
                let workspace = root.downcast::<Workspace>().expect("the workspace");
                workspace.update(cx, |w, cx| {
                    let id = w.model().read(cx).snapshot().threads[0].id.clone();
                    w.model().clone().update(cx, |m, cx| m.open(&id, cx));
                    let _ = window;
                });
                workspace
            })
            .expect("open a thread");
        cx.run_until_parked();
        at_scale(&mut cx, window, scale);
        let frame = layout(&mut cx, window);
        let mut check = frame.check();
        check.inside("sidebar", "workspace");
        check.inside("main", "workspace");
        check.inside("composer", "main");
        check.inside("titlebar", "workspace");
        check.inside("right-panel", "workspace");
        check.no_overflow("titlebar");
        check.assert();
        assert!(
            frame.bounds("main").size.width >= px(320.),
            "{scale}: {}",
            frame.dump().to_text()
        );
        for section in Section::ALL {
            cx.update_window(window, |_, window, cx| {
                ids.update(cx, |w, cx| w.open_settings(Some(section), window, cx))
            })
            .expect("open the settings");
            cx.run_until_parked();
            draw(&mut cx, window);
            draw(&mut cx, window);
            let frame = layout(&mut cx, window);
            let mut check = frame.check();
            check.inside("settings-box/settings", "workspace");
            check.no_overflow("settings-box/settings");
            check.assert();
        }
    }
}

#[core::prelude::v1::test]
fn the_model_picker_stays_in_the_main_column_of_the_smallest_window() {
    let (width, height) = crate::ui_state::MIN_WINDOW;
    let mut cx = headless_app();
    cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
    let window: AnyWindowHandle = open_window(&mut cx, size(px(width), px(height)), |window, cx| {
        cx.new(|cx| Workspace::new(UiState::default(), None, window, cx))
    })
    .into();
    draw(&mut cx, window);
    cx.update_window(window, |root, _, cx| {
        let workspace = root.downcast::<Workspace>().expect("the workspace");
        let model = workspace.read(cx).model().clone();
        let id = model.read(cx).snapshot().threads[0].id.clone();
        model.update(cx, |m, cx| m.open(&id, cx));
    })
    .expect("open a thread");
    cx.run_until_parked();
    draw(&mut cx, window);
    cx.update_window(window, |root, window, cx| {
        let workspace = root.downcast::<Workspace>().expect("the workspace");
        let composer = workspace.read(cx).composer_view().expect("a composer").clone();
        composer.update(cx, |c, cx| {
            c.toggle_menu(crate::thread::composer::Menu::Model, window, cx)
        });
    })
    .expect("open the picker");
    cx.run_until_parked();
    draw(&mut cx, window);
    draw(&mut cx, window);
    let frame = layout(&mut cx, window);
    // The main column clips what is drawn outside it, so a picker over the sidebar is half gone.
    let (main, panel) = (frame.bounds("main"), frame.bounds("model-panel"));
    assert!(
        panel.left() >= main.left() && panel.right() <= main.right(),
        "{panel:?} in {main:?}"
    );
}

/// A table cell's short word stays whole under the app's root at the largest text (the kit
/// measured its columns for less padding than it drew).
#[core::prelude::v1::test]
fn a_tables_short_words_do_not_break_at_a_large_chat_size() {
    use crate::design::tokens::scale::{self, Density};
    use crate::model::{AppModel, FixtureBackend, fixture};
    use crate::thread::data::HistoryItem;

    let mut cx = headless_app();
    cx.update(|cx| {
        scale::set(18, 18, 18, Density::Comfortable);
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
    });
    // The height of the answer with `word` in the first column: the same for each word that fits.
    let mut height = |word: &str| {
        let text = format!(
            "| Step | What it does | How long |\n|---|---|---|\n\
             | {word} | `crates/native/src/thread/composer/view.rs` | 14 min 3 s |\n\
             | {word} | reads every file of the project once | 1.2 s |\n"
        );
        let backend = FixtureBackend::new(fixture::snapshot());
        backend.set_history("t1", vec![HistoryItem::Assistant { text, at_ms: 0 }]);
        let shared = backend.clone();
        let mut made = None;
        let window: AnyWindowHandle =
            open_window(&mut cx, size(px(1280.), px(800.)), |window, cx| {
                let model = cx.new(|cx| {
                    AppModel::with_snapshot(shared, fixture::snapshot(), cx)
                });
                let workspace = cx.new(|cx| {
                    Workspace::with_model(UiState::default(), None, model, window, cx)
                });
                made = Some(workspace.clone());
                cx.new(|cx| gpui_kit::component::Root::new(workspace, window, cx))
            })
            .into();
        let workspace = made.expect("the workspace");
        cx.update(|cx| {
            let model = workspace.read(cx).model().clone();
            model.update(cx, |m, cx| m.open("t1", cx));
        });
        cx.run_until_parked();
        draw(&mut cx, window);
        draw(&mut cx, window);
        let frame = layout(&mut cx, window);
        let body = frame
            .dump()
            .entries
            .iter()
            .find(|e| e.path.last().is_some_and(|s| s.starts_with("assistant-body")))
            .map(|e| e.bounds.size.height)
            .unwrap_or_else(|| panic!("no answer: {}", frame.dump().to_text()));
        body
    };
    let one = height("a");
    let (check, layout_word) = (height("check"), height("layout"));
    scale::set(14, 14, 13, Density::Comfortable);
    assert_eq!((check, layout_word), (one, one));
}
