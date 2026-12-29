//! The line at the end of the conversation (CP12.4): its words for each mix, its details with one
//! and with eight, the end of the thread that stays in view while it grows, the line of the
//! subagents that need the user, and narrow widths.

use athena_core::delegation::{BackgroundChild, ProcessSnapshot, ProcessState};
use athena_core::wake::Rest;
use athena_core::{Asker, CoreEvent};
use gpui_kit::Render;

use super::*;
use crate::model::backend::ComposerOp;
use crate::thread::composer::{ComposerModel, ComposerView, Target};
use crate::thread::now::{attention_words, rest_words, work_words};

fn command(n: usize, command: &str, tail: &str) -> ProcessSnapshot {
    ProcessSnapshot {
        id: format!("proc_{n}"),
        call_id: None,
        command: command.into(),
        cwd: "C:/work".into(),
        started_ms: NOW_MS - 26_000 + n as i64,
        ended_ms: None,
        state: ProcessState::Running,
        tail: tail.into(),
        lines: tail.lines().count() as u64,
        seq: 1,
    }
}

fn agent(n: usize, title: &str) -> BackgroundChild {
    BackgroundChild {
        subagent_id: format!("sa-{n}"),
        call: "d".into(),
        index: n,
        title: title.into(),
        started_ms: NOW_MS - 22_000 + n as i64,
        run: 1,
    }
}

/// A rig over `items` with these running in the background, `width` x `height`.
fn running_in(
    items: Vec<HistoryItem>,
    commands: Vec<ProcessSnapshot>,
    agents: Vec<BackgroundChild>,
    (width, height): (f32, f32),
) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
    let backend = FixtureBackend::new(fixture::snapshot());
    backend.set_history("s", items);
    backend.set_background_processes("s", commands);
    backend.set_background_subagents("s", agents);
    let model = {
        let backend = backend.clone();
        cx.update(|cx| cx.new(|cx| ThreadModel::new("s", backend, cx).with_clock(|| NOW_MS)))
    };
    let root = model.clone();
    let window = open_window(&mut cx, size(px(width), px(height)), move |window, cx| {
        cx.new(|cx| ThreadView::new(root, None, window, cx))
    });
    let view = cx.update(|cx| window.entity(cx).expect("the thread view"));
    let mut rig = Rig {
        cx,
        view,
        window: window.into(),
        backend,
        model,
    };
    rig.settle();
    rig
}

fn one_message() -> Vec<HistoryItem> {
    vec![HistoryItem::Assistant {
        text: "They run.".into(),
        at_ms: NOW_MS - 60_000,
    }]
}

const LONG_COMMAND: &str =
    "cargo test --workspace --all-features --release -- --nocapture --test-threads=1 parser::frames";

#[core::prelude::v1::test]
fn the_words_say_what_runs_and_whether_the_agent_waits_for_it() {
    assert_eq!(work_words(false, 1, 0), "Waiting on 1 subagent");
    assert_eq!(work_words(false, 2, 0), "Waiting on 2 subagents");
    assert_eq!(work_words(false, 0, 1), "Waiting on 1 command");
    assert_eq!(work_words(false, 0, 3), "Waiting on 3 commands");
    assert_eq!(work_words(false, 1, 1), "Waiting on 1 subagent and 1 command");
    assert_eq!(work_words(true, 2, 3), "Running 2 subagents and 3 commands");
    assert_eq!(attention_words(1, true, false), "1 subagent needs approval");
    assert_eq!(attention_words(2, true, false), "2 subagents need approval");
    assert_eq!(attention_words(1, false, true), "1 subagent has a question");
    assert_eq!(attention_words(2, false, true), "2 subagents have questions");
    assert_eq!(attention_words(1, true, true), "1 subagent needs input");
    assert_eq!(attention_words(3, true, true), "3 subagents need input");
}

#[core::prelude::v1::test]
fn the_line_is_under_the_last_message_with_the_names_and_the_time_of_one() {
    let mut rig = running_in(
        one_message(),
        vec![command(0, "npm run dev\nsecond line", "")],
        Vec::new(),
        (800., 600.),
    );
    assert_eq!(rig.reads("now-title").as_deref(), Some("Waiting on 1 command"));
    assert_eq!(rig.reads("now-names").as_deref(), Some("npm run dev"));
    assert_eq!(rig.reads("now-time").as_deref(), Some("26s"));
    // Whole where there is room.
    let layout = rig.layout();
    let names = layout.get("now-names").unwrap();
    let needs = names.text_width.expect("a probed text");
    assert!(names.bounds.size.width >= needs - px(0.5), "{needs:?} {:?}", names.bounds);
    let key = rig.key_of(0);
    let layout = rig.layout();
    let (row, now) = (layout.bounds(&format!("row:{key}")), layout.bounds("now"));
    assert!(now.top() >= row.bottom(), "under the message: {row:?} {now:?}");
    // The icon on the conversation's edge.
    let lane = layout.bounds(&format!("lane:{key}"));
    assert!((layout.bounds("now-icon").left() - lane.left()).abs() < px(1.));
    layout
        .check()
        .same_row("now-title", "now-details")
        .same_row("now-details", "now-stop")
        .apart("now-about", "now-details")
        .apart("now-details", "now-stop")
        .assert();

    // Of two, each has its time in the details.
    let second = command(1, "sleep 60", "");
    rig.emit(CoreEvent::ProcessChanged {
        session_id: "s".into(),
        process: std::sync::Arc::new(second),
    });
    assert_eq!(rig.reads("now-title").as_deref(), Some("Waiting on 2 commands"));
    assert!(rig.layout().get("now-time").is_err());
    // "Running" while the agent works.
    rig.emit(started());
    assert_eq!(rig.reads("now-title").as_deref(), Some("Running 2 commands"));
    rig.emit(ended());
    assert_eq!(rig.reads("now-title").as_deref(), Some("Waiting on 2 commands"));
}

#[core::prelude::v1::test]
fn a_subagent_and_a_command_are_named_and_the_command_is_in_the_code_font() {
    let mut rig = running_in(
        one_message(),
        vec![command(0, "ping -n 60 127.0.0.1", "")],
        vec![agent(0, "Long counter")],
        (800., 600.),
    );
    assert_eq!(
        rig.reads("now-title").as_deref(),
        Some("Waiting on 1 subagent and 1 command")
    );
    assert_eq!(
        rig.reads("now-names").as_deref(),
        Some("Long counter, ping -n 60 127.0.0.1")
    );
    rig.click("now-details");
    let layout = rig.layout();
    assert!(layout.get("now-subagents-head").is_ok(), "heading with commands too");
    layout
        .check()
        .inside("now-agent:0", "now-list")
        .inside("now-command-block:0", "now-list")
        .apart("now-agent:0", "now-command-block:0")
        .assert();
}

#[core::prelude::v1::test]
fn details_of_one_have_no_heading_and_no_scroll() {
    let mut rig = running_in(
        one_message(),
        Vec::new(),
        vec![agent(0, "Long counter")],
        (800., 600.),
    );
    rig.click("now-details");
    let layout = rig.layout();
    assert!(layout.get("now-subagents-head").is_err());
    let (list, row) = (layout.bounds("now-list"), layout.bounds("now-agent:0"));
    assert!(list.size.height < px(60.), "{list:?}");
    assert!(row.bottom() <= list.bottom() + px(0.5));
    layout
        .check()
        .same_row("now-agent-title:0", "now-agent-state:0")
        .same_row("now-agent-state:0", "now-agent-time:0")
        .same_row("now-agent-time:0", "now-agent-stop:0")
        .assert();
    rig.click("now-details");
    assert!(rig.layout().get("now-list").is_err());
}

fn eight() -> Rig {
    let commands = (0..4)
        .map(|n| command(n, LONG_COMMAND, "line one\nline two\nline three"))
        .collect();
    let agents = (0..4).map(|n| agent(n, "Look into the parser")).collect();
    running_in(one_message(), commands, agents, (800., 700.))
}

#[core::prelude::v1::test]
fn details_of_eight_scroll_in_their_place() {
    let mut rig = eight();
    assert_eq!(
        rig.reads("now-title").as_deref(),
        Some("Waiting on 4 subagents and 4 commands")
    );
    rig.click("now-details");
    rig.settle();
    let layout = rig.layout();
    let list = layout.bounds("now-list");
    assert!((list.size.height - px(384.)).abs() < px(1.), "{list:?}");
    for i in 0..4 {
        layout
            .check()
            .same_row(&format!("now-agent-title:{i}"), &format!("now-agent-stop:{i}"))
            .assert();
    }
    rig.click("now-agent-stop:3");
    assert_eq!(rig.backend.composer_ops().len(), 1);
}

#[core::prelude::v1::test]
fn the_lines_stop_ends_all_it_lists() {
    let mut rig = eight();
    rig.click("now-stop");
    let ops = rig.backend.composer_ops();
    let kills = ops.iter().filter(|op| matches!(op, ComposerOp::KillProcess { .. })).count();
    let stops = ops.iter().filter(|op| matches!(op, ComposerOp::StopSubagent { .. })).count();
    assert_eq!((kills, stops, ops.len()), (4, 4, 8));
    assert_eq!(rig.reads("now-stop").as_deref(), Some("Stopping..."));
}

#[core::prelude::v1::test]
fn the_end_of_the_thread_stays_in_view_while_the_line_grows() {
    let mut rig = running_in(
        fixture::long_history(60),
        vec![command(0, "npm run dev", "ready")],
        Vec::new(),
        (800., 600.),
    );
    let at_end = |rig: &mut Rig| {
        let layout = rig.layout();
        let (timeline, now) = (layout.bounds("timeline"), layout.bounds("now"));
        let below = timeline.bottom() - now.bottom();
        assert!(rig.following(), "still follows the end");
        assert!(below >= px(0.) && below < px(40.), "{below:?}");
    };
    at_end(&mut rig);
    rig.click("now-details");
    at_end(&mut rig);
    for n in 1..4 {
        let process = std::sync::Arc::new(command(n, "sleep 60", "a\nb\nc\nd\ne\nf"));
        rig.emit(CoreEvent::ProcessChanged {
            session_id: "s".into(),
            process,
        });
        at_end(&mut rig);
    }
}

#[core::prelude::v1::test]
fn a_thread_with_no_message_still_lists_what_runs() {
    let mut rig = running_in(
        Vec::new(),
        vec![command(0, "npm run dev", "ready")],
        vec![agent(0, "Long counter")],
        (800., 600.),
    );
    assert_eq!(
        rig.reads("now-title").as_deref(),
        Some("Waiting on 1 subagent and 1 command")
    );
    rig.click("now-details");
    rig.layout().check().inside("now-list", "now-lane").assert();
    rig.click("now-stop");
    assert_eq!(rig.backend.composer_ops().len(), 2);
}

fn asks(n: usize, prompt: &str) -> CoreEvent {
    CoreEvent::ApprovalRequested {
        session_id: "s".into(),
        prompt_id: prompt.into(),
        command: "rm -rf build".into(),
        description: "recursive delete".into(),
        choices: vec!["once", "deny"],
        asker: Some(Asker {
            id: format!("sa-{n}"),
            call: Some("d".into()),
            index: n,
            of: 2,
            title: ["Slow counter", "Haiku writer"][n].into(),
            background: true,
        }),
    }
}

/// The thread beside what hears the lines' actions, over a thread with a message box.
struct Heard {
    thread: Entity<ThreadView>,
    opened: std::rc::Rc<std::cell::RefCell<Vec<(String, usize)>>>,
}

impl Render for Heard {
    fn render(
        &mut self,
        _: &mut Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::{InteractiveElement as _, ParentElement as _, Styled as _};
        let opened = self.opened.clone();
        gpui_kit::div()
            .size_full()
            .on_action(move |open: &crate::thread::OpenSubagent, _, _| {
                opened.borrow_mut().push((open.call.clone(), open.index));
            })
            .child(self.thread.clone())
    }
}

#[core::prelude::v1::test]
fn subagents_that_need_the_user_have_a_line_of_their_own_that_leads_to_each() {
    let mut rig = running_in(
        one_message(),
        Vec::new(),
        vec![agent(0, "Slow counter"), agent(1, "Haiku writer")],
        (800., 600.),
    );
    let (backend, thread) = (rig.backend.clone(), rig.model.clone());
    let composer = rig.cx.update(|cx| {
        cx.new(|cx| ComposerModel::new(Target::Thread("s".into()), backend, Some(thread), cx))
    });
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (model, asked, sink) = (rig.model.clone(), composer.clone(), opened.clone());
    let window = open_window(&mut rig.cx, size(px(800.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| ComposerView::new(asked, "s".into(), None, window, cx));
        let thread = cx.new(|cx| ThreadView::new(model, Some(view), window, cx));
        cx.new(|_| Heard { thread, opened: sink })
    });
    rig.window = window.into();
    rig.settle();
    assert!(rig.layout().get("now-attention").is_err());
    for event in [asks(0, "p0"), asks(1, "p1")] {
        rig.emit(event.clone());
        rig.cx.update(|cx| composer.update(cx, |c, cx| c.on_event(&event, cx)));
        rig.settle();
    }
    assert_eq!(
        rig.reads("now-attention-title").as_deref(),
        Some("2 subagents need approval")
    );
    assert_eq!(rig.reads("now-attention-open").as_deref(), Some("Open approval"));
    // Above the work's line.
    let layout = rig.layout();
    let (attention, work) = (layout.bounds("now-attention"), layout.bounds("now-line"));
    assert!(attention.bottom() <= work.top());
    layout
        .check()
        .same_row("now-attention-title", "now-attention-open")
        .apart("now-attention-name:0", "now-attention-name:1")
        .same_row("now-attention-name:0", "now-attention-name:1")
        .assert();
    for i in 0..2 {
        let name = layout.get(&format!("now-attention-name:{i}")).unwrap();
        let needs = name.text_width.expect("a probed text");
        assert!(name.bounds.size.width >= needs - px(0.5), "{i} is cut: {needs:?} {:?}", name.bounds);
    }
    rig.click("now-details");
    assert_eq!(rig.reads("now-agent-state:0").as_deref(), Some("Open approval"));
    let shown = |rig: &mut Rig| {
        rig.cx.update(|cx| composer.read(cx).current_ask().map(|r| r.prompt_id.clone()))
    };
    assert_eq!(shown(&mut rig).as_deref(), Some("p0"));
    rig.click("now-attention-name:1");
    assert_eq!(shown(&mut rig).as_deref(), Some("p1"));
    rig.click("now-attention-open");
    assert_eq!(shown(&mut rig).as_deref(), Some("p0"));
    assert_eq!(
        *opened.borrow(),
        [("d".to_string(), 1), ("d".to_string(), 0)]
    );
    // Answered, the line goes.
    for prompt in ["p0", "p1"] {
        rig.emit(CoreEvent::Settled {
            session_id: "s".into(),
            prompt_id: prompt.into(),
            kind: athena_core::QuestionKind::Approval,
        });
    }
    assert!(rig.layout().get("now-attention").is_err());
}

#[core::prelude::v1::test]
fn at_narrow_widths_the_names_give_way_and_the_words_and_actions_stay_whole() {
    for width in [320., 420.] {
        let mut rig = running_in(
            one_message(),
            vec![command(0, LONG_COMMAND, "ready")],
            vec![agent(0, "Look into why the parser stops early on long frames")],
            (width, 700.),
        );
        for open in [false, true] {
            if open {
                rig.click("now-details");
            }
            let key = rig.key_of(0);
            let lane = format!("lane:{key}");
            let layout = rig.layout();
            let right = layout.bounds(&lane).right() + px(0.5);
            for part in ["now-title", "now-details", "now-stop"] {
                let at = layout.bounds(part);
                assert!(at.right() <= right, "{width}: {part} {at:?}");
                assert!(at.size.width > px(8.), "{width}: {part} {at:?}");
            }
            // The names have room to say something, or are not there.
            if let Ok(names) = layout.get("now-names") {
                let at = names.bounds;
                let below = at.top() >= layout.bounds("now-about").bottom();
                assert!(below || at.size.width >= px(48.), "{width}: a cut that says nothing {at:?}");
            }
            layout
                .check()
                .apart("now-title", "now-details")
                .apart("now-details", "now-stop")
                .assert();
            if open {
                for part in ["now-agent-stop:0", "now-command-stop:0", "now-agent-state:0"] {
                    assert!(layout.bounds(part).right() <= right, "{width}: {part}");
                }
            }
        }
    }
}

// --- what waits for the user's next message (CP12.5) -------------------------------------------

/// How the thread stands where nothing wakes the agent.
fn asleep(running: bool, waiting: usize) -> Rest {
    Rest { running, waiting, asleep: running, turn_due: false }
}

fn rests(rest: Rest) -> CoreEvent {
    CoreEvent::BackgroundRest { session_id: "s".into(), rest }
}

#[core::prelude::v1::test]
fn the_words_say_what_waits_for_the_next_message() {
    let words = |rest, running| rest_words(rest, running);
    assert_eq!(words(Rest::default(), 0), None);
    // The agent is woken: nothing to say.
    assert_eq!(words(Rest { running: true, ..Rest::default() }, 2), None);
    assert_eq!(words(Rest { turn_due: true, ..Rest::default() }, 0), None);
    let said = |rest, running| words(rest, running).unwrap();
    assert_eq!(said(asleep(true, 0), 1), "The result will wait for your next message");
    assert_eq!(said(asleep(true, 0), 2), "The results will wait for your next message");
    assert_eq!(said(asleep(true, 1), 2), "1 result waits for your next message");
    assert_eq!(said(asleep(false, 3), 0), "3 results wait for your next message");
}

#[core::prelude::v1::test]
fn a_line_says_that_results_wait_until_a_turn_takes_them() {
    let agents = vec![agent(0, "Long counter"), agent(1, "Haiku writer")];
    let mut rig = running_in(one_message(), Vec::new(), agents, (800., 600.));
    assert!(rig.layout().get("now-rest").is_err(), "a turn will tell of them");
    rig.emit(rests(asleep(true, 0)));
    assert_eq!(
        rig.reads("now-rest-title").as_deref(),
        Some("The results will wait for your next message")
    );
    let layout = rig.layout();
    let (work, rest) = (layout.bounds("now-line"), layout.bounds("now-rest"));
    assert!((work.bottom() - rest.top()).abs() < px(1.), "right under it: {work:?} {rest:?}");
    assert_eq!(work.size.height, rest.size.height);
    let (one, other) = (layout.bounds("now-icon"), layout.bounds("now-rest-icon"));
    assert_eq!((one.left(), one.size), (other.left(), other.size));
    assert_eq!(layout.bounds("now-title").left(), layout.bounds("now-rest-title").left());
    // With the list open it stays under the list.
    rig.click("now-details");
    let layout = rig.layout();
    assert!(layout.bounds("now-list").bottom() <= layout.bounds("now-rest").top() + px(0.5));
    rig.emit(rests(asleep(true, 1)));
    assert_eq!(
        rig.reads("now-rest-title").as_deref(),
        Some("1 result waits for your next message")
    );
    // The agent works: it is told at its next step.
    rig.emit(started());
    assert!(rig.layout().get("now-rest").is_err());
    rig.emit(ended());
    assert!(rig.layout().get("now-rest").is_err(), "they went with the turn");
}

/// `/undo` may take what waited, or make it wait again, and no turn follows to say so.
#[core::prelude::v1::test]
fn a_thread_read_again_after_a_cut_asks_what_waits_now() {
    let mut rig = running_in(one_message(), Vec::new(), Vec::new(), (800., 600.));
    rig.emit(rests(asleep(false, 2)));
    assert!(rig.layout().get("now-rest").is_ok());
    let model = rig.model.clone();
    rig.cx.update(|cx| model.update(cx, |m, cx| m.restart(cx)));
    rig.settle();
    assert!(rig.layout().get("now-rest").is_err(), "they went with the cut");
    rig.backend.set_background_rest("s", asleep(false, 1));
    rig.cx.update(|cx| model.update(cx, |m, cx| m.restart(cx)));
    rig.settle();
    assert_eq!(rig.reads("now-rest-title").as_deref(), Some("1 result waits for your next message"));
}

/// Also those of an earlier run of Athena, which no event tells of.
#[core::prelude::v1::test]
fn results_that_wait_have_their_line_when_nothing_runs_any_more() {
    for (items, under) in [(one_message(), true), (Vec::new(), false)] {
        let mut cx = headless_app();
        cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Light, cx));
        let backend = FixtureBackend::new(fixture::snapshot());
        backend.set_history("s", items);
        backend.set_background_rest("s", asleep(false, 2));
        let model = {
            let backend = backend.clone();
            cx.update(|cx| cx.new(|cx| ThreadModel::new("s", backend, cx).with_clock(|| NOW_MS)))
        };
        let root = model.clone();
        let window = open_window(&mut cx, size(px(320.), px(600.)), move |window, cx| {
            cx.new(|cx| ThreadView::new(root, None, window, cx))
        });
        let view = cx.update(|cx| window.entity(cx).expect("the thread view"));
        let mut rig = Rig { cx, view, window: window.into(), backend, model };
        rig.settle();
        assert_eq!(
            rig.reads("now-rest-title").as_deref(),
            Some("2 results wait for your next message")
        );
        assert!(rig.layout().get("now-line").is_err());
        if under {
            let lane = format!("lane:{}", rig.key_of(0));
            let layout = rig.layout();
            let (lane, title) = (layout.bounds(&lane), layout.bounds("now-rest-title"));
            assert!(title.right() <= lane.right() + px(0.5), "{title:?} {lane:?}");
        }
        rig.emit(rests(Rest::default()));
        assert!(rig.layout().get("now-rest").is_err());
    }
}

// --- a server's address (CP12.12) ---------------------------------------------------------------

#[core::prelude::v1::test]
fn a_command_that_printed_an_address_of_this_computer_gets_open_and_nothing_opens_by_itself() {
    let mut rig = running_in(
        one_message(),
        vec![command(
            1,
            "npm run dev",
            "  Local:   \u{1b}[36mhttp://localhost:5173/\u{1b}[0m\n  see https://vite.dev\n",
        )],
        Vec::new(),
        (900., 600.),
    );
    let layout = rig.layout();
    let open = layout.get("now-open").expect("Open in the line");
    assert_eq!(open.label.as_deref(), Some("Open http://localhost:5173/"));
    layout
        .check()
        .same_row("now-open", "now-details")
        .apart("now-open", "now-details")
        .assert();
    // Under Details the command has its own, before its time.
    rig.click("now-details");
    let layout = rig.layout();
    layout
        .check()
        .same_row("now-command-open:0", "now-command-stop:0")
        .apart("now-command-open:0", "now-command-time:0")
        .assert();
}

#[core::prelude::v1::test]
fn an_address_elsewhere_or_two_servers_put_no_open_in_the_line() {
    for commands in [
        vec![command(1, "curl", "fetched https://example.com/\n")],
        vec![
            command(1, "web", "http://localhost:3000\n"),
            command(2, "api", "http://127.0.0.1:8000\n"),
        ],
    ] {
        let mut rig = running_in(one_message(), commands, Vec::new(), (900., 600.));
        assert!(rig.layout().get("now-open").is_err());
    }
}

#[core::prelude::v1::test]
fn an_address_that_comes_in_two_pieces_is_opened_whole() {
    let piece = |tail: &str, seq| ProcessSnapshot {
        seq,
        ..command(1, "npm run dev", tail)
    };
    let mut rig = running_in(one_message(), Vec::new(), Vec::new(), (900., 600.));
    let mut news = |tail: &str, seq| {
        rig.emit(CoreEvent::ProcessChanged {
            session_id: "s".into(),
            process: Arc::new(piece(tail, seq)),
        });
        rig.read(|m, _| m.address_of("proc_1").map(|url| url.to_string()))
    };
    news("  Local: http://localhost:51", 2);
    let whole = Some("http://localhost:5173/".to_string());
    assert_eq!(news("  Local: http://localhost:5173/", 3), whole);
    assert_eq!(news("  Local: http://localhost:5173/\nready\npress h", 4), whole);
    // Its line has been seen whole: what is printed later changes nothing.
    assert_eq!(news("GET http://localhost:5173/api/users\na\nb", 5), whole);
}
