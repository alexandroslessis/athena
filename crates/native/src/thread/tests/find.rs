//! CP10.7, find in the thread, headless with real text: `Ctrl+F` opens the bar with the keyboard
//! in it, the keys move between the matches (`Enter`, `Shift+Enter`, `F3`, `Shift+F3`) and `Esc`
//! closes it and gives the keyboard back; a match in a message not loaded is loaded and brought
//! into view; the matches are highlighted in the message text (the current one apart); the case
//! toggle; an answer to an older query is dropped; the bar's place over the timeline.

use super::*;
use crate::thread::find as find_bar;
use gpui_kit::{Focusable as _, test::TestWindowExt as _};

/// Six turns; "parser" in prompts and replies, in both cases.
fn parser_history() -> Vec<HistoryItem> {
    let user = |text: &str, row: usize| HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS,
        row: Some(row),
        skills: Vec::new(),
    };
    let reply = |text: &str| HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS,
    };
    vec![
        user("Move the parser to its own crate.", 1),
        reply("Done: the **parser** lives in `crates/parser` now."),
        user("Run its tests.", 3),
        reply("All 48 tests pass."),
        user("Does the Parser keep its errors?", 5),
        reply("Yes. The PARSER returns them whole, and a parser\nerror names its line."),
    ]
}

impl Rig {
    /// A key, through the app's whole keymap (as the window gets it).
    fn key(&mut self, key: &'static str) {
        let key = gpui_kit::Keystroke::parse(key).expect("a key");
        self.with_window(move |window, cx| {
            window.dispatch_keystroke(key, cx);
        });
    }

    /// Text typed where the keyboard is.
    fn type_in(&mut self, text: &str) {
        let text = text.to_string();
        self.with_window(move |window, cx| window.input(&text, cx));
    }

    /// The thread view has the keyboard.
    fn focus_thread(&mut self) {
        let focus = self.cx.update(|cx| self.view.read(cx).focus_handle(cx));
        self.with_window(|window, cx| window.focus(&focus, cx));
    }

    fn find_open(&mut self) -> bool {
        self.read(|m, _| m.find_state().is_open())
    }

    fn current(&mut self) -> Option<usize> {
        self.read(|m, _| m.find_state().current())
    }

    fn count(&mut self) -> String {
        self.read(|m, _| m.find_state().count_label())
    }
}

fn find_rig(items: Vec<HistoryItem>, page: usize, size: (f32, f32)) -> Rig {
    let mut rig = rig_sized("s", Some(items), page, size, false);
    rig.cx.update(crate::keymap::bind_all);
    rig
}

#[core::prelude::v1::test]
fn ctrl_f_opens_the_bar_and_the_keys_move_between_the_matches() {
    let mut rig = find_rig(parser_history(), PAGE, (900., 600.));
    rig.focus_thread();
    assert!(!rig.find_open());
    rig.key("ctrl-f");
    assert!(rig.find_open(), "Ctrl+F opens the find bar");
    let bar = rig
        .cx
        .update(|cx| rig.view.read(cx).find_bar().cloned())
        .expect("a bar");
    let input_focused = rig
        .cx
        .update_window(rig.window, |_, window, cx| {
            bar.read(cx).focus_handle(cx).is_focused(window)
        })
        .unwrap();
    assert!(input_focused, "the keyboard is in the find bar");
    rig.type_in("parser");
    // The typed message, the bold word in the reply, the crate's name, "Parser", "PARSER" and the
    // last "parser": six, in reading order.
    assert_eq!(rig.read(|m, _| m.find_state().hits().len()), 6);
    let first = rig.current().expect("a match is chosen");
    assert_eq!(rig.count(), format!("{} of 6", first + 1));
    rig.key("enter");
    assert_eq!(rig.current(), Some((first + 1) % 6), "Enter: the next");
    rig.key("shift-enter");
    assert_eq!(rig.current(), Some(first), "Shift+Enter: the previous");
    rig.key("f3");
    assert_eq!(rig.current(), Some((first + 1) % 6), "F3: the next");
    rig.key("shift-f3");
    rig.key("shift-f3");
    assert_eq!(
        rig.current(),
        Some((first + 5) % 6),
        "Shift+F3, round past the start"
    );
    // Esc closes the bar; the thread has the keyboard again and the query is kept.
    rig.key("escape");
    assert!(!rig.find_open());
    let thread_focused = rig
        .cx
        .update_window(rig.window, |_, window, cx| {
            rig.view.read(cx).focus_handle(cx).is_focused(window)
        })
        .unwrap();
    assert!(thread_focused, "Esc gives the keyboard back to the thread");
    assert_eq!(
        rig.read(|m, _| m.find_state().query().to_string()),
        "parser"
    );
    // F3 with the bar closed opens it again, on the same query.
    rig.key("f3");
    assert!(rig.find_open());
    assert_eq!(rig.read(|m, _| m.find_state().hits().len()), 6);
}

/// `Ctrl+F` typed in the message box opens the bar too: GPUI Kit's text field sends it on as its
/// own search, which the thread view answers.
#[core::prelude::v1::test]
fn ctrl_f_in_a_text_field_of_the_thread_opens_the_bar() {
    let mut rig = find_rig(parser_history(), PAGE, (900., 600.));
    rig.focus_thread();
    rig.key("ctrl-f");
    rig.key("escape");
    // The bar's own input is a Kit text field: Ctrl+F there selects the query again.
    rig.key("ctrl-f");
    rig.type_in("tests");
    rig.key("ctrl-f");
    assert!(rig.find_open());
    let bar = rig
        .cx
        .update(|cx| rig.view.read(cx).find_bar().cloned())
        .unwrap();
    assert_eq!(rig.cx.update(|cx| bar.read(cx).text(cx)), "tests");
    rig.type_in("parser");
    assert_eq!(
        rig.cx.update(|cx| bar.read(cx).text(cx)),
        "parser",
        "the query was selected, so typing replaced it"
    );
}

/// The case toggle, and the matches' highlights in the drawn text: every match of a drawn
/// message, the current one apart, gone when the bar closes.
#[core::prelude::v1::test]
fn the_case_toggle_narrows_the_matches_and_the_text_shows_them() {
    let mut rig = find_rig(parser_history(), PAGE, (900., 700.));
    rig.focus_thread();
    rig.key("ctrl-f");
    rig.type_in("PARSER");
    assert_eq!(rig.read(|m, _| m.find_state().hits().len()), 6);
    rig.click("find-case");
    assert!(rig.read(|m, _| m.find_state().case_sensitive()));
    assert_eq!(
        rig.read(|m, _| m.find_state().hits().len()),
        1,
        "PARSER, once"
    );
    rig.click("find-case");
    assert_eq!(rig.read(|m, _| m.find_state().hits().len()), 6);
    // Go to the last reply's second match: its row carries the highlights, the current one too.
    rig.model(|m, cx| {
        while m.find_state().current() != Some(5) {
            m.find_step(true, cx);
        }
    });
    rig.settle();
    let last_reply = rig.key_of(5);
    let painted = rig.read(|m, _| {
        m.find_state()
            .painted
            .get(&last_reply)
            .map(|p| (p.stamp, p.shown))
    });
    let ((_, current), shown) = painted.expect("the reply drawn with its highlights");
    assert_eq!(current, Some(1), "its second match is the current one");
    assert_eq!(
        shown, 2,
        "both its matches highlighted in the rendered text"
    );
    // The bold word of the first reply: found in the Markdown source, highlighted in the text.
    let first_reply = rig.key_of(1);
    let shown = rig.read(|m, _| m.find_state().painted.get(&first_reply).map(|p| p.shown));
    assert_eq!(shown, Some(2), "`**parser**` and `crates/parser`");
    let target = rig.read(|m, _| m.find_state().target);
    assert_eq!(target, Some(last_reply));
    // The prompts and replies drawn have their matches too.
    let drawn = rig.read(|m, _| m.find_state().painted.len());
    assert!(drawn >= 4, "{drawn} rows highlighted");
    rig.key("escape");
    assert!(
        rig.read(|m, _| m.find_state().painted.is_empty()),
        "closed: no highlights"
    );
}

/// A match in a message older than the loaded rows: chosen without reading anything while typing
/// (the nearest match is the last one above), then `Enter` loads its page and brings it into view.
#[core::prelude::v1::test]
fn a_match_in_a_message_not_loaded_is_loaded_and_shown() {
    let mut rig = find_rig(fixture::long_history(200), 20, (1200., 700.));
    let pages = rig.backend.pages().len();
    rig.focus_thread();
    rig.key("ctrl-f");
    rig.type_in("step 0 change");
    assert_eq!(rig.count(), "1 of 1");
    assert_eq!(rig.backend.pages().len(), pages, "typing reads no page");
    assert!(rig.read(|m, _| {
        m.rows()
            .iter()
            .all(|r| !matches!(r.kind, RowKind::User { row: Some(1), .. }))
    }));
    rig.key("enter");
    let ix = rig.read(|m, _| {
        m.rows()
            .iter()
            .position(|r| matches!(r.kind, RowKind::User { row: Some(1), .. }))
    });
    let ix = ix.expect("the first message is loaded");
    let key = rig.key_of(ix);
    assert_eq!(rig.read(|m, _| m.find_state().target), Some(key));
    let visible = rig.read(|m, cx| m.scroller().read(cx).visible_range());
    assert!(
        visible.as_ref().is_some_and(|v| v.contains(&ix)),
        "{visible:?} shows row {ix}"
    );
    assert!(!rig.read(|m, _| m.jumping()));
}

/// Typing faster than the search: one search at a time, the answer to the older query dropped,
/// the last query answered.
#[core::prelude::v1::test]
fn an_answer_to_an_older_query_is_dropped() {
    let mut rig = find_rig(parser_history(), PAGE, (900., 600.));
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.open_find(cx);
            m.set_find_query("pars", false, cx);
            m.set_find_query("tests", false, cx);
        })
    });
    rig.settle();
    let (searches, busy, hits, label) = rig.read(|m, _| {
        let f = m.find_state();
        (f.searches(), f.busy(), f.hits().len(), f.count_label())
    });
    assert_eq!(searches, 2, "the second query waited for the first");
    assert!(!busy);
    assert_eq!(hits, 2, "\"tests\" (twice), not \"pars\"");
    assert!(label.ends_with("of 2") || label == "2 matches", "{label}");
}

/// An answer that arrives after the bar was closed moves nothing: the thread stays where the
/// reader left it.
#[core::prelude::v1::test]
fn an_answer_after_the_bar_closed_moves_nothing() {
    let mut rig = find_rig(fixture::long_history(120), 200, (1200., 700.));
    rig.settle();
    let before = rig.read(|m, cx| m.scroller().read(cx).logical_scroll_top());
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.open_find(cx);
            m.set_find_query("step 2 change", false, cx);
            m.close_find(cx);
        })
    });
    rig.settle();
    let (current, target, busy) = rig.read(|m, _| {
        let f = m.find_state();
        (f.current(), f.target, f.busy())
    });
    assert!(!busy);
    assert_eq!((current, target), (None, None));
    let after = rig.read(|m, cx| m.scroller().read(cx).logical_scroll_top());
    assert_eq!(
        (before.item_ix, before.offset_in_item),
        (after.item_ix, after.offset_in_item),
        "the thread did not move"
    );
}

/// The bar sits over the timeline's top, its right edge on the text column's, inside the
/// timeline in a narrow window too; its count and controls are there and named.
#[core::prelude::v1::test]
fn the_find_bar_sits_over_the_text_column() {
    for (w, h) in [(1400., 700.), (520., 500.)] {
        let mut rig = find_rig(parser_history(), PAGE, (w, h));
        rig.focus_thread();
        rig.key("ctrl-f");
        rig.type_in("parser");
        let key = rig.key_of(0);
        let layout = rig.layout();
        let bar = layout.bounds("find-bar");
        let timeline = layout.bounds("timeline");
        let lane = layout.bounds(&format!("lane:{key}"));
        assert!(
            (bar.top() - timeline.top() - px(find_bar::INSET)).abs() < px(1.),
            "{bar:?} at the timeline's top {timeline:?}"
        );
        assert!(
            bar.left() >= timeline.left() && bar.right() <= timeline.right(),
            "{w}: {bar:?}"
        );
        if w > 1000. {
            assert!(
                (bar.right() - lane.right()).abs() < px(1.),
                "{bar:?} ends with {lane:?}"
            );
            assert!((bar.size.width - px(find_bar::WIDTH)).abs() < px(1.));
        }
        assert!((bar.size.height - px(find_bar::HEIGHT)).abs() < px(1.));
        for part in [
            "find-input",
            "find-count",
            "find-case",
            "find-previous",
            "find-next",
            "find-close",
        ] {
            let inner = layout.bounds(part);
            assert!(
                inner.left() >= bar.left() && inner.right() <= bar.right() + px(0.5),
                "{part} {inner:?} inside {bar:?}"
            );
        }
        assert_eq!(
            layout.get("find-count").unwrap().label.as_deref(),
            rig.read(|m, _| Some(m.find_state().count_label()))
                .as_deref()
        );
    }
}

/// The current match is never left under the bar (the review's finding: the first match of a
/// thread read from its top sat under it): the first row starts below the bar while it is open,
/// and a match gone to is scrolled below it, loaded already, off screen, or read in by a jump.
#[core::prelude::v1::test]
fn the_current_match_is_never_under_the_bar() {
    /// The top of the target message's text (its first line: a prompt's bubble has 12 px of
    /// padding, a reply's body none), the bar's bottom and the timeline's, laid out.
    fn target_and_bar(rig: &mut Rig) -> (gpui_kit::Pixels, gpui_kit::Pixels, gpui_kit::Pixels) {
        let key = rig
            .read(|m, _| m.find_state().target)
            .expect("the view went to a match");
        let layout = rig.layout();
        let text = match layout.get(&format!("user-bubble:{key}")) {
            Ok(bubble) => bubble.bounds.top() + px(12.),
            Err(_) => layout.bounds(&format!("assistant-body:{key}")).top(),
        };
        let bar = layout.bounds("find-bar");
        let timeline = layout.bounds("timeline");
        (text, bar.bottom(), timeline.bottom())
    }

    // The first message, at the top of the thread: the story's case.
    let mut rig = find_rig(parser_history(), PAGE, (900., 600.));
    rig.focus_thread();
    rig.key("ctrl-f");
    rig.type_in("parser");
    assert_eq!(rig.current(), Some(0));
    let (top, bar, _) = target_and_bar(&mut rig);
    assert!(
        top >= bar,
        "the first match's row {top:?} below the bar {bar:?}"
    );
    // Closed, the first row goes back to the timeline's top.
    rig.key("escape");
    let layout = rig.layout();
    let lane = layout.bounds(&format!("lane:{}", rig.key_of(0)));
    let timeline = layout.bounds("timeline");
    assert!(
        lane.top() - timeline.top() < px(find_bar::BAND),
        "{lane:?} back up in {timeline:?}"
    );

    // Loaded, off screen (the reader is at the end): a prompt and a reply in the middle.
    let mut rig = find_rig(fixture::long_history(120), 200, (1200., 700.));
    rig.focus_thread();
    for query in ["step 40 change", "Reply 61:"] {
        // Ctrl+F selects the query typed last, so the new one replaces it.
        rig.key("ctrl-f");
        rig.type_in(query);
        rig.settle();
        assert_eq!(rig.count(), "1 of 1", "{query}");
        let (top, bar, bottom) = target_and_bar(&mut rig);
        assert!(
            top >= bar && top < bottom,
            "{query}: {top:?} below {bar:?}, above {bottom:?}"
        );
        // Going to it again (Enter) leaves it where it is.
        rig.key("enter");
        let (again, _, _) = target_and_bar(&mut rig);
        assert!(
            (again - top).abs() < px(1.),
            "{query}: {again:?} stayed at {top:?}"
        );
    }

    // Read in by a jump (CP10.4's): the first message of a long thread.
    let mut rig = find_rig(fixture::long_history(200), 20, (1200., 700.));
    rig.focus_thread();
    rig.key("ctrl-f");
    rig.type_in("step 0 change");
    rig.key("enter");
    let (top, bar, bottom) = target_and_bar(&mut rig);
    assert!(
        top >= bar && top < bottom,
        "{top:?} below {bar:?}, above {bottom:?}"
    );
}

/// Flaw 31 of Phase 12: the bar lay over whatever was read there. The conversation moves down by
/// its band when it opens in the middle of a thread, and back when it closes.
#[core::prelude::v1::test]
fn the_conversation_makes_room_for_the_bar() {
    let mut rig = find_rig(fixture::long_history(60), 200, (900., 600.));
    rig.model(|m, cx| m.scroller().clone().update(cx, |list, cx| list.scroll_to_item(20, cx)));
    rig.settle();
    let lane = format!("lane:{}", rig.key_of(20));
    let before = rig.layout().bounds(&lane).top();
    rig.focus_thread();
    rig.key("ctrl-f");
    let layout = rig.layout();
    let bar = layout.bounds("find-bar");
    let list = rig.read(|m, cx| m.scroller().read(cx).list_state().viewport_bounds());
    assert!(list.top() >= bar.bottom(), "{list:?} under {bar:?}");
    assert_eq!(layout.bounds(&lane).top() - before, px(find_bar::BAND));
    assert_eq!(list.bottom(), layout.bounds("timeline").bottom(), "it still ends where it did");
    rig.key("escape");
    assert_eq!(rig.layout().bounds(&lane).top(), before);
}

/// The visual check of CP12.6: the first match's bubble was cut flat along its top under the bar,
/// since only the match's line was brought into view. A message that fits shows whole: gone to
/// while typing, and when the bar opens on the query typed last, which makes the list shorter.
#[core::prelude::v1::test]
fn the_message_of_the_current_match_shows_whole() {
    // Read from its end, in windows where the first message is whole, cut or gone.
    let mut cut = 0;
    for height in (240..460).step_by(20) {
        let mut rig = find_rig(parser_history()[..4].to_vec(), PAGE, (900., height as f32));
        rig.focus_thread();
        for typed in [true, false] {
            rig.model(|m, cx| m.scroll_to_end(cx));
            rig.settle();
            if typed {
                rig.key("ctrl-f");
                let first = |m: &ThreadModel, cx: &gpui_kit::App| {
                    let list = m.scroller().read(cx).list_state().clone();
                    list.bounds_for_item(0).is_some_and(|row| {
                        let top = list.viewport_bounds().top();
                        row.top() < top - px(20.) && row.bottom() > top
                    })
                };
                cut += usize::from(rig.read(first));
                rig.type_in("Move the parser");
                rig.settle();
            } else {
                // The answer is there before the next frame: gone to in the list as it was. No
                // `settle`: the search that opening starts would go to it again.
                let model = rig.model.clone();
                rig.cx.update(|cx| {
                    model.update(cx, |m, cx| {
                        m.open_find(cx);
                        m.find_step(true, cx);
                    })
                });
                for _ in 0..3 {
                    draw(&mut rig.cx, rig.window);
                }
                assert!(rig.read(|m, _| m.find_state().busy()), "not searched yet");
            }
            assert_eq!(rig.current(), Some(0));
            let bubble = format!("user-bubble:{}", rig.key_of(0));
            let layout = rig.layout();
            let list = rig.read(|m, cx| m.scroller().read(cx).list_state().viewport_bounds());
            let bubble = layout.bounds(&bubble);
            assert!(
                bubble.top() >= list.top() && bubble.bottom() <= list.bottom(),
                "{height} high, typed {typed}: {bubble:?} in {list:?}"
            );
            rig.model(|m, cx| m.close_find(cx));
        }
    }
    assert!(cut > 0, "the case of the visual check is among them");
    // And one cut off at the bottom.
    let mut rig = find_rig(fixture::long_history(60), 200, (900., 600.));
    rig.model(|m, cx| m.scroller().clone().update(cx, |list, cx| list.scroll_to_item(18, cx)));
    rig.settle();
    let cut = rig.read(|m, cx| {
        let list = m.scroller().read(cx).list_state().clone();
        (18..40).find(|ix| {
            list.bounds_for_item(*ix)
                .is_some_and(|row| row.bottom() > list.viewport_bounds().bottom() + px(1.))
        })
    });
    let cut = cut.expect("a row cut off at the bottom");
    rig.model(|m, cx| m.scroller().clone().update(cx, |list, cx| list.scroll_into_view(cut, cx)));
    rig.settle();
    let (at, list) = rig.read(|m, cx| {
        let list = m.scroller().read(cx).list_state().clone();
        (list.bounds_for_item(cut).expect("on screen"), list.viewport_bounds())
    });
    assert!(
        at.top() >= list.top() && at.bottom() <= list.bottom() + px(1.),
        "row {cut}: {at:?} in {list:?}"
    );
}

/// The bar's band does not move the navigator's marks away from where they answer.
#[core::prelude::v1::test]
fn a_mark_of_the_navigator_answers_where_it_is_drawn_while_the_bar_is_open() {
    let mut rig = find_rig(fixture::long_history(40), 200, (1500., 700.));
    rig.focus_thread();
    rig.key("ctrl-f");
    let strip = rig.layout().bounds("navigator");
    for n in [0, 10, 19] {
        let mark = rig.layout().bounds(&format!("nav-mark:{n}")).center();
        let at = gpui_kit::point(strip.left() + px(6.), mark.y);
        rig.with_window(|window, cx| window.pointer_move(at, None, cx));
        let active = rig.cx.update(|cx| rig.view.read(cx).nav_active());
        assert_eq!(active, Some(n));
    }
}

/// `Ctrl+F` reaches the thread through the workspace too (the command's global binding).
#[core::prelude::v1::test]
fn the_command_is_in_the_keymap() {
    let command = crate::keymap::find("thread.find").expect("the command");
    assert_eq!(command.title, "Find in thread");
    assert_eq!(crate::keymap::shortcut_labels(command), ["Ctrl+F"]);
}
