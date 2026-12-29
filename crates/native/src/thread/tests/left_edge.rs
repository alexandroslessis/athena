//! CP11.10: every kind of row starts on one left edge (`thread/edge.rs`), and the notice about
//! untrusted content is a short line that counts its repeats and opens to every source. Selecting
//! and copying in those rows is in `menu_tests.rs`.

use serde_json::json;

use athena_core::CoreEvent;

use super::*;
use crate::design::button::Size as ButtonSize;
use crate::design::motion::DOTS_PAD;
use crate::thread::edge::{BLEED, NEST};

fn status(kind: &str, text: &str) -> CoreEvent {
    CoreEvent::Status {
        session_id: "s".into(),
        kind: kind.into(),
        text: text.into(),
    }
}

/// The notice the runtime sends after reading `sources` (oldest first).
fn untrusted(sources: &[&str]) -> CoreEvent {
    let mut taint = athena_tools::taint::Taint::default();
    for source in sources {
        taint.mark(source);
    }
    status(athena_tools::taint::STATUS_KIND, &taint.notice())
}

fn call(
    id: &str,
    name: &str,
    args: serde_json::Value,
    result: serde_json::Value,
) -> [CoreEvent; 2] {
    [
        CoreEvent::ToolStarted {
            session_id: "s".into(),
            tool_id: id.into(),
            name: name.into(),
            args,
        },
        CoreEvent::ToolCompleted {
            session_id: "s".into(),
            tool_id: id.into(),
            name: name.into(),
            text: result.to_string(),
            is_error: false,
        },
    ]
}

fn run(rig: &mut Rig, id: &str) {
    let ok = json!({"output": "ok", "exit_code": 0, "error": null});
    for event in call(id, "terminal", json!({"command": "make"}), ok) {
        rig.emit(event);
    }
}

/// What a row is, for the assertions.
fn kind(kind: &RowKind) -> &'static str {
    match kind {
        RowKind::User { .. } => "user",
        RowKind::Assistant { .. } => "reply",
        RowKind::Reasoning { .. } => "reasoning",
        RowKind::Work(_) => "work",
        RowKind::Footer(_) => "footer",
        RowKind::Failure { .. } => "error",
        RowKind::Notice { error: true, .. } => "error",
        RowKind::Notice {
            compaction: true, ..
        } => "compacting",
        RowKind::Notice { .. } => "notice",
        RowKind::Taint { .. } => "taint",
        RowKind::Command { .. } => "command",
        RowKind::Compaction { .. } => "compaction",
        RowKind::Skills { .. } => "skills",
        RowKind::Background(_) => "background",
    }
}

fn rows(rig: &mut Rig) -> Vec<(u64, &'static str)> {
    rig.read(|m, _| m.rows().iter().map(|r| (r.key, kind(&r.kind))).collect())
}

fn of(rows: &[(u64, &'static str)], wanted: &str) -> Vec<u64> {
    let keys: Vec<u64> = rows
        .iter()
        .filter(|(_, k)| *k == wanted)
        .map(|(key, _)| *key)
        .collect();
    assert!(!keys.is_empty(), "no {wanted} row in {rows:?}");
    keys
}

/// `name` starts `inset` px right of the lane of the row `key`.
fn starts_at(layout: &Layout, name: &str, key: u64, inset: f32) {
    let lane = layout.bounds(&format!("lane:{key}")).left().as_f32();
    let at = layout.bounds(name).left().as_f32();
    assert!(
        (at - lane - inset).abs() < 0.5,
        "{name} starts at {at}, {} from the edge, not {inset}",
        at - lane
    );
}

#[core::prelude::v1::test]
fn every_kind_of_row_starts_on_one_left_edge() {
    let items = vec![
        HistoryItem::User {
            text: "Earlier".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS,
            row: None,
            skills: Vec::new(),
        },
        HistoryItem::Compaction {
            tokens_before: 231_000,
            tokens_after: 40_000,
            at_ms: NOW_MS,
        },
        HistoryItem::Skills {
            names: vec!["release-notes".into()],
        },
        HistoryItem::Background {
            job: Arc::new(athena_tools::background_results::FinishedJob {
                id: "proc_1".into(),
                kind: athena_tools::background_results::JobKind::Process,
                name: "make".into(),
                call_id: Some("c1".into()),
                index: 0,
                ended_ms: NOW_MS,
                end: athena_tools::background_results::JobEnd::Completed,
                text: String::new(),
                message: None,
            }),
        },
    ];
    let mut rig = rig_sized("s", Some(items), PAGE, (800., 8000.), false);
    // Thinking, replies, calls of every kind, the footer with its changed files.
    rig.model(|m, cx| m.replay(&Recording::fixture(), cx));
    rig.emit(started());
    rig.emit(status("fallback", "Switched to the fallback model"));
    rig.emit(status("compacting", "Compacting the conversation"));
    run(&mut rig, "x");
    rig.emit(untrusted(&["a web page"]));
    rig.model(|m, cx| m.show_command_note("/usage", "Session usage", cx));
    rig.emit(text_delta("Done."));
    // The dots, while the turn still produces.
    let newest = rig.read(|m, _| m.rows().last().unwrap().key);
    starts_at(&rig.layout(), "activity-dots-box", newest, -DOTS_PAD);

    rig.emit(
        Recorded::TurnEnded {
            outcome: "error".into(),
            error: Some("The provider failed.".into()),
            text: String::new(),
            user_row: Some(3),
            last_row: Some(4),
            failure: None,
        }
        .to_core("s"),
    );
    rig.model(|m, cx| m.expand_all(cx));
    let all = rows(&mut rig);
    for key in of(&all, "reasoning") {
        rig.model(|m, cx| m.toggle_reasoning(key, cx));
    }
    for key in of(&all, "taint") {
        rig.model(|m, cx| m.toggle_notice(key, cx));
    }
    let layout = rig.layout();

    for key in of(&all, "reply") {
        starts_at(&layout, &format!("assistant-body:{key}"), key, 0.);
    }
    for key in of(&all, "background") {
        starts_at(&layout, &format!("job-line:{key}"), key, -BLEED);
        starts_at(&layout, &format!("job-icon:{key}"), key, 0.);
        starts_at(&layout, &format!("job-words:{key}"), key, NEST);
    }
    for key in of(&all, "reasoning") {
        starts_at(&layout, &format!("reasoning-icon:{key}"), key, 0.);
        starts_at(&layout, &format!("reasoning-content:{key}"), key, NEST);
    }
    let (mut calls, mut subtasks) = (0, 0);
    for key in of(&all, "work") {
        if layout.get(&format!("work-label:{key}")).is_ok() {
            starts_at(&layout, &format!("work-head:{key}"), key, -BLEED);
            starts_at(&layout, &format!("work-label:{key}"), key, 0.);
        }
        let entries: Vec<u64> = rig.read(|m, _| match &m.rows()[m.index_of(key).unwrap()].kind {
            RowKind::Work(g) => g.entries.iter().map(|e| e.key).collect(),
            _ => Vec::new(),
        });
        for e in entries {
            // A subagent's line starts as any call's.
            let subtask = e << 16;
            if layout.get(&format!("subtask:{subtask}")).is_ok() {
                subtasks += 1;
                starts_at(&layout, &format!("subtask:{subtask}"), key, -BLEED);
                starts_at(&layout, &format!("subtask-icon:{subtask}"), key, 0.);
                starts_at(&layout, &format!("subtask-title:{subtask}"), key, NEST);
                continue;
            }
            // The list scrolls after six lines: the later ones may be out of it.
            if layout.get(&format!("entry-icon:{e}")).is_err() {
                continue;
            }
            calls += 1;
            starts_at(&layout, &format!("entry-head:{e}"), key, -BLEED);
            starts_at(&layout, &format!("entry-icon:{e}"), key, 0.);
            if layout.get(&format!("entry-body:{e}")).is_ok() {
                starts_at(&layout, &format!("entry-body:{e}"), key, NEST);
            }
        }
    }
    assert!(calls >= 6, "{calls} call lines in view");
    assert!(subtasks > 0, "a subagent's line");
    let mut retries = 0;
    for key in of(&all, "footer") {
        if layout.get(&format!("changed-files:{key}")).is_ok() {
            starts_at(&layout, &format!("changed-files:{key}"), key, 0.);
        }
        let retry = format!("retry:{key}");
        retries += usize::from(layout.get(&retry).is_ok());
        // The first of the actions stands on the edge: the glyph of the reply's copy button, or
        // the box of the Retry a failed or stopped turn keeps in sight.
        if let Some(answer) = rig.read(|m, _| m.answer_of(key)) {
            let copy = format!("copy-message:{answer}");
            let kept = layout
                .get(&retry)
                .is_ok_and(|r| r.bounds.left() < layout.bounds(&copy).left());
            match kept {
                true => starts_at(&layout, &retry, key, -ButtonSize::Xs.inset(false)),
                false => starts_at(&layout, &copy, key, -ButtonSize::Xs.inset(true)),
            }
        }
    }
    assert!(retries > 0, "a footer offers Retry");
    for key in of(&all, "skills") {
        starts_at(&layout, &format!("loaded-icon:{key}"), key, 0.);
    }
    for key in of(&all, "notice") {
        starts_at(&layout, &format!("notice-text:{key}"), key, 0.);
    }
    for key in of(&all, "error") {
        starts_at(&layout, &format!("failure-icon:{key}"), key, 0.);
        starts_at(&layout, &format!("failure-title:{key}"), key, NEST);
    }
    for key in of(&all, "compacting") {
        starts_at(&layout, &format!("notice-icon:{key}"), key, 0.);
        starts_at(&layout, &format!("notice-text:{key}"), key, NEST);
    }
    for key in of(&all, "taint") {
        starts_at(&layout, &format!("taint-text:{key}"), key, 0.);
        starts_at(&layout, &format!("taint-body:{key}"), key, 0.);
    }
    for key in of(&all, "command") {
        starts_at(&layout, &format!("command-note:{key}"), key, 0.);
    }
    for key in of(&all, "compaction") {
        starts_at(&layout, &format!("compaction:{key}"), key, 0.);
    }
    let mut check = layout.check();
    check.no_overflow("timeline");
    check.assert();
}

#[core::prelude::v1::test]
fn the_notice_about_untrusted_content_counts_its_repeats_and_opens_to_every_source() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    rig.emit(started());
    for id in ["a", "b", "c"] {
        run(&mut rig, id);
        rig.emit(untrusted(&["a web page", "results from MCP server calc"]));
    }
    // One run of calls, one notice.
    let all = rows(&mut rig);
    assert_eq!(
        all.iter().map(|r| r.1).collect::<Vec<_>>(),
        ["work", "taint"]
    );
    let note = all[1].0;
    let read = |rig: &mut Rig, key: u64| {
        rig.read(|m, _| match &m.rows()[m.index_of(key).unwrap()].kind {
            RowKind::Taint {
                short, count, open, ..
            } => (short.to_string(), *count, *open),
            _ => unreachable!(),
        })
    };
    assert_eq!(
        read(&mut rig, note),
        (
            "Ran after untrusted content. Read MCP server calc, a web page".to_string(),
            3,
            false
        )
    );
    // The same sources read in another order are the same notice; other sources are not.
    rig.emit(untrusted(&["results from MCP server calc", "a web page"]));
    assert_eq!(read(&mut rig, note).1, 4);
    rig.emit(untrusted(&["a web page"]));
    let all = rows(&mut rig);
    assert_eq!(
        all.iter().map(|r| r.1).collect::<Vec<_>>(),
        ["work", "taint", "taint"]
    );
    // The next call still joins the run above the notices.
    run(&mut rig, "d");
    assert_eq!(rows(&mut rig).len(), 3);

    // Closed: the short line, the count and "Details"; no source list.
    let layout = rig.layout();
    let (text, count) = (format!("taint-text:{note}"), format!("taint-count:{note}"));
    let (details, body) = (
        format!("taint-details:{note}"),
        format!("taint-body:{note}"),
    );
    let mut check = layout.check();
    check.same_row(&text, &count).same_row(&text, &details);
    check.assert();
    assert!(layout.get(&body).is_err(), "closed");
    assert!(
        layout.get(&format!("taint-count:{}", all[2].0)).is_err(),
        "once: no count"
    );

    rig.click(&details);
    assert!(read(&mut rig, note).2);
    rig.layout().bounds(&body);
    // What a copy of the whole note takes: the short line and every source.
    let copied = rig.read(|m, cx| m.copy_text(note, cx)).unwrap();
    assert_eq!(
        copied,
        "Ran after untrusted content. Read MCP server calc, a web page\n\
         What was read, newest first:\n- results from MCP server calc\n- a web page"
    );
    rig.click(&details);
    assert!(rig.layout().get(&body).is_err(), "closed again");

    // Another turn says it again.
    rig.emit(ended());
    rig.emit(started());
    rig.emit(untrusted(&["a web page", "results from MCP server calc"]));
    let newest = rows(&mut rig).pop().unwrap();
    assert_eq!(newest.1, "taint");
    assert_ne!(newest.0, note);
    assert_eq!(read(&mut rig, newest.0).1, 1);
    assert_eq!(read(&mut rig, note).1, 4, "the old one is as it was");
}

/// The hover fill of a call's line and of the notice's "Details" reaches out past the edge, and
/// nothing cuts it: the work list and the timeline, which clip, hold it whole.
#[core::prelude::v1::test]
fn a_hover_fill_reaches_past_the_edge_and_is_not_cut() {
    for width in [360., 800., 1200.] {
        let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (width, 800.), false);
        rig.emit(started());
        run(&mut rig, "a");
        rig.emit(untrusted(&["a web page"]));
        run(&mut rig, "b");
        rig.model(|m, cx| m.open_groups(cx));
        let all = rows(&mut rig);
        let (work, note) = (of(&all, "work")[0], of(&all, "taint")[0]);
        let entry = rig.read(|m, _| match &m.rows()[m.index_of(work).unwrap()].kind {
            RowKind::Work(g) => g.entries[0].key,
            _ => unreachable!(),
        });
        let palette = rig.cx.update(|cx| cx.design_theme().palette);
        let (head, toggle) = (format!("entry-head:{entry}"), format!("taint-details:{note}"));

        rig.hover(&head);
        let layout = rig.layout();
        let mut check = layout.check();
        check
            .background(&head, palette.accent.hsla())
            .inside(&head, &format!("work-list:{work}"))
            .inside(&head, "timeline");
        check.assert();
        starts_at(&layout, &head, work, -BLEED);

        rig.hover(&toggle);
        let layout = rig.layout();
        let mut check = layout.check();
        check
            .background(&toggle, palette.muted.hsla().opacity(0.3))
            .inside(&toggle, "timeline");
        check.assert();
    }
}

#[core::prelude::v1::test]
fn a_long_notice_wraps_inside_a_narrow_thread() {
    let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (360., 800.), false);
    rig.emit(started());
    let outside = format!(
        r"a file outside the working folder (C:\x\{}.txt)",
        "n".repeat(120)
    );
    let sources = [
        outside.as_str(),
        "results from MCP server a-server-with-a-rather-long-name",
        "a web page",
    ];
    rig.emit(untrusted(&sources));
    rig.emit(untrusted(&sources));
    let note = rows(&mut rig)[0].0;
    rig.click(&format!("taint-details:{note}"));
    let layout = rig.layout();
    let lane = format!("lane:{note}");
    let mut check = layout.check();
    for part in ["taint-text", "taint-count", "taint-body"] {
        check.inside(&format!("{part}:{note}"), &lane);
    }
    check.assert();
    // The toggle's hover fill reaches its own 4 px past the edge, never past the lane's right.
    let toggle = layout.bounds(&format!("taint-details:{note}"));
    assert!(toggle.right() <= layout.bounds(&lane).right() + px(0.5));
}
