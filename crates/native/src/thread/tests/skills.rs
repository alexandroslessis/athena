//! CP11.11, the skills of a sent message: each name that loaded one is a chip in the bubble, a
//! button that asks for the skill's text; the line it stands in is as tall as any other; find,
//! "Copy message" and a plain `/name` see the text as it was typed.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::thread::composer::mention::copied_skills;
use athena_core::loaded::{LoadedBy, LoadedSkill};

const TEXT: &str = "Run /lint on the parser, then /deploy-checklist.\nThe log says /tmp is full.";

fn message(text: &str, skills: &[&str]) -> Vec<HistoryItem> {
    vec![HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS,
        row: Some(1),
        skills: skills.iter().map(|s| s.to_string()).collect(),
    }]
}

/// The names of the chips on screen, in order.
fn chips(rig: &mut Rig) -> Vec<String> {
    rig.layout()
        .dump()
        .entries
        .iter()
        .filter_map(|e| e.path.last())
        .filter(|n| n.starts_with("sent-skill"))
        .cloned()
        .collect()
}

#[core::prelude::v1::test]
fn a_sent_message_shows_its_skills_as_chips_and_a_click_asks_for_the_skill() {
    let mut rig = rig(
        "s",
        Some(message(TEXT, &["lint", "deploy-checklist"])),
        PAGE,
    );
    let found = chips(&mut rig);
    assert_eq!(found.len(), 2, "{found:?}");
    let asked = Rc::new(RefCell::new(Vec::new()));
    let heard = asked.clone();
    rig.cx.update(|cx| {
        cx.on_action(move |open: &OpenSkillInPanel, _| heard.borrow_mut().push(open.name.clone()));
    });
    rig.click(&found[1]);
    rig.click(&found[0]);
    assert_eq!(*asked.borrow(), ["deploy-checklist", "lint"]);
}

#[core::prelude::v1::test]
fn a_line_with_a_chip_is_as_tall_as_one_without() {
    let mut plain = rig("s", Some(message(TEXT, &[])), PAGE);
    assert!(chips(&mut plain).is_empty(), "a plain name is text");
    let mut with = rig(
        "s",
        Some(message(TEXT, &["lint", "deploy-checklist"])),
        PAGE,
    );
    let height = |rig: &mut Rig| {
        let key = rig.key_of(0);
        rig.layout()
            .bounds(&format!("user-bubble:{key}"))
            .size
            .height
            .as_f32()
    };
    let (a, b) = (height(&mut plain), height(&mut with));
    assert!((a - b).abs() < 0.6, "{a} against {b}");
}

#[core::prelude::v1::test]
fn copy_message_copies_the_typed_text_and_says_which_names_are_chips() {
    let mut rig = rig("s", Some(message(TEXT, &["lint"])), PAGE);
    let key = rig.key_of(0);
    let item = rig.read(|m, cx| m.copy_item(key, cx)).unwrap();
    assert_eq!(item.text().as_deref(), Some(TEXT));
    assert_eq!(copied_skills(&item), ["lint"]);
}

#[core::prelude::v1::test]
fn a_chip_reads_at_four_and_a_half_to_one_on_a_message_and_under_the_pointer() {
    use crate::design::tokens::Palette;
    for (palette, dark) in [(Palette::light(), false), (Palette::dark(), true)] {
        let ink = palette.info_foreground;
        let ground = palette.message_surface.over(palette.background);
        for ground in [ground, ink.with_alpha(31).over(ground)] {
            let ratio = timeline::contrast(ink, ground);
            assert!(ratio >= 4.5, "dark {dark}: {ratio:.2}:1");
        }
    }
}

// --- "Skill loaded" (CP11.12) -------------------------------------------------------------------

/// The names on the "Skill loaded" lines on screen, in order.
fn loaded_names(rig: &mut Rig) -> Vec<(String, String)> {
    rig.layout()
        .dump()
        .entries
        .iter()
        .filter(|e| {
            e.path
                .last()
                .is_some_and(|n| n.starts_with("loaded-skill:"))
        })
        .map(|e| (e.name(), e.label.clone().unwrap_or_default()))
        .collect()
}

fn labels(rig: &mut Rig) -> Vec<String> {
    loaded_names(rig)
        .into_iter()
        .map(|(_, label)| label)
        .collect()
}

fn skills_loaded(names: &[&str], by: LoadedBy) -> CoreEvent {
    CoreEvent::SkillsLoaded {
        session_id: "s".into(),
        skills: names
            .iter()
            .map(|name| LoadedSkill {
                name: name.to_string(),
                by,
            })
            .collect(),
    }
}

fn open_requests(rig: &mut Rig) -> Rc<RefCell<Vec<String>>> {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let heard = asked.clone();
    rig.cx.update(|cx| {
        cx.on_action(move |open: &OpenSkillInPanel, _| heard.borrow_mut().push(open.name.clone()));
    });
    asked
}

fn view_call(rig: &mut Rig, id: &str, name: &str) {
    let args = serde_json::json!({"name": name});
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: id.into(),
        name: "skill_view".into(),
        args,
    });
    rig.emit(CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: id.into(),
        name: "skill_view".into(),
        text: serde_json::json!({"success": true, "name": name, "content": "x"}).to_string(),
        is_error: false,
    });
}

#[core::prelude::v1::test]
fn a_message_that_came_with_skills_has_one_line_naming_them_and_a_click_opens_one() {
    let mut items = message("tidy the notes", &[]);
    items.push(HistoryItem::Skills {
        names: vec!["release-notes".into(), "lint".into()],
    });
    let mut rig = rig("s", Some(items), PAGE);
    let asked = open_requests(&mut rig);
    let found = loaded_names(&mut rig);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(
        labels(&mut rig),
        ["Open the skill release-notes", "Open the skill lint"]
    );
    let key = rig.key_of(1);
    // A quiet line: the names in the muted colour, lit while the pointer is on the line (CP12.8).
    let first = format!("loaded-skill:{}", crate::thread::skill_chip::loaded_id(key, 0));
    let (muted, lit) = rig.cx.update(|cx| {
        let palette = cx.design_theme().palette;
        (palette.muted_foreground, palette.info_foreground)
    });
    assert_eq!(rig.layout().get(&first).unwrap().text_color, Some(muted.hsla().into()));
    rig.hover(&format!("loaded-title:{key}"));
    assert_eq!(rig.layout().get(&first).unwrap().text_color, Some(lit.hsla().into()));
    rig.click(&format!(
        "loaded-skill:{}",
        crate::thread::skill_chip::loaded_id(key, 1)
    ));
    assert_eq!(*asked.borrow(), ["lint"]);
    let copied = rig.read(|m, cx| m.copy_text(key, cx));
    assert_eq!(
        copied.as_deref(),
        Some("Skills loaded: release-notes, lint")
    );
}

#[core::prelude::v1::test]
fn skills_that_arrive_in_a_turn_get_one_line_and_the_agents_views_no_line_of_their_own() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    rig.emit(started());
    let rows = |rig: &mut Rig| {
        rig.read(|m, _| {
            m.rows()
                .iter()
                .filter(|r| matches!(r.kind, RowKind::Skills { .. }))
                .count()
        })
    };
    rig.emit(skills_loaded(&["lint"], LoadedBy::Automatically));
    assert_eq!(rows(&mut rig), 1);
    assert_eq!(labels(&mut rig), ["Open the skill lint"]);
    // Told twice (the history read and the live event): still one line.
    rig.emit(skills_loaded(&["lint"], LoadedBy::Automatically));
    assert_eq!(rows(&mut rig), 1);
    // What `skill_view` reads is the work group's to show.
    rig.emit(skills_loaded(&["deploy"], LoadedBy::Agent));
    assert_eq!(rows(&mut rig), 1);
    let listed = rig.read(|m, _| {
        m.skills()
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(listed, ["lint", "deploy"]);
}

#[core::prelude::v1::test]
fn a_skill_view_is_a_line_not_a_card_and_two_of_one_skill_name_it_once() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    rig.emit(started());
    view_call(&mut rig, "a", "lint");
    assert_eq!(labels(&mut rig), ["Open the skill lint"]);
    let cards = |rig: &mut Rig| {
        rig.layout()
            .dump()
            .entries
            .iter()
            .filter(|e| e.path.last().is_some_and(|n| n.starts_with("entry-head:")))
            .count()
    };
    assert_eq!(cards(&mut rig), 0, "no card for the view alone");
    view_call(&mut rig, "b", "lint");
    view_call(&mut rig, "c", "deploy");
    assert_eq!(
        labels(&mut rig),
        ["Open the skill lint", "Open the skill deploy"]
    );
    assert_eq!(cards(&mut rig), 0);
    // A call that is not a view is drawn under the line, and counts as the group's one step.
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "terminal".into(),
        args: serde_json::json!({"command": "ls"}),
    });
    assert_eq!(
        labels(&mut rig),
        ["Open the skill lint", "Open the skill deploy"]
    );
    assert_eq!(cards(&mut rig), 1);
}

#[core::prelude::v1::test]
fn a_failed_view_or_a_supporting_file_stays_a_card() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    rig.emit(started());
    let args = serde_json::json!({"name": "lint", "file_path": "a.md"});
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "a".into(),
        name: "skill_view".into(),
        args,
    });
    rig.emit(CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: "a".into(),
        name: "skill_view".into(),
        text: serde_json::json!({"success": true, "name": "lint", "file": "a.md"}).to_string(),
        is_error: false,
    });
    assert!(labels(&mut rig).is_empty());
}

#[core::prelude::v1::test]
fn a_reopened_thread_shows_the_same_lines_from_what_is_stored() {
    let items = vec![
        HistoryItem::User {
            text: "tidy".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS,
            row: Some(0),
            skills: Vec::new(),
        },
        HistoryItem::Skills {
            names: vec!["lint".into()],
        },
        HistoryItem::Tool {
            id: "a".into(),
            name: "skill_view".into(),
            args: serde_json::json!({"name": "deploy"}),
            result: Some(
                serde_json::json!({"success": true, "name": "deploy", "content": "x"}).to_string(),
            ),
            is_error: false,
            at_ms: NOW_MS,
        },
    ];
    let mut rig = rig("s", Some(items), PAGE);
    assert_eq!(
        labels(&mut rig),
        ["Open the skill lint", "Open the skill deploy"]
    );
}

/// A steer is on screen from when it was sent, and is delivered after a tool result: its line goes
/// under it, not below what was streamed meanwhile (where the stored thread has it).
#[core::prelude::v1::test]
fn a_steers_line_stands_under_the_steers_message() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    rig.model(|m, _| m.expect_prompt("a", "the prompt"));
    rig.emit(started());
    rig.emit(skills_loaded(&["deploy"], LoadedBy::Automatically));
    rig.model(|m, cx| m.show_user_now("lint it too", cx));
    rig.emit(CoreEvent::TextDelta {
        session_id: "s".into(),
        text: "On it.".into(),
    });
    for _ in 0..2 {
        rig.emit(skills_loaded(&["lint"], LoadedBy::User));
    }
    let rows = rig.read(|m, _| {
        m.rows()
            .iter()
            .map(|r| match &r.kind {
                RowKind::User { text, .. } => format!("user {text}"),
                RowKind::Skills { names } => format!("skills {}", names.join(" ")),
                _ => "other".to_string(),
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(
        rows,
        [
            "user the prompt",
            "skills deploy",
            "user lint it too",
            "skills lint",
            "other"
        ]
    );
    // The reply goes on in its own row.
    rig.emit(CoreEvent::TextDelta {
        session_id: "s".into(),
        text: " Done.".into(),
    });
    assert_eq!(rig.read(|m, _| m.rows().len()), 5);
    assert_eq!(rig.rows_painted(), 5);
}

/// The details' list is read again when a compaction ends in the middle of a turn and when the
/// thread is read again, not only at the turn's end.
#[core::prelude::v1::test]
fn a_compaction_and_a_restart_read_the_threads_skills_again() {
    use athena_core::loaded::ThreadSkill;
    let stored = |name: &str| {
        vec![ThreadSkill {
            name: name.into(),
            by: vec![LoadedBy::User],
        }]
    };
    let listed = |rig: &mut Rig| {
        rig.read(|m, _| m.skills().iter().map(|s| s.name.clone()).collect::<Vec<_>>())
    };
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    rig.emit(started());
    rig.emit(skills_loaded(&["lint"], LoadedBy::User));
    assert_eq!(listed(&mut rig), ["lint"]);
    rig.backend.set_loaded_skills("s", stored("deploy"));
    rig.emit(CoreEvent::Status {
        session_id: "s".into(),
        kind: "compacted".into(),
        text: "Compacted.".into(),
    });
    rig.settle();
    assert_eq!(listed(&mut rig), ["deploy"]);
    rig.backend.set_loaded_skills("s", Vec::new());
    rig.model(|m, cx| m.restart(cx));
    rig.settle();
    assert!(listed(&mut rig).is_empty());
}
