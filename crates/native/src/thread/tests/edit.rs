//! CP11.17: a sent message edited in place. The pencil and what it says when it can't be used, the
//! editor (its text, chips and attachments, its keys, the dimmed rows below), the question before a
//! send that leaves something as it is, the rows when the new turn starts, and what is left when
//! a step fails: everything.

use std::cell::RefCell;
use std::rc::Rc;

use athena_core::{EditEffects, StayingFile, TurnEnd, WhyStays};
use gpui_kit::{Focusable as _, test::TestWindowExt as _};

use super::timeline::{reply_item, user_item};
use super::*;
use crate::model::backend::ThreadOp;
use crate::thread::composer::data::SendRequest;
use crate::thread::composer::mention::Typed;
use crate::thread::composer::{ComposerViewEvent, view::bind};
use crate::thread::data::FileChip;
use crate::thread::model::editing::{ANOTHER, COMPACTED, TURN_RUNS};

/// Three turns.
fn turns() -> Vec<HistoryItem> {
    vec![
        user_item("first question", 1),
        reply_item("first reply"),
        user_item("second question", 3),
        reply_item("second reply"),
        user_item("third question", 5),
        reply_item("third reply"),
    ]
}

fn edit_rig(items: Vec<HistoryItem>) -> Rig {
    let mut rig = rig("s", Some(items), PAGE);
    rig.cx.update(bind);
    rig
}

fn effects() -> EditEffects {
    EditEffects {
        put_back: Vec::new(),
        staying: vec![StayingFile {
            path: "a.txt".into(),
            why: WhyStays::ChangedSince,
        }],
        commands: vec!["cargo test".into()],
        ..Default::default()
    }
}

impl Rig {
    fn texts(&mut self) -> Vec<String> {
        self.read(|m, cx| {
            m.rows()
                .iter()
                .map(|r| match &r.kind {
                    RowKind::User { text, .. } => format!("user:{text}"),
                    RowKind::Assistant { body } => format!("reply:{}", body.text(cx)),
                    RowKind::Notice { text, .. } => format!("notice:{text}"),
                    RowKind::Failure { failure, .. } => format!("notice:{}", failure.plain()),
                    _ => "other".into(),
                })
                .collect()
        })
    }

    /// Clicks the pencil of row `ix`.
    fn edit(&mut self, ix: usize) {
        let key = self.key_of(ix);
        self.hover(&format!("user:{key}"));
        self.click(&format!("edit-prompt:{key}"));
    }

    fn editor(&mut self) -> Option<Entity<ComposerView>> {
        let view = self.view.clone();
        self.cx.update(|cx| view.read(cx).editor().cloned())
    }

    fn written(&mut self) -> String {
        let editor = self.editor().expect("an editor");
        self.cx.update(|cx| editor.read(cx).text(cx))
    }

    /// Presses `keys` as the window would get them, wherever the keyboard is.
    fn keys(&mut self, keys: &str) {
        self.with_window(|window, cx| window.press(keys, cx));
    }

    fn type_text(&mut self, text: &str) {
        self.with_window(|window, cx| window.input(text, cx));
    }

    fn shown(&mut self, name: &str) -> bool {
        self.layout().get(name).is_ok()
    }

    fn label(&mut self, name: &str) -> String {
        let layout = self.layout();
        layout.get(name).unwrap().label.clone().unwrap_or_default()
    }

    /// The edits the backend was asked for: the request and whether it was agreed to.
    fn edits(&mut self) -> Vec<(usize, SendRequest, bool)> {
        self.backend
            .thread_ops()
            .into_iter()
            .filter_map(|op| match op {
                ThreadOp::Edit {
                    sent,
                    request,
                    agreed,
                } => Some((sent.row, request, agreed)),
                _ => None,
            })
            .collect()
    }

    /// The turn of the newest edit starts, after the core's word that it cut the thread.
    fn edited_turn_starts(&mut self) {
        let id = self.edits().last().expect("an edit").1.admission_id.clone();
        self.thread_cut();
        self.emit(CoreEvent::TurnStarted {
            session_id: "s".into(),
            admission_id: id,
        });
    }

    /// Opens row `ix` and does `then` with its editor before any attachment has been read.
    fn edit_at_once(
        &mut self,
        ix: usize,
        then: impl FnOnce(&mut ComposerView, &mut Window, &mut gpui_kit::Context<ComposerView>),
    ) {
        let (key, view, model) = (self.key_of(ix), self.view.clone(), self.model.clone());
        self.cx
            .update_window(self.window, |_, _, cx| {
                model.update(cx, |m, cx| m.begin_edit(key, cx))
            })
            .unwrap();
        self.with_window(|window, cx| {
            let editor = view.read(cx).editor().cloned().expect("an editor");
            editor.update(cx, |e, cx| {
                assert!(e.model().read(cx).preparing() > 0, "not read yet");
                then(e, window, cx)
            });
        });
    }

    fn thread_cut(&mut self) {
        self.emit(CoreEvent::ThreadCut {
            session_id: "s".into(),
        });
    }

    /// The titles and texts of the toasts the editor asks for from now on.
    fn notices(&mut self) -> Rc<RefCell<Vec<String>>> {
        let editor = self.editor().expect("an editor");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let kept = seen.clone();
        self.cx.update(|cx| {
            cx.subscribe(&editor, move |_, event: &ComposerViewEvent, _| {
                if let ComposerViewEvent::Notice(spec) = event {
                    kept.borrow_mut().push(format!("{spec:?}"));
                }
            })
            .detach()
        });
        seen
    }
}

fn given_back(error: &str) -> CoreEvent {
    let CoreEvent::TurnEnded {
        session_id,
        status,
        end,
    } = ended()
    else {
        unreachable!("an end")
    };
    CoreEvent::TurnEnded {
        session_id,
        status,
        end: Box::new(TurnEnd {
            error: Some(error.into()),
            restored: true,
            files_left: vec!["C:/work/src/a.rs".into()],
            ..*end
        }),
    }
}

// --- the pencil -----------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn every_message_has_a_pencil_beside_retry_which_opens_it_in_place() {
    let mut rig = edit_rig(turns());
    for ix in [0, 2, 4] {
        let key = rig.key_of(ix);
        assert_eq!(rig.label(&format!("edit-prompt:{key}")), "Edit message");
        let layout = rig.layout();
        let mut check = layout.check();
        check
            .same_row(
                &format!("retry-prompt:{key}"),
                &format!("edit-prompt:{key}"),
            )
            .same_row(
                &format!("edit-prompt:{key}"),
                &format!("copy-message:{key}"),
            );
        check.assert();
    }
    let (first, second, third) = (rig.key_of(0), rig.key_of(2), rig.key_of(4));
    let bubble = rig.layout().bounds(&format!("user-bubble:{second}"));
    rig.edit(2);
    assert_eq!(rig.written(), "second question");
    let layout = rig.layout();
    assert!(layout.get(&format!("user-bubble:{second}")).is_err());
    let lane = layout.bounds(&format!("lane:{second}"));
    let card = layout.bounds("message-edit");
    assert!(
        (card.right() - lane.right()).abs() < px(1.),
        "at the bubble's edge"
    );
    // In the bubble's place; a bubble narrower than the editor's least width grows to it.
    assert!((card.top() - bubble.top()).abs() < px(1.), "{card:?} {bubble:?}");
    assert!((card.right() - bubble.right()).abs() < px(1.), "{card:?} {bubble:?}");
    assert!(
        (card.size.width - bubble.size.width.max(px(200.))).abs() < px(1.),
        "{card:?} {bubble:?}"
    );
    // The input keeps 10 px at its sides of its own: its text is 12 px in, as the bubble's was.
    let input = layout.bounds("message-edit-input");
    assert!((input.left() - card.left() - px(2.)).abs() < px(1.), "{input:?}");
    assert!((input.right() - card.right() - px(8.)).abs() < px(1.), "{input:?}");
    let mut check = layout.check();
    check
        .inside("message-edit", &format!("lane:{second}"))
        .inside("message-edit-actions", "message-edit")
        .same_row("message-edit-cancel", "message-edit-send")
        .apart("message-edit-input", "message-edit-actions")
        .no_overflow("message-edit");
    check.assert();
    assert!(
        layout.dump().entries.iter().any(|e| {
            e.role.as_deref() == Some("MultilineTextInput")
                && e.label.as_deref() == Some("Edit message")
        }),
        "the input has a name"
    );
    // The two are words.
    assert_eq!(rig.label("message-edit-send"), "Send");
    assert_eq!(rig.label("message-edit-cancel"), "Cancel");
    // Only what comes after it is dimmed.
    let reply = rig.key_of(3);
    for (key, dimmed) in [
        (first, false),
        (second, false),
        (reply, true),
        (third, true),
    ] {
        assert_eq!(rig.shown(&format!("dimmed:{key}")), dimmed, "{key}");
    }
    // One at a time, and no Retry meanwhile.
    assert_eq!(rig.label(&format!("edit-prompt:{first}")), ANOTHER);
    assert!(!rig.shown(&format!("retry-prompt:{first}")));
    rig.click(&format!("edit-prompt:{first}"));
    assert_eq!(rig.written(), "second question");
    assert!(rig.edits().is_empty(), "nothing was asked of the core");
}

#[core::prelude::v1::test]
fn a_message_is_not_edited_while_a_turn_runs_or_before_a_compaction() {
    let mut items = turns();
    items.insert(
        4,
        HistoryItem::Compaction {
            tokens_before: 90_000,
            tokens_after: 12_000,
            at_ms: NOW_MS,
        },
    );
    let mut rig = edit_rig(items);
    let (first, second, third) = (rig.key_of(0), rig.key_of(2), rig.key_of(5));
    for key in [first, second] {
        assert_eq!(rig.label(&format!("edit-prompt:{key}")), COMPACTED);
        rig.click(&format!("edit-prompt:{key}"));
        assert!(rig.editor().is_none());
    }
    assert_eq!(rig.label(&format!("edit-prompt:{third}")), "Edit message");
    rig.emit(started());
    rig.model(|m, cx| m.show_user("a new one", NOW_MS, cx));
    let newest = rig.read(|m, _| m.rows().last().unwrap().key);
    for key in [third, newest] {
        assert_eq!(rig.label(&format!("edit-prompt:{key}")), TURN_RUNS);
        rig.click(&format!("edit-prompt:{key}"));
        assert!(rig.editor().is_none());
    }
}

// --- the keys -------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn enter_sends_shift_enter_is_a_new_line_and_escape_cancels() {
    let mut rig = edit_rig(turns());
    rig.edit(2);
    let (palette, second) = (rig.cx.update(|cx| cx.design_theme().palette), rig.key_of(2));
    let border = |rig: &mut Rig| rig.layout().get("message-edit").unwrap().border;
    assert_eq!(border(&mut rig), Some(palette.ring.hsla().into()));
    let height = rig.layout().bounds("message-edit").size.height;
    // The keyboard is in it, with the caret at the end.
    rig.type_text(", again");
    rig.keys("shift-enter");
    rig.type_text("in two lines");
    assert_eq!(rig.written(), "second question, again\nin two lines");
    assert!(rig.edits().is_empty());
    // Its row grows with it: the reply below moves down.
    let layout = rig.layout();
    assert!(layout.bounds("message-edit").size.height > height + px(15.));
    let reply = rig.read(|m, _| m.rows()[3].key);
    layout
        .check()
        .apart(&format!("lane:{second}"), &format!("lane:{reply}"))
        .assert();
    // The edit stays open while the keyboard is elsewhere.
    let home = rig.cx.update(|cx| rig.view.focus_handle(cx));
    rig.with_window(|window, cx| window.focus(&home, cx));
    assert_eq!(
        border(&mut rig),
        Some(palette.muted_foreground.hsla().into())
    );
    assert_eq!(rig.written(), "second question, again\nin two lines");
    rig.click("message-edit-input");
    assert_eq!(border(&mut rig), Some(palette.ring.hsla().into()));
    rig.keys("escape");
    assert!(rig.editor().is_none());
    assert!(
        rig.cx
            .update_window(rig.window, |_, window, _| home.is_focused(window))
            .unwrap(),
        "the thread has the keyboard again"
    );
    assert!(rig.shown(&format!("user-bubble:{second}")));
    assert_eq!(
        rig.texts()[2],
        "user:second question",
        "left as it was sent"
    );
    assert!(
        rig.shown(&format!("retry-prompt:{second}")),
        "Retry is back"
    );
    // Opened again it starts from the message, and unchanged text sends too.
    rig.edit(2);
    assert_eq!(rig.written(), "second question");
    rig.keys("enter");
    let edits = rig.edits();
    assert_eq!(edits.len(), 1);
    assert_eq!(
        (edits[0].0, edits[0].1.text.as_str()),
        (3, "second question")
    );
    // Its send is on its way: neither sent twice nor cancelled.
    rig.keys("enter");
    rig.keys("escape");
    assert_eq!(rig.edits().len(), 1);
    assert!(rig.editor().is_some());
}

#[core::prelude::v1::test]
fn escape_closes_the_menu_first_and_a_message_with_a_command_opens_without_one() {
    let mut items = turns();
    items[2] = user_item("/pl", 3);
    let mut rig = edit_rig(items);
    rig.edit(2);
    assert!(
        !rig.shown("composer-suggest"),
        "not opened by the message's own text"
    );
    let editor = rig.editor().unwrap();
    rig.with_window(|window, cx| editor.update(cx, |e, cx| e.set_text("", window, cx)));
    rig.type_text("/pla");
    assert!(rig.shown("composer-suggest"));
    rig.keys("escape");
    assert!(!rig.shown("composer-suggest"));
    assert_eq!(rig.written(), "/pla", "still open");
    // What sends no message is neither listed nor run.
    let listed: Vec<String> = rig.cx.update(|cx| {
        let commands = editor.read(cx).model().read(cx).commands();
        commands.into_iter().map(|c| c.name).collect()
    });
    assert!(listed.contains(&"plan".to_string()));
    for name in ["new", "compact", "usage"] {
        assert!(!listed.contains(&name.to_string()), "{name}");
    }
    let notices = rig.notices();
    rig.with_window(|window, cx| {
        editor.update(cx, |e, cx| {
            e.set_text("/compact", window, cx);
            e.submit(false, window, cx);
        })
    });
    assert!(rig.edits().is_empty());
    assert!(notices.borrow()[0].contains("/compact sends no message"));
    rig.keys("escape");
    assert!(rig.editor().is_none());
}

#[core::prelude::v1::test]
fn a_click_on_the_dimmed_rows_cancels_unless_something_was_written() {
    let mut rig = edit_rig(turns());
    let reply = rig.key_of(3);
    rig.edit(2);
    rig.click(&format!("dimmed:{reply}"));
    assert!(rig.editor().is_none());
    rig.edit(2);
    rig.type_text("!");
    rig.click(&format!("dimmed:{reply}"));
    assert_eq!(rig.written(), "second question!");
    // The keyboard is back in it.
    rig.type_text("?");
    assert_eq!(rig.written(), "second question!?");
    rig.click("message-edit-cancel");
    assert!(rig.editor().is_none());
}

#[core::prelude::v1::test]
fn the_menu_opens_where_there_is_room() {
    let items = (0..6).flat_map(|i| {
        [
            user_item(&format!("question {i}"), 2 * i + 1),
            reply_item("a reply"),
        ]
    });
    let mut rig = edit_rig(items.collect());
    // The thread opens at its end; its first message is at the window's top once scrolled there.
    for (ix, below) in [(10, false), (0, true)] {
        if below {
            rig.model(|m, cx| {
                let list = m.scroller().clone();
                list.update(cx, |list, cx| list.scroll_to_item(ix, cx));
            });
        }
        rig.edit(ix);
        let editor = rig.editor().unwrap();
        rig.with_window(|window, cx| editor.update(cx, |e, cx| e.set_text("", window, cx)));
        rig.type_text("/p");
        let layout = rig.layout();
        let (menu, card) = (
            layout.bounds("composer-suggest"),
            layout.bounds("message-edit"),
        );
        if below {
            assert!(menu.top() >= card.bottom(), "{menu:?} under {card:?}");
        } else {
            assert!(menu.bottom() <= card.top(), "{menu:?} over {card:?}");
        }
        assert!(
            menu.top() >= px(0.) && menu.bottom() <= px(600.),
            "{menu:?}"
        );
        // It takes the click, not the dimmed rows under it.
        rig.click("suggest-item:0");
        assert_eq!(rig.written(), "/plan ");
        rig.click("message-edit-cancel");
    }
}

// --- what is sent ---------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_rows_from_the_message_on_go_when_the_new_turn_starts() {
    let mut rig = edit_rig(turns());
    rig.edit(2);
    rig.type_text(", better");
    rig.click("message-edit-send");
    let before = turns().len();
    assert_eq!(
        rig.texts().len(),
        before,
        "nothing goes before the core cut the thread"
    );
    rig.edited_turn_starts();
    assert_eq!(
        rig.texts(),
        [
            "user:first question",
            "reply:first reply",
            "user:second question, better",
        ]
    );
    assert!(!rig.shown("message-edit"));
    let marks = rig.read(|m, _| m.marks().len());
    assert_eq!(marks, 2, "the navigator follows");
    rig.emit(text_delta("A better reply"));
    rig.emit(ended());
    assert!(rig.editor().is_none(), "the edit is over");
    assert_eq!(rig.texts()[..4][3], "reply:A better reply");
    // The next one can be edited.
    let first = rig.key_of(0);
    assert_eq!(rig.label(&format!("edit-prompt:{first}")), "Edit message");
}

#[core::prelude::v1::test]
fn the_chips_and_attachments_of_the_message_are_carried_over() {
    let mut items = turns();
    items[2] = HistoryItem::User {
        text: "/deploy this".into(),
        images: fixture::images(),
        files: Vec::new(),
        at_ms: NOW_MS,
        row: Some(3),
        skills: vec!["deploy".into()],
    };
    let mut rig = edit_rig(items);
    rig.edit(2);
    let editor = rig.editor().unwrap();
    let typed = rig.cx.update(|cx| editor.read(cx).typed(cx));
    assert_eq!(
        typed,
        Typed::new("/deploy this".to_string(), &["deploy".to_string()])
    );
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("composer-attachments", "message-edit")
        .no_overflow("message-edit");
    check.assert();
    // One is taken out; the other goes with the message.
    let removed = rig.cx.update(|cx| {
        let model = editor.read(cx).model().clone();
        let id = model.read(cx).attachments()[0].id;
        model.update(cx, |m, cx| m.remove_attachment(id, cx));
        id
    });
    rig.settle();
    assert!(!rig.shown(&format!("attach-tile:{removed}")));
    rig.keys("enter");
    let edits = rig.edits();
    let names: Vec<&str> = edits[0]
        .1
        .attachments
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names.len(), 1);
    assert_eq!(edits[0].1.skills, ["deploy"]);
}

#[core::prelude::v1::test]
fn a_message_whose_attachments_cannot_be_read_is_not_opened_without_them() {
    let mut items = turns();
    items[2] = HistoryItem::User {
        text: "look".into(),
        images: fixture::images(),
        files: Vec::new(),
        at_ms: NOW_MS,
        row: Some(3),
        skills: Vec::new(),
    };
    let mut rig = edit_rig(items);
    rig.backend.fail_with(Some("The store could not be read."));
    rig.edit(2);
    assert!(rig.editor().is_none());
    assert!(rig.edits().is_empty());
}

/// A message with a picture, and a file that is `there` or was deleted since.
fn with_attachments(there: bool) -> Vec<HistoryItem> {
    let mut items = turns();
    items[2] = HistoryItem::User {
        text: "look".into(),
        images: fixture::images()[..1].to_vec(),
        files: vec![FileChip {
            name: "notes.txt".into(),
            size: there.then_some(12),
        }],
        at_ms: NOW_MS,
        row: Some(3),
        skills: Vec::new(),
    };
    items
}

/// Enter right after a paste, while the message's own attachments and the pasted one are still
/// being read: the send waits for all of them.
#[core::prelude::v1::test]
fn a_send_waits_for_what_was_just_added() {
    let dir = athena_testdir::tempdir().unwrap();
    let added = dir.path().join("added.txt");
    std::fs::write(&added, "more").unwrap();
    for paste_first in [true, false] {
        let mut rig = edit_rig(with_attachments(true));
        let path = added.clone();
        rig.edit_at_once(2, |editor, window, cx| {
            if paste_first {
                editor.attach_paths(vec![path.clone()], cx);
            }
            editor.submit(false, window, cx);
            if !paste_first {
                editor.attach_paths(vec![path], cx);
            }
        });
        let edits = rig.edits();
        assert_eq!(edits.len(), 1, "sent once");
        let mut names: Vec<&str> = edits[0]
            .1
            .attachments
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        names.sort();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(names.contains(&"added.txt"), "{names:?}");
    }
}

/// An attachment that is gone: a send that waited does not go without it, as it would delete the
/// turns after the message first. Sent again, it is the user's choice.
#[core::prelude::v1::test]
fn a_send_that_waited_does_not_go_without_an_attachment_that_is_gone() {
    let mut rig = edit_rig(with_attachments(false));
    rig.edit_at_once(2, |editor, window, cx| editor.submit(false, window, cx));
    assert!(rig.edits().is_empty(), "not sent");
    assert_eq!(rig.written(), "look");
    rig.keys("enter");
    assert_eq!(rig.edits()[0].1.attachments.len(), 1);
}

#[core::prelude::v1::test]
fn a_click_on_the_dimmed_rows_keeps_an_edit_whose_attachments_were_changed() {
    let dir = athena_testdir::tempdir().unwrap();
    let added = dir.path().join("added.txt");
    std::fs::write(&added, "more").unwrap();
    let mut rig = edit_rig(with_attachments(true));
    let reply = rig.key_of(3);
    rig.edit(2);
    let editor = rig.editor().unwrap();
    rig.with_window(|_, cx| editor.update(cx, |e, cx| e.attach_paths(vec![added], cx)));
    rig.settle();
    rig.click(&format!("dimmed:{reply}"));
    assert!(rig.editor().is_some());
    let first = rig.cx.update(|cx| {
        let model = editor.read(cx).model().clone();
        let id = model.read(cx).attachments().last().unwrap().id;
        model.update(cx, |m, cx| m.remove_attachment(id, cx));
        model.read(cx).attachments().len()
    });
    assert_eq!(first, 2, "as it came");
    rig.settle();
    rig.click(&format!("dimmed:{reply}"));
    assert!(rig.editor().is_none());
}

/// The edit was sent by a view of the thread that is gone (another thread was opened while its
/// files were copied): this one read the thread before the cut, and follows it all the same.
#[core::prelude::v1::test]
fn a_cut_made_by_another_view_of_the_thread_is_followed() {
    let mut rig = edit_rig(turns());
    rig.backend.set_history("s", turns()[..2].to_vec());
    // Opened here meanwhile, on the message that goes.
    rig.edit(4);
    rig.thread_cut();
    rig.emit(CoreEvent::TurnStarted {
        session_id: "s".into(),
        admission_id: "of the other view".into(),
    });
    assert!(rig.editor().is_none());
    assert_eq!(rig.texts(), ["user:first question", "reply:first reply"]);
    rig.emit(text_delta("A better reply"));
    let mut stored = turns()[..2].to_vec();
    stored.push(user_item("second question, better", 3));
    stored.push(reply_item("A better reply"));
    rig.backend.set_history("s", stored);
    rig.emit(ended());
    assert_eq!(
        rig.texts()[..4],
        [
            "user:first question",
            "reply:first reply",
            "user:second question, better",
            "reply:A better reply",
        ]
    );
    // The turn after it is an ordinary one again.
    rig.emit(started());
    assert!(!rig.read(|m, _| m.live_is_partial()));
}

#[core::prelude::v1::test]
fn a_retrys_own_cut_reads_nothing_again() {
    let mut rig = edit_rig(turns());
    let key = rig.key_of(4);
    rig.model(|m, cx| m.retry_prompt(key, cx));
    rig.thread_cut();
    assert_eq!(rig.key_of(4), key, "the rows are the ones there were");
}

#[core::prelude::v1::test]
fn what_stays_as_it_is_is_asked_about_before_anything_changes() {
    let mut rig = edit_rig(turns());
    rig.backend.set_edit_effects(effects());
    rig.edit(2);
    rig.type_text("!");
    rig.keys("enter");
    assert!(rig.shown("message-edit-ask"));
    assert!(!rig.shown("message-edit-send"), "one set of buttons: the question's");
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("message-edit-ask", "message-edit")
        .same_row("message-edit-anyway", "message-edit-keep")
        .no_overflow("message-edit-ask");
    check.assert();
    assert_eq!(rig.texts().len(), 6, "nothing was cut");
    // Escape takes back the question, not the edit.
    rig.keys("escape");
    assert!(!rig.shown("message-edit-ask"));
    assert_eq!(rig.written(), "second question!");
    // Asked again, not remembered.
    rig.keys("enter");
    rig.click("message-edit-keep");
    assert!(!rig.shown("message-edit-ask"));
    rig.keys("enter");
    rig.click("message-edit-anyway");
    let agreed: Vec<bool> = rig.edits().iter().map(|e| e.2).collect();
    assert_eq!(agreed, [false, false, false, true]);
    rig.edited_turn_starts();
    assert_eq!(rig.texts()[2], "user:second question!");
}

/// CP12.8: one long paragraph scrolls inside the card, its bar and all.
#[core::prelude::v1::test]
fn a_long_paragraph_scrolls_inside_the_card() {
    let mut rig = edit_rig(vec![
        user_item(&"many words in one paragraph ".repeat(120), 1),
        reply_item("a reply"),
    ]);
    rig.edit(0);
    rig.layout();
    let layout = rig.layout();
    let (card, input) = (layout.bounds("message-edit"), layout.bounds("message-edit-input"));
    assert!(input.right() <= card.right(), "{input:?} in {card:?}");
}

#[core::prelude::v1::test]
fn an_answer_to_an_older_question_is_asked_again() {
    let mut rig = edit_rig(turns());
    rig.backend.set_edit_effects(effects());
    rig.edit(2);
    rig.keys("enter");
    let more = EditEffects {
        memory: 1,
        ..effects()
    };
    rig.backend.set_edit_effects(more.clone());
    rig.click("message-edit-anyway");
    assert!(rig.shown("message-edit-ask"));
    let editor = rig.editor().unwrap();
    let asked = rig
        .cx
        .update(|cx| editor.read(cx).model().read(cx).question().cloned());
    assert_eq!(asked, Some(more));
    assert_eq!(rig.texts().len(), 6);
}

#[core::prelude::v1::test]
fn the_files_that_were_put_back_are_named() {
    let mut rig = edit_rig(turns());
    rig.backend.set_edit_effects(EditEffects {
        put_back: vec!["src/a.rs".into(), "src/b.rs".into()],
        ..Default::default()
    });
    rig.edit(2);
    let notices = rig.notices();
    let changed = Rc::new(RefCell::new(0));
    let (model, count) = (rig.model.clone(), changed.clone());
    rig.cx.update(|cx| {
        cx.subscribe(&model, move |_, event: &ThreadEvent, _| {
            if matches!(event, ThreadEvent::CheckoutChanged) {
                *count.borrow_mut() += 1;
            }
        })
        .detach()
    });
    rig.keys("enter");
    assert!(
        !rig.shown("message-edit-ask"),
        "going back needs no question"
    );
    assert!(notices.borrow()[0].contains("2 files were put back"));
    assert!(notices.borrow()[0].contains("src/a.rs, src/b.rs"));
    assert_eq!(*changed.borrow(), 1, "the diff and the tree are read again");
}

// --- when a step fails ----------------------------------------------------------------------------

#[core::prelude::v1::test]
fn a_refused_send_leaves_every_row_and_the_edit() {
    let mut rig = edit_rig(turns());
    rig.edit(2);
    rig.type_text(", better");
    let notices = rig.notices();
    rig.backend.fail_with(Some("No provider is set up."));
    rig.keys("enter");
    assert_eq!(rig.texts().len(), 6);
    assert_eq!(rig.written(), "second question, better");
    assert!(notices.borrow()[0].contains("No provider is set up."));
    // And can be sent again.
    rig.backend.fail_with(None);
    rig.keys("enter");
    assert_eq!(rig.edits().len(), 2);
    // A turn of something else is no answer to it.
    rig.emit(started());
    assert_eq!(rig.texts().len(), 6);
}

#[core::prelude::v1::test]
fn a_turn_that_did_not_start_gives_the_thread_and_the_edit_back() {
    let mut rig = edit_rig(turns());
    rig.edit(2);
    rig.type_text(", better");
    rig.keys("enter");
    rig.edited_turn_starts();
    assert_eq!(rig.texts().len(), 3);
    // The core put its store back as it was.
    rig.backend.set_history("s", turns());
    rig.emit(given_back("The model is not set up."));
    let texts = rig.texts();
    assert_eq!(texts.len(), 7);
    assert_eq!(texts[2], "user:second question");
    assert_eq!(texts[5], "reply:third reply");
    assert!(
        texts[6].contains("The model is not set up."),
        "{}",
        texts[6]
    );
    assert!(texts[6].contains("Your edit is still open."));
    assert!(texts[6].contains("C:/work/src/a.rs"), "{}", texts[6]);
    assert_eq!(rig.written(), "second question, better");
    assert!(rig.shown("message-edit"));
    // It is sent again.
    rig.click("message-edit-send");
    assert_eq!(rig.edits().len(), 2);
    assert_eq!(rig.edits()[1].1.text, "second question, better");
}

#[core::prelude::v1::test]
fn a_retry_that_did_not_start_shows_the_thread_as_it_is_again() {
    let mut rig = edit_rig(turns());
    let third = rig.key_of(4);
    rig.hover(&format!("user:{third}"));
    rig.click(&format!("retry-prompt:{third}"));
    rig.emit(started());
    assert_eq!(rig.texts().len(), 5);
    rig.backend.set_history("s", turns());
    rig.emit(given_back("The model is not set up."));
    let texts = rig.texts();
    assert_eq!(texts[5], "reply:third reply");
    assert!(!texts[6].contains("Your edit"), "{}", texts[6]);
}
