//! Stories of the thread view (CP4.1; CP8.4: the fold, Retry and the navigator, `thread-timeline`
//! and `thread-navigator`): each message kind over fixture histories, and the
//! recorded turn (`crates/native/fixtures/thread-session.json`, made by a real core) replayed
//! whole, cut off mid-stream, ending in an error, and a long thread scrolled up (the "Scroll
//! to end" button). `thread-edge` (CP11.10): every kind of row on one left edge, with the notice
//! about untrusted content closed and open. `thread-retry` (CP11.14): a failed request that is tried
//! again. `thread-edit` (CP11.17): a sent message as its editor. `thread-subagents` (CP11.21): the
//! lines of a delegation (CP12.1; the right panel's are in `panel_subagents.rs`).
//! `thread-background-told` (CP11.25): background subagents, and the agent told of their end. t3code's
//! two themes; the references are named in `thread/view.rs` and
//! `thread/markdown.rs` (`app-thread-dark.png`, `app-codeblock_closeup-dark.png`).
//!
//! The views live in the story window's element state (`use_keyed_state`), so the history read
//! and the parses survive the frames the harness draws.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px,
};

use athena_core::delegation::{
    BackgroundChild, Change, ProcessSnapshot, ProcessState, Step, SubagentLog, SubagentState,
    SubagentSteps, ToolStep,
};
use athena_core::{CoreEvent, EditEffects, RetryEvent, StayingFile, WhyStays, wake::Rest};
use athena_tools::background_results::{FinishedJob, JobEnd, JobKind};
use serde_json::json;

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    theme::DesignTheme as _,
    model::{
        FixtureBackend,
        fixture::{self, NOW_MS},
    },
    thread::{
        ThreadModel, ThreadView,
        data::HistoryItem,
        model::{RowKind, ThreadPhase},
        recording::{Recorded, Recording},
    },
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const MESSAGE_STATES: [State; 4] = [
    at_rest("reply"),
    at_rest("reasoning-open"),
    at_rest("attachments-code"),
    at_rest("rich"),
];

const LIVE_STATES: [State; 4] = [
    at_rest("recorded"),
    at_rest("streaming"),
    at_rest("error"),
    at_rest("scrolled-up"),
];

/// What the provider of `thread-live`'s failed turn says.
const RATE_LIMITED: &str = "Rate limit exceeded: 429 Too Many Requests, please try again in 20s";

/// The thread view of `session` over the fixture histories, in a 720 x 560 frame.
fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("thread-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            backend.set_history("long", fixture::long_history(200));
            let session = match name {
                "reply" | "reasoning-open" => "t1",
                "attachments-code" => "t2",
                "rich" => "t4",
                "scrolled-up" => "long",
                _ => "rec",
            };
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new(session, Arc::clone(&backend) as _, cx).with_clock(|| NOW_MS);
                if name == "reasoning-open" {
                    model = model.with_reasoning_open();
                }
                let recording = Recording::fixture();
                match name {
                    "recorded" => model.replay(&recording, cx),
                    // Cut after the code block's first chunk: the fence is still open.
                    "streaming" => model.replay(&recording.truncated(13), cx),
                    "error" => {
                        let mut failed = recording.truncated(7);
                        failed
                            .events
                            .push(crate::thread::recording::Recorded::TurnEnded {
                                outcome: "error".into(),
                                error: Some(RATE_LIMITED.into()),
                                text: String::new(),
                                user_row: Some(1),
                                last_row: None,
                                // As the core sends a provider's error.
                                failure: Some((
                                    athena_llm::conversation::message::MessageErrorKind::RateLimit,
                                    RATE_LIMITED.into(),
                                )),
                            });
                        model.replay(&failed, cx);
                    }
                    _ => {}
                }
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    if name == "scrolled-up" {
        // Once the history is in, scroll up once (a person's wheel; the button shows).
        let done = window.use_keyed_state("thread-story-scrolled", cx, |_, _| false);
        let model = view.read(cx).model().clone();
        if !*done.read(cx) && !model.read(cx).rows().is_empty() {
            done.update(cx, |d, _| *d = true);
            let scroller = model.read(cx).scroller().clone();
            scroller.update(cx, |s, cx| {
                s.scroll_to_item(40, cx);
            });
        }
    }
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(560.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// Each message kind: a reply with its reasoning closed and open, a user message with images and
/// a code reply, the rich reply (alerts, a wide table, file links, code, a tool line, a failed
/// turn).
pub static THREAD: Story = Story {
    name: "thread",
    title: "Thread: messages",
    size: (760., 600.),
    themes: Themes::T3AndDelta,
    states: &MESSAGE_STATES,
    render: cell,
};

/// The recorded turn replayed: whole, mid-stream, ending in an error; a long thread scrolled up.
pub static THREAD_LIVE: Story = Story {
    name: "thread-live",
    title: "Thread: live turn",
    size: (760., 600.),
    themes: Themes::T3,
    states: &LIVE_STATES,
    render: cell,
};

// --- fold, retry, navigator (CP8.4) -------------------------------------------------------------


/// Two turns, the first with a long prompt.
fn fold_history() -> Vec<crate::thread::data::HistoryItem> {
    use crate::thread::data::HistoryItem;
    vec![
        HistoryItem::User {
            text: fixture::long_prompt(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 120_000,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Assistant {
            text: "Done: the timeline keeps its place.".into(),
            at_ms: NOW_MS - 110_000,
        },
        HistoryItem::User {
            text: "And the navigator?".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 60_000,
            row: Some(3),
            skills: Vec::new(),
        },
        HistoryItem::Assistant {
            text: "It is at the left of the thread.".into(),
            at_ms: NOW_MS - 50_000,
        },
    ]
}

const TURN_STATES: [State; 3] = [
    // A stopped turn keeps its Retry in sight; the other's actions are not there at rest.
    at_rest("rest"),
    // The pointer on the first reply: its actions and time under it, where nothing moves.
    State {
        name: "hover",
        interaction: Interaction::Hover("assistant:2"),
    },
    // A thread whose history takes long to read.
    at_rest("loading"),
];

/// Two turns: one that ended, one that was stopped.
fn turn_history() -> Vec<crate::thread::data::HistoryItem> {
    use crate::thread::data::HistoryItem;
    let user = |text: &str, ago: i64, row: usize| HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - ago,
        row: Some(row),
        skills: Vec::new(),
    };
    let reply = |text: &str, ago: i64| HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS - ago,
    };
    let footer = |row: usize, broken: bool| HistoryItem::TurnFooter {
        files: Vec::new(),
        user_row: Some(row),
        last_row: Some(row + 1),
        broken,
    };
    vec![
        user("Where does the parser read a frame?", 120_000, 1),
        reply("In `frame()` in src/parse.rs.", 110_000),
        footer(1, false),
        user("Add a test for a short frame.", 60_000, 3),
        reply("I started on the test.", 50_000),
        footer(3, true),
    ]
}

fn turn_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    if state.name == "loading" {
        let palette = cx.design_theme().palette;
        return div()
            .id("thread-frame")
            .relative()
            .w(px(560.))
            .h(px(360.))
            .child(crate::thread::view::reading_line(&palette))
            .probe()
            .into_any_element();
    }
    let view = window.use_keyed_state("turn-story", cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::snapshot());
        backend.set_history("turns", turn_history());
        let model = cx.new(|cx| {
            ThreadModel::new("turns", Arc::clone(&backend) as _, cx).with_clock(|| NOW_MS)
        });
        ThreadView::new(model, None, window, cx)
    });
    div()
        .id("thread-frame")
        .w(px(560.))
        .h(px(360.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// The actions under an answer (CP12.8).
pub static THREAD_TURN: Story = Story {
    name: "thread-turn",
    title: "Thread: under an answer",
    size: (600., 400.),
    themes: Themes::T3,
    states: &TURN_STATES,
    render: turn_cell,
};

const TIMELINE_STATES: [State; 4] = [
    at_rest("folded"),
    at_rest("expanded"),
    // The second prompt hovered: its time, Retry and copy (row keys are the history's order).
    State {
        name: "retry-hover",
        interaction: Interaction::Hover("user:3"),
    },
    at_rest("retry-ask"),
];

const NAVIGATOR_STATES: [State; 2] = [
    at_rest("rest"),
    State {
        name: "hover",
        interaction: Interaction::Hover("navigator"),
    },
];

/// The fold, Retry and the navigator: what each state does once the history is in.
fn timeline_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let wide = matches!(name, "rest" | "hover");
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("timeline-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("fold", fold_history());
            backend.set_history("long", fixture::long_history(40));
            let session = if wide { "long" } else { "fold" };
            let model = cx.new(|cx| {
                ThreadModel::new(session, Arc::clone(&backend) as _, cx).with_clock(|| NOW_MS)
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    let done = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("timeline-story-done-{name}").into()),
        cx,
        |_, _| false,
    );
    let model = view.read(cx).model().clone();
    if !*done.read(cx) && !model.read(cx).rows().is_empty() {
        done.update(cx, |d, _| *d = true);
        let first = model.read(cx).rows()[0].key;
        model.update(cx, |m, cx| match name {
            "expanded" => m.toggle_fold(first, cx),
            "retry-ask" => m.retry_prompt(first, cx),
            "rest" | "hover" => {
                let scroller = m.scroller().clone();
                scroller.update(cx, |s, cx| {
                    s.scroll_to_item(14, cx);
                });
            }
            _ => {}
        });
    }
    // The navigator in a maximised window with the right panel open: its card lies over part of the
    // text column, as t3code's does (the user's decision, 2026-12-02; it was 1480 px wide so the
    // card fitted the gutter).
    let (w, h) = if wide { (1100., 560.) } else { (720., 640.) };
    div()
        .id("thread-frame")
        .w(px(w))
        .h(px(h))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// A long prompt folded and opened, a prompt's hover actions with Retry, Retry's confirmation.
pub static THREAD_TIMELINE: Story = Story {
    name: "thread-timeline",
    title: "Thread: fold and retry",
    size: (760., 680.),
    themes: Themes::T3,
    states: &TIMELINE_STATES,
    render: timeline_cell,
};

/// The message navigator at the left of a wide thread: at rest, and hovered with its card.
pub static THREAD_NAVIGATOR: Story = Story {
    name: "thread-navigator",
    title: "Thread: message navigator",
    size: (1520., 600.),
    themes: Themes::T3,
    states: &NAVIGATOR_STATES,
    render: timeline_cell,
};

// --- skills in a sent message (CP11.11) ---------------------------------------------------------

/// The pointer is on the first message's first chip in `hover`.
const SKILL_STATES: [State; 2] = [
    at_rest("chips"),
    State {
        name: "hover",
        interaction: Interaction::Hover("sent-skill:4"),
    },
];

fn skills_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("skills-story-{name}").into()),
        cx,
        |window, cx| {
            use crate::thread::data::HistoryItem;
            let user = |text: &str, skills: &[&str], row: usize| HistoryItem::User {
                text: text.into(),
                images: Vec::new(),
                files: Vec::new(),
                at_ms: NOW_MS - 60_000,
                row: Some(row),
                skills: skills.iter().map(|s| s.to_string()).collect(),
            };
            let reply = |text: &str| HistoryItem::Assistant {
                text: text.into(),
                at_ms: NOW_MS - 50_000,
            };
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history(
                "skills",
                vec![
                    user(
                        "Run /lint on the parser, then /release-notes for what changed.\nThe log \
                         says /tmp is full: leave it.",
                        &["lint", "release-notes"],
                        1,
                    ),
                    reply("The linters pass, and the notes are in `CHANGELOG.md`."),
                    user("/deploy-checklist for v0.5.9", &["deploy-checklist"], 3),
                    reply("Every step of the checklist passes."),
                ],
            );
            let model = cx.new(|cx| {
                ThreadModel::new("skills", backend as _, cx).with_clock(|| NOW_MS)
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(360.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// Two messages whose skills are chips, among a plain `/name`; the pointer on a chip.
pub static THREAD_SKILLS: Story = Story {
    name: "thread-skills",
    title: "Thread: skills in a message",
    size: (760., 400.),
    themes: Themes::T3,
    states: &SKILL_STATES,
    render: skills_cell,
};

// --- a sent message edited in place (CP11.17) ---------------------------------------------------

const EDIT_STATES: [State; 6] = [
    at_rest("focused"),
    // The keyboard is elsewhere: the edit stays open.
    at_rest("unfocused"),
    at_rest("attachments"),
    // A skill, a file and a folder named in the message.
    at_rest("chips"),
    // What would stay as it is, asked about first.
    at_rest("question"),
    // The `/` menu, over the rows beside it.
    at_rest("menu"),
];

/// What the question of the `question` state names.
pub(super) fn edit_effects() -> EditEffects {
    let staying = |path: &str, why| StayingFile {
        path: path.into(),
        why,
    };
    EditEffects {
        staying: vec![
            staying("src/parser.rs", WhyStays::ChangedSince),
            staying("src/lexer.rs", WhyStays::WithTheOthers),
        ],
        commands: vec!["cargo test -p parser".into(), "cargo fmt".into()],
        memory: 1,
        ..EditEffects::default()
    }
}

fn edit_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("edit-story-{name}").into()),
        cx,
        |window, cx| {
            use crate::thread::data::{FileChip, HistoryItem};
            let user = |text: &str, row: usize| HistoryItem::User {
                text: text.into(),
                images: Vec::new(),
                files: Vec::new(),
                at_ms: NOW_MS - 60_000,
                row: Some(row),
                skills: Vec::new(),
            };
            let reply = |text: &str| HistoryItem::Assistant {
                text: text.into(),
                at_ms: NOW_MS - 50_000,
            };
            let edited = "Make the parser accept trailing commas in lists and in calls, and add a \
                          test for each.";
            let edited = match name {
                "attachments" => HistoryItem::User {
                    text: edited.into(),
                    images: fixture::images(),
                    files: vec![FileChip {
                        name: "grammar.md".into(),
                        size: Some(4_200),
                    }],
                    at_ms: NOW_MS - 60_000,
                    row: Some(3),
                    skills: Vec::new(),
                },
                "chips" => HistoryItem::User {
                    text: "Make @file:src/parser.rs accept trailing commas, run /lint on it, and \
                           add a test for each to @folder:tests/ please."
                        .into(),
                    images: Vec::new(),
                    files: Vec::new(),
                    at_ms: NOW_MS - 60_000,
                    row: Some(3),
                    skills: vec!["lint".into()],
                },
                _ => user(edited, 3),
            };
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history(
                "edit",
                vec![
                    user("What does the parser do with a trailing comma?", 1),
                    reply("It stops with `expected an expression`."),
                    edited,
                    reply("Done: `parse_list` and `parse_call` take one, with a test for each."),
                    user("Now the same for tuples", 5),
                    reply("Tuples take one too."),
                ],
            );
            let model =
                cx.new(|cx| ThreadModel::new("edit", backend as _, cx).with_clock(|| NOW_MS));
            ThreadView::new(model, None, window, cx)
        },
    );
    // First the history is read, then the message opens, then its editor is there. Each step is
    // made after the frame: what a model says while its window is drawn reaches no observer.
    let step = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("edit-story-step-{name}").into()),
        cx,
        |_, _| 0,
    );
    let model = view.read(cx).model().clone();
    match *step.read(cx) {
        0 if !model.read(cx).rows().is_empty() => {
            step.update(cx, |s, _| *s = 1);
            let key = model.read(cx).rows()[2].key;
            cx.defer(move |cx| model.update(cx, |m, cx| m.begin_edit(key, cx)));
        }
        1 => {
            if let Some(editor) = view.read(cx).editor().cloned() {
                step.update(cx, |s, _| *s = 2);
                let thread = view.clone();
                window.defer(cx, move |window, cx| match name {
                    "unfocused" => window.focus(&thread.focus_handle(cx), cx),
                    "question" => {
                        let composer = editor.read(cx).model().clone();
                        composer.update(cx, |m, cx| m.seed_question(edit_effects(), cx));
                    }
                    "menu" => editor.update(cx, |e, cx| e.set_text("/", window, cx)),
                    _ => {}
                });
            }
        }
        _ => {}
    }
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(560.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// The second message of a thread as its editor, the rows after it dimmed.
pub static THREAD_EDIT: Story = Story {
    name: "thread-edit",
    title: "Thread: a sent message edited",
    size: (760., 600.),
    themes: Themes::T3,
    states: &EDIT_STATES,
    render: edit_cell,
};

// --- the "Skill loaded" lines (CP11.12) ---------------------------------------------------------

/// The pointer is on the first name of the message's line in `hover`.
const LOADED_STATES: [State; 2] = [
    at_rest("lines"),
    State {
        name: "hover",
        interaction: Interaction::Hover("loaded-skill:2000"),
    },
];

/// A message with two skills attached, an agent that reads another and runs a command.
fn loaded_history() -> Vec<crate::thread::data::HistoryItem> {
    use crate::thread::data::HistoryItem;
    let call = |id: &str, name: &str, args: serde_json::Value, result: String| HistoryItem::Tool {
        id: id.into(),
        name: name.into(),
        args,
        result: Some(result),
        is_error: false,
        at_ms: NOW_MS - 55_000,
    };
    vec![
        HistoryItem::User {
            text: "Cut the v0.5.9 release.".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 60_000,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Skills {
            names: vec!["release-notes".into(), "lint".into()],
        },
        call(
            "v",
            "skill_view",
            serde_json::json!({"name": "deploy-checklist"}),
            serde_json::json!({"success": true, "name": "deploy-checklist", "content": "x"})
                .to_string(),
        ),
        call(
            "t",
            "terminal",
            serde_json::json!({"command": "cargo test --workspace"}),
            serde_json::json!({"output": "ok", "exit_code": 0}).to_string(),
        ),
        HistoryItem::Assistant {
            text: "The tests pass; the notes are in `CHANGELOG.md`.".into(),
            at_ms: NOW_MS - 50_000,
        },
    ]
}

fn loaded_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("loaded-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("loaded", loaded_history());
            let model =
                cx.new(|cx| ThreadModel::new("loaded", backend as _, cx).with_clock(|| NOW_MS));
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(280.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// The "Skill loaded" line under a message that came with skills, and above the agent's work log
/// for what `skill_view` read; the pointer on a name.
pub static THREAD_LOADED: Story = Story {
    name: "thread-loaded",
    title: "Thread: skills loaded",
    size: (760., 310.),
    themes: Themes::T3,
    states: &LOADED_STATES,
    render: loaded_cell,
};

// --- attached files (CP8.7) ---------------------------------------------------------------------

const FILE_STATES: [State; 3] = [
    at_rest("with-text"),
    at_rest("files-only"),
    at_rest("narrow"),
];

fn files_history(name: &str) -> Vec<crate::thread::data::HistoryItem> {
    use crate::thread::data::{Attachment, FileChip, HistoryItem};
    let chip = |name: &str, size: Option<u64>| FileChip {
        name: name.into(),
        size,
    };
    let alone = name == "files-only";
    let images = if alone {
        Vec::new()
    } else {
        vec![Attachment {
            name: "image 1".into(),
            mime: "image/png".into(),
            bytes: Arc::new(crate::thread::composer::attach::sample_png(96, 72, 90)),
        }]
    };
    vec![
        HistoryItem::User {
            text: if alone {
                String::new()
            } else {
                "What do these say about the failed run?".into()
            },
            images,
            files: vec![
                chip("report.pdf", Some(245_000)),
                chip("a-very-long-name-of-a-capture-taken-on-the-build-machine.pcap", Some(1 << 30)),
                chip("old-log.txt", None),
            ],
            at_ms: NOW_MS - 60_000,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Assistant {
            text: "The run stopped when the disk filled up.".into(),
            at_ms: NOW_MS - 50_000,
        },
    ]
}

fn files_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("files-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("files", files_history(name));
            let model = cx.new(|cx| {
                ThreadModel::new("files", Arc::clone(&backend) as _, cx).with_clock(|| NOW_MS)
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    let w = if name == "narrow" { 360. } else { 720. };
    div()
        .id("thread-frame")
        .w(px(w))
        .h(px(300.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// A sent message with files as chips beside a picture's thumbnail, with and without text.
pub static THREAD_FILES: Story = Story {
    name: "thread-files",
    title: "Thread: attached files",
    size: (760., 600.),
    themes: Themes::T3,
    states: &FILE_STATES,
    render: files_cell,
};

// --- the work log (CP4.2) ----------------------------------------------------------------------

/// How much of a story's cards is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Nothing,
    /// The group's list, every card still closed.
    Group,
    /// Everything: the group, each card, each subagent task.
    All,
}

/// One state of a tool story: which calls of the recorded turn it shows and how.
struct Spec {
    calls: &'static [&'static str],
    /// The usage and the end of the turn too (its footer).
    end: bool,
    /// This call has not finished: its result is left out (a command gets live output).
    running: Option<&'static str>,
    /// The turn is stopped after the calls: an `interrupted` end.
    stopped: bool,
    open: Open,
    /// The footer's folders are closed.
    close_dirs: bool,
    /// The footer's actions wait.
    busy: bool,
    /// Calls the recording does not have (shapes documented in `thread/tools.rs`).
    synthetic: Option<fn() -> Vec<Recorded>>,
}

const SPEC: Spec = Spec {
    calls: &[],
    end: false,
    running: None,
    stopped: false,
    open: Open::All,
    close_dirs: false,
    busy: false,
    synthetic: None,
};

/// A web fetch that worked: `web_extract`'s result, `{results: [{url, title, content, error}]}`.
fn web_ok() -> Vec<Recorded> {
    vec![
        Recorded::ToolStarted {
            tool: "s1".into(),
            name: "web_extract".into(),
            args: json!({"urls": ["https://example.com/gpui-timings"]}),
        },
        Recorded::ToolCompleted {
            tool: "s1".into(),
            name: "web_extract".into(),
            text: json!({"results": [{"url": "https://example.com/gpui-timings", "title": "GPUI timings",
                "content": "# GPUI timings\n\nA list re-measures only the rows marked dirty.\n", "error": null}]})
            .to_string(),
            is_error: false,
        },
    ]
}

/// A tool the cards do not know: its name, arguments and result as they are.
fn generic() -> Vec<Recorded> {
    vec![
        Recorded::ToolStarted {
            tool: "s2".into(),
            name: "todo_list".into(),
            args: json!({"todos": [{"id": "1", "content": "Measure the list", "status": "in_progress"}]}),
        },
        Recorded::ToolCompleted {
            tool: "s2".into(),
            name: "todo_list".into(),
            text: json!({"todos": [{"id": "1", "content": "Measure the list", "status": "in_progress"}], "summary": {"total": 1}})
                .to_string(),
            is_error: false,
        },
    ]
}

/// A command, a token with no break in it and a path far longer than the card (CP8.5, finding 12):
/// every kind of card with a call line that cannot fit.
pub fn long_calls() -> Vec<Recorded> {
    let token = "A".repeat(300);
    let command = format!(
        "cargo test -p athena --features snapshots -- --nocapture --test-threads=1 {} && echo {token}",
        "--skip some_very_long_test_name ".repeat(6)
    );
    let path = format!(
        "C:/Users/someone/repos/a-very-long-repository-name/crates/native/src/{}timeline_scroller_regressions.rs",
        "deeply/nested/".repeat(12)
    );
    let url = format!("https://example.com/{}?q={token}", "segment/".repeat(20));
    let mut calls = Vec::new();
    let mut call = |id: &str, name: &str, args: serde_json::Value, result: serde_json::Value| {
        calls.push(Recorded::ToolStarted {
            tool: id.into(),
            name: name.into(),
            args,
        });
        calls.push(Recorded::ToolCompleted {
            tool: id.into(),
            name: name.into(),
            text: result.to_string(),
            is_error: false,
        });
    };
    call(
        "l0",
        "terminal",
        json!({"command": command, "workdir": path}),
        json!({"output": format!("{token}
ok"), "exit_code": 0, "duration_ms": 1200}),
    );
    call(
        "l1",
        "patch",
        json!({"path": path, "old_string": token, "new_string": format!("{token} // changed")}),
        json!({"success": true, "diff": format!("--- a
+++ b
@@ -1 +1 @@
-{token}
+{token} // changed
")}),
    );
    call(
        "l2",
        "read_file",
        json!({"path": path, "offset": 1, "limit": 200}),
        json!({"content": format!("1|{token}"), "total_lines": 1, "file_size": 301}),
    );
    call(
        "l3",
        "search_files",
        json!({"pattern": token, "path": path}),
        json!({"matches": [{"path": path, "line": 1, "content": token}], "total_count": 1}),
    );
    call(
        "l4",
        "web_extract",
        json!({"urls": [url]}),
        json!({"results": [{"url": url, "title": token, "content": token, "error": null}]}),
    );
    call(
        "l5",
        "mcp__a_server_with_a_very_long_name__a_tool_with_an_even_longer_name_that_cannot_fit",
        json!({"query": token, "path": path}),
        json!({"result": token}),
    );
    call(
        "l6",
        "delegate_task",
        json!({"tasks": [{"goal": format!("Investigate {token} in {path}")}]}),
        json!({"results": [{"task_index": 0, "status": "completed", "summary": token, "duration_seconds": 3.5}]}),
    );
    call(
        "l7",
        "memory",
        json!({"target": "memory", "operations": [{"action": "add", "content": token}]}),
        json!({"success": true, "message": format!("Saved {token}")}),
    );
    calls
}

/// [`long_calls`] with a line of reply between them, so every call is its own card; `a` the first
/// four, `b` the rest.
fn apart(range: std::ops::Range<usize>) -> Vec<Recorded> {
    long_calls()
        .chunks(2)
        .skip(range.start)
        .take(range.len())
        .flat_map(|pair| {
            let mut pair = pair.to_vec();
            pair.push(Recorded::Text { text: "Next.".into() });
            pair
        })
        .collect()
}

fn long_calls_apart_a() -> Vec<Recorded> {
    apart(0..3)
}

fn long_calls_apart_b() -> Vec<Recorded> {
    apart(3..8)
}

const ALL_CALLS: &[&str] = &[
    "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10",
];

fn spec(name: &str) -> Spec {
    match name {
        // The command card: finished, failed with its exit code, running with live output, closed.
        "command-ok" => Spec {
            calls: &["t0"],
            ..SPEC
        },
        "command-failed" => Spec {
            calls: &["t1"],
            ..SPEC
        },
        "command-running" => Spec {
            calls: &["t0"],
            running: Some("t0"),
            ..SPEC
        },
        "command-closed" => Spec {
            calls: &["t0"],
            open: Open::Nothing,
            ..SPEC
        },
        // File edits: the diff of a patch, a written file, a closed card, a failed read.
        "patch-open" => Spec {
            calls: &["t4"],
            ..SPEC
        },
        "write-open" => Spec {
            calls: &["t5"],
            ..SPEC
        },
        "patch-closed" => Spec {
            calls: &["t4"],
            open: Open::Nothing,
            ..SPEC
        },
        "read-failed" => Spec {
            calls: &["t10"],
            ..SPEC
        },
        // Look-ups: a read, a search, a blocked and a good web fetch.
        "read-open" => Spec {
            calls: &["t2"],
            ..SPEC
        },
        "search-open" => Spec {
            calls: &["t3"],
            ..SPEC
        },
        "web-blocked" => Spec {
            calls: &["t8"],
            ..SPEC
        },
        "web-ok" => Spec {
            synthetic: Some(web_ok),
            ..SPEC
        },
        // Delegation, memory, skill, a tool nobody knows.
        "delegate-open" => Spec {
            calls: &["t9"],
            ..SPEC
        },
        "memory-open" => Spec {
            calls: &["t6"],
            ..SPEC
        },
        "skill-open" => Spec {
            calls: &["t7"],
            ..SPEC
        },
        "generic-open" => Spec {
            synthetic: Some(generic),
            ..SPEC
        },
        // Groups of calls.
        "group-folded" => Spec {
            calls: ALL_CALLS,
            open: Open::Nothing,
            ..SPEC
        },
        "group-open" => Spec {
            calls: ALL_CALLS,
            open: Open::Group,
            ..SPEC
        },
        "group-running" => Spec {
            calls: &["t2", "t3", "t4", "t0"],
            running: Some("t0"),
            open: Open::Group,
            ..SPEC
        },
        "group-stopped" => Spec {
            calls: &["t2", "t3", "t4", "t0"],
            running: Some("t0"),
            stopped: true,
            open: Open::Group,
            ..SPEC
        },
        // Call lines that cannot fit (CP8.5, finding 12).
        "long-closed" => Spec {
            synthetic: Some(long_calls),
            open: Open::Group,
            ..SPEC
        },
        "long-open-a" => Spec {
            synthetic: Some(long_calls_apart_a),
            ..SPEC
        },
        "long-open-b" => Spec {
            synthetic: Some(long_calls_apart_b),
            ..SPEC
        },
        // The turn's footer.
        "footer-tree" => Spec {
            calls: &["t4", "t5"],
            end: true,
            open: Open::Nothing,
            ..SPEC
        },
        "footer-closed" => Spec {
            calls: &["t4", "t5"],
            end: true,
            open: Open::Nothing,
            close_dirs: true,
            ..SPEC
        },
        "footer-usage" => Spec {
            calls: &["t0"],
            end: true,
            open: Open::Nothing,
            ..SPEC
        },
        _ => Spec {
            calls: &["t4", "t5"],
            end: true,
            open: Open::Nothing,
            busy: true,
            ..SPEC
        },
    }
}

/// The model of a story state: the recorded turn's calls (or made-up ones) replayed through the
/// real model code, then opened as the state says.
pub fn tools_model(
    name: &str,
    cx: &mut gpui_kit::Context<ThreadModel>,
    backend: Arc<FixtureBackend>,
) -> ThreadModel {
    let spec = spec(name);
    let mut model = ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS);
    let mut recording = Recording::fixture().only_calls(spec.calls, spec.end);
    if let Some(running) = spec.running {
        recording
            .events
            .retain(|e| !matches!(e, Recorded::ToolCompleted { tool, .. } if tool == running));
        // Live output of the command: its tail so far, as the core relays it.
        let is_command = recording.events.iter().any(|e| {
            matches!(e, Recorded::ToolStarted { tool, name, .. } if tool == running && name == "terminal")
        });
        if is_command {
            recording.events.push(Recorded::ToolProgress {
                tool: running.into(),
                name: "terminal".into(),
                message: "\u{1b}[32mpass\u{1b}[0m 12 tests\nrunning 1 more...".into(),
            });
        }
    }
    if let Some(synthetic) = spec.synthetic {
        recording.events.extend(synthetic());
    }
    if spec.stopped {
        recording.events.push(Recorded::TurnEnded {
            outcome: "interrupted".into(),
            error: None,
            text: String::new(),
            user_row: Some(1),
            last_row: None,
            failure: None,
        });
    }
    model.replay_turn(&recording, cx);
    match spec.open {
        Open::All => model.expand_all(cx),
        Open::Group => model.open_groups(cx),
        Open::Nothing => {}
    }
    if spec.close_dirs {
        model.close_all_dirs(cx);
    }
    if spec.busy {
        model.mark_footer_busy(cx);
    }
    model
}

fn tools_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("tools-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            let model = cx.new(|cx| tools_model(name, cx, backend));
            ThreadView::new(model, None, window, cx)
        },
    );
    let height = if name.starts_with("long") { 900. } else { 300. };
    div()
        .id("thread-frame")
        .w(px(560.))
        .h(px(height))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

macro_rules! tool_story {
    ($ident:ident, $name:literal, $title:literal, [$($state:literal),*]) => {
        pub static $ident: Story = Story {
            name: $name,
            title: $title,
            size: (620., 340.),
            themes: Themes::T3,
            states: &[$(at_rest($state)),*],
            render: tools_cell,
        };
    };
}

tool_story!(
    TOOLS_COMMAND,
    "thread-tools-command",
    "Thread: command cards",
    [
        "command-ok",
        "command-failed",
        "command-running",
        "command-closed"
    ]
);
tool_story!(
    TOOLS_EDIT,
    "thread-tools-edit",
    "Thread: file edit cards",
    ["patch-open", "write-open", "patch-closed", "read-failed"]
);
tool_story!(
    TOOLS_LOOKUP,
    "thread-tools-lookup",
    "Thread: read, search, web cards",
    ["read-open", "search-open", "web-blocked", "web-ok"]
);
tool_story!(
    TOOLS_AGENT,
    "thread-tools-agent",
    "Thread: delegate, memory, skill, generic",
    ["delegate-open", "memory-open", "skill-open", "generic-open"]
);
tool_story!(
    TOOLS_GROUP,
    "thread-tools-group",
    "Thread: a run of calls",
    [
        "group-folded",
        "group-open",
        "group-running",
        "group-stopped"
    ]
);
/// Very long commands, unbroken tokens and paths in every card kind, closed and open.
/// A turn that is still running (CP8.5): the shine over "Thinking", the dots under a reply, and a
/// running command's output under its closed card, alone and under a folded run. The snapshots
/// hold every animation at one phase.
fn activity_recording(name: &str) -> Recording {
    let command = |tool: &str, command: &str| Recorded::ToolStarted {
        tool: tool.into(),
        name: "terminal".into(),
        args: json!({ "command": command }),
    };
    let output = |tool: &str| Recorded::ToolProgress {
        tool: tool.into(),
        name: "terminal".into(),
        message: "   Compiling serde v1.0\n   Compiling gpui v0.3\n   Compiling athena_core\n   \
                  Compiling athena\n\u{1b}[33mwarning\u{1b}[0m: unused variable `x`\n\
                  \u{1b}[32m   Finished\u{1b}[0m 2 of 9 crates\n   Running tests\n"
            .into(),
    };
    let mut events = vec![Recorded::TurnStarted];
    match name {
        "thinking" => events.push(Recorded::Reasoning {
            text: "The build comes first.".into(),
        }),
        "producing" => events.push(Recorded::Text {
            text: "I'll build the project and run its tests.".into(),
        }),
        "running" => events.extend([command("a", "cargo build --workspace"), output("a")]),
        _ => events.extend([
            command("a", "git status"),
            Recorded::ToolCompleted {
                tool: "a".into(),
                name: "terminal".into(),
                text: r#"{"output": "clean", "exit_code": 0, "error": null}"#.into(),
                is_error: false,
            },
            command("b", "cargo test --workspace"),
            output("b"),
        ]),
    }
    Recording {
        prompt: "Build it".into(),
        events,
    }
}

fn activity_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("activity-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS);
                model.replay(&activity_recording(name), cx);
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(560.))
        .h(px(260.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

pub static ACTIVITY: Story = Story {
    name: "thread-activity",
    title: "Thread: a turn that is still running",
    size: (620., 300.),
    themes: Themes::T3AndDelta,
    states: &[
        at_rest("thinking"),
        at_rest("producing"),
        at_rest("running"),
        at_rest("folded"),
    ],
    render: activity_cell,
};

pub static TOOLS_LONG: Story = Story {
    name: "thread-tools-long",
    title: "Thread: call lines that cannot fit",
    size: (620., 940.),
    themes: Themes::T3,
    states: &[at_rest("long-closed"), at_rest("long-open-a"), at_rest("long-open-b")],
    render: tools_cell,
};
tool_story!(
    TOOLS_FOOTER,
    "thread-tools-footer",
    "Thread: the turn's footer",
    [
        "footer-tree",
        "footer-closed",
        "footer-usage",
        "footer-busy"
    ]
);

/// A running command's live output (CP10.3): the card open on its output from the first moment,
/// twelve lines with the end followed and a scroll inside, a script's with its language, and
/// the wait before anything is printed.
fn live_output_recording(name: &str) -> Recording {
    let started = |tool: &str, name: &str, args: serde_json::Value| Recorded::ToolStarted {
        tool: tool.into(),
        name: name.into(),
        args,
    };
    let progress = |tool: &str, name: &str, message: String| Recorded::ToolProgress {
        tool: tool.into(),
        name: name.into(),
        message,
    };
    let mut events = vec![Recorded::TurnStarted];
    match name {
        "waiting" => events.push(started("a", "terminal", json!({"command": "make all"}))),
        "script" => events.extend([
            started(
                "a",
                "run_script",
                json!({"language": "python", "code": "for i in range(60):\n    print(i)\n    time.sleep(1)"}),
            ),
            progress(
                "a",
                "run_script",
                (46..60).map(|n| format!("step {n} of 60\n")).collect::<String>()
                    + "\u{1b}[31mwarning\u{1b}[0m: step 59 was slow\n",
            ),
        ]),
        _ => events.extend([
            started(
                "a",
                "terminal",
                json!({"command": "1..60 | ForEach-Object { \"tick $_\"; Start-Sleep 1 }"}),
            ),
            progress(
                "a",
                "terminal",
                (28..52)
                    .map(|n| {
                        if n % 8 == 0 {
                            format!("\u{1b}[33mtick {n}\u{1b}[0m (slow)\n")
                        } else {
                            format!("tick {n}\n")
                        }
                    })
                    .collect(),
            ),
        ]),
    }
    Recording {
        prompt: "Count to sixty".into(),
        events,
    }
}

fn live_output_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("live-output-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS);
                model.replay(&live_output_recording(name), cx);
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(560.))
        .h(px(380.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

pub static LIVE_OUTPUT: Story = Story {
    name: "thread-live-output",
    title: "Thread: a command's live output",
    size: (620., 420.),
    themes: Themes::T3AndDelta,
    states: &[at_rest("long"), at_rest("waiting"), at_rest("script")],
    render: live_output_cell,
};

// --- compaction (CP10.4) ------------------------------------------------------------------------

/// A thread compacted before its second prompt: the divider the history keeps.
fn compacted_history() -> Vec<crate::thread::data::HistoryItem> {
    use crate::thread::data::HistoryItem;
    let user = |text: &str, ago: i64, row: usize| HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - ago,
        row: Some(row),
        skills: Vec::new(),
    };
    let reply = |text: &str, ago: i64| HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS - ago,
    };
    vec![
        user("Move the parser to its own crate.", 900_000, 1),
        reply(
            "Done: `crates/parser` holds the tokenizer and the grammar; the app depends on it.",
            880_000,
        ),
        HistoryItem::Compaction {
            tokens_before: 231_400,
            tokens_after: 40_200,
            at_ms: NOW_MS - 600_000,
        },
        user("Now run its tests.", 600_000, 4),
        reply("All 48 tests pass.", 580_000),
    ]
}

/// A turn while its conversation is compacted: its one line with the icon, which changes when it
/// is `done`.
fn compacting_recording(done: bool) -> Recording {
    use athena_core::stream::{COMPACTED_TEXT, COMPACTING_TEXT};
    let mut events = vec![
        Recorded::TurnStarted,
        Recorded::Status {
            status: "compacting".into(),
            text: COMPACTING_TEXT.into(),
        },
    ];
    if done {
        events.push(Recorded::Status {
            status: "compacted".into(),
            text: COMPACTED_TEXT.into(),
        });
    }
    Recording {
        prompt: "Now run its tests.".into(),
        events,
    }
}

fn compaction_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("compaction-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("history", compacted_history());
            backend.set_history("rec", Vec::new());
            let session = if name == "divider" { "history" } else { "rec" };
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new(session, backend as _, cx).with_clock(|| NOW_MS);
                if name != "divider" {
                    model.replay(&compacting_recording(name == "done"), cx);
                }
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(360.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// A conversation for the find bar: "parser" in prompts and replies, in bold, in code and in
/// other cases.
fn find_history() -> Vec<crate::thread::data::HistoryItem> {
    use crate::thread::data::HistoryItem;
    let user = |text: &str, ago: i64, row: usize| HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - ago,
        row: Some(row),
        skills: Vec::new(),
    };
    let reply = |text: &str, ago: i64| HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS - ago,
    };
    vec![
        user("Move the parser to its own crate.", 900_000, 1),
        reply(
            "Done: the **parser** lives in `crates/parser` now, and the workspace lists it.",
            880_000,
        ),
        user("Does the Parser keep its errors?", 700_000, 3),
        reply(
            "Yes. The PARSER returns them whole, and a parser error names its line and column.",
            680_000,
        ),
    ]
}

fn find_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("find-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("history", find_history());
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new("history", backend as _, cx).with_clock(|| NOW_MS);
                let (query, case) = match name {
                    "case" => ("PARSER", true),
                    "none" => ("lexer", false),
                    _ => ("parser", false),
                };
                model.set_find_query(query, case, cx);
                // Asked again once the history is in: an answer that came first had no loaded
                // match to start from and chose the last one ("6 of 6" in some runs).
                let mut again = true;
                cx.observe_self(move |model: &mut ThreadModel, cx| {
                    if *model.phase() != ThreadPhase::Loading && std::mem::take(&mut again) {
                        model.set_find_query("", case, cx);
                        model.set_find_query(query, case, cx);
                    }
                })
                .detach();
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    if view.read(cx).find_bar().is_none() {
        view.update(cx, |view, cx| view.open_find(window, cx));
    }
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(360.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// Find in the thread (CP10.7): the bar over the timeline with "1 of 6" and every match
/// highlighted (the current one stronger), the case toggle on, and no results.
pub static THREAD_FIND: Story = Story {
    name: "thread-find",
    title: "Thread: find",
    size: (760., 400.),
    themes: Themes::T3,
    states: &[at_rest("found"), at_rest("case"), at_rest("none")],
    render: find_cell,
};

/// A finished turn and a failed one that between them hold every kind of row.
fn edge_recording() -> Recording {
    let command = |tool: &str, command: &str, output: &str| {
        [
            Recorded::ToolStarted {
                tool: tool.into(),
                name: "terminal".into(),
                args: json!({"command": command}),
            },
            Recorded::ToolCompleted {
                tool: tool.into(),
                name: "terminal".into(),
                text: json!({"output": output, "exit_code": 0, "error": null}).to_string(),
                is_error: false,
            },
        ]
    };
    let untrusted = || {
        let mut taint = athena_tools::taint::Taint::default();
        for source in [
            r"a file outside the working folder (C:\Users\alex\Downloads\install-notes.md)",
            "results from MCP server calc",
            "web search results",
            "a web page",
        ] {
            taint.mark(source);
        }
        Recorded::Status {
            status: athena_tools::taint::STATUS_KIND.into(),
            text: taint.notice(),
        }
    };
    let mut events = vec![
        Recorded::TurnStarted,
        Recorded::Reasoning {
            text: "The page names a build step. I will run the tests first.".into(),
        },
        Recorded::Text {
            text: "I will run the checks.".into(),
        },
    ];
    events.extend(command("e1", "cargo test", "test result: ok. 12 passed"));
    events.push(untrusted());
    events.extend(command("e2", "cargo clippy", "Finished"));
    events.push(untrusted());
    events.extend([
        Recorded::ToolStarted {
            tool: "e3".into(),
            name: "patch".into(),
            args: json!({"path": "notes.md", "old_string": "old", "new_string": "new"}),
        },
        Recorded::ToolCompleted {
            tool: "e3".into(),
            name: "patch".into(),
            text: json!({"success": true, "diff": "--- a/notes.md\n+++ b/notes.md\n@@ -1 +1 @@\n-Run the build.\n+Run the tests, then the build.\n"})
                .to_string(),
            is_error: false,
        },
        Recorded::Text {
            text: "Both pass, and the note says so now.".into(),
        },
        Recorded::TurnEnded {
            outcome: "complete".into(),
            error: None,
            text: String::new(),
            user_row: Some(1),
            last_row: Some(6),
            failure: None,
        },
        Recorded::TurnStarted,
        Recorded::Status {
            status: "fallback".into(),
            text: "The provider did not answer: switched to the fallback model.".into(),
        },
        Recorded::Status {
            status: "compacting".into(),
            text: "Compacting the conversation".into(),
        },
        Recorded::TurnEnded {
            outcome: "error".into(),
            error: Some("The model provider is rate-limiting requests (mock).".into()),
            text: String::new(),
            user_row: Some(7),
            last_row: None,
            failure: None,
        },
    ]);
    Recording {
        prompt: "Do what the install notes say".into(),
        events,
    }
}

/// A call's line of [`edge_recording`] (the story's test checks that the pointer is on it).
pub(super) const EDGE_HOVERED: &str = "entry-head:4";

fn edge_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("edge-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS);
                model.replay(&edge_recording(), cx);
                model.show_command_note("/usage", "12,345 tokens in, 1,234 out this session", cx);
                if name == "open" {
                    model.expand_all(cx);
                    let folded: Vec<(u64, bool)> = model
                        .rows()
                        .iter()
                        .filter_map(|r| match r.kind {
                            RowKind::Reasoning { .. } => Some((r.key, false)),
                            RowKind::Taint { .. } => Some((r.key, true)),
                            _ => None,
                        })
                        .collect();
                    for (key, notice) in folded {
                        if notice {
                            model.toggle_notice(key, cx);
                        } else {
                            model.toggle_reasoning(key, cx);
                        }
                    }
                } else {
                    model.open_groups(cx);
                }
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(720.))
        .h(px(1240.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// CP11.10: every kind of row on one left edge; the notice about untrusted content counted
/// ("×2") and, in `open`, opened to every source. `hover`: the pointer on a call's line, whose
/// fill reaches out past the edge.
pub static THREAD_EDGE: Story = Story {
    name: "thread-edge",
    title: "Thread: the left edge",
    size: (760., 1280.),
    themes: Themes::T3,
    states: &[
        at_rest("rows"),
        at_rest("open"),
        State {
            name: "hover",
            interaction: Interaction::Hover(EDGE_HOVERED),
        },
    ],
    render: edge_cell,
};

/// The call and the reply so far of the turn whose request fails (CP11.14).
fn retry_recording(delegate: bool) -> Recording {
    let mut events = vec![Recorded::TurnStarted];
    if delegate {
        events.push(Recorded::ToolStarted {
            tool: "d1".into(),
            name: "delegate_task".into(),
            args: json!({"tasks": [{"goal": "Find where the parser reads a frame"},
                                   {"goal": "List the tests of the parser"}]}),
        });
        for (i, goal) in ["Find where the parser reads a frame", "List the tests of the parser"]
            .iter()
            .enumerate()
        {
            events.push(Recorded::Subagent {
                phase: "subagent.start".into(),
                payload: json!({"tool_call_id": "d1", "subagent_id": format!("s{i}"),
                    "task_index": i, "goal": goal}),
            });
        }
        events.push(Recorded::Subagent {
            phase: "subagent.retry".into(),
            payload: json!({"tool_call_id": "d1", "subagent_id": "s0", "task_index": 0,
                "state": "waiting",
                "error": RETRY_ERROR, "attempt": 1, "of": 4, "wait_ms": 5_300}),
        });
    } else {
        events.push(Recorded::Text {
            text: "The parser reads one frame at a time, so a frame that is cut".into(),
        });
    }
    Recording {
        prompt: "Why does the parser stop early?".into(),
        events,
    }
}

const RETRY_ERROR: &str = "Server error (503 Service Unavailable): the model is overloaded";

fn retry_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("retry-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS);
                model.replay(&retry_recording(name == "subagent"), cx);
                let mut say = |retry| {
                    let session_id = "rec".to_string();
                    model.on_event(&CoreEvent::Retry { session_id, retry }, cx);
                };
                let waiting = |error: &str, attempt, seconds| RetryEvent::Waiting {
                    error: error.into(),
                    attempt,
                    of: 4,
                    wait: std::time::Duration::from_secs(seconds),
                    dropped_thinking: false,
                };
                match name {
                    "waiting" => say(waiting(RETRY_ERROR, 2, 12)),
                    "long" => say(waiting(
                        "Rate limit exceeded: the free tier of this model allows 20 requests per \
                         minute for each key, and this key has sent more than that",
                        4,
                        95,
                    )),
                    "trying" => {
                        say(waiting(RETRY_ERROR, 2, 12));
                        say(RetryEvent::Trying { attempt: 2, of: 4 });
                    }
                    _ => model.expand_all(cx),
                }
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(560.))
        .h(px(260.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// CP11.14: a failed request that is tried again, under the newest row: the wait with its
/// countdown, an error too long for the line, the try on its way, and a subagent's own under its
/// task.
pub static THREAD_RETRY: Story = Story {
    name: "thread-retry",
    title: "Thread: a request tried again",
    size: (620., 300.),
    themes: Themes::T3,
    states: &[
        at_rest("waiting"),
        at_rest("long"),
        at_rest("trying"),
        at_rest("subagent"),
    ],
    render: retry_cell,
};

/// The line of the first subagent in the `hover` state.
pub const SUBAGENT_HOVERED: &str = "subtask:131072";

pub(super) fn subagent_event(phase: &'static str, index: usize, extra: serde_json::Value) -> CoreEvent {
    let mut payload = json!({"tool_call_id": "d", "task_index": index,
        "subagent_id": format!("sa-{index}"), "goal": "", "model": "kimi-k2.5"});
    for (key, value) in extra.as_object().into_iter().flatten() {
        payload[key] = value.clone();
    }
    CoreEvent::Subagent {
        session_id: "rec".into(),
        kind: phase,
        payload,
    }
}

fn subagent_steps(index: usize, seq: u64, steps: Vec<Step>) -> CoreEvent {
    subagent_steps_from(0, index, seq, steps)
}

/// [`subagent_steps`] after the `first` ones before them.
pub(super) fn subagent_steps_from(
    first: u64,
    index: usize,
    seq: u64,
    steps: Vec<Step>,
) -> CoreEvent {
    let changes = steps.into_iter().zip(first..).map(|(step, n)| (n, Change::Open(step))).collect();
    CoreEvent::SubagentSteps {
        session_id: "rec".into(),
        steps: Arc::new(SubagentSteps {
            call: "d".into(),
            index,
            id: format!("sa-{index}"),
            seq,
            changes,
        }),
    }
}

pub(super) fn subagent_call(id: &str, name: &str, args: serde_json::Value, result: Option<&str>) -> Step {
    Step::Tool(ToolStep {
        call: id.into(),
        name: name.into(),
        args,
        tail: match result {
            None => "   Compiling parser v0.3.1\nrunning 14 tests".into(),
            Some(_) => String::new(),
        },
        result: result.map(str::to_string),
        ..ToolStep::default()
    })
}

/// The subagents of a story: their titles (the last has none, as in an older thread) and goals.
const SUBAGENTS: [(&str, &str); 4] = [
    ("Find the frame reader", "Find where the parser reads a frame, and what it does when the buffer ends inside one"),
    (
        "Run the parser's tests and compare what fails",
        "Run the parser's tests and say which of them fail, then look at what the failing ones have in common",
    ),
    ("List the last release's changes", "List what changed in the last release"),
    ("", "Read the protocol's description"),
];

/// A thread whose turn gave work to subagents: `live` (three of them), `waiting` (two of three wait
/// for the user), `ended` (four, one each way it can end) or `one`.
pub(super) fn subagents_model(
    name: &str,
    backend: Arc<FixtureBackend>,
    cx: &mut gpui_kit::Context<ThreadModel>,
) -> ThreadModel {
    let tasks = &SUBAGENTS[..match name {
        "live" | "waiting" => 3,
        "ended" => 4,
        _ => 1,
    }];
    let mut model = ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS);
    let count = tasks.len();
    let tasks: Vec<_> = tasks
        .iter()
        .map(|(title, goal)| {
            json!({"title": title, "goal": goal,
                "context": "The parser is in src/parse.rs. Its tests are in tests/."})
        })
        .collect();
    let start = Recording {
        prompt: "Why does the parser stop early?".into(),
        events: vec![
            Recorded::TurnStarted,
            Recorded::ToolStarted {
                tool: "d".into(),
                name: "delegate_task".into(),
                args: json!({"tasks": tasks}),
            },
        ],
    };
    model.replay(&start, cx);
    let thinking = |text: &str| Step::Thinking { text: text.into(), ms: Some(2_800) };
    let words = |text: &str| Step::Text { text: text.into() };
    let read = r#"{"content": "1|fn frame()", "total_lines": 1, "file_size": 12}"#;
    let mut say = |event: CoreEvent, seconds_ago: i64| {
        model.on_event_at(&event, NOW_MS - seconds_ago * 1000, cx);
    };
    for index in 0..count {
        say(subagent_event("subagent.start", index, json!({})), 74 - 30 * index as i64);
    }
    say(
        subagent_steps(0, 1, vec![
            thinking("The frame is read where the buffer is filled."),
            words("I look for the reader first, then for who calls it."),
            subagent_call("a", "read_file", json!({"path": "src/parse.rs"}), Some(read)),
            words("`frame()` in `src/parse.rs` reads **one** frame, and gives up when the buffer ends inside it"),
        ]),
        0,
    );
    say(subagent_event("subagent.tool", 0, json!({"tool_name": "read_file", "tool_count": 1})), 0);
    if count > 1 {
        let mut steps: Vec<Step> = (0..34)
            .map(|n| subagent_call(&format!("s{n}"), "read_file",
                json!({"path": format!("tests/case_{n:02}.rs")}), Some(read)))
            .collect();
        steps.push(words("Now all of them together."));
        steps.push(subagent_call("t", "terminal", json!({"command": "cargo test -p parser"}), None));
        say(subagent_steps(1, 1, steps), 0);
        say(subagent_event("subagent.tool", 1, json!({"tool_name": "terminal", "tool_count": 35})), 0);
    }
    if name == "waiting" {
        for index in [1, 2] {
            let asker = athena_core::Asker {
                id: format!("sa-{index}"),
                call: Some("d".into()),
                index,
                of: count,
                title: SUBAGENTS[index].0.into(),
                background: false,
            };
            say(
                CoreEvent::ApprovalRequested {
                    session_id: "rec".into(),
                    prompt_id: format!("p{index}"),
                    command: "cargo test -p parser".into(),
                    description: "run a command".into(),
                    choices: vec!["once", "deny"],
                    asker: Some(asker),
                },
                0,
            );
        }
    }
    if name == "ended" {
        let end = |index, status: &str, summary: &str, seconds: f64| {
            subagent_event("subagent.complete", index,
                json!({"status": status, "summary": summary, "duration_seconds": seconds}))
        };
        say(end(0, "completed", "It is `frame()` in src/parse.rs: it gives up when the buffer ends inside a frame.", 41.), 0);
        say(end(1, "failed", "Server error (503 Service Unavailable): the model is overloaded", 12.4), 0);
        say(end(2, "interrupted", "", 8.), 0);
        say(end(3, "completed", "Frames may be split over several packets.", 63.), 0);
    }
    model
}

fn subagents_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("subagents-story-{name}").into()),
        cx,
        |window, cx| {
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", Vec::new());
            let name = if name == "hover" { "live" } else { name };
            let model = cx.new(|cx| subagents_model(name, backend, cx));
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(700.))
        .h(px(300.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// CP12.1: a delegation's subagents, a line each (cards until then, CP11.21): three at once, one
/// each way they can end, and the pointer on a line.
pub static THREAD_SUBAGENTS: Story = Story {
    name: "thread-subagents",
    title: "Thread: subagents",
    size: (760., 340.),
    themes: Themes::T3,
    states: &[
        at_rest("live"),
        at_rest("ended"),
        State {
            name: "hover",
            interaction: Interaction::Hover(SUBAGENT_HOVERED),
        },
    ],
    render: subagents_cell,
};

/// CP11.22: two of three subagents wait for the user.
pub static THREAD_SUBAGENTS_WAITING: Story = Story {
    name: "thread-subagents-waiting",
    title: "Thread: subagents that ask",
    size: (760., 340.),
    themes: Themes::T3,
    states: &[at_rest("waiting")],
    render: subagents_cell,
};

/// A thread with background commands in every state: one runs, one ended with an error, one was
/// stopped, one ended when Athena closed (and a second one runs, for the line's two).
fn background_history() -> (Vec<HistoryItem>, Vec<ProcessSnapshot>) {
    let commands = [
        (
            "npm run dev",
            ProcessState::Running,
            "> vite\n\n  VITE v7.0.2  ready in 412 ms\n\n  Local:   http://localhost:5173/",
        ),
        (
            "cargo test -p parser",
            ProcessState::Exited { code: Some(101) },
            "running 3 tests\ntest frame::short ... FAILED\ntest result: FAILED. 2 passed; 1 failed",
        ),
        (
            "python -m http.server 8000",
            ProcessState::Stopped,
            "Serving HTTP on :: port 8000 ...",
        ),
        (
            "tail -f build.log",
            ProcessState::Closed,
            "compiling parser v0.4.1",
        ),
        (
            "cargo watch -x check",
            ProcessState::Running,
            "[Running 'cargo check']",
        ),
    ];
    let mut items = Vec::new();
    let mut processes = Vec::new();
    for (i, (command, state, tail)) in commands.into_iter().enumerate() {
        let (call, id) = (format!("b{i}"), format!("proc_{i}"));
        items.push(HistoryItem::Assistant {
            text: format!("I start `{command}` and leave it running."),
            at_ms: NOW_MS - 600_000,
        });
        let result = json!({"session_id": id, "status": "running", "cwd": "C:/dev/parser"});
        items.push(HistoryItem::Tool {
            id: call.clone(),
            name: "terminal".into(),
            args: json!({"command": command, "background": true}),
            result: Some(result.to_string()),
            is_error: false,
            at_ms: NOW_MS - 600_000,
        });
        let started_ms = NOW_MS - 200_000 + 40_000 * i as i64;
        processes.push(ProcessSnapshot {
            id,
            call_id: Some(call),
            command: command.into(),
            cwd: "C:/dev/parser".into(),
            started_ms,
            ended_ms: matches!(state, ProcessState::Exited { .. } | ProcessState::Stopped)
                .then_some(started_ms + 8_000),
            state,
            tail: tail.into(),
            lines: tail.lines().count() as u64,
            seq: 1,
        });
    }
    (items, processes)
}

fn background_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("background-story-{name}").into()),
        cx,
        |window, cx| {
            let (items, processes) = background_history();
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", items);
            backend.set_background_processes("rec", processes);
            let model =
                cx.new(|cx| ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS));
            if name == "cards" {
                // The first running one, opened on its live output, and the stopped and the closed
                // one on their last; the others as they come, folded.
                cx.observe(&model, |_, model, cx| {
                    model.update(cx, open_some_cards);
                })
                .detach();
            }
            let view = ThreadView::new(model, None, window, cx);
            if name == "details" {
                open_when_read(&view, cx);
            }
            view
        },
    );
    // Tall enough for every card of the history, opened or not.
    let height = if name == "cards" { 1240. } else { 440. };
    div()
        .id("thread-frame")
        .w(px(700.))
        .h(px(height))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// The list opens once the thread has read what runs in it (a story starts before that).
fn open_when_read(view: &ThreadView, cx: &mut gpui_kit::Context<ThreadView>) {
    let now = view.now().clone();
    cx.observe(view.model(), move |_, _, cx| {
        now.update(cx, |now, cx| {
            if !now.is_open() {
                now.toggle(cx);
            }
        });
    })
    .detach();
}

/// Two subagents in the background with the turn over (one still runs, beside a command), or what
/// the agent is told when such work ends: with a message of the user's, and by a turn of its own.
fn told_history(name: &str) -> (Vec<HistoryItem>, Vec<SubagentLog>) {
    let goals = [
        "Find where the parser reads a frame",
        "List what changed in the last release",
    ];
    let user = |text: &str, row| HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - 300_000,
        row: Some(row),
        skills: Vec::new(),
    };
    let reply = |text: &str| HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS - 200_000,
    };
    let footer = |user_row, last_row| HistoryItem::TurnFooter {
        files: Vec::new(),
        user_row,
        last_row: Some(last_row),
        broken: false,
    };
    let job = |kind, name: &str, end| HistoryItem::Background {
        job: Arc::new(FinishedJob {
            id: format!("{kind:?}-{end:?}"),
            kind,
            name: name.into(),
            call_id: Some("d".into()),
            index: 0,
            ended_ms: NOW_MS - 100_000,
            end,
            text: String::new(),
            message: None,
        }),
    };
    let sent: Vec<_> = goals
        .iter()
        .enumerate()
        .map(|(i, goal)| {
            json!({"task_index": i, "subagent_id": format!("sa-{i}"), "goal": goal,
                "model": "qwen3-coder", "status": "running"})
        })
        .collect();
    let mut items = vec![
        user("Why does the parser stop early? Look at both sides.", 0),
        HistoryItem::Tool {
            id: "d".into(),
            name: "delegate_task".into(),
            args: json!({"tasks": goals.map(|goal| json!({"goal": goal})), "background": true}),
            result: Some(json!({"background": true, "subagents": sent}).to_string()),
            is_error: false,
            at_ms: NOW_MS - 290_000,
        },
        reply("Two subagents look into it. I tell you when they are done."),
        footer(Some(0), 3),
    ];
    if name == "told" {
        items.extend([
            job(JobKind::Subagent, goals[0], JobEnd::Completed),
            job(JobKind::Subagent, goals[1], JobEnd::Failed),
            reply("`frame()` gives up when the buffer ends inside a frame."),
            footer(None, 6),
            user("And the build?", 7),
            job(
                JobKind::Process,
                "cargo build --workspace --release --all-features --target x86_64-pc-windows-msvc",
                JobEnd::Completed,
            ),
            job(JobKind::Process, "npm run dev", JobEnd::Stopped),
            job(JobKind::Process, "tail -f build.log", JobEnd::Closed),
            reply("It is built."),
            footer(Some(7), 10),
        ]);
    }
    let log = |index: usize, state: SubagentState, summary: &str| {
        let mut log = SubagentLog {
            call: "d".into(),
            index,
            id: format!("sa-{index}"),
            goal: goals[index].into(),
            model: "qwen3-coder".into(),
            background: true,
            started_ms: (NOW_MS - 64_000) as u64,
            tools: 3,
            steps: [Step::Text {
                text: "I look for the reader first, then for who calls it.".into(),
            }]
            .into(),
            ..SubagentLog::default()
        };
        log.finish(state, summary.into(), (NOW_MS - 20_000) as u64);
        log
    };
    let first = match name {
        "told" => log(0, SubagentState::Completed, "It is `frame()` in src/parse.rs."),
        _ => SubagentLog {
            state: SubagentState::Running,
            ended_ms: None,
            ..log(0, SubagentState::Completed, "")
        },
    };
    (items, vec![first, log(1, SubagentState::Failed, "The model is overloaded")])
}

fn told_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("told-story-{name}").into()),
        cx,
        |window, cx| {
            let (items, logs) = told_history(name);
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("rec", items);
            for log in logs {
                backend.set_subagent_log(log);
            }
            if name == "running" {
                let (_, processes) = background_history();
                backend.set_background_processes("rec", processes[..1].to_vec());
                let child = BackgroundChild {
                    subagent_id: "sa-0".into(),
                    call: "d".into(),
                    index: 0,
                    title: "Find where the parser reads a frame".into(),
                    started_ms: NOW_MS - 64_000,
                    run: 1,
                };
                backend.set_background_subagents("rec", vec![child]);
            }
            let model =
                cx.new(|cx| ThreadModel::new("rec", backend as _, cx).with_clock(|| NOW_MS));
            let view = ThreadView::new(model, None, window, cx);
            if name == "running" {
                open_when_read(&view, cx);
            }
            view
        },
    );
    div()
        .id("thread-frame")
        .w(px(700.))
        .h(px(560.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// CP11.25: background subagents: one goes on after its turn, with the line that lists it beside a
/// command; and the lines where the agent is told what such work came to, the first of them the
/// start of a turn nobody typed (its footer has no Retry).
pub static THREAD_TOLD: Story = Story {
    name: "thread-background-told",
    title: "Thread: background work that ended",
    size: (760., 620.),
    themes: Themes::T3,
    states: &[at_rest("running"), at_rest("told")],
    render: told_cell,
};

/// What the line's stories run: the titles and tasks of up to four subagents, and the commands.
const NOW_AGENTS: [(&str, &str); 4] = [
    ("Long counter", "Count the replies to ping, and say how many were lost"),
    ("Frame reader", "Find where the parser reads a frame, and what it does when the buffer ends inside one"),
    ("Release notes", "List what changed in the last release"),
    ("Protocol reader", "Read the protocol's description"),
];
const NOW_COMMANDS: [(&str, &str); 4] = [
    ("ping -n 60 127.0.0.1", "Reply from 127.0.0.1: bytes=32 time<1ms TTL=128\nReply from 127.0.0.1: bytes=32 time<1ms TTL=128\nReply from 127.0.0.1: bytes=32 time<1ms TTL=128"),
    ("npm run dev", "\u{1b}[32m  VITE v7.0.2\u{1b}[0m  ready in 412 ms\n\n  Local:   http://localhost:5173/"),
    ("cargo watch -x check -x \"test -p athena_parser --all-features\" -- --nocapture --test-threads=1", ""),
    ("python -m http.server 8000", "Serving HTTP on :: port 8000 ..."),
];

/// A thread with `agents` subagents and `commands` commands in the background, its turn over.
fn now_model(
    agents: usize,
    commands: usize,
    rest: Rest,
    cx: &mut App,
) -> (gpui_kit::Entity<ThreadModel>, Arc<FixtureBackend>) {
    let tasks = &NOW_AGENTS[..agents];
    let args: Vec<_> = tasks
        .iter()
        .map(|(title, goal)| json!({"title": title, "goal": goal}))
        .collect();
    let sent: Vec<_> = tasks
        .iter()
        .enumerate()
        .map(|(i, (_, goal))| {
            json!({"task_index": i, "subagent_id": format!("sa-{i}"), "goal": goal,
                "status": "running"})
        })
        .collect();
    let mut items = vec![HistoryItem::User {
        text: "Run these in the background while we talk.".into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - 300_000,
        row: Some(0),
        skills: Vec::new(),
    }];
    if agents > 0 {
        items.push(HistoryItem::Tool {
            id: "d".into(),
            name: "delegate_task".into(),
            args: json!({"tasks": args, "background": true}),
            result: Some(json!({"background": true, "subagents": sent}).to_string()),
            is_error: false,
            at_ms: NOW_MS - 290_000,
        });
    }
    items.push(HistoryItem::Assistant {
        text: "They run. I will report both results when they finish.".into(),
        at_ms: NOW_MS - 200_000,
    });
    items.push(HistoryItem::TurnFooter {
        files: Vec::new(),
        user_row: Some(0),
        last_row: Some(3),
        broken: false,
    });
    let processes = NOW_COMMANDS[..commands]
        .iter()
        .enumerate()
        .map(|(i, (command, tail))| ProcessSnapshot {
            id: format!("proc_{i}"),
            call_id: None,
            command: (*command).into(),
            cwd: "C:/dev/parser".into(),
            started_ms: NOW_MS - 26_000 + i as i64,
            ended_ms: None,
            state: ProcessState::Running,
            tail: (*tail).into(),
            lines: tail.lines().count() as u64,
            seq: 1,
        })
        .collect();
    let children = tasks
        .iter()
        .enumerate()
        .map(|(i, (title, _))| BackgroundChild {
            subagent_id: format!("sa-{i}"),
            call: "d".into(),
            index: i,
            title: (*title).into(),
            started_ms: NOW_MS - 22_000 + i as i64,
            run: 1,
        })
        .collect();
    let backend = FixtureBackend::new(fixture::snapshot());
    backend.set_history("rec", items);
    backend.set_background_processes("rec", processes);
    backend.set_background_subagents("rec", children);
    backend.set_background_rest("rec", rest);
    for (index, (title, goal)) in tasks.iter().enumerate() {
        backend.set_subagent_log(SubagentLog {
            call: "d".into(),
            index,
            id: format!("sa-{index}"),
            title: (*title).into(),
            goal: (*goal).into(),
            background: true,
            started_ms: (NOW_MS - 22_000) as u64 + index as u64,
            state: SubagentState::Running,
            ..SubagentLog::default()
        });
    }
    let handle = backend.clone();
    let model = cx.new(|cx| ThreadModel::new("rec", handle as _, cx).with_clock(|| NOW_MS));
    (model, backend)
}

/// A request of the background subagent `index`.
fn now_asks(index: usize, question: bool) -> CoreEvent {
    let asker = athena_core::Asker {
        id: format!("sa-{index}"),
        call: Some("d".into()),
        index,
        of: 4,
        title: NOW_AGENTS[index].0.into(),
        background: true,
    };
    let (session_id, prompt_id) = ("rec".to_string(), format!("p{index}"));
    if question {
        return CoreEvent::ClarifyRequested {
            session_id,
            prompt_id,
            question: "Which release?".into(),
            choices: vec!["0.5".into(), "0.4".into()],
            multi_select: false,
            asker: Some(asker),
        };
    }
    CoreEvent::ApprovalRequested {
        session_id,
        prompt_id,
        command: "cargo test -p parser".into(),
        description: "run a command".into(),
        choices: vec!["once", "deny"],
        asker: Some(asker),
    }
}

fn now_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("now-story-{name}").into()),
        cx,
        |window, cx| {
            let (agents, commands) = match name {
                "eight" => (4, 4),
                "approval" | "narrow-approval" => (3, 0),
                "stopping" => (2, 0),
                "will-wait" | "narrow-waits" => (2, 0),
                "results-wait" => (0, 0),
                _ => (1, 1),
            };
            // CP12.5: where nothing wakes the agent.
            let rest = match name {
                "will-wait" => Rest { running: true, asleep: true, ..Rest::default() },
                "narrow-waits" => Rest { running: true, asleep: true, waiting: 1, turn_due: false },
                "results-wait" => Rest { waiting: 3, ..Rest::default() },
                _ => Rest::default(),
            };
            let (model, _) = now_model(agents, commands, rest, cx);
            if name == "running" {
                let turn = CoreEvent::TurnStarted {
                    session_id: "rec".into(),
                    admission_id: "a1".into(),
                };
                model.update(cx, |m, cx| m.on_event(&turn, cx));
            }
            if matches!(name, "approval" | "narrow-approval") {
                model.update(cx, |m, cx| {
                    m.on_event(&now_asks(1, false), cx);
                    m.on_event(&now_asks(2, name == "narrow-approval"), cx);
                });
            }
            let view = ThreadView::new(model, None, window, cx);
            if matches!(name, "details" | "eight" | "narrow") {
                open_when_read(&view, cx);
            }
            if name == "stopping" {
                let model = view.model().clone();
                cx.observe(&model, |_, model, cx| {
                    model.update(cx, |m, cx| {
                        let ids: Vec<String> = m
                            .background_children()
                            .iter()
                            .map(|c| c.subagent_id.clone())
                            .collect();
                        for id in ids {
                            m.stop_child(&id, cx);
                        }
                    });
                })
                .detach();
            }
            view
        },
    );
    let width = if name.starts_with("narrow") { 360. } else { 700. };
    let height = match name {
        "eight" => 660.,
        _ => 420.,
    };
    div()
        .id("thread-frame")
        .w(px(width))
        .h(px(height))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// CP12.4: the line at the end of the conversation that says what runs in the background
/// (waiting, or running with the turn), its details, the line of the subagents that need the user,
/// the narrow widths, and what waits for the user's next message (CP12.5).
pub static THREAD_NOW: Story = Story {
    name: "thread-now",
    title: "Thread: background work line",
    size: (760., 720.),
    themes: Themes::T3,
    states: &[
        at_rest("waiting"),
        at_rest("running"),
        at_rest("details"),
        at_rest("eight"),
        at_rest("approval"),
        at_rest("stopping"),
        at_rest("narrow"),
        at_rest("narrow-approval"),
        at_rest("will-wait"),
        at_rest("results-wait"),
        at_rest("narrow-waits"),
    ],
    render: now_cell,
};

fn open_some_cards(model: &mut ThreadModel, cx: &mut gpui_kit::Context<ThreadModel>) {
    let closed: Vec<(u64, u64)> = model
        .rows()
        .iter()
        .filter_map(|row| match &row.kind {
            RowKind::Work(group) => {
                let entry = group.entries.first()?;
                let process = entry.card.process.as_ref()?;
                let wanted = process.id == "proc_0"
                    || matches!(process.state, ProcessState::Stopped | ProcessState::Closed);
                (wanted && !entry.open).then_some((row.key, entry.key))
            }
            _ => None,
        })
        .collect();
    for (row, entry) in closed {
        model.toggle_entry(row, entry, cx);
    }
}

/// CP11.24: the cards of background commands (running, opened and folded; ended, stopped, ended
/// with Athena), and
/// the line at the end of the conversation (CP12.4), closed and with its details.
pub static THREAD_BACKGROUND: Story = Story {
    name: "thread-background",
    title: "Thread: background commands",
    size: (760., 1280.),
    themes: Themes::T3,
    states: &[at_rest("cards"), at_rest("line"), at_rest("details")],
    render: background_cell,
};

/// A compaction: the divider it leaves in the history, and the live status lines with the fold
/// icon (CP10.4).
pub static THREAD_COMPACTION: Story = Story {
    name: "thread-compaction",
    title: "Thread: compaction",
    size: (760., 400.),
    themes: Themes::T3,
    states: &[at_rest("divider"), at_rest("live"), at_rest("done")],
    render: compaction_cell,
};

// --- easier to read (CP12.12) -------------------------------------------------------------------

/// The history of one state of `thread-readable`: a reply with a long code block, or a turn that
/// failed.
fn readable_history(name: &str) -> Vec<HistoryItem> {
    let user = HistoryItem::User {
        text: "Show me the parser.".into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - 120_000,
        row: Some(1),
        skills: Vec::new(),
    };
    if name.starts_with("failed") {
        return vec![
            user,
            HistoryItem::Failed {
                text: "Your request was not processed. Send it again if you still want me to \
                       carry it out."
                    .into(),
                kind: athena_llm::conversation::message::MessageErrorKind::Authentication,
                error: "Authentication error: 401 Unauthorized: invalid x-api-key \
                        (request id req_011CZ8)"
                    .into(),
            },
            HistoryItem::TurnFooter {
                files: Vec::new(),
                user_row: Some(1),
                last_row: None,
                broken: true,
            },
        ];
    }
    let mut code = String::from("```rust\n");
    for n in 1..=40 {
        code.push_str(&format!("let token_{n} = lexer.next()?; // {n}\n"));
    }
    code.push_str("```");
    vec![
        user,
        HistoryItem::Assistant {
            text: code,
            at_ms: NOW_MS - 60_000,
        },
    ]
}

/// The turn of one state of `thread-readable`: a long output with addresses in it, or a to-do
/// list.
fn readable_recording(name: &str) -> Recording {
    let (tool, args, result) = if name == "todo" {
        let todos = json!([
            {"id": "1", "content": "Read the parser", "status": "completed"},
            {"id": "2", "content": "Move it to its own crate", "status": "in_progress"},
            {"id": "3", "content": "Run the tests", "status": "pending"},
            {"id": "4", "content": "Rewrite the old tokenizer", "status": "cancelled"},
        ]);
        ("todo_list", json!({"todos": todos}), json!({"todos": todos}))
    } else {
        let mut output: String = (1..=30).map(|n| format!("compiled module {n}\n")).collect();
        output.push_str(
            "  Local:   http://localhost:5173/\n  Docs:    https://vite.dev/guide/.\n  \
             Not a link: javascript:alert(1) http://user@example.com\n",
        );
        (
            "terminal",
            json!({"command": "npm run build"}),
            json!({"output": output, "exit_code": 0, "duration_ms": 2100}),
        )
    };
    Recording {
        prompt: "Build it.".into(),
        events: vec![
            Recorded::TurnStarted,
            Recorded::ToolStarted {
                tool: "a".into(),
                name: tool.into(),
                args,
            },
            Recorded::ToolCompleted {
                tool: "a".into(),
                name: tool.into(),
                text: result.to_string(),
                is_error: false,
            },
        ],
    }
}

fn readable_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("readable-story-{name}").into()),
        cx,
        |window, cx| {
            let replayed = name == "output" || name == "todo";
            let session = if replayed { "rec" } else { "history" };
            let backend = FixtureBackend::new(fixture::snapshot());
            backend.set_history("history", readable_history(name));
            backend.set_history("rec", Vec::new());
            let model = cx.new(|cx| {
                let mut model =
                    ThreadModel::new(session, backend as _, cx).with_clock(|| NOW_MS);
                if replayed {
                    model.replay_turn(&readable_recording(name), cx);
                    model.expand_all(cx);
                }
                model
            });
            ThreadView::new(model, None, window, cx)
        },
    );
    div()
        .id("thread-frame")
        .w(px(600.))
        .h(px(560.))
        .flex()
        .child(view)
        .probe()
        .into_any_element()
}

/// CP12.12: a long code block and a long output folded, addresses in the output as links, the
/// to-do list's card with the step at work, and a failed turn in plain words, its "Details"
/// closed and open.
pub static THREAD_READABLE: Story = Story {
    name: "thread-readable",
    title: "Thread: easier to read",
    size: (660., 600.),
    themes: Themes::T3,
    states: &[
        at_rest("code"),
        at_rest("output"),
        at_rest("todo"),
        at_rest("failed"),
        State {
            name: "failed-details",
            interaction: Interaction::Click("failure-details:2"),
        },
    ],
    render: readable_cell,
};
