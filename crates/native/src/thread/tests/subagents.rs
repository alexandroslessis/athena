//! The subagents of a thread (CP11.21, in the right panel since CP12.1), over the conversation and
//! the panel side by side as the workspace has them: from the core's events to the lines and the
//! panel (three at once with one open; what the others cost; events twice, out of turn, for no
//! subagent and after the end); the list and one subagent in each state; the timeline that follows
//! its end; one that fails, is stopped or whose parent is stopped; a thread read again, left and
//! opened again, opened in the middle, or from before the logs; Stop and Message. CP11.22: one that
//! waits for the user.

mod in_background;

use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use athena_core::CoreEvent;
use athena_core::delegation::{
    Change, Step, SubagentLog, SubagentState, SubagentSteps, ToolStep,
};
use athena_runtime::TurnStatus;
use gpui_kit::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, div};
use serde_json::{Value, json};

use super::*;
use crate::model::backend::ComposerOp;
use crate::panel::{RightPanel, Tab};
use crate::thread::delegations::{Activity, ChildId};
use crate::thread::model::MESSAGE_HINT;
use crate::thread::subagent::{ChildKind, ChildRun, Known, SHOWN};
use crate::thread::tools::{Status, Subtask};
use crate::thread::work::ToolEntry;

/// The conversation with the right panel beside it, which a click on a line opens.
struct BothView {
    thread: Entity<ThreadView>,
    panel: Entity<RightPanel>,
    width: f32,
}

impl Render for BothView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .on_action(cx.listener(|this, open: &OpenSubagent, _, cx| {
                this.panel.update(cx, |panel, cx| {
                    panel.set_visible(true, cx);
                    panel.open_subagent(open, cx);
                });
            }))
            .child(div().flex_1().min_w_0().h_full().child(self.thread.clone()))
            .child(div().w(px(self.width)).flex_shrink_0().h_full().child(self.panel.clone()))
    }
}

struct Both {
    rig: Rig,
    root: Entity<BothView>,
    panel: Entity<RightPanel>,
}

impl Deref for Both {
    type Target = Rig;
    fn deref(&self) -> &Rig {
        &self.rig
    }
}

impl DerefMut for Both {
    fn deref_mut(&mut self) -> &mut Rig {
        &mut self.rig
    }
}

/// The panel beside the rig's thread, `width` px wide. It is closed until a line is clicked.
fn beside(mut rig: Rig, width: f32) -> Both {
    let (thread, model, backend) = (rig.view.clone(), rig.model.clone(), rig.backend.clone());
    let made = Rc::new(std::cell::RefCell::new(None));
    let sink = made.clone();
    let window = open_window(&mut rig.cx, size(px(800. + width), px(600.)), move |window, cx| {
        let app = cx.new(|cx| {
            AppModel::with_snapshot(backend, fixture::snapshot(), cx).with_clock(|| NOW_MS)
        });
        let panel = cx.new(|cx| {
            let mut panel = RightPanel::new(app, window, cx);
            panel.set_thread(Some(model), cx);
            panel
        });
        *sink.borrow_mut() = Some(panel.clone());
        cx.new(|_| BothView { thread, panel, width })
    });
    let root = rig.cx.update(|cx| window.entity(cx).expect("the view"));
    rig.window = window.into();
    rig.settle();
    let panel = made.borrow_mut().take().expect("the panel");
    Both { rig, root, panel }
}

fn both(session: &str, items: Vec<HistoryItem>) -> Both {
    beside(rig(session, Some(items), PAGE), 380.)
}

fn empty() -> Both {
    both("s", Vec::new())
}

/// Leaves the thread for a fresh model of the thread `session`, as the app does.
fn go_to(rig: &mut Both, session: &'static str) {
    let backend = rig.backend.clone();
    let model = rig
        .cx
        .update(|cx| cx.new(|cx| ThreadModel::new(session, backend, cx).with_clock(|| NOW_MS)));
    let (root, panel, shown) = (rig.root.clone(), rig.panel.clone(), model.clone());
    let mut view = None;
    rig.with_window(|window, cx| {
        let thread = cx.new(|cx| ThreadView::new(shown.clone(), None, window, cx));
        root.update(cx, |root, cx| {
            root.thread = thread.clone();
            cx.notify();
        });
        panel.update(cx, |panel, cx| panel.set_thread(Some(shown), cx));
        view = Some(thread);
    });
    rig.rig.view = view.expect("the thread view");
    rig.rig.model = model;
    rig.settle();
}

fn reopen(rig: &mut Both) {
    go_to(rig, "s");
}

fn delegate(goals: &[&str]) -> CoreEvent {
    let tasks: Vec<Value> = goals.iter().map(|goal| json!({"goal": goal})).collect();
    CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"tasks": tasks}),
    }
}

fn delegated(results: Value) -> CoreEvent {
    CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        text: json!({"results": results}).to_string(),
        is_error: false,
    }
}

fn child(kind: &'static str, index: usize, extra: Value) -> CoreEvent {
    let mut payload = json!({"tool_call_id": "d", "task_index": index,
        "subagent_id": format!("sa-{index}"), "goal": "", "model": "m"});
    for (key, value) in extra.as_object().expect("an object") {
        payload[key] = value.clone();
    }
    CoreEvent::Subagent {
        session_id: "s".into(),
        kind,
        payload,
    }
}

fn start(index: usize) -> CoreEvent {
    child("subagent.start", index, json!({"status": "running"}))
}

fn complete(index: usize, status: &str, summary: &str) -> CoreEvent {
    child(
        "subagent.complete",
        index,
        json!({"status": status, "summary": summary, "duration_seconds": 12.0, "tool_count": 1}),
    )
}

fn steps(index: usize, seq: u64, changes: Vec<(u64, Change)>) -> CoreEvent {
    CoreEvent::SubagentSteps {
        session_id: "s".into(),
        steps: Arc::new(SubagentSteps {
            call: "d".into(),
            index,
            id: format!("sa-{index}"),
            seq,
            changes,
        }),
    }
}

fn said(text: &str) -> Change {
    Change::Open(Step::Text { text: text.into() })
}

fn more(text: &str) -> Change {
    Change::More(text.into())
}

fn command(call: &str, result: Option<&str>) -> Change {
    Change::Open(Step::Tool(ToolStep {
        call: call.into(),
        name: "terminal".into(),
        args: json!({"command": "make"}),
        result: result.map(|out| json!({"output": out, "exit_code": 0}).to_string()),
        ..ToolStep::default()
    }))
}

/// The delegation's entry.
fn delegation(m: &ThreadModel) -> &ToolEntry {
    let entries = m.rows().iter().filter_map(|row| match &row.kind {
        RowKind::Work(group) => Some(group.entries.iter()),
        _ => None,
    });
    entries.flatten().find(|e| e.call_id == "d").expect("the delegation")
}

fn id(rig: &mut Both, i: usize) -> ChildId {
    rig.read(|m, _| m.subagents().find("d", i, None).expect("the subagent"))
}

/// What `f` says of subagent `i`.
fn card<R>(rig: &mut Both, i: usize, f: impl FnOnce(&Subtask, &ChildRun) -> R) -> R {
    let id = id(rig, i);
    rig.read(|m, _| {
        let child = m.subagents().get(id).expect("the subagent");
        f(&child.task, &child.run)
    })
}

/// The drawn texts of its text rows, in order.
fn texts(rig: &mut Both, i: usize) -> Vec<String> {
    let id = id(rig, i);
    rig.read(|m, cx| {
        let rows = m.subagents().get(id).expect("the subagent").run.rows.iter();
        rows.filter_map(|row| match &row.kind {
            ChildKind::Text { state, .. } => Some(Body::Live(state.clone()).text(cx).to_string()),
            _ => None,
        })
        .collect()
    })
}

/// The words it wrote, as its log has them.
fn written(rig: &mut Both, i: usize) -> Vec<String> {
    card(rig, i, |_, run| {
        let steps = run.log.steps.iter();
        steps
            .filter_map(|step| match step {
                Step::Text { text } => Some(text.clone()),
                _ => None,
            })
            .collect()
    })
}

/// `subtask-title:3` for "subtask-title" of the line `i`.
fn name(rig: &mut Both, part: &str, i: usize) -> String {
    let key = rig.read(|m, _| delegation(m).key);
    format!("{part}:{}", (key << 16) | i as u64)
}

/// What the part `part` of the line `i` reads; none when it is not there.
fn says(rig: &mut Both, part: &str, i: usize) -> Option<String> {
    let name = name(rig, part, i);
    shows(rig, &name)
}

/// What the element `name` reads.
fn shows(rig: &mut Both, name: &str) -> Option<String> {
    rig.layout().get(name).ok().map(|e| e.text.clone().or(e.label.clone()).unwrap_or_default())
}

fn there(rig: &mut Both, name: &str) -> bool {
    rig.layout().get(name).is_ok()
}

/// Clicks the line `i`.
fn open(rig: &mut Both, i: usize) {
    let line = name(rig, "subtask", i);
    rig.click(&line);
}

fn facts(rig: &mut Both, i: usize) -> String {
    says(rig, "subtask-facts", i).unwrap_or_default()
}

fn active(rig: &mut Both) -> Tab {
    let panel = rig.panel.clone();
    rig.cx.update(|cx| panel.read(cx).active_tab())
}

/// What was told to draw itself again since it was last asked: the thread (the conversation), the
/// tab with its list and header, the timeline.
struct Drawn([Rc<Cell<usize>>; 3]);

impl Drawn {
    fn watch(rig: &mut Both) -> Self {
        let counts = Self(Default::default());
        let [thread, tab, timeline] = counts.0.clone();
        let count = |count: Rc<Cell<usize>>| move || count.set(count.get() + 1);
        let (model, panel) = (rig.model.clone(), rig.panel.clone());
        rig.cx.update(|cx| {
            let subagents = panel.read(cx).subagents().clone();
            let (thread, tab) = (count(thread), count(tab));
            cx.observe(&model, move |_, _| thread()).detach();
            cx.observe(&subagents, move |_, _| tab()).detach();
            let timeline = count(timeline);
            subagents.update(cx, |subagents, cx| subagents.on_timeline(timeline, cx));
        });
        counts
    }

    fn take(&self) -> [usize; 3] {
        self.0.each_ref().map(|count| count.replace(0))
    }
}

// --- from the events to the lines and the panel -------------------------------------------------

#[core::prelude::v1::test]
fn three_at_once_each_have_a_line_and_the_open_one_its_timeline() {
    let mut rig = empty();
    rig.emit(started());
    assert!(!there(&mut rig, "panel-tab-subagents"), "none yet");
    rig.emit(delegate(&["one", "two", "three"]));
    for i in 0..3 {
        rig.emit(start(i));
    }
    // The panel does not turn to them by itself.
    assert!(there(&mut rig, "panel-tab-subagents"));
    assert_eq!(active(&mut rig), Tab::Diff);
    open(&mut rig, 1);
    assert_eq!(active(&mut rig), Tab::Subagents);
    // Interleaved, as three streams are.
    rig.emit(steps(0, 1, vec![(0, said("alpha"))]));
    rig.emit(steps(2, 1, vec![(0, command("t", None))]));
    rig.emit(steps(1, 1, vec![(0, said("beta"))]));
    rig.emit(steps(0, 2, vec![(0, more(" and on")), (1, command("t", None))]));
    rig.emit(steps(2, 2, vec![(0, Change::Progress("compiling".into()))]));
    rig.emit(child("subagent.tool", 2, json!({"tool_name": "terminal", "tool_count": 1})));
    assert_eq!(texts(&mut rig, 1), ["beta"]);
    for i in [0, 2] {
        assert_eq!(card(&mut rig, i, |_, run| run.rows.len()), 0, "subagent {i} is not drawn");
    }
    assert_eq!(written(&mut rig, 0), ["alpha and on"]);
    // Another in its place: its rows are made, those of the one before go.
    open(&mut rig, 2);
    let output = card(&mut rig, 2, |_, run| match &run.rows[0].kind {
        ChildKind::Tool(entry) => entry.card.plain_text(),
        _ => panic!("a tool card"),
    });
    assert!(output.contains("compiling"), "{output}");
    assert_eq!(card(&mut rig, 1, |_, run| run.rows.len()), 0);
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("three"));

    // The lines are one under the other, of one height, each part in its place.
    let names: Vec<String> = (0..3).map(|i| name(&mut rig, "subtask", i)).collect();
    let layout = rig.layout();
    let mut last = px(0.);
    for line in &names {
        let at = layout.bounds(line);
        assert!(at.top() >= last && at.size.height == px(24.), "{line}: {at:?}");
        last = at.bottom();
        let part = |part: &str| line.replace("subtask", part);
        layout
            .check()
            .inside(&part("subtask-title"), line)
            .inside(&part("subtask-facts"), line)
            .inside(&part("subtask-state"), line)
            .same_row(&part("subtask-title"), &part("subtask-facts"))
            .apart(&part("subtask-title"), &part("subtask-facts"))
            .apart(&part("subtask-facts"), &part("subtask-state"))
            .assert();
    }
    assert!(facts(&mut rig, 2).starts_with("1 tool \u{b7} "));

    // The second ends, the others go on.
    rig.emit(complete(1, "completed", "**beta** it is"));
    assert_eq!(facts(&mut rig, 1), "1 tool \u{b7} 12s");
    assert_eq!(says(&mut rig, "subtask-preview", 1).as_deref(), Some("beta it is"));
    assert_eq!(card(&mut rig, 0, |task, _| task.status), Status::Running);
    // The call's result names the rest.
    rig.emit(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "alpha it is"},
        {"task_index": 1, "status": "completed", "summary": "beta it is"},
        {"task_index": 2, "status": "completed", "summary": "built"},
    ])));
    for i in 0..3 {
        assert_eq!(card(&mut rig, i, |task, _| task.status), Status::Done);
    }
    // The timeline is there without reading anything, the answer its last row.
    open(&mut rig, 0);
    assert_eq!(texts(&mut rig, 0), ["alpha and on"]);
    rig.layout().check().inside("subagent-summary", "subagent-area").assert();
    assert_eq!(rig.backend.subagent_reads(), 0);
}

/// The hot path: a batch of one that is not on screen draws nothing at all, one of the subagent on
/// screen its timeline and nothing else, and there it changes the rows it names.
#[core::prelude::v1::test]
fn three_streaming_with_one_open_draw_only_its_timeline() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two", "three"]));
    for i in 0..3 {
        rig.emit(start(i));
        rig.emit(steps(i, 1, vec![
            (0, said("first")),
            (1, command("t", Some("ok"))),
            (2, said("a")),
        ]));
    }
    open(&mut rig, 1);
    let views = |rig: &mut Both| {
        card(rig, 1, |_, run| {
            let rows = run.rows.iter();
            rows.map(|row| match &row.kind {
                ChildKind::Text { state, .. } => (row.key, Some(state.entity_id())),
                _ => (row.key, None),
            })
            .collect::<Vec<_>>()
        })
    };
    let before = views(&mut rig);
    let drawn = Drawn::watch(&mut rig);
    for seq in 2..22 {
        rig.emit(steps(0, seq, vec![(2, more("."))]));
        rig.emit(steps(2, seq, vec![(2, more("."))]));
    }
    assert_eq!(drawn.take(), [0, 0, 0], "forty batches of the two that are not on screen");
    for seq in 2..12 {
        rig.emit(steps(1, seq, vec![(2, more("b"))]));
    }
    assert_eq!(drawn.take(), [0, 0, 10], "ten of the one that is: its timeline only");
    assert_eq!(views(&mut rig), before, "the same rows, the same parsed text");
    assert_eq!(texts(&mut rig, 1), ["first".to_string(), format!("a{}", "b".repeat(10))]);
    for i in [0, 2] {
        assert_eq!(card(&mut rig, i, |_, run| run.rows.len()), 0);
        assert_eq!(written(&mut rig, i)[1], format!("a{}", ".".repeat(20)), "nothing was missed");
    }
    // What a line says is news for all three.
    rig.emit(child("subagent.tool", 0, json!({"tool_name": "terminal", "tool_count": 1})));
    assert!(drawn.take().iter().all(|count| *count >= 1));
    // Back on the list none is drawn.
    rig.click("subagent-back");
    assert_eq!(card(&mut rig, 1, |_, run| run.rows.len()), 0);
    assert_eq!(rig.backend.subagent_reads(), 0);
}

#[core::prelude::v1::test]
fn what_comes_twice_out_of_turn_for_no_one_or_after_the_end_changes_nothing() {
    let mut rig = empty();
    rig.emit(started());
    // Before its call, and of a run that is in no list (`/bg`).
    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, said("early"))]));
    assert!(rig.read(|m, _| m.rows().is_empty() && m.subagents().is_empty()));
    rig.emit(delegate(&["one"]));
    rig.emit(child("subagent.start", 0, json!({"tool_call_id": null, "subagent_id": "bg"})));
    assert_eq!(card(&mut rig, 0, |task, _| task.id.clone()), None);
    // No such task.
    rig.emit(start(7));
    rig.emit(steps(7, 1, vec![(0, said("no one's"))]));

    rig.emit(start(0));
    open(&mut rig, 0);
    rig.emit(steps(0, 1, vec![(0, said("a"))]));
    rig.emit(steps(0, 2, vec![(0, more("b"))]));
    rig.emit(steps(0, 2, vec![(0, more("b"))]));
    rig.emit(steps(0, 1, vec![(0, said("a"))]));
    assert_eq!(texts(&mut rig, 0), ["ab"]);
    // A gap: the log is read again, and what came after the gap is added to it.
    let log = SubagentLog {
        call: "d".into(),
        id: "sa-0".into(),
        seq: 3,
        steps: [Step::Text { text: "abc".into() }].into(),
        ..SubagentLog::default()
    };
    rig.backend.set_subagent_log(log);
    rig.emit(steps(0, 4, vec![(0, more("d"))]));
    assert_eq!(rig.backend.subagent_reads(), 1);
    assert_eq!(texts(&mut rig, 0), ["abcd"]);

    rig.emit(complete(0, "completed", "done"));
    let ended = card(&mut rig, 0, |task, run| (task.clone(), run.log.clone()));
    rig.emit(steps(0, 5, vec![(0, more("late")), (1, said("later"))]));
    rig.emit(start(0));
    rig.emit(child("subagent.tool", 0, json!({"tool_name": "terminal", "tool_count": 9})));
    rig.emit(complete(0, "failed", "no"));
    assert_eq!(card(&mut rig, 0, |task, run| (task.clone(), run.log.clone())), ended);
    assert_eq!(texts(&mut rig, 0), ["abcd"]);
}

/// A provider that names every call alike: the turn renames the call after its line was made, and
/// everything about it comes under the new id.
#[core::prelude::v1::test]
fn a_call_that_was_renamed_still_finds_its_line() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    // It is on screen when it gets its new name, and stays there.
    open(&mut rig, 0);
    let renamed = |mut event: CoreEvent| {
        match &mut event {
            CoreEvent::Subagent { payload, .. } => payload["tool_call_id"] = json!("d_2"),
            CoreEvent::SubagentSteps { steps, .. } => Arc::make_mut(steps).call = "d_2".into(),
            CoreEvent::ToolCompleted { tool_id, .. } => *tool_id = "d_2".into(),
            _ => {}
        }
        event
    };
    rig.emit(renamed(start(0)));
    rig.emit(renamed(steps(0, 1, vec![(0, said("alpha"))])));
    let state = |rig: &mut Both| {
        rig.read(|m, _| {
            let calls = m.subagents().calls().iter();
            calls
                .map(|call| {
                    let run = &call.children[0].run;
                    (call.call.clone(), call.children[0].task.status, run.log.steps.len(), run.rows.len())
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(state(&mut rig), [("d_2".to_string(), Status::Running, 1, 1)]);
    rig.emit(renamed(complete(0, "completed", "alpha")));
    rig.emit(renamed(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "alpha"},
    ]))));
    assert_eq!(state(&mut rig), [("d_2".to_string(), Status::Done, 1, 1)]);
}

/// Its answer is markdown as what it wrote is; an error is shown as it came.
#[core::prelude::v1::test]
fn the_answer_is_drawn_as_markdown_and_an_error_as_it_is() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    rig.emit(complete(0, "completed", "It is `frame()`"));
    rig.emit(complete(1, "failed", "No `model` here"));
    let answer = |rig: &mut Both, i: usize| {
        let state = card(rig, i, |_, run| run.answer().cloned());
        state.map(|state| rig.read(|_, cx| Body::Live(state).text(cx).to_string()))
    };
    assert_eq!(answer(&mut rig, 0), None, "nothing is parsed for one that is not on screen");
    open(&mut rig, 0);
    assert_eq!(answer(&mut rig, 0).as_deref(), Some("It is `frame()`"));
    assert!(there(&mut rig, "subagent-summary"));
    open(&mut rig, 1);
    assert_eq!(answer(&mut rig, 1), None);
    assert!(there(&mut rig, "subagent-summary"));
}

/// A call the turn refused starts no subagent: its card is an ordinary one, and there is no tab.
#[core::prelude::v1::test]
fn a_call_that_was_refused_leaves_no_subagent() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    assert!(there(&mut rig, "panel-tab-subagents"));
    open(&mut rig, 0);
    rig.emit(CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        text: json!({"error": "Delegation is off"}).to_string(),
        is_error: true,
    });
    let left = rig.read(|m, _| (m.subagents().len(), delegation(m).card.status));
    // Whether its line stays with the reason or goes, the panel and the conversation agree.
    assert_eq!(left.1, Status::Failed);
    assert_eq!(there(&mut rig, "panel-tab-subagents"), left.0 > 0);
}

// --- what it is called and was asked ------------------------------------------------------------

#[core::prelude::v1::test]
fn a_title_names_it_everywhere_and_its_task_unfolds_with_the_context() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"tasks": [
            {"title": "Find the reader", "goal": "Find where a frame\nis read", "context": "In src/."},
            {"goal": "\nList the tests\nof the parser"},
        ]}),
    });
    rig.emit(start(0));
    rig.emit(start(1));
    assert_eq!(says(&mut rig, "subtask-title", 0).as_deref(), Some("Find the reader"));
    assert_eq!(says(&mut rig, "subtask-title", 1).as_deref(), Some("List the tests"));
    rig.click("panel-tab-files");
    rig.click("panel-tab-subagents");
    assert_eq!(shows(&mut rig, "subagent-row-title:0").as_deref(), Some("Find the reader"));
    open(&mut rig, 0);
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("Find the reader"));
    assert_eq!(shows(&mut rig, "subagent-task-label").as_deref(), Some("Find where a frame"));
    let folded = rig.layout().bounds("subagent-task").size.height;
    rig.click("subagent-task-head");
    assert!(rig.layout().bounds("subagent-task").size.height > folded + px(40.));
    let all = rig.model(|m, _| {
        let id = m.subagents().find("d", 0, None).unwrap();
        m.subtask_text(id).unwrap()
    });
    assert!(all.contains("is read") && all.contains("In src/."), "{all}");
    rig.click("subagent-task-head");
    assert_eq!(rig.layout().bounds("subagent-task").size.height, folded);
}

/// The model, the effort and the counts are over the timeline, live and from the kept result
/// (CP11.23).
#[core::prelude::v1::test]
fn the_panel_shows_its_model_and_its_effort_when_it_has_one() {
    let mut rig = empty();
    rig.emit(delegate(&["one", "two"]));
    rig.emit(child("subagent.start", 0, json!({"model": "big", "effort": "high"})));
    rig.emit(child("subagent.start", 1, json!({"model": "small", "effort": null})));
    let meta = |rig: &mut Both| {
        [0, 1].map(|i| {
            open(rig, i);
            shows(rig, "subagent-meta").unwrap_or_default()
        })
    };
    assert_eq!(meta(&mut rig), ["big \u{b7} High", "small"]);
    rig.emit(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "a", "model": "big", "effort": "high"},
        {"task_index": 1, "status": "completed", "summary": "b", "model": "small", "effort": null}
    ])));
    assert_eq!(meta(&mut rig), ["big \u{b7} High", "small"]);
}

// --- the timeline -------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_timeline_fills_the_panel_follows_its_end_and_stays_where_the_reader_scrolled() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    let many = |from: u64, to: u64| {
        (from..to).map(|n| (n, said(&format!("Paragraph {n}")))).collect::<Vec<_>>()
    };
    rig.emit(steps(0, 1, many(0, 60)));
    let layout = rig.layout();
    let (area, foot) = (layout.bounds("subagent-area"), layout.bounds("subagent-foot"));
    assert_eq!(area.top(), layout.bounds("subagent-header").bottom());
    assert_eq!(area.bottom(), foot.top());
    assert_eq!(foot.bottom(), px(600.));
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len() as u64), SHOWN);
    let from_end = |rig: &mut Both| {
        card(rig, 0, |_, run| run.scroll.offset().y + run.scroll.max_offset().y)
    };
    assert!(from_end(&mut rig).abs() < px(1.), "at its end");
    rig.emit(steps(0, 2, many(60, 65)));
    assert!(from_end(&mut rig).abs() < px(1.), "it follows");
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len() as u64), SHOWN);

    let wheel = |rig: &mut Both, dy: f32| {
        rig.with_window(|window, cx| {
            window.pointer_move(area.center(), None, cx);
            let event = ScrollEvent {
                position: area.center(),
                delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
    };
    wheel(&mut rig, 200.);
    assert!(card(&mut rig, 0, |_, run| run.away.load(Ordering::Relaxed)));
    let at = card(&mut rig, 0, |_, run| run.scroll.offset().y);
    let first = card(&mut rig, 0, |_, run| run.rows[0].number);
    rig.emit(steps(0, 3, many(65, 75)));
    assert_eq!(card(&mut rig, 0, |_, run| run.scroll.offset().y), at, "nothing moved");
    assert_eq!(card(&mut rig, 0, |_, run| run.rows[0].number), first, "no row above was taken");
    wheel(&mut rig, -9_000.);
    assert!(!card(&mut rig, 0, |_, run| run.away.load(Ordering::Relaxed)));
    rig.emit(steps(0, 4, many(75, 76)));
    assert!(from_end(&mut rig).abs() < px(1.), "and follows again");
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len() as u64), SHOWN);

    // The earlier steps are a click away.
    wheel(&mut rig, 9_000.);
    rig.click("subagent-earlier");
    assert_eq!(card(&mut rig, 0, |_, run| (run.rows.len(), run.earlier())), (76, (0, 0)));
}

/// A tool card in the timeline opens like one of the conversation's.
#[core::prelude::v1::test]
fn a_tool_card_in_the_timeline_opens_and_gives_its_text() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, command("t", Some("built")))]));
    open(&mut rig, 0);
    let nested = |rig: &mut Both| {
        card(rig, 0, |_, run| match &run.rows[0].kind {
            ChildKind::Tool(entry) => (entry.key, entry.open),
            _ => panic!("a tool card"),
        })
    };
    let (key, before) = nested(&mut rig);
    assert!(!before);
    rig.model(|m, cx| m.toggle_entry(super::super::model::SUBAGENT_ROW, key, cx));
    assert!(nested(&mut rig).1);
    let text = rig.read(|m, _| m.entry_text(super::super::model::SUBAGENT_ROW, key));
    assert!(text.is_some_and(|text| text.contains("built")));
}

// --- the list -----------------------------------------------------------------------------------

/// The list in each state, at both ends of the panel's width, in both themes: nothing over its
/// neighbour or cut off outside the row.
#[core::prelude::v1::test]
fn the_list_has_a_row_for_each_newest_call_first_with_its_state() {
    for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
        for width in [crate::ui_state::right_panel::MIN, 420.] {
            let mut rig = beside(rig("s", Some(Vec::new()), PAGE), width);
            rig.cx.update(|cx| crate::theme::apply_theme(theme, cx));
            rig.emit(started());
            rig.emit(delegate(&["one, whose goal is a long one that goes on", "two", "three", "four"]));
            for i in 0..4 {
                rig.emit(start(i));
            }
            rig.emit(asks(1, "p1"));
            rig.emit(complete(2, "completed", "Found *it* in `src`"));
            rig.emit(complete(3, "failed", "The provider refused the request and says why at length"));
            let second = CoreEvent::ToolStarted {
                session_id: "s".into(),
                tool_id: "e".into(),
                name: "delegate_task".into(),
                args: json!({"goal": "five"}),
            };
            rig.emit(second);
            open(&mut rig, 0);
            rig.click("subagent-back");
            let state = |rig: &mut Both, part: &str| -> Vec<String> {
                (0..5).map(|ix| shows(rig, &format!("{part}:{ix}")).unwrap_or_default()).collect()
            };
            assert_eq!(state(&mut rig, "subagent-row-title")[0], "five");
            assert_eq!(state(&mut rig, "subagent-row-title")[2..], ["two", "three", "four"]);
            let states = state(&mut rig, "subagent-row-state");
            assert!(states[0].starts_with("Running"), "{states:?}");
            assert!(states[1].starts_with("Running"), "{states:?}");
            assert!(states[2].starts_with("Waiting for you"), "{states:?}");
            assert_eq!(states[3..], ["12s", "Failed \u{b7} 12s"]);
            let previews = state(&mut rig, "subagent-row-preview");
            assert_eq!(previews[3], "Found it in src");
            assert!(previews[4].starts_with("The provider refused"));
            assert_eq!(
                shows(&mut rig, "subagents-counts").as_deref(),
                Some("2 working \u{b7} 1 waiting for you \u{b7} 1 done \u{b7} 1 failed \u{b7} 5 subagents")
            );
            let layout = rig.layout();
            for ix in 0..5 {
                let part = |part: &str| format!("subagent-row{part}:{ix}");
                layout
                    .check()
                    .inside(&part(""), "subagents-rows")
                    .inside(&part("-avatar"), &part(""))
                    .inside(&part("-title"), &part(""))
                    .inside(&part("-state"), &part(""))
                    .apart(&part("-avatar"), &part("-title"))
                    .apart(&part("-title"), &part("-state"))
                    .assert();
                let height = layout.bounds(&part("")).size.height;
                assert_eq!(height, layout.bounds("subagent-row:0").size.height, "row {ix}");
            }
            layout
                .check()
                .inside("panel-tab-subagents", "panel-tabs")
                .inside("panel-subagents-dot", "panel-tab-subagents")
                .apart("panel-tab-files", "panel-tab-subagents")
                .assert();
            // The state's words are not cut into the title.
            assert!(layout.bounds("subagent-row-title:2").size.width >= px(24.));
        }
    }
}

/// The tab's dot: one works, one waits for the user, none does any more.
#[core::prelude::v1::test]
fn the_tab_has_a_dot_while_one_runs_or_waits() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    let dot = |rig: &mut Both| {
        let activity = rig.read(|m, _| m.subagents_activity());
        assert_eq!(there(rig, "panel-subagents-dot"), activity.is_some());
        (activity, rig.layout().get("panel-tab-subagents").unwrap().label.clone().unwrap())
    };
    assert_eq!(dot(&mut rig), (Some(Activity::Running), "Subagents, running".to_string()));
    rig.emit(asks(1, "p1"));
    assert_eq!(dot(&mut rig), (Some(Activity::Waiting), "Subagents, waiting for you".to_string()));
    rig.emit(answered("p1"));
    assert_eq!(dot(&mut rig).0, Some(Activity::Running));
    rig.emit(complete(0, "completed", "a"));
    rig.emit(complete(1, "completed", "b"));
    assert_eq!(dot(&mut rig), (None, "Subagents".to_string()));
}

/// The times count while the tab is on screen and one runs, and only then.
#[core::prelude::v1::test]
fn the_panel_counts_only_while_it_shows_one_that_runs() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    let ticking = |rig: &mut Both| {
        let panel = rig.panel.clone();
        rig.cx.update(|cx| panel.read(cx).subagents().read(cx).ticking())
    };
    assert!(!ticking(&mut rig), "closed");
    open(&mut rig, 0);
    assert!(ticking(&mut rig));
    rig.click("panel-tab-files");
    assert!(!ticking(&mut rig), "another tab");
    assert_eq!(rig.read(|m, _| m.subagents().open()), None);
    rig.click("panel-tab-subagents");
    assert!(ticking(&mut rig) && there(&mut rig, "subagent-header"), "it is where it was left");
    rig.emit(complete(0, "completed", "done"));
    assert!(!ticking(&mut rig));
}

// --- how it ends --------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn one_that_fails_says_so_and_why() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, command("t", None))]));
    rig.emit(complete(0, "failed", "The provider refused the request"));
    assert_eq!(facts(&mut rig, 0), "Failed \u{b7} 1 tool \u{b7} 12s");
    assert_eq!(
        says(&mut rig, "subtask-preview", 0).as_deref(),
        Some("The provider refused the request")
    );
    let line = name(&mut rig, "subtask", 0);
    let said = rig.layout().get(&line).expect("the line").label.clone();
    assert_eq!(
        said.as_deref(),
        Some("Subagent: one, failed: The provider refused the request. Show it in the right panel")
    );
    open(&mut rig, 0);
    assert_eq!(shows(&mut rig, "subagent-state").as_deref(), Some("Failed \u{b7} 12s"));
    assert!(there(&mut rig, "subagent-summary"));
    assert!(!there(&mut rig, "subagent-stop") && !there(&mut rig, "subagent-foot"));
    // The call it never finished does not spin on.
    let status = card(&mut rig, 0, |_, run| match &run.rows[0].kind {
        ChildKind::Tool(entry) => entry.card.status,
        _ => panic!("a tool card"),
    });
    assert_eq!(status, Status::Failed);
}

#[core::prelude::v1::test]
fn stop_asks_the_core_and_its_end_shows_as_stopped() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    open(&mut rig, 1);
    rig.click("subagent-stop");
    rig.click("subagent-stop");
    let stop = |i: usize| ComposerOp::StopSubagent {
        session: "s".into(),
        id: format!("sa-{i}"),
    };
    assert_eq!(rig.backend.composer_ops(), [stop(1)], "asked once");
    assert!(card(&mut rig, 1, |task, run| run.stopping && task.status == Status::Running));
    rig.emit(complete(1, "interrupted", ""));
    assert!(facts(&mut rig, 1).starts_with("Stopped"));
    assert_eq!(shows(&mut rig, "subagent-state").as_deref(), Some("Stopped \u{b7} 12s"));
    assert_eq!(card(&mut rig, 0, |task, _| task.status), Status::Running, "the other goes on");
    // From the list, on its row, which does not open it.
    rig.click("subagent-back");
    rig.hover("subagent-row:0");
    rig.click("subagent-row-stop:0");
    assert_eq!(rig.backend.composer_ops(), [stop(1), stop(0)]);
    assert!(there(&mut rig, "subagents-list"));
}

/// A row's Stop shows for the pointer; with the keyboard on it, it shows too.
#[core::prelude::v1::test]
fn the_keyboard_reaches_stop_on_a_row_and_sees_it() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    open(&mut rig, 0);
    rig.click("subagent-back");
    let shown = |rig: &mut Both| {
        let (panel, mut stops) = (rig.panel.clone(), Vec::new());
        rig.with_window(|window, cx| {
            let subagents = panel.read(cx).subagents().clone();
            stops = subagents.read(cx).stops_shown(window);
        });
        stops
    };
    assert_eq!(shown(&mut rig), [false, false]);
    let on_it = |rig: &mut Both| rig.layout().get("subagent-row-stop:1").unwrap().focused;
    for _ in 0..60 {
        if on_it(&mut rig) == Some(true) {
            break;
        }
        // Tab, which is the workspace's to bind.
        key(&mut rig, "shift");
        rig.with_window(|window, cx| window.focus_next(cx));
    }
    assert_eq!(on_it(&mut rig), Some(true), "Tab does not reach it");
    assert_eq!(shown(&mut rig), [false, true]);
    rig.with_window(|window, cx| {
        window.key_down("enter", false, cx);
        window.key_up("enter", cx);
    });
    let stop = ComposerOp::StopSubagent {
        session: "s".into(),
        id: "sa-1".into(),
    };
    assert_eq!(rig.backend.composer_ops(), [stop]);
    assert!(there(&mut rig, "subagents-list"), "it does not open the row too");
}

/// The end of its turn went by unseen (a window that slept): nothing runs in an idle thread. What
/// became of the subagent is in its log.
#[core::prelude::v1::test]
fn one_whose_turns_end_was_missed_does_not_run_on() {
    for log in [None, Some(kept(0, SubagentState::Completed, "found"))] {
        let mut rig = empty();
        rig.emit(started());
        rig.emit(delegate(&["one"]));
        rig.emit(start(0));
        rig.emit(steps(0, 1, vec![(0, said("half"))]));
        open(&mut rig, 0);
        rig.backend.set_history("s", stored(&["one"], None));
        let finished = log.is_some();
        if let Some(log) = log {
            rig.backend.set_subagent_log(log);
        }
        rig.emit(CoreEvent::Idle { session_id: "s".into() });
        rig.settle();
        let end = card(&mut rig, 0, |task, _| (task.status, task.stopped, task.summary.clone()));
        let expected = match finished {
            true => (Status::Done, false, "found".to_string()),
            false => (Status::Failed, true, String::new()),
        };
        assert_eq!(end, expected);
        assert_eq!(texts(&mut rig, 0), [if finished { "What it wrote" } else { "half" }]);
        assert!(rig.read(|m, _| m.subagents_activity().is_none()));
        assert!(!there(&mut rig, "subagent-stop"));
        assert_eq!(rig.read(|m, _| m.subagents().len()), 1);
    }
}

/// Retry on a message takes the subagents of the turns it drops with it.
#[core::prelude::v1::test]
fn a_retried_message_has_none_of_the_dropped_turns_subagents() {
    let mut rig = both("other", Vec::new());
    let mut items = vec![super::timeline::user_item("look into it", 1)];
    items.extend(stored(&["one", "two"], Some(json!([
        {"task_index": 0, "status": "completed", "summary": "found"},
        {"task_index": 1, "status": "completed", "summary": "found too"},
    ]))));
    rig.backend.set_history("s", items);
    reopen(&mut rig);
    open(&mut rig, 0);
    let prompt = rig.read(|m, _| m.rows()[0].key);
    // Refused: they are where they were.
    rig.backend.fail_with(Some("busy"));
    rig.model(|m, cx| m.retry_prompt(prompt, cx));
    assert_eq!(rig.read(|m, _| m.subagents().len()), 2);
    assert_eq!(says(&mut rig, "subtask-title", 1).as_deref(), Some("two"));
    rig.backend.fail_with(None);
    rig.model(|m, cx| m.retry_prompt(prompt, cx));
    assert!(rig.read(|m, _| m.subagents().is_empty()));
    assert!(!there(&mut rig, "panel-tab-subagents"));
}

#[core::prelude::v1::test]
fn a_parent_that_is_stopped_stops_its_subagents_too() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    rig.emit(steps(0, 1, vec![(0, said("half a th"))]));
    rig.emit(complete(1, "completed", "two is done"));
    let mut end = ended();
    if let CoreEvent::TurnEnded { status, .. } = &mut end {
        *status = TurnStatus::Cancelled;
    }
    rig.emit(end);
    assert!(card(&mut rig, 0, |task, run| task.stopped && !run.log.is_running()));
    assert_eq!(card(&mut rig, 1, |task, _| task.status), Status::Done, "it had ended before");
    // What it was doing is still there to read, and the line says how far it got.
    assert_eq!(says(&mut rig, "subtask-preview", 0).as_deref(), Some("half a th"));
    open(&mut rig, 0);
    assert_eq!(texts(&mut rig, 0), ["half a th"]);
}

// --- a thread read again ------------------------------------------------------------------------

fn kept(index: usize, state: SubagentState, summary: &str) -> SubagentLog {
    let mut log = SubagentLog {
        call: "d".into(),
        index,
        id: format!("sa-{index}"),
        goal: "one".into(),
        model: "m".into(),
        started_ms: NOW_MS as u64,
        seq: 5,
        first: 4,
        tools: 9,
        steps: [
            Step::Thinking { text: "hmm".into(), ms: Some(800) },
            Step::Text { text: "What it wrote".into() },
        ]
        .into(),
        ..SubagentLog::default()
    };
    log.finish(state, summary.into(), NOW_MS as u64 + 3_000);
    log
}

fn stored(goals: &[&str], result: Option<Value>) -> Vec<HistoryItem> {
    let tasks: Vec<Value> = goals.iter().map(|goal| json!({"goal": goal})).collect();
    vec![HistoryItem::Tool {
        id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"tasks": tasks}),
        result: result.map(|results| json!({"results": results}).to_string()),
        is_error: false,
        at_ms: NOW_MS,
    }]
}

#[core::prelude::v1::test]
fn a_reopened_thread_reads_a_log_when_its_subagent_is_opened() {
    let mut rig = both("other", Vec::new());
    rig.backend.set_history(
        "s",
        stored(
            &["one", "two", "three"],
            Some(json!([
                {"task_index": 0, "status": "completed", "summary": "found", "model": "m",
                 "duration_seconds": 3.0},
                {"task_index": 1, "status": "failed", "error": "refused"},
                {"task_index": 2, "status": "completed", "summary": "old",
                 "tool_trace": [{"tool": "read_file", "status": "ok"}]},
            ])),
        ),
    );
    rig.backend.set_subagent_log(kept(0, SubagentState::Completed, "found"));
    rig.backend.set_subagent_log(kept(1, SubagentState::Failed, "refused"));
    reopen(&mut rig);
    assert_eq!(rig.backend.subagent_reads(), 0, "nothing is read for one nobody opened");
    assert_eq!(facts(&mut rig, 0), "3.0s");
    open(&mut rig, 0);
    assert_eq!(rig.backend.subagent_reads(), 1);
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
    assert_eq!(card(&mut rig, 0, |_, run| run.earlier()), (0, 4), "four were not kept");
    assert_eq!(facts(&mut rig, 0), "9 tools \u{b7} 3.0s");
    // Left and opened: read once.
    rig.click("subagent-back");
    open(&mut rig, 0);
    assert_eq!(rig.backend.subagent_reads(), 1);
    open(&mut rig, 1);
    assert!(facts(&mut rig, 1).starts_with("Failed"));
    assert!(there(&mut rig, "subagent-summary"));
    // One of a thread from before the logs: what the call's result names.
    open(&mut rig, 2);
    assert_eq!(card(&mut rig, 2, |_, run| run.known()), Known::Nothing);
    assert!(there(&mut rig, "subagent-summary"));
    assert_eq!(shows(&mut rig, "subagent-meta").as_deref(), Some("1 tool"));
}

/// Each thread is where it was left: one on a subagent, one on its list, one on the files.
#[core::prelude::v1::test]
fn a_thread_that_was_left_shows_the_same_again() {
    let mut rig = both("other", Vec::new());
    let two = || Some(json!([
        {"task_index": 0, "status": "completed", "summary": "found"},
        {"task_index": 1, "status": "completed", "summary": "found too"},
    ]));
    rig.backend.set_history("s", stored(&["one", "two"], two()));
    rig.backend.set_history("t", stored(&["three", "four"], two()));
    reopen(&mut rig);
    open(&mut rig, 1);
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("two"));
    // Another thread with subagents: its panel stays on the tab it was on, Diff.
    go_to(&mut rig, "t");
    assert_eq!(active(&mut rig), Tab::Diff);
    rig.click("panel-tab-subagents");
    assert!(there(&mut rig, "subagents-list"));
    // One without any has no such tab.
    go_to(&mut rig, "other");
    assert_eq!(active(&mut rig), Tab::Diff);
    assert!(!there(&mut rig, "panel-tab-subagents"));
    go_to(&mut rig, "s");
    assert_eq!(active(&mut rig), Tab::Subagents);
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("two"));
    go_to(&mut rig, "t");
    assert!(there(&mut rig, "subagents-list"));
    // Read again in its place, the open one stays.
    open(&mut rig, 0);
    rig.model(|m, cx| m.restart(cx));
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("three"));
    // Its turn is gone when the thread is opened again: back on nothing.
    go_to(&mut rig, "other");
    rig.backend.set_history("t", Vec::new());
    go_to(&mut rig, "t");
    assert_eq!(active(&mut rig), Tab::Diff);
    assert!(!there(&mut rig, "panel-tab-subagents"));
}

/// A subagent far up the thread is in the list before its page is loaded, and opens from there.
#[core::prelude::v1::test]
fn the_list_has_those_of_pages_that_are_not_loaded() {
    let mut rig = both("other", Vec::new());
    let mut items = stored(&["one"], Some(json!([
        {"task_index": 0, "status": "completed", "summary": "found"},
    ])));
    items.extend(fixture::long_history(PAGE * 3));
    rig.backend.set_history("s", items);
    rig.backend.set_subagent_log(kept(0, SubagentState::Completed, "found"));
    reopen(&mut rig);
    assert!(rig.read(|m, _| m.has_older()));
    rig.click("panel-tab-subagents");
    rig.click("subagent-row:0");
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
    // Its page is loaded: its line is the same subagent's.
    let shown = id(&mut rig, 0);
    for _ in 0..12 {
        rig.model(|m, cx| m.load_older(cx));
    }
    assert!(!rig.read(|m, _| m.has_older()));
    let call = rig.read(|m, _| m.subagents().of_entry(delegation(m).key).map(|call| call.id));
    assert_eq!(call, Some(shown.call));
    assert_eq!(rig.read(|m, _| (m.subagents().len(), m.subagents().open())), (1, Some(shown)));
}

/// The parent's turn was stopped: its call has no result, the logs say what became of each.
#[core::prelude::v1::test]
fn a_call_without_a_result_takes_its_subagents_ends_from_their_logs() {
    let mut rig = both("other", Vec::new());
    rig.backend.set_history("s", stored(&["one", "two", "three"], None));
    rig.backend.set_subagent_log(kept(0, SubagentState::Completed, "found"));
    rig.backend.set_subagent_log(kept(1, SubagentState::Interrupted, ""));
    reopen(&mut rig);
    let ends: Vec<_> = (0..3)
        .map(|i| card(&mut rig, i, |task, _| (task.status, task.stopped)))
        .collect();
    assert_eq!(ends, [(Status::Done, false), (Status::Failed, true), (Status::Failed, true)]);
    assert_eq!(facts(&mut rig, 0), "9 tools \u{b7} 3.0s");
}

#[core::prelude::v1::test]
fn a_thread_opened_in_the_middle_joins_its_subagents() {
    let mut rig = both("other", Vec::new());
    rig.backend.set_history("s", stored(&["one"], None));
    let running = SubagentLog {
        state: SubagentState::Running,
        ended_ms: None,
        first: 0,
        ..kept(0, SubagentState::Completed, "")
    };
    rig.backend.set_subagent_log(running);
    rig.backend.update_controls("s", |c| c.running = true);
    reopen(&mut rig);
    let head = card(&mut rig, 0, |task, _| (task.status, task.id.clone(), task.started_ms));
    assert_eq!(head, (Status::Running, Some("sa-0".into()), Some(NOW_MS)));
    open(&mut rig, 0);
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
    // What the log had already, then what is new.
    rig.emit(steps(0, 5, vec![(1, more(" twice"))]));
    rig.emit(steps(0, 6, vec![(1, more(" and more"))]));
    assert_eq!(texts(&mut rig, 0), ["What it wrote and more"]);
    rig.click("subagent-stop");
    assert_eq!(rig.backend.composer_ops().len(), 1);
    rig.emit(complete(0, "completed", "found"));
    assert_eq!(
        card(&mut rig, 0, |task, run| (task.status, run.log.state)),
        (Status::Done, SubagentState::Completed)
    );
}

// --- a message ----------------------------------------------------------------------------------

fn write(rig: &mut Both, text: &str) {
    let input = card(rig, 0, |_, run| run.message.as_ref().expect("the field").input.clone());
    let text = text.to_string();
    rig.with_window(|window, cx| input.update(cx, |i, cx| i.set_value(&text, window, cx)));
}

fn key(rig: &mut Both, key: &'static str) {
    let key = gpui_kit::Keystroke::parse(key).unwrap();
    rig.with_window(|window, cx| {
        window.dispatch_keystroke(key, cx);
    });
}

fn field(rig: &mut Both) -> Option<String> {
    let input = card(rig, 0, |_, run| run.message.as_ref().map(|field| field.input.clone()))?;
    Some(rig.read(|_, cx| input.read(cx).value().to_string()))
}

#[core::prelude::v1::test]
fn a_message_reaches_the_subagent_and_waits_until_it_is_read() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.click("subagent-message");
    rig.layout().check().inside("subagent-field", "subagent-foot").assert();
    key(&mut rig, "enter");
    assert!(rig.backend.composer_ops().is_empty(), "nothing to send");
    write(&mut rig, "look in src");
    key(&mut rig, "enter");
    let sent = ComposerOp::MessageSubagent {
        session: "s".into(),
        id: "sa-0".into(),
        text: "look in src".into(),
    };
    assert_eq!(rig.backend.composer_ops(), [sent]);
    assert_eq!(field(&mut rig).as_deref(), Some(""));
    assert!(there(&mut rig, "subagent-sent:0"), "on its way");
    let read = Change::Open(Step::Said { text: "look in src".into() });
    rig.emit(steps(0, 1, vec![(0, read)]));
    let said = card(&mut rig, 0, |_, run| {
        (run.sent.len(), matches!(run.rows[0].kind, ChildKind::Said(_)))
    });
    assert_eq!(said, (0, true));
    assert!(!there(&mut rig, "subagent-sent:0"), "it is in the timeline now");
    key(&mut rig, "escape");
    assert_eq!(field(&mut rig), None);
}

/// What stands in the empty field is whole at the panel's narrowest.
#[core::prelude::v1::test]
fn the_message_fields_hint_fits_the_narrowest_panel() {
    let narrow = crate::ui_state::right_panel::MIN;
    let mut rig = beside(rig("s", Some(Vec::new()), PAGE), narrow);
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.click("subagent-message");
    let field = rig.layout().bounds("subagent-field").size.width;
    let mut hint = px(0.);
    rig.with_window(|window, _| {
        let run = window.text_style().to_run(MESSAGE_HINT.len());
        let text = window.text_system().clone();
        hint = text.shape_line(MESSAGE_HINT.into(), px(14.), &[run], None).width;
    });
    // The border and the room Kit keeps left and right of the text.
    assert!(hint + px(18.) <= field, "{hint:?} in {field:?}");
}

/// It ended first: the text is not lost, and the panel says it was not sent.
#[core::prelude::v1::test]
fn a_message_that_was_not_taken_is_back_in_the_field() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.click("subagent-message");
    write(&mut rig, "look in src");
    rig.backend.fail_with(Some("it has ended"));
    rig.click("subagent-send");
    assert_eq!(field(&mut rig).as_deref(), Some("look in src"));
    assert!(card(&mut rig, 0, |_, run| run.sent.is_empty()));
    assert!(there(&mut rig, "subagent-not-taken"));
    // Its end does not take the text away.
    rig.emit(complete(0, "completed", "done"));
    assert!(there(&mut rig, "subagent-field"));
    assert_eq!(field(&mut rig).as_deref(), Some("look in src"));
    key(&mut rig, "escape");
    assert!(!there(&mut rig, "subagent-foot"));
}

// --- a subagent that waits for the user (CP11.22) -----------------------------------------------

fn asks(index: usize, id: &str) -> CoreEvent {
    CoreEvent::ApprovalRequested {
        session_id: "s".into(),
        prompt_id: id.into(),
        command: "rm -rf build".into(),
        description: "recursive delete".into(),
        choices: vec!["once", "deny"],
        asker: Some(athena_core::Asker {
            id: format!("sa-{index}"),
            call: Some("d".into()),
            index,
            of: 2,
            title: "g".into(),
            background: false,
        }),
    }
}

fn answered(id: &str) -> CoreEvent {
    CoreEvent::Settled {
        session_id: "s".into(),
        prompt_id: id.into(),
        kind: athena_core::QuestionKind::Approval,
    }
}

/// Its line, its row and the panel say so for as long as something of its own waits; in the panel a
/// click on that asks for its own oldest request.
#[core::prelude::v1::test]
fn one_that_asks_says_waiting_for_you_and_leads_to_its_request() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    let shown = Rc::new(std::cell::RefCell::new(Vec::new()));
    let (sink, model) = (shown.clone(), rig.model.clone());
    rig.cx.update(|cx| {
        cx.subscribe(&model, move |_, event: &ThreadEvent, _| {
            if let ThreadEvent::ShowAsk(id) = event {
                sink.borrow_mut().push(id.clone());
            }
        })
        .detach();
    });
    let waits = |rig: &mut Both| {
        [0, 1].map(|i| says(rig, "subtask-preview", i).as_deref() == Some("Waiting for you"))
    };
    assert_eq!(waits(&mut rig), [false, false]);
    rig.emit(asks(1, "p1"));
    rig.emit(asks(1, "p2"));
    assert_eq!(waits(&mut rig), [false, true]);
    open(&mut rig, 1);
    assert!(shows(&mut rig, "subagent-state").unwrap().starts_with("Waiting for you"));
    rig.layout().check().inside("subagent-asks", "subagent-foot").assert();
    rig.click("subagent-asks");
    assert_eq!(*shown.borrow(), ["p1"]);
    rig.emit(asks(0, "p0"));
    open(&mut rig, 0);
    rig.click("subagent-asks");
    assert_eq!(*shown.borrow(), ["p1", "p0"]);
    // One is answered, the other still waits.
    rig.emit(answered("p1"));
    assert_eq!(waits(&mut rig), [true, true]);
    rig.emit(answered("p2"));
    assert_eq!(waits(&mut rig), [true, false]);
    // The subagent was stopped while it waited.
    rig.emit(answered("p0"));
    rig.emit(complete(0, "interrupted", ""));
    assert_eq!(waits(&mut rig), [false, false]);
    assert!(!there(&mut rig, "subagent-asks"));
}

/// The thread is opened while a subagent waits: its line says so from the start.
#[core::prelude::v1::test]
fn a_thread_opened_while_a_subagent_waits_says_so() {
    let mut rig = empty();
    let CoreEvent::ApprovalRequested { asker, .. } = asks(0, "p0") else {
        unreachable!()
    };
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| m.wait_on(vec![("p0".into(), asker)], cx));
    });
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    assert_eq!(says(&mut rig, "subtask-preview", 0).as_deref(), Some("Waiting for you"));
    assert_eq!(says(&mut rig, "subtask-preview", 1), None);
}

/// "Copy all" of a line gives everything the panel would show.
#[core::prelude::v1::test]
fn a_right_click_on_a_line_copies_all_of_the_subagent() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, said("alpha")), (1, command("t", Some("built")))]));
    rig.emit(complete(0, "completed", "beta it is"));
    let id = id(&mut rig, 0);
    let text = rig.read(|m, _| m.subtask_text(id)).expect("its text");
    for part in ["one", "alpha", "built", "beta it is"] {
        assert!(text.contains(part), "{part}: {text}");
    }
}
