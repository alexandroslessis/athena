//! CP8.5, tool cards and activity: a long call stays inside its card and is whole when opened,
//! a running command's output shows as it arrives, the dots under a reply being produced, what
//! moves only while something runs, the work clock standing while the agent waits for the user,
//! the language tag's room, and a thread opened during its turn.

use athena_core::{CoreEvent, QuestionKind};
use serde_json::json;

use super::*;
use crate::design::motion::probe;
use crate::thread::cards::line_h;
use crate::thread::model::ThreadModel;
use crate::thread::tools::{Detail, LIVE_LINES, Status};

fn tool(id: &str, name: &str, args: serde_json::Value) -> CoreEvent {
    CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: id.into(),
        name: name.into(),
        args,
    }
}

fn done(id: &str, name: &str, text: String) -> CoreEvent {
    CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: id.into(),
        name: name.into(),
        text,
        is_error: false,
    }
}

fn progress(id: &str, message: &str) -> CoreEvent {
    CoreEvent::ToolProgress {
        session_id: "s".into(),
        tool_id: id.into(),
        name: "terminal".into(),
        progress: 0.,
        message: message.into(),
    }
}

fn ok_command() -> String {
    json!({"output": "ok", "exit_code": 0, "error": null}).to_string()
}

fn ask(prompt: &str) -> CoreEvent {
    CoreEvent::ApprovalRequested {
        session_id: "s".into(),
        prompt_id: prompt.into(),
        command: "rm -r build".into(),
        description: "deletes files".into(),
        choices: vec!["once", "deny"],
        asker: None,
    }
}

fn settled(prompt: &str) -> CoreEvent {
    CoreEvent::Settled {
        session_id: "s".into(),
        prompt_id: prompt.into(),
        kind: QuestionKind::Approval,
    }
}

/// (row key, entry key) of every call, in order.
fn calls(rig: &mut Rig) -> Vec<(u64, u64)> {
    rig.read(|m, _| {
        m.rows()
            .iter()
            .filter_map(|r| match &r.kind {
                RowKind::Work(g) => Some(g.entries.iter().map(|e| (r.key, e.key))),
                _ => None,
            })
            .flatten()
            .collect()
    })
}

fn activity_shown(rig: &mut Rig) -> bool {
    rig.layout().get("activity").is_ok()
}

/// The animations asked to move by one frame drawn now.
fn moving(rig: &mut Rig) -> usize {
    rig.settle();
    probe::take_running();
    draw(&mut rig.cx, rig.window);
    probe::take_running()
}

// --- long calls (finding 12) ------------------------------------------------------------------

fn long_calls() -> Vec<(&'static str, serde_json::Value)> {
    let token = "A".repeat(300);
    let path = format!("C:/{}/main.rs", "a-very-long-folder-name/".repeat(10));
    vec![
        (
            "terminal",
            json!({"command": format!("cargo run --release -- --key {token} --in {path}"), "workdir": path}),
        ),
        ("patch", json!({"path": path, "old_string": "a", "new_string": "b"})),
        ("read_file", json!({"path": path, "offset": 1, "limit": 200})),
        ("search_files", json!({"pattern": token, "path": path})),
        ("web_extract", json!({"urls": [format!("https://example.com/{token}")]})),
        (
            "mcp__a_server_with_a_very_long_name__a_tool_with_an_even_longer_name_that_cannot_fit",
            json!({"query": token, "path": path}),
        ),
        ("delegate_task", json!({"tasks": [{"goal": format!("Look through {path} for {token}")}]})),
        ("memory", json!({"operations": [{"action": "add", "content": format!("{token}\nand {path}")}]})),
    ]
}

/// Every card kind with a very long command, token or path, at a narrow and a wide window: the
/// head stays inside the content lane, and the opened card shows the call wrapped inside it.
#[core::prelude::v1::test]
fn a_long_call_stays_inside_its_card_and_is_whole_when_opened() {
    for width in [420., 900.] {
        for (name, args) in long_calls() {
            let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (width, 1400.), false);
            rig.emit(started());
            rig.emit(tool("a", name, args));
            let (row, entry) = calls(&mut rig)[0];
            let lane = format!("lane:{row}");
            // A delegated task is its subagent's card.
            let (card, key) = match name {
                "delegate_task" => ("subtask", entry << 16),
                _ => ("entry", entry),
            };
            let layout = rig.layout();
            within_bleed(&layout, &format!("{card}-head:{key}"), &lane);
            let mut check = layout.check();
            check
                .inside(&format!("{card}-title:{key}"), &format!("{card}-head:{key}"))
                .width_within(&format!("{card}-icon:{key}"), 16., 16.)
                .inside(&lane, "timeline");
            check.assert();
            rig.model(|m, cx| m.expand_all(cx));
            let layout = rig.layout();
            let mut check = layout.check();
            let part = match name {
                "terminal" => "command",
                "patch" => "diff-path",
                "delegate_task" => "tasks",
                _ => "call",
            };
            check.inside(&format!("{part}:{entry}"), &lane);
            // Wrapped, not cut: more than one line tall.
            let tall = match name {
                "delegate_task" => {
                    // It scrolls with the subagent's steps, in an area as wide as the card.
                    let goal = format!("subtask-goal:{}", entry << 16);
                    let (goal_at, lane_at) = (layout.bounds(&goal), layout.bounds(&lane));
                    assert!(goal_at.left() >= lane_at.left() && goal_at.right() <= lane_at.right());
                    check.inside(&format!("subtask-body:{}", entry << 16), &lane);
                    goal
                }
                _ => format!("{part}:{entry}"),
            };
            assert!(
                layout.bounds(&tall).size.height.as_f32() > 30.,
                "{name} at {width}: {:?}",
                layout.bounds(&tall)
            );
            if name.starts_with("mcp__") {
                check.inside(&format!("args:{entry}"), &lane);
                assert!(layout.bounds(&format!("args:{entry}")).size.height.as_f32() > 80.);
            }
            check.assert();
        }
    }
}

/// An edit's diff with a line far wider than the card wraps inside it (the review found the
/// lines run to the card's edge and cut there).
#[core::prelude::v1::test]
fn a_long_diff_line_wraps_inside_the_card() {
    let mut rig = empty();
    rig.emit(started());
    let token = "A".repeat(300);
    rig.emit(tool(
        "a",
        "patch",
        json!({"path": "a.rs", "old_string": token, "new_string": format!("{token} b")}),
    ));
    let diff = format!("--- a\n+++ b\n@@ -1 +1 @@\n-{token}\n+{token} b\n");
    rig.emit(done(
        "a",
        "patch",
        json!({"success": true, "diff": diff}).to_string(),
    ));
    let (row, entry) = calls(&mut rig)[0];
    rig.model(|m, cx| m.expand_all(cx));
    let layout = rig.layout();
    let lines = format!("diff-lines:{entry}");
    layout
        .check()
        .inside(&lines, &format!("lane:{row}"))
        .assert();
    // A hunk line and two changed lines, each of several rows.
    let height = layout.bounds(&lines).size.height.as_f32();
    assert!(height > 6. * line_h(), "{height}");
}

#[core::prelude::v1::test]
fn a_finished_command_without_output_can_still_be_read_whole() {
    let mut rig = empty();
    rig.emit(started());
    let long = format!("true # {}", "very long words ".repeat(30));
    rig.emit(tool("a", "terminal", json!({"command": long})));
    rig.emit(done(
        "a",
        "terminal",
        json!({"output": "", "exit_code": 0, "error": null}).to_string(),
    ));
    let (row, entry) = calls(&mut rig)[0];
    rig.click(&format!("entry-head:{entry}"));
    let layout = rig.layout();
    layout
        .check()
        .inside(&format!("command:{entry}"), &format!("lane:{row}"))
        .assert();
    assert!(layout.bounds(&format!("command:{entry}")).size.height.as_f32() > 40.);
}

fn empty() -> Rig {
    rig_sized("s", Some(Vec::new()), PAGE, (800., 900.), false)
}

// --- live output (finding 13) -----------------------------------------------------------------

/// The scroll position of a card's output list: (offset, largest offset), in pixels.
fn list_position(rig: &mut Rig, entry: u64) -> (f32, f32) {
    rig.read(|m, _| {
        let RowKind::Work(g) = &m.rows().last().unwrap().kind else {
            panic!("a work row")
        };
        let e = g.entries.iter().find(|e| e.key == entry).unwrap();
        let base = e.scroll.0.borrow().base_handle.clone();
        (base.offset().y.as_f32(), base.max_offset().y.as_f32())
    })
}

fn at_end(rig: &mut Rig, entry: u64) -> bool {
    let (offset, max) = list_position(rig, entry);
    max > 0. && (-offset - max).abs() < 3.
}

/// A wheel over the middle of `name`.
fn wheel_over(rig: &mut Rig, name: &str, dy: f32) {
    let at = rig.layout().bounds(name).center();
    rig.with_window(|window, cx| {
        window.pointer_move(at, None, cx);
        window.dispatch_event(
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    });
}

fn lines(n: usize) -> String {
    (0..n).map(|n| format!("line {n} {}\n", "x".repeat(40))).collect()
}

#[core::prelude::v1::test]
fn a_running_command_opens_on_its_live_output_and_scrolls_after_twelve_lines() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "make"})));
    let (row, entry) = calls(&mut rig)[0];
    // Open from the start, waiting for output; no second copy of it under the head.
    rig.layout()
        .check()
        .inside(&format!("command:{entry}"), &format!("lane:{row}"))
        .assert();
    assert!(rig.layout().get(&format!("output:{entry}")).is_err(), "nothing printed yet");
    rig.emit(progress("a", "one\ntwo\n"));
    let two = rig.layout().bounds(&format!("output:{entry}")).size.height.as_f32();
    assert!((two - 2. * line_h()).abs() < 1., "{two}");
    // Forty long lines: twelve rows tall, and the list is at its end.
    rig.emit(progress("a", &lines(40)));
    let layout = rig.layout();
    layout
        .check()
        .inside(&format!("output:{entry}"), &format!("command:{entry}"))
        .inside(&format!("command:{entry}"), &format!("lane:{row}"))
        .assert();
    let many = layout.bounds(&format!("output:{entry}")).size.height.as_f32();
    assert!((many - LIVE_LINES as f32 * line_h()).abs() < 1., "{many}");
    assert!(at_end(&mut rig, entry), "{:?}", list_position(&mut rig, entry));
    rig.read(|m, _| {
        let RowKind::Work(g) = &m.rows()[0].kind else {
            panic!("a work row")
        };
        let Detail::Command { output, .. } = &g.entries[0].card.detail else {
            panic!("a command")
        };
        assert!(output.lines().unwrap().last().unwrap().text.starts_with("line 39"));
    });
    // Done: the usual closed card, unless the user opened it.
    rig.emit(done("a", "terminal", ok_command()));
    assert!(rig.layout().get(&format!("command:{entry}")).is_err(), "closed again");
}

#[core::prelude::v1::test]
fn the_live_output_follows_the_end_until_the_user_wheels_up_and_again_when_they_come_back() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "make"})));
    let (_, entry) = calls(&mut rig)[0];
    rig.emit(progress("a", &lines(30)));
    assert!(at_end(&mut rig, entry));
    // Up: it stays where it is while more arrives.
    let list = format!("output:{entry}");
    wheel_over(&mut rig, &list, 40.);
    let (kept, _) = list_position(&mut rig, entry);
    assert!(!at_end(&mut rig, entry), "the wheel moved the list");
    rig.emit(progress("a", &lines(34)));
    let (after, _) = list_position(&mut rig, entry);
    assert!((after - kept).abs() < 3., "followed anyway: {kept} then {after}");
    // Back down to the end: it follows again.
    wheel_over(&mut rig, &list, -4000.);
    assert!(at_end(&mut rig, entry));
    rig.emit(progress("a", &lines(50)));
    assert!(at_end(&mut rig, entry), "{:?}", list_position(&mut rig, entry));
}

#[core::prelude::v1::test]
fn the_user_can_close_the_live_card_and_one_they_opened_stays_open_when_the_call_ends() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "make"})));
    rig.emit(tool("b", "terminal", json!({"command": "test"})));
    let all = calls(&mut rig);
    let (first, second) = (all[0].1, all[1].1);
    rig.emit(progress("a", "compiling\n"));
    rig.emit(progress("b", "testing\n"));
    // Both show their output; closing one is the user's, and stays while it runs.
    assert!(rig.layout().get(&format!("output:{first}")).is_ok());
    rig.click(&format!("entry-head:{first}"));
    assert!(rig.layout().get(&format!("command:{first}")).is_err(), "closed by the user");
    rig.emit(progress("a", "compiling\nlinking\n"));
    assert!(rig.layout().get(&format!("command:{first}")).is_err(), "still closed");
    assert!(rig.layout().get(&format!("output:{second}")).is_ok(), "the other one is not touched");
    // Opening it again, it stays open at the end; the other one closes.
    rig.click(&format!("entry-head:{first}"));
    assert!(rig.layout().get(&format!("output:{first}")).is_ok());
    rig.emit(done("a", "terminal", ok_command()));
    rig.emit(done("b", "terminal", ok_command()));
    // (The two calls are a folded group now: read what each entry says.)
    let shown = |rig: &mut Rig| -> Vec<bool> {
        rig.read(|m, _| {
            let RowKind::Work(g) = &m.rows()[0].kind else {
                panic!("a work row")
            };
            g.entries.iter().map(|e| e.shown_open()).collect()
        })
    };
    assert_eq!(shown(&mut rig), [true, false], "opened by the user; the other one ended");
}

#[core::prelude::v1::test]
fn a_progress_event_measures_the_row_only_when_the_card_changes_its_height() {
    let mut card = crate::thread::tools::ToolCard::started("terminal", &json!({"command": "make"}));
    assert!(card.progress("one\n"), "no rows, one row");
    assert!(card.progress("one\ntwo\n"));
    assert!(!card.progress("one\ntwo\n"), "the same two rows");
    assert!(card.progress(&lines(12)));
    assert!(!card.progress(&lines(40)), "twelve rows show; the rest scrolls inside");
    assert!(!card.progress(&lines(41)));
    card.finish(&ok_command(), false);
    assert!(!card.progress("late\n"), "a finished card takes no more");
}

#[core::prelude::v1::test]
fn a_folded_run_shows_the_call_that_is_running_and_its_output() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "first"})));
    rig.emit(done("a", "terminal", ok_command()));
    rig.emit(tool("b", "terminal", json!({"command": "second"})));
    rig.emit(progress("b", "compiling\n"));
    let all = calls(&mut rig);
    let layout = rig.layout();
    assert!(layout.get(&format!("entry:{}", all[0].1)).is_err(), "folded");
    layout
        .check()
        .inside(&format!("output:{}", all[1].1), &format!("lane:{}", all[1].0))
        .assert();
    rig.emit(done("b", "terminal", ok_command()));
    assert!(rig.layout().get(&format!("entry:{}", all[1].1)).is_err());
}

#[core::prelude::v1::test]
fn a_script_is_a_command_card_that_shows_its_output_live_and_its_stderr_after() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(tool(
        "a",
        "run_script",
        json!({"language": "python", "code": "print(1)\nprint(2)"}),
    ));
    let (_, entry) = calls(&mut rig)[0];
    rig.emit(CoreEvent::ToolProgress {
        session_id: "s".into(),
        tool_id: "a".into(),
        name: "run_script".into(),
        progress: 0.,
        message: "1\n".into(),
    });
    assert!(rig.layout().get(&format!("output:{entry}")).is_ok());
    rig.emit(done(
        "a",
        "run_script",
        json!({"output": "1\n2", "stderr": "warning: x", "exit_code": 0, "language": "python"})
            .to_string(),
    ));
    rig.read(|m, _| {
        let RowKind::Work(g) = &m.rows()[0].kind else {
            panic!("a work row")
        };
        let card = &g.entries[0].card;
        assert_eq!(card.title, "print(1) \u{2026}");
        let Detail::Command { output, command, .. } = &card.detail else {
            panic!("a command")
        };
        assert_eq!(command, "print(1)\nprint(2)");
        assert_eq!(&*output.raw, "1\n2\nwarning: x");
    });
}

// --- the dots and what moves (findings 9, 11, 36) ---------------------------------------------

#[core::prelude::v1::test]
fn the_dots_sit_under_the_newest_row_while_the_turn_produces_and_nothing_moves_after() {
    let mut rig = empty();
    assert_eq!(moving(&mut rig), 0, "an empty thread is still");
    rig.emit(started());
    rig.emit(text_delta("Half a reply"));
    let key = rig.read(|m, _| m.rows().last().unwrap().key);
    assert_eq!(rig.read(|m, _| m.activity_row()), Some(key));
    let layout = rig.layout();
    layout.check().inside("activity", &format!("lane:{key}")).assert();
    assert_eq!(moving(&mut rig), 1, "the dots");
    // A running call: its ring and the dots.
    rig.emit(tool("a", "terminal", json!({"command": "sleep 9"})));
    assert_eq!(moving(&mut rig), 2);
    rig.emit(done("a", "terminal", ok_command()));
    assert_eq!(moving(&mut rig), 1, "no text for a while: the dots stay");
    // Thinking says so itself, with its shine.
    rig.emit(CoreEvent::ReasoningDelta {
        session_id: "s".into(),
        text: "hmm".into(),
    });
    assert!(!activity_shown(&mut rig));
    assert_eq!(moving(&mut rig), 1, "the shine");
    rig.emit(ended());
    assert!(!activity_shown(&mut rig));
    assert_eq!(moving(&mut rig), 0, "the turn is over: nothing moves");
}

/// The thread redraws at the pace of what moves, once per tick however many things move (the
/// review measured a quiet turn at 11 % of a core: every animation kept its own timer).
#[core::prelude::v1::test]
fn a_running_turn_redraws_at_the_pace_of_what_moves() {
    use crate::design::motion::{PULSE, SPIN};
    let mut rig = empty();
    rig.emit(started());
    rig.emit(text_delta("Half a reply"));
    // Ticks of the clock in a second, the window drawn (as the platform would) every 10 ms.
    let over_a_second = |rig: &mut Rig| {
        rig.settle();
        probe::take_ticks();
        for _ in 0..100 {
            rig.cx.advance_clock(std::time::Duration::from_millis(10));
            rig.settle();
        }
        probe::take_ticks()
    };
    let near = |n: usize, pace: f32| (pace as usize - 1..=pace as usize + 1).contains(&n);
    let dots = over_a_second(&mut rig);
    assert!(near(dots, PULSE.1), "the dots alone: {dots} ticks");
    for id in ["a", "b", "c"] {
        rig.emit(tool(id, "terminal", json!({"command": "sleep 9"})));
    }
    rig.model(|m, cx| m.expand_all(cx));
    assert_eq!(moving(&mut rig), 4, "three rings and the dots");
    let many = over_a_second(&mut rig);
    assert!(near(many, SPIN.1), "three rings and the dots: {many} ticks");
    rig.emit(ended());
    rig.settle();
    rig.cx.advance_clock(std::time::Duration::from_secs(1));
    rig.settle();
    assert_eq!(over_a_second(&mut rig), 0, "over: no tick");
}

/// CP8.10: the rings and the dots of the timeline are painted by the thread view's layer: the
/// rows record a slot each, and the clock redraws the thread view at the ring's pace.
#[core::prelude::v1::test]
fn the_rings_and_dots_of_a_running_turn_are_left_to_the_layer() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "sleep 9"})));
    assert_eq!(moving(&mut rig), 2, "the ring and the dots move");
    let view = rig.view.clone();
    let pane = rig.cx.update(|cx| view.read(cx).timeline_pane_id());
    let slots = rig.cx.update(|cx| crate::design::motion::slots(pane, cx));
    assert_eq!(
        slots, 2,
        "the ring of the call and the dots are left to the layer"
    );
    rig.emit(ended());
    assert_eq!(moving(&mut rig), 0);
    assert_eq!(
        rig.cx.update(|cx| crate::design::motion::slots(pane, cx)),
        0,
        "over: nothing for the layer to paint"
    );
}

#[core::prelude::v1::test]
fn with_animations_off_the_signs_are_still_there_and_nothing_moves() {
    let mut rig = empty();
    rig.cx.update(|cx| cx.set_reduce_motion(true));
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "sleep 9"})));
    assert!(activity_shown(&mut rig));
    assert_eq!(moving(&mut rig), 0);
}

#[core::prelude::v1::test]
fn the_once_a_second_redraw_runs_only_while_a_clock_counts() {
    let mut rig = empty();
    let view = rig.view.clone();
    let ticking = |rig: &mut Rig| rig.cx.update(|cx| view.read(cx).ticking());
    assert!(!ticking(&mut rig), "idle: no timer");
    rig.emit(started());
    rig.emit(tool("a", "terminal", json!({"command": "make"})));
    rig.emit(tool("b", "terminal", json!({"command": "make"})));
    assert!(ticking(&mut rig));
    rig.emit(ended());
    rig.cx.advance_clock(std::time::Duration::from_secs(2));
    rig.settle();
    assert!(!ticking(&mut rig), "it ends itself");
}

// --- waiting for the user (finding 10) --------------------------------------------------------

#[core::prelude::v1::test]
fn the_work_clock_stands_and_the_dots_go_while_the_agent_waits_for_the_user() {
    let mut rig = empty();
    let at = |rig: &mut Rig, event: CoreEvent, s: i64| {
        rig.model(|m, cx| m.on_event_at(&event, NOW_MS + s * 1000, cx));
    };
    let label = |rig: &mut Rig, s: i64| {
        rig.read(|m, _| {
            let RowKind::Work(g) = &m.rows()[0].kind else {
                panic!("a work row")
            };
            g.summary(NOW_MS + s * 1000).label
        })
    };
    at(&mut rig, started(), 0);
    at(&mut rig, tool("a", "terminal", json!({"command": "rm -r build"})), 0);
    at(&mut rig, ask("p1"), 10);
    assert_eq!(label(&mut rig, 60), "Working for 10s");
    assert!(!activity_shown(&mut rig));
    assert!(!rig.read(|m: &ThreadModel, _| m.activity_row().is_some()));
    at(&mut rig, settled("p1"), 70);
    assert_eq!(label(&mut rig, 75), "Working for 15s");
    assert!(activity_shown(&mut rig));
    at(
        &mut rig,
        CoreEvent::ClarifyRequested {
            session_id: "s".into(),
            prompt_id: "p2".into(),
            question: "which?".into(),
            choices: Vec::new(),
            multi_select: false,
            asker: None,
        },
        80,
    );
    assert_eq!(label(&mut rig, 500), "Working for 20s");
    // The turn is stopped while it waits: the clock keeps what it counted.
    at(&mut rig, done("a", "terminal", ok_command()), 500);
    at(&mut rig, ended(), 500);
    let after = label(&mut rig, 900);
    assert!(after.starts_with("Worked"), "{after}");
    assert!(!activity_shown(&mut rig));
}

// --- the language tag (finding 31) ------------------------------------------------------------

#[core::prelude::v1::test]
fn a_code_blocks_language_tag_has_room_to_its_left() {
    // Any language, one line or many, in a list too.
    for code in [
        "```python\nprint(1)\n```\n",
        "```rust\nfn main() {\n    run();\n}\n```\n",
        "- one\n\n  ```sh\n  ls\n  ```\n",
    ] {
        let mut rig = empty();
        rig.emit(started());
        rig.emit(text_delta(code));
        rig.emit(ended());
        rig.settle();
        let layout = rig.layout();
        let (header, lang) = (layout.bounds("code-header"), layout.bounds("code-lang"));
        assert_eq!((lang.left() - header.left()).as_f32(), 8., "{code}");
        layout.check().inside("code-lang", "code-header").assert();
    }
}

// --- a thread opened during its turn ----------------------------------------------------------

#[core::prelude::v1::test]
fn a_thread_opened_while_its_turn_runs_shows_the_call_running_and_takes_its_output() {
    let mut cx_rig = rig("other", Some(Vec::new()), PAGE);
    let backend = cx_rig.backend.clone();
    backend.set_history(
        "s",
        vec![
            HistoryItem::User {
                text: "build".into(),
                images: Vec::new(),
                files: Vec::new(),
                at_ms: NOW_MS,
                row: None,
                skills: Vec::new(),
            },
            HistoryItem::Tool {
                id: "a".into(),
                name: "terminal".into(),
                args: json!({"command": "make"}),
                result: None,
                is_error: false,
                at_ms: NOW_MS,
            },
        ],
    );
    backend.update_controls("s", |c| c.running = true);
    let model = cx_rig.cx.update(|cx| {
        cx.new(|cx| ThreadModel::new("s", backend.clone(), cx).with_clock(|| NOW_MS))
    });
    cx_rig.model = model;
    cx_rig.settle();
    let status = |rig: &mut Rig| {
        rig.read(|m, _| match &m.rows()[1].kind {
            RowKind::Work(g) => g.entries[0].card.status,
            _ => panic!("a work row"),
        })
    };
    assert_eq!(status(&mut cx_rig), Status::Running);
    assert!(cx_rig.read(|m, _| m.activity_row().is_some()));
    cx_rig.emit(progress("a", "compiling\n"));
    cx_rig.read(|m, _| {
        let RowKind::Work(g) = &m.rows()[1].kind else {
            panic!("a work row")
        };
        let Detail::Command { output, .. } = &g.entries[0].card.detail else {
            panic!("a command")
        };
        assert_eq!(output.lines().unwrap()[0].text, "compiling");
    });
}

/// A prompt sent before the history is read: the history's unfinished call is an older, stopped
/// turn's, not this one's, and stays stopped (the review found it spinning).
#[core::prelude::v1::test]
fn a_stopped_call_of_an_older_turn_does_not_run_again_when_a_new_turn_starts() {
    let mut cx_rig = rig("other", Some(Vec::new()), PAGE);
    let backend = cx_rig.backend.clone();
    backend.set_history(
        "s",
        vec![
            HistoryItem::User {
                text: "build".into(),
                images: Vec::new(),
                files: Vec::new(),
                at_ms: NOW_MS,
                row: None,
                skills: Vec::new(),
            },
            HistoryItem::Tool {
                id: "old".into(),
                name: "terminal".into(),
                args: json!({"command": "make"}),
                result: None,
                is_error: false,
                at_ms: NOW_MS,
            },
        ],
    );
    backend.update_controls("s", |c| c.running = true);
    let model = cx_rig.cx.update(|cx| {
        let model = cx.new(|cx| ThreadModel::new("s", backend.clone(), cx).with_clock(|| NOW_MS));
        model.update(cx, |m, cx| m.on_event_at(&started(), NOW_MS, cx));
        model
    });
    cx_rig.model = model;
    cx_rig.settle();
    let status = cx_rig.read(|m, _| {
        m.rows()
            .iter()
            .find_map(|r| match &r.kind {
                RowKind::Work(g) => Some(g.entries[0].card.status),
                _ => None,
            })
            .expect("the old call")
    });
    assert_eq!(status, Status::Failed);
}
