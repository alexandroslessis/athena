//! CP11.11 in a headless window: the `/` menu anywhere in a message, a skill as a chip (picked or
//! typed by hand, deleted by one Backspace, copied, pasted, kept in the draft and the queue), and
//! what a message with skills sends. The trigger's own table is in `mention.rs`; what the core
//! makes of the names is tested there and, against a real core, in `real_tests.rs`.

use gpui_kit::ClipboardItem;

use super::*;
use crate::thread::composer::data::SendRequest;
use crate::thread::composer::mention::{CommandOrigin, CommandSpec, Typed};

/// A composer whose catalog has the skills `deploy-checklist` and `lint`.
fn skills_rig() -> Rig {
    let rig = rig();
    let mut catalog = FixtureBackend::default_catalog();
    catalog.push(CommandSpec::from_core(
        "lint",
        "Lints",
        CommandOrigin::Skill,
    ));
    rig.backend.set_catalog(catalog);
    rig
}

impl Rig {
    fn chip_texts(&mut self) -> Vec<String> {
        self.chips().into_iter().map(|(_, text)| text).collect()
    }

    fn typed(&mut self) -> Typed {
        self.view_read(|v, cx| v.typed(cx))
    }

    fn requests(&self) -> Vec<SendRequest> {
        self.ops()
            .into_iter()
            .filter_map(|op| match op {
                ComposerOp::Send { request, .. } => Some(request),
                _ => None,
            })
            .collect()
    }

    fn set_typed(&mut self, typed: Typed) {
        let view = self.view.clone();
        self.with_window(move |window, cx| {
            view.update(cx, |v, cx| {
                v.set_typed(&typed, window, cx);
                v.focus_input(window, cx);
            })
        });
    }
}

fn typed(text: &str, skills: &[&str]) -> Typed {
    let skills: Vec<String> = skills.iter().map(|s| s.to_string()).collect();
    Typed::new(text, &skills)
}

#[core::prelude::v1::test]
fn a_slash_in_the_middle_of_a_message_lists_the_skills_only_and_a_pick_is_a_chip() {
    let mut rig = skills_rig();
    rig.type_text("fix the bug, then /");
    assert_eq!(rig.entries(), ["deploy-checklist", "lint"]);
    rig.type_text("li");
    assert_eq!(rig.entries()[0], "lint");
    rig.press("enter");
    assert_eq!(rig.text(), "fix the bug, then /lint ");
    assert_eq!(rig.chip_texts(), ["/lint"]);
    assert!(!rig.drawer_open(), "the pick closes the menu");
    assert!(rig.requests().is_empty(), "and sends nothing");
    // On a new line too; a path or an address opens nothing.
    rig.set_text("");
    rig.type_text("one");
    rig.press("shift-enter");
    rig.type_text("/dep");
    assert_eq!(rig.entries(), ["deploy-checklist"]);
    for text in ["see src/li", "https://li", "read /home/li"] {
        rig.set_text("");
        rig.type_text(text);
        assert!(!rig.drawer_open(), "{text}");
    }
    // A lone slash of a sentence that names no skill keeps no empty drawer over the text.
    rig.set_text("");
    rig.type_text("this /qqq");
    assert!(!rig.drawer_open());
    rig.set_text("");
    rig.type_text("/qqq");
    assert!(rig.present("suggest-empty"), "at the start it says so");
}

#[core::prelude::v1::test]
fn a_picked_skill_at_the_start_is_a_chip_with_its_hint_and_one_backspace_removes_it() {
    let mut rig = skills_rig();
    rig.type_text("/dep");
    rig.press("enter");
    assert_eq!(rig.text(), "/deploy-checklist ");
    assert_eq!(rig.chip_texts(), ["/deploy-checklist"]);
    assert!(!rig.drawer_open());
    assert_eq!(rig.hint().as_deref(), Some("[what to do with it]"));
    // The hint stands right after the chip and its space, on its line.
    let layout = rig.layout();
    let (chip, hint) = (
        layout.bounds("mention-chip:0"),
        layout.bounds("composer-hint"),
    );
    let gap = (hint.left() - chip.right()).as_f32();
    assert!((0. ..12.).contains(&gap), "gap {gap}");
    let off = (hint.center().y - chip.center().y).as_f32();
    assert!(off.abs() < 2., "{off}: {hint:?} {chip:?}");
    rig.press("backspace");
    assert_eq!(rig.text(), "/deploy-checklist");
    assert_eq!(rig.hint(), None);
    rig.press("backspace");
    assert_eq!(rig.text(), "", "the chip goes as one");
    // Undo brings the chip back as a chip.
    rig.press("ctrl-z");
    assert_eq!(rig.chip_texts(), ["/deploy-checklist"]);
}

#[core::prelude::v1::test]
fn a_click_on_a_skill_chip_asks_for_its_text() {
    let mut rig = skills_rig();
    rig.set_typed(typed("use /lint here", &["lint"]));
    let asked = Rc::new(RefCell::new(Vec::new()));
    let heard = asked.clone();
    rig.cx.update(|cx| {
        cx.on_action(move |open: &crate::thread::OpenSkillInPanel, _| {
            heard.borrow_mut().push(open.name.clone())
        });
    });
    rig.click("mention-chip:4");
    assert_eq!(*asked.borrow(), ["lint"]);
    assert_eq!(rig.typed(), typed("use /lint here", &["lint"]));
}

#[core::prelude::v1::test]
fn a_name_typed_by_hand_is_a_chip_at_the_space_if_there_is_such_a_skill() {
    let mut rig = skills_rig();
    rig.type_text("run /lint");
    assert!(rig.chips().is_empty(), "not while it is typed");
    rig.type_text(" ");
    assert_eq!(rig.chip_texts(), ["/lint"]);
    assert_eq!(rig.typed(), typed("run /lint ", &["lint"]));
    // No such skill, a command, and a path stay text.
    for text in ["run /nothing", "run /plan", "see docs/lint", "see /lint/x"] {
        rig.set_text("");
        rig.type_text(text);
        rig.type_text(" ");
        assert!(rig.chips().is_empty(), "{text}");
    }
    // Written before text that is there already.
    rig.set_text("the parser");
    rig.press("home");
    rig.type_text("/lint");
    rig.type_text(" ");
    assert_eq!(rig.typed(), typed("/lint the parser", &["lint"]));
}

#[core::prelude::v1::test]
fn a_name_typed_while_the_skills_are_read_is_a_chip_once_they_are_known() {
    let mut rig = skills_rig();
    rig.focus_input();
    // The keys come one after another, and the catalog's read has not run yet.
    let window = rig.window;
    for keys in ["run /lint", " ", "then /linty", " ", "go"] {
        rig.cx
            .update_window(window, |_, window, cx| window.input(keys, cx))
            .unwrap();
    }
    assert!(rig.chips().is_empty(), "nothing is known yet");
    rig.settle();
    assert_eq!(rig.text(), "run /lint then /linty go");
    assert_eq!(rig.chip_texts(), ["/lint"]);
}

#[core::prelude::v1::test]
fn a_space_after_a_pasted_name_does_not_make_it_a_chip() {
    let mut rig = skills_rig();
    rig.type_text("x ");
    rig.cx.update(|cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("it failed in /lint".to_string()))
    });
    rig.press("ctrl-v");
    rig.type_text(" ");
    assert_eq!(rig.text(), "x it failed in /lint ");
    assert!(rig.chips().is_empty());
    // Not after an edit before it either, nor in a draft that comes back as text.
    rig.press("backspace");
    rig.press("home");
    rig.type_text("so ");
    rig.press("end");
    rig.type_text(" ");
    assert_eq!(rig.text(), "so x it failed in /lint ");
    assert!(rig.chips().is_empty());
    // A name typed after it is one.
    rig.type_text("/lint");
    rig.type_text(" ");
    assert_eq!(rig.chips().len(), 1);
    assert_eq!(rig.chips()[0].0, 24..29);
    rig.set_text("see /lint");
    rig.press("end");
    rig.type_text(" ");
    assert!(rig.chips().is_empty());
}

#[core::prelude::v1::test]
fn a_pasted_name_is_text_and_loads_nothing_but_a_copied_chip_is_one_again() {
    let mut rig = skills_rig();
    rig.type_text("/");
    rig.set_text("");
    rig.cx.update(|cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(
            "logs say /lint failed ".to_string(),
        ))
    });
    rig.press("ctrl-v");
    assert_eq!(rig.text(), "logs say /lint failed ");
    assert!(rig.chips().is_empty());
    rig.press("enter");
    let sent = rig.requests().pop().unwrap();
    assert_eq!(sent.text, "logs say /lint failed", "sent as it is");
    assert!(sent.skills.is_empty() && sent.display.is_none());

    // Copied from the composer, the chip comes back, beside a plain one that stays plain.
    rig.set_typed(typed("use /lint", &["lint"]));
    rig.press("ctrl-a");
    rig.press("ctrl-c");
    let copied = rig.cx.update(|cx| cx.read_from_clipboard()).unwrap();
    assert_eq!(copied.text().as_deref(), Some("use /lint"));
    rig.set_text("plain /lint, ");
    rig.press("end");
    rig.press("ctrl-v");
    assert_eq!(rig.text(), "plain /lint, use /lint");
    assert_eq!(rig.chips().len(), 1);
    assert_eq!(rig.chips()[0].0, 17..22);

    // Cut and pasted back.
    rig.set_typed(typed("use /lint now", &["lint"]));
    rig.press("ctrl-a");
    rig.press("ctrl-x");
    assert_eq!(rig.text(), "");
    rig.press("ctrl-v");
    assert_eq!(rig.typed(), typed("use /lint now", &["lint"]));
}

#[core::prelude::v1::test]
fn two_skills_in_one_message_are_loaded_and_the_row_shows_what_was_typed() {
    let mut rig = skills_rig();
    rig.type_text("run /li");
    rig.press("enter");
    rig.type_text("and then /dep");
    rig.press("enter");
    rig.type_text("for v2");
    let text = "run /lint and then /deploy-checklist for v2";
    assert_eq!(rig.text(), text);
    rig.press("enter");
    let sent = rig.requests().pop().unwrap();
    assert_eq!(sent.skills, ["lint", "deploy-checklist"]);
    assert_eq!(sent.display.as_deref(), Some(text));
    assert!(sent.text.contains("[lint loaded]"));
    assert!(sent.text.contains("[deploy-checklist loaded]"));
    assert_eq!(rig.text(), "", "the input is cleared");
    let id = rig.admission_of_last_send();
    rig.emit(started(&id));
    assert_eq!(rig.last_user_row().as_deref(), Some(text));
    let thread = rig.thread.clone().unwrap();
    let skills = rig.read(|cx| match &thread.read(cx).rows().last().unwrap().kind {
        RowKind::User { skills, .. } => skills.clone(),
        _ => Vec::new(),
    });
    assert_eq!(skills, ["lint", "deploy-checklist"]);
}

#[core::prelude::v1::test]
fn a_skill_that_cannot_be_loaded_refuses_the_send_and_keeps_the_text_with_its_chip() {
    let mut rig = skills_rig();
    rig.set_typed(typed("run /lint now", &["lint"]));
    rig.backend
        .fail_with(Some("The skill /lint could not be loaded."));
    rig.press("enter");
    assert!(rig.requests().is_empty());
    assert_eq!(rig.typed(), typed("run /lint now", &["lint"]));
    assert_eq!(
        rig.notices().last().unwrap().1,
        "Could not send the message"
    );
}

#[core::prelude::v1::test]
fn a_chip_written_against_is_set_apart_so_its_skill_still_loads() {
    let mut rig = skills_rig();
    rig.set_typed(typed("/lint", &["lint"]));
    rig.press("home");
    rig.type_text("x");
    rig.press("end");
    rig.type_text("y");
    assert_eq!(rig.text(), "x/linty");
    assert_eq!(rig.typed(), typed("x /lint y", &["lint"]));
    rig.press("enter");
    let sent = rig.requests().pop().unwrap();
    assert_eq!(sent.display.as_deref(), Some("x /lint y"));
    assert_eq!(rig.text(), "", "and the input is cleared");
}

#[core::prelude::v1::test]
fn the_draft_the_queue_and_an_edit_keep_the_chips() {
    let mut rig = skills_rig();
    rig.set_typed(typed("use /lint", &["lint"]));
    rig.press("end");
    rig.type_text("!");
    let draft = rig
        .events
        .borrow()
        .iter()
        .rev()
        .find_map(|e| match e {
            ComposerViewEvent::Draft { draft, .. } => Some(draft.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(draft, typed("use /lint!", &["lint"]));
    // Through `native-ui.json` and back.
    let mut drafts = data::Drafts::default();
    drafts.set("t1", draft.clone(), 1);
    let json = serde_json::to_string(&drafts).unwrap();
    let read: data::Drafts = serde_json::from_str(&json).unwrap();
    assert_eq!(read.typed("t1"), Some(&draft));

    // Queued behind a running turn: the card shows what was typed, and an edit starts from it.
    let mut rig = running_rig(Vec::new());
    rig.set_typed(typed(
        "then /deploy-checklist please",
        &["deploy-checklist"],
    ));
    rig.press("enter");
    let queue = rig.controls().queue;
    assert_eq!(
        queue[0].typed(),
        typed("then /deploy-checklist please", &["deploy-checklist"])
    );
    let id = queue[0].id.clone();
    rig.model(|m, cx| m.begin_edit(&id, cx));
    assert_eq!(rig.chip_texts(), ["/deploy-checklist"]);
    rig.press("end");
    rig.type_text(" now");
    rig.press("enter");
    let replaced = rig
        .ops()
        .into_iter()
        .find_map(|op| match op {
            ComposerOp::Queue {
                op: QueueOp::Replace { text, .. },
                ..
            } => Some(text),
            _ => None,
        })
        .unwrap();
    assert!(replaced.starts_with("then /deploy-checklist please now"));
    assert!(
        replaced.contains("[deploy-checklist loaded]"),
        "loaded again"
    );
    assert_eq!(
        rig.controls().queue[0].typed(),
        typed("then /deploy-checklist please now", &["deploy-checklist"])
    );
}

/// CP11.12: another program may add or remove a skill at any time, so the menu reads the list each
/// time it opens; the list it had stays on screen until the new one is there.
#[core::prelude::v1::test]
fn each_time_the_menu_opens_the_list_is_read_again_and_the_old_one_stays_meanwhile() {
    let mut rig = skills_rig();
    rig.type_text("/lin");
    assert_eq!(rig.entries(), ["lint"]);
    rig.set_text("");
    assert!(!rig.drawer_open());
    // Another program adds a skill and removes one.
    let mut catalog = FixtureBackend::default_catalog();
    catalog.push(CommandSpec::from_core(
        "linty-new",
        "Added",
        CommandOrigin::Skill,
    ));
    rig.backend.set_catalog(catalog);
    rig.focus_input();
    let window = rig.window;
    rig.cx
        .update_window(window, |_, window, cx| window.input("/lin", cx))
        .unwrap();
    assert_eq!(rig.entries(), ["lint"], "the list it had, meanwhile");
    rig.settle();
    assert_eq!(rig.entries(), ["linty-new"]);
}

/// CP11.12: a name typed by hand for a skill added since the last look becomes a chip once the list
/// read on opening the menu is there.
#[core::prelude::v1::test]
fn a_new_skills_name_typed_by_hand_is_a_chip_once_the_list_is_read_again() {
    let mut rig = skills_rig();
    rig.type_text("/lin");
    rig.set_text("");
    let mut catalog = FixtureBackend::default_catalog();
    catalog.push(CommandSpec::from_core(
        "fresh-steps",
        "Added",
        CommandOrigin::Skill,
    ));
    rig.backend.set_catalog(catalog);
    rig.focus_input();
    let window = rig.window;
    for keys in ["run /fresh-steps", " "] {
        rig.cx
            .update_window(window, |_, window, cx| window.input(keys, cx))
            .unwrap();
    }
    rig.settle();
    assert_eq!(rig.chip_texts(), ["/fresh-steps"]);
}

/// A name the list already has does not wait for the list being read again: Enter right after the
/// space still sends the skill.
#[core::prelude::v1::test]
fn a_known_skills_name_is_a_chip_at_once_while_the_list_is_read_again() {
    let mut rig = skills_rig();
    rig.type_text("/lin");
    rig.set_text("");
    rig.focus_input();
    let window = rig.window;
    for keys in ["run /lint", " "] {
        rig.cx
            .update_window(window, |_, window, cx| window.input(keys, cx))
            .unwrap();
    }
    assert_eq!(rig.chip_texts(), ["/lint"], "before the new list is there");
    rig.settle();
    assert_eq!(rig.typed(), typed("run /lint ", &["lint"]));
}

/// The first row keeps the highlight when the list read again puts another command before it.
#[core::prelude::v1::test]
fn enter_picks_the_command_that_was_highlighted_when_the_list_changes() {
    let mut rig = skills_rig();
    rig.type_text("/lin");
    rig.set_text("");
    let mut catalog = FixtureBackend::default_catalog();
    for name in ["lin", "lint"] {
        catalog.push(CommandSpec::from_core(name, "x", CommandOrigin::Skill));
    }
    rig.backend.set_catalog(catalog);
    rig.focus_input();
    let window = rig.window;
    rig.cx
        .update_window(window, |_, window, cx| window.input("/lin", cx))
        .unwrap();
    assert_eq!(rig.view_read(|v, cx| v.highlighted(cx)), 0);
    rig.settle();
    assert_eq!(rig.entries(), ["lin", "lint"]);
    assert_eq!(rig.view_read(|v, cx| v.highlighted(cx)), 1, "still /lint");
}

/// Before the first read the menu has the built-in commands only: the best match of the whole list
/// is highlighted when it comes, not the one that was first until then.
#[core::prelude::v1::test]
fn the_first_list_highlights_its_best_match() {
    let mut rig = skills_rig();
    rig.type_text("/in");
    assert_eq!(rig.entries().first().map(String::as_str), Some("init"));
    assert_eq!(rig.view_read(|v, cx| v.highlighted(cx)), 0);
}
