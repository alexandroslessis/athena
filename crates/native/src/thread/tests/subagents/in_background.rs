//! Background subagents in the thread (CP11.25): one that goes on after its call and its turn,
//! also one read back from the store; their questions when a turn ends; the strip over the
//! composer; and the row that says the agent was told, with the turn it may start.

use athena_core::delegation::BackgroundChild;
use athena_tools::background_results::{FinishedJob, JobEnd, JobKind};

use super::super::background::Strip;
use super::*;

/// What the call answers at once.
fn sent(count: usize) -> Value {
    let subagents: Vec<Value> = (0..count)
        .map(|i| {
            json!({"task_index": i, "subagent_id": format!("sa-{i}"), "goal": "one", "model": "m",
                "effort": null, "status": "running"})
        })
        .collect();
    json!({"background": true, "subagents": subagents, "note": "They run in the background."})
}

fn sent_away(call: &str, count: usize) -> CoreEvent {
    CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: call.into(),
        name: "delegate_task".into(),
        text: sent(count).to_string(),
        is_error: false,
    }
}

fn starts(index: usize) -> CoreEvent {
    let extra = json!({"status": "running", "background": true, "goal": "one"});
    child("subagent.start", index, extra)
}

fn ends(index: usize, status: &str, summary: &str) -> CoreEvent {
    let extra = json!({"status": status, "summary": summary, "duration_seconds": 12.0,
        "tool_count": 1, "background": true});
    child("subagent.complete", index, extra)
}

/// Two subagents in the background, their call and its turn over.
fn two_away() -> Both {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(starts(0));
    rig.emit(sent_away("d", 2));
    // The second one's start comes after its call's end.
    rig.emit(starts(1));
    rig.emit(ended());
    rig
}

fn states(rig: &mut Both) -> [(Status, bool); 2] {
    [0, 1].map(|i| card(rig, i, |task, _| (task.status, task.stopped)))
}

fn job(kind: JobKind, id: &str, call: &str, end: JobEnd) -> FinishedJob {
    FinishedJob {
        id: id.into(),
        kind,
        name: "Look at the parser".into(),
        call_id: Some(call.into()),
        index: 0,
        ended_ms: NOW_MS,
        end,
        text: "Found.".into(),
        message: None,
    }
}

fn told_of(jobs: Vec<FinishedJob>, starts_turn: bool) -> CoreEvent {
    CoreEvent::BackgroundDelivered {
        session_id: "s".into(),
        jobs: Arc::new(jobs),
        starts_turn,
    }
}

#[core::prelude::v1::test]
fn a_background_card_goes_on_after_its_call_and_its_turn() {
    let mut rig = two_away();
    assert!(!rig.read(|m, _| m.is_live()));
    assert_eq!(states(&mut rig), [(Status::Running, false); 2]);
    rig.emit(steps(0, 1, vec![(0, said("alpha"))]));
    rig.emit(steps(1, 1, vec![(0, said("beta"))]));
    rig.emit(steps(0, 2, vec![(0, more(" and on"))]));
    assert_eq!(written(&mut rig, 0), ["alpha and on"]);
    open(&mut rig, 1);
    assert_eq!(texts(&mut rig, 1), ["beta"]);
    assert!(shows(&mut rig, "subagent-meta").unwrap().ends_with("In background"));
    // The next turn runs beside them, and its Stop is not theirs.
    rig.emit(started());
    rig.emit(steps(1, 2, vec![(0, more("!"))]));
    rig.emit(ended());
    assert_eq!(texts(&mut rig, 1), ["beta!"]);
    open(&mut rig, 0);
    rig.click("subagent-stop");
    assert_eq!(rig.backend.composer_ops().len(), 1);
    rig.emit(ends(0, "interrupted", ""));
    rig.emit(ends(1, "completed", "found"));
    assert_eq!(states(&mut rig), [(Status::Failed, true), (Status::Done, false)]);
}

/// The user stopped the turn before the call had its result, and the start came after that.
#[core::prelude::v1::test]
fn a_start_after_the_turn_ended_still_finds_its_card() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(ended());
    assert_eq!(states(&mut rig), [(Status::Failed, true); 2]);
    rig.emit(starts(0));
    assert_eq!(states(&mut rig), [(Status::Running, false), (Status::Failed, true)]);
    // Their logs say it when the thread is opened again.
    let running = |index| SubagentLog {
        state: SubagentState::Running,
        ended_ms: None,
        background: true,
        ..kept(index, SubagentState::Completed, "")
    };
    rig.backend.set_history("s", stored(&["one", "two"], None));
    rig.backend.set_subagent_log(running(0));
    rig.backend.set_subagent_log(kept(1, SubagentState::Interrupted, ""));
    reopen(&mut rig);
    assert_eq!(states(&mut rig), [(Status::Running, false), (Status::Failed, true)]);
    rig.emit(ends(0, "completed", "found"));
    assert_eq!(states(&mut rig)[0], (Status::Done, false));
}

/// Some providers use a call's id again: the turn gives the call a new one, and its result, which
/// comes before its subagents start, names that.
#[core::prelude::v1::test]
fn a_call_with_a_new_id_takes_its_result_before_its_subagents_start() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(sent_away("d_2", 2));
    let found = rig.read(|m, _| {
        let entries = m.rows().iter().filter_map(|row| match &row.kind {
            RowKind::Work(group) => group.entries.first(),
            _ => None,
        });
        entries.map(|e| (e.call_id.clone(), e.card.status)).collect::<Vec<_>>()
    });
    assert_eq!(found, [("d_2".to_string(), Status::Done)]);
}

/// A thread opened again: the call's result says only that they were started, their logs say what
/// became of each.
#[core::prelude::v1::test]
fn a_reopened_thread_learns_from_the_logs_which_still_run() {
    let mut rig = both("other", Vec::new());
    let mut items = stored(&["one", "two"], None);
    if let HistoryItem::Tool { result, .. } = &mut items[0] {
        *result = Some(sent(2).to_string());
    }
    rig.backend.set_history("s", items);
    let running = SubagentLog {
        state: SubagentState::Running,
        ended_ms: None,
        first: 0,
        background: true,
        ..kept(0, SubagentState::Completed, "")
    };
    rig.backend.set_subagent_log(running);
    rig.backend.set_subagent_log(kept(1, SubagentState::Failed, "refused"));
    reopen(&mut rig);
    assert_eq!(states(&mut rig), [(Status::Running, false), (Status::Failed, false)]);
    open(&mut rig, 0);
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
    rig.emit(steps(0, 6, vec![(1, more(" and more"))]));
    assert_eq!(texts(&mut rig, 0), ["What it wrote and more"]);
    rig.emit(ends(0, "completed", "found"));
    assert_eq!(states(&mut rig)[0], (Status::Done, false));
}

/// The end comes while the log is being read, which still says that it runs.
#[core::prelude::v1::test]
fn an_end_during_the_reading_of_the_log_is_not_lost() {
    let mut rig = both("other", Vec::new());
    let mut items = stored(&["one", "two"], None);
    if let HistoryItem::Tool { result, .. } = &mut items[0] {
        *result = Some(sent(2).to_string());
    }
    rig.backend.set_history("s", items);
    reopen(&mut rig);
    // No log yet: a card at rest.
    assert_eq!(states(&mut rig), [(Status::Done, false); 2]);
    rig.emit(starts(0));
    assert_eq!(states(&mut rig)[0], (Status::Running, false));
    rig.emit(ends(1, "failed", "refused"));
    assert_eq!(states(&mut rig)[1], (Status::Failed, false));

    let mut run = ChildRun::default();
    let mut task = Subtask::new("one");
    (task.background, task.status) = (true, Status::Done);
    assert!(run.want() && run.listens(&task));
    task.end("failed");
    run.end(&task, NOW_MS);
    let log = SubagentLog {
        state: SubagentState::Running,
        ended_ms: None,
        background: true,
        ..kept(0, SubagentState::Completed, "")
    };
    run.arrived(Some(log));
    run.tell(&mut task, false, false);
    assert_eq!(task.status, Status::Failed);
    assert!(!run.listens(&task));
}

// --- their questions ----------------------------------------------------------------------------

#[core::prelude::v1::test]
fn a_background_question_stays_when_the_turn_ends_and_holds_up_none() {
    let asks_behind = |index: usize, id: &str| match asks(index, id) {
        CoreEvent::ApprovalRequested {
            session_id,
            prompt_id,
            command,
            description,
            choices,
            asker: Some(asker),
        } => CoreEvent::ApprovalRequested {
            session_id,
            prompt_id,
            command,
            description,
            choices,
            asker: Some(athena_core::Asker { background: true, ..asker }),
        },
        _ => unreachable!(),
    };
    let waits =
        |rig: &mut Both| says(rig, "subtask-preview", 0).as_deref() == Some("Waiting for you");
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(starts(0));
    rig.emit(starts(1));
    rig.emit(sent_away("d", 2));
    rig.emit(asks_behind(0, "p0"));
    assert!(waits(&mut rig));
    assert!(rig.read(|m, _| m.activity_row().is_some()), "the turn goes on");
    rig.emit(ended());
    rig.emit(CoreEvent::Idle { session_id: "s".into() });
    assert!(waits(&mut rig));
    rig.emit(answered("p0"));
    assert!(!waits(&mut rig));
}

// --- the strip ------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_strip_lists_background_subagents_with_stop_and_a_jump() {
    let mut rig = two_away();
    let strip = Strip::over(&mut rig);
    let head = |strip: &Strip, rig: &mut Both| strip.label(rig, "background-head");
    assert_eq!(head(&strip, &mut rig).as_deref(), Some("2 running in background"));
    strip.click(&mut rig, "background-head");
    strip
        .layout(&mut rig)
        .check()
        .inside("background-row:0", "background-list")
        .inside("background-row:1", "background-list")
        .apart("background-row:0", "background-row:1")
        .same_row("background-command:0", "background-stop:0")
        .same_row("background-stop:0", "background-show:0")
        .assert();
    let tip = strip.label(&mut rig, "background-show:1");
    assert_eq!(tip.as_deref(), Some("Show in the right panel"));
    strip.click(&mut rig, "background-show:1");
    assert_eq!(strip.shown(), [("d".to_string(), 1)]);
    // Stop is one for the panel and the strip.
    strip.click(&mut rig, "background-stop:0");
    open(&mut rig, 0);
    rig.click("subagent-stop");
    let stop = ComposerOp::StopSubagent {
        session: "s".into(),
        id: "sa-0".into(),
    };
    assert_eq!(rig.backend.composer_ops(), [stop]);
    let label = strip.label(&mut rig, "background-stop:0");
    assert_eq!(label.as_deref(), Some("Stopping..."));
    rig.emit(ends(0, "interrupted", ""));
    assert_eq!(head(&strip, &mut rig).as_deref(), Some("1 running in background"));
    // A list read before that end does not bring it back.
    let listed = |index: usize| BackgroundChild {
        subagent_id: format!("sa-{index}"),
        call: "d".into(),
        index,
        title: "one".into(),
        started_ms: NOW_MS,
        run: 1,
    };
    rig.backend.set_background_subagents("s", vec![listed(0), listed(1)]);
    rig.model(|m, cx| m.restart(cx));
    assert_eq!(head(&strip, &mut rig).as_deref(), Some("1 running in background"));
    rig.emit(ends(1, "completed", "found"));
    assert!(strip.layout(&mut rig).get("background-strip").is_err());
}

/// Its call is on a page not loaded yet: Stop works all the same, and the panel has it.
#[core::prelude::v1::test]
fn a_running_subagent_far_up_the_thread_is_stopped_and_found_from_the_strip() {
    let mut rig = both("other", Vec::new());
    let mut items = stored(&["one"], None);
    if let HistoryItem::Tool { result, .. } = &mut items[0] {
        *result = Some(sent(1).to_string());
    }
    items.extend(fixture::long_history(PAGE * 3));
    rig.backend.set_history("s", items);
    let listed = BackgroundChild {
        subagent_id: "sa-0".into(),
        call: "d".into(),
        index: 0,
        title: "one".into(),
        started_ms: NOW_MS - 5_000,
        run: 1,
    };
    rig.backend.set_background_subagents("s", vec![listed]);
    reopen(&mut rig);
    let strip = Strip::over(&mut rig);
    strip.click(&mut rig, "background-head");
    strip.click(&mut rig, "background-stop:0");
    assert_eq!(rig.backend.composer_ops().len(), 1);
    strip.click(&mut rig, "background-show:0");
    let shown = strip.shown();
    assert_eq!(shown, [("d".to_string(), 0)]);
    let open = OpenSubagent {
        call: "d".into(),
        index: 0,
        delegation: None,
    };
    let panel = rig.panel.clone();
    rig.with_window(|_, cx| panel.update(cx, |panel, cx| panel.open_subagent(&open, cx)));
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("one"));
}

// --- the agent is told -----------------------------------------------------------------------------

fn line_keys(rig: &mut Rig) -> Vec<u64> {
    rig.read(|m, _| {
        let lines = m.rows().iter().filter(|r| matches!(r.kind, RowKind::Background(_)));
        lines.map(|r| r.key).collect()
    })
}

#[core::prelude::v1::test]
fn a_woken_turn_starts_with_a_line_that_leads_to_the_panel_and_has_no_retry() {
    let mut rig = two_away();
    rig.emit(ends(0, "completed", "found"));
    rig.emit(started());
    let told = told_of(vec![job(JobKind::Subagent, "sa-0", "d", JobEnd::Completed)], true);
    rig.emit(told.clone());
    // Heard twice, it is one line.
    rig.emit(told);
    rig.emit(text_delta("It is blue."));
    // What the user steers in has its place in the turn's end.
    rig.emit(CoreEvent::SteerDelivered {
        session_id: "s".into(),
        admission_id: "q".into(),
        text: "And red?".into(),
        skills: Vec::new(),
        message_id: Some("m9".into()),
    });
    rig.emit(
        Recorded::TurnEnded {
            outcome: "complete".into(),
            error: None,
            text: "It is blue.".into(),
            user_row: Some(7),
            last_row: Some(9),
        }
        .to_core("s"),
    );
    let steered = rig.read(|m, _| {
        m.rows().iter().rev().find_map(|row| match &row.kind {
            RowKind::User { row, .. } => Some(*row),
            _ => None,
        })
    });
    assert_eq!(steered, Some(Some(7)));
    let lines = line_keys(&mut rig);
    assert_eq!(lines.len(), 1);
    let line = lines[0];
    let copied = rig.read(|m, cx| m.copy_text(line, cx));
    assert_eq!(
        copied.as_deref(),
        Some("Background task finished: Look at the parser")
    );
    let footer = rig.read(|m, _| m.rows().last().unwrap().key);
    let layout = rig.layout();
    assert!(layout.get(&format!("retry:{footer}")).is_err());
    assert!(layout.get(&format!("branch:{footer}")).is_ok());
    layout
        .check()
        .inside(&format!("job-line:{line}"), &format!("row:{line}"))
        .same_row(&format!("job-icon:{line}"), &format!("job-words:{line}"))
        .same_row(&format!("job-words:{line}"), &format!("job-name:{line}"))
        .apart(&format!("job-words:{line}"), &format!("job-name:{line}"))
        .assert();
    rig.click(&format!("job-line:{line}"));
    assert_eq!(shows(&mut rig, "subagent-title").as_deref(), Some("one"), "the panel shows it");
}

/// A retry of a message drops the turns background work started after it as well, though nobody
/// typed anything there: it asks first.
#[core::prelude::v1::test]
fn a_retry_that_drops_a_woken_turn_asks_first() {
    let reply = |text: &str| HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS,
    };
    let footer = |user_row, last_row| HistoryItem::TurnFooter {
        files: Vec::new(),
        user_row,
        last_row: Some(last_row),
    };
    let items = vec![
        HistoryItem::User {
            text: "Look into it".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS,
            row: Some(1),
            skills: Vec::new(),
        },
        reply("One looks."),
        footer(Some(1), 2),
        HistoryItem::Background {
            job: Arc::new(job(JobKind::Subagent, "sa-0", "d", JobEnd::Completed)),
        },
        reply("It is blue."),
        footer(None, 4),
    ];
    let mut rig = rig_sized("s", Some(items), PAGE, (700., 600.), false);
    let typed = rig.key_of(0);
    rig.hover(&format!("user:{typed}"));
    rig.click(&format!("retry-prompt:{typed}"));
    assert!(rig.layout().get(&format!("retry-ask-text:{typed}")).is_ok());
    assert!(rig.backend.thread_ops().is_empty(), "nothing sent yet");
    assert_eq!(rig.read(|m, _| m.later_prompts(typed)), 1);
}

/// The same from the store, where the turns are told apart by who started them.
#[core::prelude::v1::test]
fn a_stored_woken_turn_has_its_line_and_its_own_footer() {
    use athena_core::transcript::{BackgroundEntry, Entry, MessageEntry, Speaker};
    let message = |speaker, text: &str, row_id| {
        Entry::Message(MessageEntry {
            speaker,
            text: text.into(),
            reasoning: None,
            timestamp: 1_700_000_000.,
            row_id,
            failed_turn: None,
            compaction: None,
            skills: Vec::new(),
        })
    };
    let told = |id: &str, starts_turn| {
        Entry::Background(BackgroundEntry {
            jobs: vec![job(JobKind::Process, id, "c1", JobEnd::Failed)],
            starts_turn,
        })
    };
    let entries = [
        message(Speaker::User, "build", 0),
        told("proc_1", false),
        message(Speaker::Assistant, "It runs.", 2),
        told("proc_2", true),
        message(Speaker::Assistant, "It is built.", 4),
    ];
    let items = crate::thread::data::items_from_entries(&entries, |_, _| Vec::new());
    let kinds: Vec<_> = items
        .iter()
        .map(|item| match item {
            HistoryItem::User { .. } => "user".to_string(),
            HistoryItem::Assistant { .. } => "reply".to_string(),
            HistoryItem::Background { job } => job.id.clone(),
            HistoryItem::TurnFooter { user_row, last_row, .. } => {
                format!("footer {user_row:?} {last_row:?}")
            }
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "user",
            "proc_1",
            "reply",
            "footer Some(0) Some(2)",
            "proc_2",
            "reply",
            "footer None Some(4)"
        ]
    );
    let mut rig = rig("s", Some(items), PAGE);
    let footers: Vec<u64> = rig.read(|m, _| {
        let footers = m.rows().iter().filter(|r| matches!(r.kind, RowKind::Footer(_)));
        footers.map(|r| r.key).collect()
    });
    let layout = rig.layout();
    assert!(layout.get(&format!("retry:{}", footers[0])).is_ok());
    assert!(layout.get(&format!("retry:{}", footers[1])).is_err());
}

/// A long command's line is one line, whatever the width, and says how it ended.
#[core::prelude::v1::test]
fn a_long_name_is_cut_and_each_end_has_its_words() {
    let ends = [JobEnd::Completed, JobEnd::Failed, JobEnd::Stopped, JobEnd::Closed];
    let items = ends.iter().enumerate().map(|(i, end)| {
        let mut job = job(JobKind::Process, &format!("proc_{i}"), "c1", *end);
        job.name = "cargo test --workspace --all-features -- --nocapture ".repeat(6);
        HistoryItem::Background { job: Arc::new(job) }
    });
    let mut rig = rig_sized("s", Some(items.collect()), PAGE, (420., 600.), false);
    let lines = line_keys(&mut rig);
    assert_eq!(lines.len(), 4);
    let layout = rig.layout();
    for key in lines {
        let line = layout.bounds(&format!("job-line:{key}"));
        assert!(line.size.height < px(30.), "{line:?}");
        within_bleed(&layout, &format!("job-line:{key}"), &format!("lane:{key}"));
        layout
            .check()
            .inside(&format!("job-name:{key}"), &format!("job-line:{key}"))
            .assert();
    }
}
