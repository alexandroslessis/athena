//! The Subagents tab's stories (CP12.1), the right panel as the app draws it, over the threads of
//! the conversation's own subagent stories (`thread.rs`): `panel-subagents`, the list with three at
//! work, with two that wait for the user, with one each way a subagent can end, and with the pointer
//! on a row (its Stop) and the keyboard on the Stop of another; `panel-subagent`, one of them in its
//! place, in every state, with its composer (CP12.2), what it asks, going on after its end (`again`),
//! a message to it that was refused, and the bar of one that cannot go on (`earlier`, `old`; CP12.3);
//! and `panel-subagents-narrow`, both at the panel's narrowest. References: `subagents-*.png`.

use std::sync::Arc;

use athena_core::CoreEvent;
use athena_core::delegation::{Change, Step, SubagentLog, SubagentState, SubagentSteps};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px,
};
use serde_json::json;

use super::thread::{subagent_call, subagent_event, subagent_steps_from, subagents_model};
use super::{Interaction, State, Story, Themes};
use crate::{
    design::{Panel, panel::Edge},
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    panel::{RightPanel, Tab},
    thread::{OpenSubagent, ThreadModel, data::HistoryItem, delegations::ChildId},
    ui_state,
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const WIDTH: f32 = 420.;
const HEIGHT: f32 = 520.;
/// Why the core does not take a message, in its longest words.
const NO_FOLDER: &str =
    "Its folder is no longer there:\nC:/Users/me/repos/parser/.worktrees/frames";
/// The row under the pointer in the `hover` state.
pub const ROW_HOVERED: &str = "subagent-row:1";
/// The Stop that has the keyboard in the `keyboard` state.
pub const STOP_FOCUSED: &str = "subagent-row-stop:1";

/// A thread from before the logs: what the call's result names is all there is.
fn old_history() -> Vec<HistoryItem> {
    let result = json!({"results": [{
        "task_index": 0, "status": "completed", "duration_seconds": 41.3,
        "summary": "It is `frame()` in **src/parse.rs**: it gives up when the buffer ends inside a frame.",
        "model": "kimi-k2.5",
        "tool_trace": [
            {"tool": "search_files", "status": "ok"},
            {"tool": "read_file", "status": "ok"},
            {"tool": "terminal", "status": "error"},
        ],
    }]});
    vec![HistoryItem::Tool {
        id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"goal": "Find where the parser reads a frame"}),
        result: Some(result.to_string()),
        is_error: false,
        at_ms: NOW_MS - 3_600_000,
    }]
}

/// The log of a subagent that ended before its conversation was kept (CP12.3).
fn earlier_log() -> SubagentLog {
    let mut log = SubagentLog {
        call: "d".into(),
        id: "sa-0".into(),
        goal: "Find where the parser reads a frame".into(),
        model: "kimi-k2.5".into(),
        effort: Some("high".into()),
        started_ms: (NOW_MS - 3_641_000) as u64,
        steps: [Step::Text {
            text: "It is `frame()` in **src/parse.rs**: it gives up when the buffer ends inside a frame."
                .into(),
        }]
        .into(),
        ..SubagentLog::default()
    };
    log.finish(SubagentState::Completed, String::new(), (NOW_MS - 3_600_000) as u64);
    log
}

/// The subagent `id`, the thread's second, had failed; the user wrote to it, and it goes on.
fn goes_on(model: &mut ThreadModel, id: ChildId, cx: &mut Context<ThreadModel>) {
    let Some(log) = model.subagents().get(id).map(|child| child.run.log.clone()) else {
        return;
    };
    let at_ms = NOW_MS - 6_000;
    let next = log.next();
    let said = "The model is there again. Go on, and only run the parser's tests.";
    let steps = SubagentSteps {
        call: log.call.clone(),
        index: log.index,
        id: log.id.clone(),
        seq: log.seq + 1,
        changes: vec![
            (0, Change::Again(at_ms as u64)),
            (next, Change::Open(Step::Note { text: format!("Failed: {}", log.summary) })),
            (next + 1, Change::Open(Step::Said { text: said.into(), starts: true })),
            (next + 2, Change::Open(Step::Text { text: "Only those of the parser, then.".into() })),
        ],
    };
    let start = subagent_event("subagent.start", log.index, json!({"run": 2, "background": true}));
    model.on_event_at(&start, at_ms, cx);
    let steps = CoreEvent::SubagentSteps { session_id: "rec".into(), steps: Arc::new(steps) };
    model.on_event_at(&steps, at_ms, cx);
}

/// The subagent of the thread "one", as it asks.
fn asker() -> athena_core::Asker {
    athena_core::Asker {
        id: "sa-0".into(),
        call: Some("d".into()),
        index: 0,
        of: 1,
        title: "Read the parser".into(),
        background: false,
    }
}

/// The panel of story state `name`: which thread it is over, and which subagent is shown.
fn make(name: &str, window: &mut Window, cx: &mut App) -> Entity<RightPanel> {
    let (thread, shown) = match name {
        "live" | "hover" | "keyboard" => ("live", None),
        "waiting" => ("waiting", None),
        "ended" => ("ended", None),
        "running" | "task" => ("live", Some(1)),
        "started" => ("live", Some(2)),
        "asking" | "redirect" => ("waiting", Some(1)),
        "question" | "edit" => ("one", Some(0)),
        "done" => ("ended", Some(0)),
        "failed" | "again" | "refused" => ("ended", Some(1)),
        "stopped" | "sent" => ("ended", Some(2)),
        "message" => ("one", Some(0)),
        "earlier" => ("earlier", Some(0)),
        _ => ("old", Some(0)),
    };
    let backend = FixtureBackend::new(fixture::snapshot());
    let stored = matches!(thread, "old" | "earlier");
    backend.set_history("rec", if stored { old_history() } else { Vec::new() });
    if thread == "earlier" {
        backend.set_subagent_log(earlier_log());
    }
    let model = cx.new(|cx| match thread {
        _ if stored => ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS),
        thread => subagents_model(thread, backend, cx),
    });
    let first = model.read(cx).subagents().newest().map(|(id, ..)| id).nth(shown.unwrap_or(0));
    if let Some(id) = first {
        model.update(cx, |model, cx| match name {
            "task" => model.toggle_task(id, cx),
            "message" => {
                let read = Step::Said { text: "Look at who calls it too".into(), starts: false };
                model.on_event_at(&subagent_steps_from(4, 0, 2, vec![read]), NOW_MS, cx);
                model.message_sent(id, "And in src/net, where the socket is read", cx);
            }
            "again" => goes_on(model, id, cx),
            "sent" => model.message_sent(id, "Go on, and list the breaking ones first", cx),
            "question" => {
                let question = CoreEvent::ClarifyRequested {
                    session_id: "rec".into(),
                    prompt_id: "q".into(),
                    question: "The tests expect two frames here. Which one is right?".into(),
                    choices: vec![
                        "The tests: the parser drops the second".into(),
                        "The parser: the tests are out of date".into(),
                    ],
                    multi_select: false,
                    asker: Some(asker()),
                };
                model.on_event_at(&question, NOW_MS, cx);
            }
            "edit" => {
                let write = subagent_call(
                    "w",
                    "write_file",
                    json!({"path": "src/net/reader.rs",
                        "content": "pub fn read(from: &mut Socket) -> Frame {\n    frame(from)\n}\n"}),
                    None,
                );
                model.on_event_at(&subagent_steps_from(4, 0, 2, vec![write]), NOW_MS, cx);
                let approval = CoreEvent::ApprovalRequested {
                    session_id: "rec".into(),
                    prompt_id: "e".into(),
                    command: "write_file src/net/reader.rs".into(),
                    description: "edit a file".into(),
                    choices: vec!["once", "session", "always", "deny"],
                    asker: Some(asker()),
                };
                model.on_event_at(&approval, NOW_MS, cx);
            }
            _ => {}
        });
    }
    let snapshot = fixture::snapshot();
    let app_backend = FixtureBackend::new(snapshot.clone());
    let app = cx.new(|cx| {
        AppModel::with_snapshot(app_backend as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    cx.new(|cx| {
        let mut panel = RightPanel::new(app, window, cx);
        panel.set_thread(Some(model), cx);
        panel.set_visible(true, cx);
        match shown {
            Some(index) => {
                let open = OpenSubagent {
                    call: "d".into(),
                    index,
                    delegation: None,
                };
                panel.open_subagent(&open, cx);
                let draft = match name {
                    "redirect" => Some("Do not run them all: only the ones of the parser"),
                    "refused" => Some("Try again, and look at who calls frame() too"),
                    _ => None,
                };
                if let (Some(id), Some(draft)) = (first, draft) {
                    panel.subagents().clone().update(cx, |tab, cx| {
                        tab.keep_draft(id, draft, cx);
                        if name == "refused" {
                            tab.show_refusal(id, draft, NO_FOLDER, window, cx);
                        }
                    });
                }
            }
            None => panel.show_tab(Tab::Subagents, cx),
        }
        panel
    })
}

fn framed(name: &'static str, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let panel = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("panel-subagents-story-{name}-{width}").into()),
        cx,
        |window, cx| make(name, window, cx),
    );
    div()
        .id("panel-frame")
        .w(px(width))
        .h(px(HEIGHT))
        .child(
            Panel::pane("right-panel", Edge::Left)
                .size_full()
                .child(panel.read(cx).clone()),
        )
        .probe()
        .into_any_element()
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    framed(state.name, WIDTH, window, cx)
}

fn narrow_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    framed(state.name, ui_state::right_panel::MIN, window, cx)
}

pub static PANEL_SUBAGENTS: Story = Story {
    name: "panel-subagents",
    title: "Right panel: the subagents",
    size: (WIDTH + 40., HEIGHT + 40.),
    themes: Themes::T3,
    states: &[
        at_rest("live"),
        at_rest("waiting"),
        at_rest("ended"),
        State {
            name: "hover",
            interaction: Interaction::Hover(ROW_HOVERED),
        },
        State {
            name: "keyboard",
            interaction: Interaction::Focus(STOP_FOCUSED),
        },
    ],
    render: cell,
};

pub static PANEL_SUBAGENT: Story = Story {
    name: "panel-subagent",
    title: "Right panel: one subagent",
    size: (WIDTH + 40., HEIGHT + 40.),
    themes: Themes::T3,
    states: &[
        at_rest("running"),
        at_rest("task"),
        at_rest("started"),
        at_rest("asking"),
        at_rest("redirect"),
        at_rest("question"),
        at_rest("edit"),
        at_rest("message"),
        at_rest("sent"),
        at_rest("again"),
        at_rest("refused"),
        at_rest("done"),
        at_rest("failed"),
        at_rest("stopped"),
        at_rest("earlier"),
        at_rest("old"),
    ],
    render: cell,
};

pub static PANEL_SUBAGENTS_NARROW: Story = Story {
    name: "panel-subagents-narrow",
    title: "Right panel: the subagents at its narrowest",
    size: (ui_state::right_panel::MIN + 40., HEIGHT + 40.),
    themes: Themes::T3,
    states: &[
        at_rest("waiting"),
        at_rest("ended"),
        at_rest("asking"),
        at_rest("question"),
        at_rest("edit"),
        at_rest("failed"),
        at_rest("refused"),
        at_rest("earlier"),
        at_rest("message"),
    ],
    render: narrow_cell,
};
