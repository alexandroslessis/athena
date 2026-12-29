//! CP8.4, the timeline's trial findings, headless with real text:
//!
//! - **The scroll bugs (finding 33)**, one regression test per cause (`scroller.rs` says why):
//!   long messages measured off screen keep their real height, so a wheel step moves the rows in
//!   view by exactly that step; a window resize keeps the reading position, and a wheel step after
//!   it does not jump to the top; opening a block while the list follows the newest row leaves the
//!   block where it was; a turn read back from the store leaves the reader where they were; a row
//!   above the screen that changes size and a turn streaming at the bottom do not move the rows in
//!   view.
//! - **The fold** of long prompts: ten lines and "Show more", the whole message and "Show less",
//!   the choice kept when the thread is read again, copy copies everything.
//! - **The navigator** (finding 23): one mark per message, beside the text column and never on
//!   it, gone with one message or no room, the card on hover, the click and the keys; every
//!   message's mark from the start, and a click that loads the message it names (CP10.4).
//! - **Compaction** (CP10.4): the divider a compaction leaves in the history, and the live status
//!   lines with their icon until the turn is read back with the divider in it.
//! - **Retry** on a prompt (finding 37): the rows after it go, the backend is asked, the new turn
//!   streams under it; the confirmation when later turns would go; refused while a turn runs; a
//!   refusal puts the rows back.
//! - **"Scroll to end"** (findings 14 and 35): an opaque ground and a border in both themes, and
//!   the text under it does not take the pointer.

use gpui_kit::{Modifiers, size};

use crate::design::tokens::text;

use super::*;
use crate::model::backend::ThreadOp;
use crate::thread::model::{FOLD_LINES, folds, plain_preview};
use crate::thread::navigator;

/// Markdown of about 5 KB: over Kit's 4 KB limit, so parsed in the background.
fn long_reply(i: usize) -> String {
    (0..60)
        .map(|p| {
            format!(
                "Paragraph {p} of reply {i}: enough words to make a line that wraps once in the lane, and a few more so a narrower window wraps it a second time."
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub(super) fn user_item(text: &str, row: usize) -> HistoryItem {
    HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS,
        row: Some(row),
        skills: Vec::new(),
    }
}

pub(super) fn reply_item(text: &str) -> HistoryItem {
    HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS,
    }
}

/// Twelve turns, each a short question and a long reply.
fn long_replies() -> Vec<HistoryItem> {
    (0..12)
        .flat_map(|i| [user_item(&format!("Question {i}"), 2 * i + 1), reply_item(&long_reply(i))])
        .collect()
}

impl Rig {
    /// The row at the top of the list and how far into it.
    fn top(&mut self) -> (usize, f32) {
        let top = self.read(|m, cx| m.scroller().read(cx).logical_scroll_top());
        (top.item_ix, top.offset_in_item.as_f32())
    }

    /// The painted top of row `ix`.
    fn row_top(&mut self, ix: usize) -> f32 {
        let key = self.key_of(ix);
        self.layout().bounds(&format!("row:{key}")).top().as_f32()
    }

    fn row_height(&mut self, ix: usize) -> f32 {
        let key = self.key_of(ix);
        self.layout()
            .bounds(&format!("row:{key}"))
            .size
            .height
            .as_f32()
    }

    fn resize(&mut self, w: f32, h: f32) {
        self.with_window(|window, cx| {
            window.resize(size(px(w), px(h)));
            // The test platform changes the bounds without telling the window.
            window.bounds_changed(cx);
        });
    }

    fn scroll_to(&mut self, ix: usize, offset: f32) {
        let scroller = self.read(|m, _| m.scroller().clone());
        self.cx.update(|cx| {
            scroller.update(cx, |s, cx| {
                s.scroll_to_offset(
                    gpui_kit::ListOffset {
                        item_ix: ix,
                        offset_in_item: px(offset),
                    },
                    cx,
                )
            })
        });
        self.settle();
    }

    fn press(&mut self, key: &'static str) {
        let key = gpui_kit::Keystroke::parse(key).expect("a key");
        self.with_window(move |window, cx| {
            window.dispatch_keystroke(key, cx);
        });
    }
}

// --- the scroll bugs ----------------------------------------------------------------------------

/// Cause 1: a message over 4 KB used to be parsed again, in the background, every time it came
/// back on screen; its first layout was almost empty and the list kept that height for the rows
/// above the screen. A wheel step then landed in the wrong row (whole turns skipped) and the rows
/// jumped when the real height arrived. Now every step moves what is on screen by the step.
#[core::prelude::v1::test]
fn a_wheel_step_moves_the_rows_in_view_by_the_step_over_long_messages() {
    let mut rig = rig_sized("long", Some(long_replies()), PAGE, (800., 600.), false);
    let start = rig.top().0;
    let mut steps = 0;
    while rig.top().0 > 2 && steps < 400 {
        let (top, _) = rig.top();
        let before = rig.row_top(top);
        rig.wheel(200.);
        let after = rig.row_top(top);
        assert!(
            (after - before - 200.).abs() < 1.,
            "step {steps}: row {top} moved {} px for a 200 px step",
            after - before
        );
        steps += 1;
    }
    assert!(
        rig.top().0 + 8 < start,
        "the wheel went up through several turns ({start} -> {:?})",
        rig.top()
    );
}

/// Cause 2: a width change made GPUI forget every height but the band on screen and 400 px
/// around it, and kept the top row's offset in pixels. The text at the top moved inside its row,
/// and a wheel step that left the measured band jumped to the top of the thread.
#[core::prelude::v1::test]
fn a_resize_keeps_the_reading_position_and_the_next_wheel_step_is_exact() {
    let mut rig = rig_sized("long", Some(long_replies()), PAGE, (1000., 600.), false);
    // In the middle of the 9th reply, a third of the way down.
    rig.scroll_to(17, 0.);
    let height = rig.row_height(17);
    rig.scroll_to(17, height / 3.);
    let (ix, offset) = rig.top();
    assert_eq!(ix, 17);
    let fraction = offset / height;

    rig.resize(300., 600.);
    let (after_ix, after_offset) = rig.top();
    let after_height = rig.row_height(17);

    assert!(after_height > height, "narrower: the reply is taller");
    assert_eq!(after_ix, 17, "the same row is at the top");
    assert!(
        (after_offset / after_height - fraction).abs() < 0.02,
        "the same part of it: {fraction:.3} before, {:.3} after",
        after_offset / after_height
    );

    // A step into the reply above, past GPUI Kit's 400 px band: the rows move by it, no jump
    // to the top of the thread.
    let step = after_offset + 300.;
    let before = rig.row_top(17);
    rig.wheel(step);
    let after = rig.row_top(17);
    assert!(
        (after - before - step).abs() < 1.,
        "row 17 moved {} px for a {step} px step (top now {:?})",
        after - before,
        rig.top()
    );
    assert!(
        (15..17).contains(&rig.top().0),
        "in the turn above, not at the top of the thread: {:?}",
        rig.top()
    );
}

/// Cause 3: opened while the list followed the newest row, a reasoning block (or a tool card)
/// pushed itself up: the list kept its bottom still. Now the block stays under the pointer and the
/// list stops following ("Scroll to end" brings it back).
#[core::prelude::v1::test]
fn opening_a_block_while_following_leaves_it_where_it_was() {
    let mut items = fixture::long_history(40);
    items.push(HistoryItem::Reasoning {
        text: long_reply(0),
        duration_ms: Some(1_200),
    });
    items.push(reply_item("The end."));
    let mut rig = rig_sized("s", Some(items), PAGE, (800., 600.), false);
    assert!(rig.following());
    let key = rig.key_of(40);
    let name = format!("reasoning-toggle:{key}");
    let before = rig.layout().bounds(&name).top();
    rig.click(&name);
    assert!(
        rig.read(|m, _| matches!(m.rows()[40].kind, RowKind::Reasoning { open: true, .. })),
        "it opened"
    );
    let after = rig.layout().bounds(&name).top();
    assert!(
        (after - before).abs() < px(1.),
        "the toggle moved from {before:?} to {after:?}"
    );
    assert!(!rig.following());
    rig.layout().bounds("jump-to-latest");
    // Closing it again does not move it either.
    rig.click(&name);
    assert!((rig.layout().bounds(&name).top() - before).abs() < px(1.));
}

/// Cause 4: a turn the thread did not see whole (opened while it ran) is read back from the store
/// when it ends. That used to replace every row and scroll to the end, under a reader who was
/// reading above. Now only the turn is replaced.
#[core::prelude::v1::test]
fn a_turn_read_back_from_the_store_leaves_the_reader_where_they_were() {
    let mut items = fixture::long_history(120);
    items.push(user_item("the new question", 121));
    let mut rig = rig_sized("s", Some(items.clone()), 200, (800., 600.), false);
    rig.scroll_to(30, 10.);
    let key = rig.key_of(30);
    let before = rig.row_top(30);
    // The middle of a turn: no `TurnStarted` was seen.
    rig.emit(text_delta("the end of the reply"));
    items.push(reply_item("The whole reply, the end of the reply"));
    let expected = [
        format!("user:{}", match &items[118] { HistoryItem::User { text, .. } => text.clone(), _ => String::new() }),
        format!("reply:{}", match &items[119] { HistoryItem::Assistant { text, .. } => text.clone(), _ => String::new() }),
        "user:the new question".to_string(),
        "reply:The whole reply, the end of the reply".to_string(),
    ];
    rig.backend.set_history("s", items);
    rig.emit(ended());
    assert_eq!(rig.key_of(30), key, "the rows above the turn are the same rows");
    assert!(
        (rig.row_top(30) - before).abs() < 1.,
        "the row read moved from {before} to {}",
        rig.row_top(30)
    );
    assert!(!rig.following(), "not sent to the end");
    let tail: Vec<String> = rig.read(|m, cx| {
        m.rows()[118..]
            .iter()
            .map(|r| match &r.kind {
                RowKind::User { text, .. } => format!("user:{text}"),
                RowKind::Assistant { body } => format!("reply:{}", body.text(cx)),
                _ => "other".into(),
            })
            .collect()
    });
    assert_eq!(tail, expected, "the turn once, as stored");
}

/// A row above the screen that changes size (here a long prompt opened through the model) and a
/// turn streaming at the bottom while the reader is up: what is on screen does not move.
#[core::prelude::v1::test]
fn rows_above_and_below_that_change_size_do_not_move_the_rows_in_view() {
    let mut items = fixture::long_history(120);
    items[4] = user_item(&fixture::long_prompt(), 5);
    let mut rig = rig_sized("s", Some(items), 200, (800., 600.), false);
    rig.scroll_to(60, 0.);
    let before = rig.row_top(60);
    let long = rig.key_of(4);
    rig.model(|m, cx| m.toggle_fold(long, cx));
    assert!((rig.row_top(60) - before).abs() < 1., "a row above opened");
    rig.emit(started());
    for i in 0..30 {
        rig.emit(text_delta(&format!("streamed {i}\n\n")));
    }
    assert!((rig.row_top(60) - before).abs() < 1., "a turn streamed below");
    assert!(!rig.following());
}

/// The scrollbar in a long thread (CP8.4 visual check, finding 6): GPUI counts a row it never
/// measured as 0 px, so the thumb knew only the rows near the screen and stood in the middle of the
/// track wherever the reader was. Now it is at the bottom at the end, and near the top a fifth of
/// the way down.
#[core::prelude::v1::test]
fn the_scrollbar_thumb_is_where_the_reader_is_in_a_long_thread() {
    let mut rig = rig_sized("s", Some(fixture::long_history(200)), 400, (800., 600.), false);
    let list = rig.read(|m, cx| m.scroller().read(cx).list_state().clone());
    let at = |list: &gpui_kit::ListState| {
        -list.scroll_px_offset_for_scrollbar().y.as_f32()
            / list.max_offset_for_scrollbar().y.as_f32()
    };
    assert_eq!(list.item_count(), 200);
    assert!((at(&list) - 1.).abs() < 0.01, "at the end: {}", at(&list));
    rig.scroll_to(40, 0.);
    let fraction = at(&list);
    assert!(
        (0.15..0.27).contains(&fraction),
        "row 40 of 200: the thumb at {fraction:.2} of the track"
    );
    // The thumb's size: the screen is a small part of the thread, not a fifth of it.
    let viewport = list.viewport_bounds().size.height.as_f32();
    let content = list.max_offset_for_scrollbar().y.as_f32() + viewport;
    // (Rows here are about 100 px: 200 of them about 20000 px; unmeasured rows counted as 0 px
    // made it about 7500 px, the thumb at 0.30 and 8% of the track.)
    assert!(viewport / content < 0.05, "{viewport} of {content} px");
}

// --- the fold -----------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_fold_rule_counts_wrapped_lines_at_the_widest_bubble() {
    assert!(!folds("one line"));
    assert!(!folds(&"line\n".repeat(FOLD_LINES)));
    assert!(folds(&"line\n".repeat(FOLD_LINES + 1)));
    // One paragraph of 12 lines' worth of characters.
    assert!(folds(&"word ".repeat(16 * 12)));
    assert!(!folds(&"word ".repeat(16 * 9)));
    assert_eq!(plain_preview("## Fix **the** `list`\n\n- one", 80), "Fix the list one");
    assert_eq!(plain_preview(&"abc ".repeat(50), 10), "abc abc a\u{2026}");
}

#[core::prelude::v1::test]
fn a_long_prompt_folds_at_ten_lines_and_opens_with_show_more() {
    let prompt = fixture::long_prompt();
    let items = vec![
        user_item(&prompt, 1),
        reply_item("ok"),
        user_item("short", 3),
        reply_item("ok"),
    ];
    let mut rig = rig_sized("s", Some(items.clone()), PAGE, (800., 900.), false);
    let (long, short) = (rig.key_of(0), rig.key_of(2));
    let layout = rig.layout();
    let folded = layout.bounds(&format!("user-text-box:{long}")).size.height;
    let line = text::SM.line_height();
    assert!(
        folded <= line * FOLD_LINES as f32 + px(1.) && folded >= line * (FOLD_LINES - 1) as f32,
        "ten lines show: {folded:?}"
    );
    assert!(layout.get(&format!("fold:{short}")).is_err(), "a short prompt has no fold");
    let mut check = layout.check();
    check
        .inside(&format!("fold:{long}"), &format!("user-bubble:{long}"))
        .no_overflow("timeline");
    check.assert();

    rig.click(&format!("fold:{long}"));
    let opened = rig
        .layout()
        .bounds(&format!("user-text-box:{long}"))
        .size
        .height;
    assert!(opened > line * 15., "the whole prompt: {opened:?}");
    assert_eq!(
        rig.layout().get(&format!("fold:{long}/label")).map(|_| ()),
        Ok(())
    );
    // Copy copies all of it, folded or not.
    assert_eq!(rig.read(|m, cx| m.copy_text(long, cx)), Some(prompt.clone()));

    // Read again (a retry, a turn read back): it stays open.
    rig.model(|m, cx| m.restart(cx));
    let key = rig.key_of(0);
    assert!(rig.read(|m, _| matches!(m.rows()[0].kind, RowKind::User { expanded: true, .. })));
    rig.click(&format!("fold:{key}"));
    let refolded = rig
        .layout()
        .bounds(&format!("user-text-box:{key}"))
        .size
        .height;
    assert!(refolded <= line * FOLD_LINES as f32 + px(1.), "Show less: {refolded:?}");
}

// --- the navigator ------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_navigator_has_a_mark_per_prompt_beside_the_text_column() {
    let mut rig = rig_sized("s", Some(fixture::long_history(40)), PAGE, (1100., 700.), false);
    let layout = rig.layout();
    let strip = layout.bounds("navigator");
    let marks = layout
        .dump()
        .entries
        .iter()
        .filter(|e| e.path.last().is_some_and(|n| n.starts_with("nav-mark:")))
        .count();
    assert_eq!(marks, 20, "one mark per user message");
    // Never on the text: the lane starts right of the strip.
    let lane = layout.bounds(&format!("lane:{}", rig.key_of(39)));
    assert!(strip.right() <= lane.left(), "{strip:?} touches the lane {lane:?}");
    assert_eq!(strip.left(), px(navigator::LEFT));
    let entry = layout.get("navigator").unwrap();
    assert_eq!(entry.role.as_deref(), Some("Button"));
    assert!(
        entry
            .label
            .as_deref()
            .is_some_and(|l| l.starts_with("Jump to message: Question ")),
        "named after the message being read: {:?}",
        entry.label
    );

    // No room (800 px leaves a 32 px gutter): gone; room again: back.
    rig.resize(800., 700.);
    assert!(rig.layout().get("navigator").is_err());
    rig.resize(1100., 700.);
    rig.layout().bounds("navigator");
}

#[core::prelude::v1::test]
fn the_navigator_needs_two_prompts() {
    let mut rig = rig_sized("t1", None, PAGE, (1100., 700.), false);
    assert!(rig.layout().get("navigator").is_err());
}

#[core::prelude::v1::test]
fn hovering_a_mark_shows_its_card_and_a_click_brings_the_message_up() {
    let mut rig = rig_sized("s", Some(fixture::long_history(40)), PAGE, (1500., 700.), false);
    let strip = rig.layout().bounds("navigator");
    // The first mark: 4 px below the strip's top.
    let at = point(strip.left() + px(6.), strip.top() + px(4.));
    rig.with_window(|window, cx| window.pointer_move(at, None, cx));
    let layout = rig.layout();
    let title = layout.get("nav-card-title").unwrap();
    assert!(title.visible);
    let card = layout.bounds("nav-card");
    assert_eq!(card.size.width, px(navigator::CARD_WIDTH));
    assert!(card.left() > strip.left());
    let first_mark = layout.bounds("nav-mark:0");
    assert_eq!(first_mark.size.width, px(navigator::MARK_WIDTH), "the one pointed at is longest");
    assert!(layout.bounds("nav-mark:5").size.width < px(10.));
    assert!(
        rig.read(|m, cx| m.mark_preview(m.rows()[0].key, cx))
            .is_some_and(|(t, r)| t.starts_with("Question 0") && r.is_some())
    );
    rig.click_at(at);
    assert_eq!(rig.top().0, 0, "the first message is at the top");
    assert!(!rig.following());
    // Moving off the strip: no card.
    rig.with_window(|window, cx| window.pointer_move(point(px(600.), px(300.)), None, cx));
    assert!(rig.layout().get("nav-card").is_err());

    // A narrower area (the right panel open): the card still shows, beside the marks, as
    // t3code's does, over part of the text column (the user's decision, 2026-12-02), inside the
    // window; it takes neither the wheel nor clicks from the text under it.
    for (w, h) in [(1100., 700.), (900., 420.)] {
        rig.resize(w, h);
        let strip = rig.layout().bounds("navigator");
        for at in [strip.top() + px(4.), strip.bottom() - px(4.)] {
            let at = point(strip.left() + px(6.), at);
            rig.with_window(|window, cx| window.pointer_move(at, None, cx));
            let layout = rig.layout();
            assert!(layout.get("nav-mark:0").is_ok());
            let card = layout.bounds("nav-card");
            assert_eq!(card.size.width, px(navigator::CARD_WIDTH), "{w}");
            assert!(card.left() >= px(0.) && card.right() <= px(w), "{card:?} in {w}");
            assert!(card.top() >= px(0.) && card.bottom() <= px(h), "{card:?} in {h}");
        }
        let card = rig.layout().bounds("nav-card").center();
        let before = rig.top();
        rig.with_window(|window, cx| {
            window.dispatch_event(
                ScrollEvent {
                    position: card,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
        rig.settle();
        assert_ne!(rig.top(), before, "the wheel over the card scrolls the thread ({w})");
        // The pointer leaves the strip: the card goes.
        rig.with_window(|window, cx| window.pointer_move(point(px(w - 40.), px(h / 2.)), None, cx));
        assert!(rig.layout().get("nav-card").is_err());
    }
}

#[core::prelude::v1::test]
fn the_navigator_is_reached_with_tab_and_moved_with_the_arrows() {
    let mut rig = rig_sized("s", Some(fixture::long_history(40)), PAGE, (1100., 700.), false);
    let view = rig
        .cx
        .update_window(rig.window, |root, _, _| root.downcast::<ThreadView>().unwrap())
        .unwrap();
    let focus = rig.cx.update(|cx| view.read(cx).nav_focus_handle());
    rig.with_window(|window, cx| window.focus(&focus, cx));
    rig.press("up");
    let current = rig.cx.update(|cx| view.read(cx).nav_active());
    assert!(current.is_some(), "focused: a mark is chosen");
    rig.press("home");
    assert_eq!(rig.cx.update(|cx| view.read(cx).nav_active()), Some(0));
    rig.press("down");
    rig.press("down");
    assert_eq!(rig.cx.update(|cx| view.read(cx).nav_active()), Some(2));
    rig.press("enter");
    assert_eq!(rig.top().0, 4, "the third message (row 4) is at the top");
}

/// Every message has its mark from the start, however little is loaded (CP10.4: the marks used
/// to be the loaded rows' only, and came back a few at a time while scrolling up); a click on a
/// mark not loaded loads the pages it needs and brings that message to the top.
#[core::prelude::v1::test]
fn the_navigator_shows_every_message_from_the_start_and_a_click_loads_the_one_it_names() {
    // 200 items in pages of 20: about a tenth of the 100 prompts are loaded.
    let mut rig = rig_sized("s", Some(fixture::long_history(200)), 20, (1500., 700.), false);
    let loaded = rig.read(|m, _| {
        m.rows()
            .iter()
            .filter(|r| matches!(r.kind, RowKind::User { .. }))
            .count()
    });
    assert!(loaded < 50, "{loaded} prompts loaded");
    let count_marks = |rig: &mut Rig| {
        rig.layout()
            .dump()
            .entries
            .iter()
            .filter(|e| e.path.last().is_some_and(|n| n.starts_with("nav-mark:")))
            .count()
    };
    assert_eq!(count_marks(&mut rig), 100, "one mark per message, loaded or not");
    // The first mark is the first message: its card has its words (the reply is not read yet).
    let strip = rig.layout().bounds("navigator");
    let at = point(strip.left() + px(6.), strip.top() + px(4.));
    rig.with_window(|window, cx| window.pointer_move(at, None, cx));
    let layout = rig.layout();
    assert!(layout.get("nav-card-title").unwrap().visible);
    assert!(layout.get("nav-card-reply").is_err(), "no reply for a message not loaded");
    let entry = layout.get("navigator").unwrap();
    assert_eq!(
        entry.label.as_deref(),
        Some("Jump to message: Question 0: what does step 0 change?")
    );
    let card = rig.read(|m, cx| m.mark_card(&m.marks()[0], cx));
    assert_eq!(
        card,
        Some(("Question 0: what does step 0 change?".to_string(), None))
    );

    rig.click_at(at);
    let first = rig.read(|m, _| {
        m.rows()
            .iter()
            .position(|r| matches!(r.kind, RowKind::User { row: Some(1), .. }))
    });
    assert_eq!(first, Some(0), "the first message is loaded");
    assert_eq!(rig.top().0, 0, "and at the top");
    assert!(!rig.read(|m, _| m.jumping()));
    assert_eq!(count_marks(&mut rig), 100, "the same marks, all loaded now");
}

// --- compaction (CP10.4) ------------------------------------------------------------------------

fn compaction_item(before: usize, after: usize) -> HistoryItem {
    HistoryItem::Compaction {
        tokens_before: before,
        tokens_after: after,
        at_ms: NOW_MS,
    }
}

fn compaction_kinds(rig: &mut Rig) -> Vec<String> {
    rig.read(|m, _| {
        m.rows()
            .iter()
            .map(|r| match &r.kind {
                RowKind::User { text, .. } => format!("user:{text}"),
                RowKind::Assistant { .. } => "reply".to_string(),
                RowKind::Footer(_) => "footer".to_string(),
                RowKind::Compaction { .. } => "compaction".to_string(),
                RowKind::Notice { compaction, .. } => format!("notice:{compaction}"),
                _ => "other".to_string(),
            })
            .collect()
    })
}

/// A compaction in the history is a divider across the content lane: a rule each side of the
/// fold icon, "Context compacted: 231.4k to 40k tokens" and the time, centred.
#[core::prelude::v1::test]
fn a_compaction_in_the_history_is_a_divider_across_the_lane() {
    let items = vec![
        user_item("one", 1),
        reply_item("first reply"),
        compaction_item(231_400, 40_000),
        user_item("two", 4),
        reply_item("second reply"),
    ];
    for (w, h) in [(800., 600.), (1400., 700.)] {
        let mut rig = rig_sized("s", Some(items.clone()), PAGE, (w, h), false);
        assert_eq!(compaction_kinds(&mut rig), ["user:one", "reply", "compaction", "user:two", "reply"]);
        let key = rig.key_of(2);
        let layout = rig.layout();
        let divider = layout.bounds(&format!("compaction:{key}"));
        let lane = layout.bounds(&format!("lane:{key}"));
        assert!(
            (divider.size.width - lane.size.width).abs() < px(1.)
                && (divider.left() - lane.left()).abs() < px(1.),
            "{divider:?} spans the lane {lane:?}"
        );
        let label = layout.bounds(&format!("compaction-label:{key}"));
        assert!(
            (label.center().x - lane.center().x).abs() < px(1.),
            "{label:?} is centred in {lane:?}"
        );
        assert!(label.size.width < lane.size.width / 2.0, "{label:?}");
        let entry = layout.get(&format!("compaction:{key}")).unwrap();
        assert_eq!(
            entry.label.as_deref(),
            Some("Context compacted: 231.4k to 40k tokens")
        );
        assert!(divider.size.height < px(32.), "a thin row: {divider:?}");
        // Copy gives its words; the time is the row's.
        assert_eq!(
            rig.read(|m, cx| m.copy_text(key, cx)).as_deref(),
            Some("Context compacted: 231.4k to 40k tokens")
        );
        assert_eq!(rig.read(|m, _| m.rows()[2].at_ms), Some(NOW_MS));
    }
}

/// The divider stays in the history, read days later without a hover: the time alone on the
/// same day, the date before it on another (review of CP10.4).
#[core::prelude::v1::test]
fn a_compaction_from_another_day_carries_its_date() {
    use crate::thread::view::{day_time_label, time_label};
    let day = 24 * 3_600_000;
    assert_eq!(day_time_label(NOW_MS, NOW_MS), time_label(NOW_MS));
    let older = day_time_label(NOW_MS - 2 * day, NOW_MS);
    assert!(older.ends_with(&time_label(NOW_MS - 2 * day)), "{older}");
    assert!(older.contains(", "), "the date comes first: {older}");
}

/// A compaction during a turn: its status lines have the fold icon while it runs; when the turn
/// ends the thread is read again and the divider the store holds sits above the turn's prompt,
/// once, and stays there after the next turn.
#[core::prelude::v1::test]
fn a_live_compaction_shows_its_icon_then_leaves_the_divider_above_the_turn() {
    let mut rig = rig("s", Some(vec![user_item("one", 1), reply_item("first reply")]), PAGE);
    rig.model(|m, _| m.expect_prompt("a", "two"));
    rig.emit(started_as("a"));
    let mut said = Vec::new();
    for (kind, text) in [
        ("compacting", athena_core::stream::COMPACTING_TEXT),
        ("compacted", athena_core::stream::COMPACTED_TEXT),
    ] {
        rig.emit(CoreEvent::Status {
            session_id: "s".into(),
            kind: kind.into(),
            text: text.into(),
        });
        said.push(rig.read(|m, _| match &m.rows().last().unwrap().kind {
            RowKind::Notice { text, .. } => text.to_string(),
            _ => String::new(),
        }));
    }
    // One line, which changes when the compaction is done.
    assert_eq!(
        said,
        [
            athena_core::stream::COMPACTING_TEXT,
            athena_core::stream::COMPACTED_TEXT
        ]
    );
    assert_eq!(
        compaction_kinds(&mut rig),
        ["user:one", "reply", "user:two", "notice:true"]
    );
    let notice = rig.key_of(3);
    let layout = rig.layout();
    let icon = layout.bounds(&format!("notice-icon:{notice}"));
    let line = layout.bounds(&format!("notice:{notice}"));
    assert!(icon.left() <= line.left() + px(1.) && icon.size.width > px(0.), "{icon:?}");
    // Another status line has no icon.
    rig.emit(CoreEvent::Status {
        session_id: "s".into(),
        kind: "fallback".into(),
        text: "Switched to the fallback model.".into(),
    });
    let plain = rig.key_of(4);
    assert!(rig.layout().get(&format!("notice-icon:{plain}")).is_err());

    // The store after the turn: the divider above its prompt.
    rig.backend.set_history(
        "s",
        vec![
            user_item("one", 1),
            reply_item("first reply"),
            compaction_item(231_000, 40_000),
            user_item("two", 4),
            reply_item("second reply"),
        ],
    );
    rig.emit(ended());
    rig.settle();
    assert_eq!(
        compaction_kinds(&mut rig),
        ["user:one", "reply", "compaction", "user:two", "reply", "footer"],
        "the live lines gave way to the divider; the turn's footer stays"
    );
}

/// After a `/compact` (its divider at the end), the next turn read back from the store does not
/// bring the divider in a second time.
#[core::prelude::v1::test]
fn a_turn_after_a_compact_does_not_read_the_divider_in_twice() {
    let compacted = vec![
        user_item("one", 1),
        reply_item("first reply"),
        compaction_item(90_000, 12_000),
    ];
    let mut rig = rig("s", Some(compacted.clone()), PAGE);
    rig.model(|m, _| m.expect_prompt("b", "two"));
    rig.emit(started_as("b"));
    rig.emit(text_delta("second reply"));
    let mut stored = compacted;
    stored.extend([user_item("two", 5), reply_item("second reply")]);
    rig.backend.set_history("s", stored);
    // The turn's end went by unseen: the thread is read again.
    rig.emit(CoreEvent::Idle {
        session_id: "s".into(),
    });
    rig.settle();
    assert_eq!(
        compaction_kinds(&mut rig),
        ["user:one", "reply", "compaction", "user:two", "reply"]
    );
}

fn started_as(admission: &str) -> CoreEvent {
    CoreEvent::TurnStarted {
        session_id: "s".into(),
        admission_id: admission.into(),
    }
}

// --- retry --------------------------------------------------------------------------------------

/// The thread of two turns: question 1, reply, question 2, reply.
fn two_turns() -> Vec<HistoryItem> {
    vec![
        user_item("first question", 1),
        reply_item("first reply"),
        user_item("second question", 3),
        reply_item("second reply"),
    ]
}

fn kinds(rig: &mut Rig) -> Vec<String> {
    rig.read(|m, cx| {
        m.rows()
            .iter()
            .map(|r| match &r.kind {
                RowKind::User { text, .. } => format!("user:{text}"),
                RowKind::Assistant { body } => format!("reply:{}", body.text(cx)),
                RowKind::Footer(_) => "footer".into(),
                RowKind::Notice { text, .. } => format!("notice:{text}"),
                _ => "other".into(),
            })
            .collect()
    })
}

#[core::prelude::v1::test]
fn retry_on_the_newest_prompt_drops_its_reply_and_the_new_turn_streams_under_it() {
    let mut rig = rig("s", Some(two_turns()), PAGE);
    let second = rig.key_of(2);
    rig.hover(&format!("user:{second}"));
    rig.click(&format!("retry-prompt:{second}"));
    assert!(rig.layout().get(&format!("retry-ask:{second}")).is_err(), "no question");
    assert_eq!(
        rig.backend.thread_ops(),
        [ThreadOp::Retry {
            session: "s".into(),
            user_row: 3
        }]
    );
    assert_eq!(
        kinds(&mut rig),
        ["user:first question", "reply:first reply", "user:second question"]
    );
    // Not again while it is on its way.
    assert!(!rig.read(|m, _| m.can_retry_prompt(second)));
    // The new turn streams under the prompt; its end gives the prompt its stored row again.
    rig.emit(CoreEvent::TurnStarted {
        session_id: "s".into(),
        admission_id: "made-by-the-core".into(),
    });
    rig.emit(text_delta("a new reply"));
    assert!(
        rig.layout().get(&format!("retry-prompt:{second}")).is_err(),
        "no Retry while the turn runs"
    );
    rig.emit(
        Recorded::TurnEnded {
            outcome: "complete".into(),
            error: None,
            text: "a new reply".into(),
            user_row: Some(3),
            last_row: Some(4),
            failure: None,
        }
        .to_core("s"),
    );
    assert_eq!(
        kinds(&mut rig),
        [
            "user:first question",
            "reply:first reply",
            "user:second question",
            "reply:a new reply",
            "footer"
        ]
    );
    assert!(rig.read(|m, _| m.can_retry_prompt(second)));
}

#[core::prelude::v1::test]
fn retry_of_an_earlier_prompt_asks_first() {
    let mut rig = rig("s", Some(two_turns()), PAGE);
    let first = rig.key_of(0);
    rig.hover(&format!("user:{first}"));
    rig.click(&format!("retry-prompt:{first}"));
    let ask = rig.layout().bounds(&format!("retry-ask-text:{first}"));
    assert!(ask.size.width > px(0.));
    assert!(rig.backend.thread_ops().is_empty(), "nothing sent yet");
    assert_eq!(rig.read(|m, _| m.later_prompts(first)), 1);
    rig.click(&format!("retry-cancel:{first}"));
    assert!(rig.layout().get(&format!("retry-ask:{first}")).is_err());
    assert_eq!(kinds(&mut rig).len(), 4, "nothing changed");

    rig.hover(&format!("user:{first}"));
    rig.click(&format!("retry-prompt:{first}"));
    rig.click(&format!("retry-anyway:{first}"));
    assert_eq!(
        rig.backend.thread_ops(),
        [ThreadOp::Retry {
            session: "s".into(),
            user_row: 1
        }]
    );
    assert_eq!(kinds(&mut rig), ["user:first question"]);
    // The store agrees (the fixture cut its history as the core does).
    rig.model(|m, cx| m.restart(cx));
    assert_eq!(kinds(&mut rig), ["user:first question"]);
}

#[core::prelude::v1::test]
fn a_refused_retry_puts_the_rows_back_and_says_why() {
    let mut rig = rig("s", Some(two_turns()), PAGE);
    rig.backend.fail_with(Some("A turn is running in this thread: retry when it finishes."));
    let second = rig.key_of(2);
    rig.model(|m, cx| m.retry_prompt(second, cx));
    let kinds = kinds(&mut rig);
    assert_eq!(&kinds[..4], [
        "user:first question",
        "reply:first reply",
        "user:second question",
        "reply:second reply"
    ]);
    assert!(kinds[4].starts_with("notice:Could not retry: A turn is running"));
    assert!(rig.read(|m, _| m.can_retry_prompt(second)));
}

#[core::prelude::v1::test]
fn retry_is_reached_with_the_keyboard_and_shows_its_actions() {
    let mut rig = rig("s", Some(two_turns()), PAGE);
    let second = rig.key_of(2);
    let name = format!("retry-prompt:{second}");
    let entry = rig.layout().get(&name).cloned().unwrap();
    assert_eq!(entry.label.as_deref(), Some("Retry"));
    // Tab from the copy button of the first reply onward reaches it; its actions show.
    rig.with_window(|window, cx| {
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("shift").unwrap(), cx);
    });
    for _ in 0..12 {
        rig.with_window(|window, cx| window.focus_next(cx));
        if rig.layout().get(&name).is_ok_and(|e| e.focused == Some(true)) {
            break;
        }
    }
    let layout = rig.layout();
    assert_eq!(layout.get(&name).unwrap().focused, Some(true), "{}", layout.dump().to_text());
    assert!(layout.get(&name).unwrap().visible, "shown while it has the keyboard");
    let _ = Modifiers::default();
}

/// CP12.8: Tab reaches each action under a turn's last reply, and they show for it.
#[core::prelude::v1::test]
fn the_actions_under_a_reply_are_reached_with_the_keyboard_and_show() {
    let mut items = two_turns();
    if !matches!(items.last(), Some(HistoryItem::TurnFooter { .. })) {
        items.push(HistoryItem::TurnFooter {
            files: Vec::new(),
            user_row: Some(3),
            last_row: Some(4),
            broken: false,
        });
    }
    let mut rig = rig("s", Some(items), PAGE);
    let footer = rig.read(|m, _| m.newest_footer()).unwrap();
    let answer = rig.read(|m, _| m.answer_of(footer)).unwrap();
    let hidden = format!("footer-hidden:{footer}");
    assert!(!rig.layout().get(&hidden).unwrap().visible, "hidden at rest");
    rig.with_window(|window, cx| {
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("shift").unwrap(), cx);
    });
    for name in [
        format!("copy-message:{answer}"),
        format!("retry:{footer}"),
        format!("branch:{footer}"),
    ] {
        let reached = (0..40).any(|_| {
            rig.with_window(|window, cx| window.focus_next(cx));
            rig.layout().get(&name).is_ok_and(|e| e.focused == Some(true))
        });
        assert!(reached, "{name}");
        assert!(rig.layout().get(&hidden).unwrap().visible, "{name}");
    }
}

/// WCAG contrast of two opaque colours.
pub(super) fn contrast(a: crate::design::tokens::Color, b: crate::design::tokens::Color) -> f32 {
    fn luminance(c: crate::design::tokens::Color) -> f32 {
        let lin = |v: u8| {
            let v = f32::from(v) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// "Retry anyway" is 12 px text: at least 4.5:1 on its ground, in both themes, at rest and under
/// the pointer (white on the destructive red was 3.5 to 3.8:1; the visual check).
#[core::prelude::v1::test]
fn retry_anyway_reads_at_four_and_a_half_to_one() {
    use crate::design::button::{Variant, variant_colors};
    use crate::design::tokens::Palette;
    for (palette, dark) in [(Palette::light(), false), (Palette::dark(), true)] {
        let colors = variant_colors(Variant::DestructiveOutline, &palette, dark);
        // The confirmation's ground is the popover.
        for ground in [colors.background, colors.hover_background] {
            let ground = ground.over(palette.popover);
            let ratio = contrast(colors.foreground.over(ground), ground);
            assert!(ratio >= 4.5, "dark {dark}: {ratio:.2}:1");
        }
    }
}

// --- "Scroll to end" ----------------------------------------------------------------------------

#[core::prelude::v1::test]
fn scroll_to_end_has_a_ground_a_border_and_takes_the_pointer() {
    for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
        let mut rig = rig("long", Some(fixture::long_history(120)), PAGE);
        rig.cx.update(|cx| crate::theme::apply_theme(theme, cx));
        rig.wheel(800.);
        let palette = rig.cx.update(|cx| cx.design_theme().palette);
        let layout = rig.layout();
        let button = layout.get("jump-to-latest").unwrap().clone();
        let ground = button.background.expect("a ground of its own");
        assert_eq!(ground.0[3], 255, "{theme:?}: opaque");
        let mut check = layout.check();
        check.background("jump-to-latest", palette.card.hsla());
        check.assert();
        assert!(button.border.is_some(), "{theme:?}: a border");
        // The edge shows on its ground (the review: in dark it was #0c0c0c on #000).
        let edge = palette.input.over(palette.card);
        assert!(
            contrast(edge, palette.card) > 1.25,
            "{theme:?}: the edge {edge:?} on {:?}",
            palette.card
        );
        // The pointer on it: the pill has it. Its shape is not in the dump (GPUI keeps the
        // cursor to itself): the pill asks for the hand and occludes the text under it
        // (`view.rs`); the user's checklist checks the hand.
        let at = button.bounds.center();
        rig.with_window(|window, cx| window.pointer_move(at, None, cx));
        assert!(rig.layout().get("jump-to-latest").unwrap().hovered);
        assert_eq!(
            rig.layout().get("jump-to-latest").unwrap().role.as_deref(),
            Some("Button")
        );
    }
}
