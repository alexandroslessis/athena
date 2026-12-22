//! CP11.11, the skills of a sent message: each name that loaded one is a chip in the bubble, a
//! button that asks for the skill's text; the line it stands in is as tall as any other; find,
//! "Copy message" and a plain `/name` see the text as it was typed.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::thread::composer::mention::copied_skills;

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
