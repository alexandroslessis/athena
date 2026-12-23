//! CP11.17: a sent message edited and sent again, on a real core: what went with it goes again, a
//! refused edit takes nothing with it, and the files the agent wrote go back or stay, as asked.

use super::*;
use crate::model::backend::AttachmentSource;
use crate::thread::ThreadModel;
use crate::thread::composer::data::SentMessage;
use crate::thread::model::ThreadEvent;

impl World {
    /// Opens the first message of `thread` as its editor, as the thread's view does, and waits
    /// until what went with it is read.
    fn edit_first(&mut self, thread: &Entity<ThreadModel>) -> Entity<ComposerModel> {
        let editor = self.cx.update(|cx| {
            let editing = thread.update(cx, |t, cx| {
                let key = t.user_rows()[0].0;
                t.begin_edit(key, cx);
                t.editing().cloned().expect("it can be edited")
            });
            let backend = thread.read(cx).backend();
            let sent: SentMessage = editing.sent;
            let thread = Some(thread.clone());
            cx.new(|cx| ComposerModel::new(Target::Edit(sent), backend, thread, cx))
        });
        let e = editor.clone();
        self.wait("what went with it", |cx| {
            cx.update(|cx| e.read(cx).preparing() == 0)
        });
        self.cx.run_until_parked();
        editor
    }

    fn send(&mut self, composer: &Entity<ComposerModel>, text: &str) {
        self.cx
            .update(|cx| composer.update(cx, |c, cx| c.send(text, false, cx)));
    }

    /// Waits until the thread shows `replies` replies and no turn runs.
    fn settled(&mut self, thread: &Entity<ThreadModel>, replies: usize) {
        let (t, core, session) = (thread.clone(), self.core.clone(), self.session.clone());
        self.wait("the turn", |cx| {
            !core.runtime().is_running(&session)
                && reply_rows(cx, &t).len() == replies
                && cx
                    .update(|cx| t.read(cx).edit_offer(t.read(cx).user_rows()[0].0) == Some(Ok(())))
        });
    }

    fn typed(&self) -> Vec<String> {
        let stored = self.core.runtime().store();
        stored
            .load_messages(&self.session)
            .unwrap()
            .iter()
            .filter(|m| athena_core::transcript::is_typed(m))
            .map(athena_runtime::preinject::user_text)
            .collect()
    }

    fn work_file(&self, name: &str) -> String {
        std::fs::read_to_string(self._work.path().join(name)).unwrap()
    }
}

#[core::prelude::v1::test]
fn an_edited_message_goes_with_its_image_and_file_and_a_refused_one_takes_nothing() {
    bounded(
        "an_edited_message_goes_with_its_image_and_file_and_a_refused_one_takes_nothing",
        an_edited_message_goes_with_its_image_and_file_body,
    );
}

fn an_edited_message_goes_with_its_image_and_file_body() {
    let mut w = world();
    w.release.take();
    let (composer, thread) = w.open();
    let outside = athena_testdir::tempdir().unwrap();
    // Larger than the thumbnail the thread's row shows.
    let png = super::super::attach::test_png(600, 400);
    let image = outside.path().join("shot.png");
    std::fs::write(&image, &png).unwrap();
    let log = outside.path().join("log.txt");
    std::fs::write(&log, "LOG-CONTENT-7\n").unwrap();
    w.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.add_attachments(
                vec![
                    AttachmentSource::Path(image),
                    AttachmentSource::Path(log.clone()),
                ],
                cx,
            )
        })
    });
    let c = composer.clone();
    w.wait("both attachments", |cx| {
        cx.update(|cx| c.read(cx).attachments().len() == 2)
    });
    w.send(&composer, "look");
    w.settled(&thread, 1);
    w.send(&composer, "and then");
    w.settled(&thread, 2);
    let copy = w._work.path().join(".athena/attachments/log.txt");
    assert!(copy.is_file());

    let editor = w.edit_first(&thread);
    let with: Vec<(String, usize)> = w.cx.update(|cx| {
        let editor = editor.read(cx);
        let all = editor.attachments().iter();
        all.map(|a| (a.name.clone(), a.size)).collect()
    });
    assert_eq!(with.len(), 2, "{with:?}");
    assert_eq!(
        with[0].1,
        png.len(),
        "the image as it was sent, no thumbnail"
    );
    assert_eq!(with[1].0, "log.txt");

    // One more, broken by the time it is sent: the core refuses it, and everything is as it was.
    let broken = outside.path().join("later.png");
    std::fs::write(&broken, super::super::attach::test_png(8, 8)).unwrap();
    w.cx.update(|cx| {
        let broken = AttachmentSource::Path(broken.clone());
        editor.update(cx, |e, cx| e.add_attachments(vec![broken], cx))
    });
    let e = editor.clone();
    w.wait("the third", |cx| {
        cx.update(|cx| e.read(cx).attachments().len() == 3)
    });
    std::fs::write(&broken, b"no longer an image").unwrap();
    let failures = Rc::new(RefCell::new(0));
    let seen = failures.clone();
    let _failed = w.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &ComposerEvent, _| {
            *seen.borrow_mut() += usize::from(matches!(e, ComposerEvent::Failed { .. }));
        })
    });
    let before = w.typed();
    w.send(&editor, "look again");
    let f = failures.clone();
    w.wait("the refusal", |_| *f.borrow() == 1);
    assert_eq!(w.typed(), before);
    assert_eq!(user_rows(&mut w.cx, &thread), ["look", "and then"]);
    assert_eq!(
        w.work_file(".athena/attachments/log.txt"),
        "LOG-CONTENT-7\n"
    );
    assert!(w.cx.update(|cx| thread.read(cx).editing().is_some()));

    // Without it, it goes.
    w.cx.update(|cx| {
        editor.update(cx, |e, cx| {
            let id = e.attachments()[2].id;
            e.remove_attachment(id, cx)
        })
    });
    w.send(&editor, "look again");
    let t = thread.clone();
    w.wait("the new reply", |cx| reply_rows(cx, &t) == ["reply-2"]);
    w.settled(&thread, 1);
    assert_eq!(user_rows(&mut w.cx, &thread), ["look again"]);
    assert_eq!(w.typed().len(), 1, "the later turn went");
    let requests = w._runtime.block_on(chats(&w._server));
    let body: Value = requests[requests.len() - 1].body_json().unwrap();
    let sent = body["messages"].to_string();
    assert!(
        sent.contains("look again") && sent.contains("LOG-CONTENT-7"),
        "{sent}"
    );
    assert!(sent.contains("[Attached image: "), "{sent}");
    assert!(!sent.contains("and then"), "{sent}");
    // The file in the thread's folder is named again, not copied again.
    let copies: Vec<_> = std::fs::read_dir(copy.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(copies, ["log.txt"]);
    // And it can be edited once more, with both.
    let editor = w.edit_first(&thread);
    assert_eq!(w.cx.update(|cx| editor.read(cx).attachments().len()), 2);
}

#[core::prelude::v1::test]
fn an_edited_message_keeps_its_skill_and_reference_on_a_real_core() {
    bounded(
        "an_edited_message_keeps_its_skill_and_reference_on_a_real_core",
        || {
            use super::super::mention::Typed;
            let mut w = world();
            w.release.take();
            let skill = "---\nname: demo\ndescription: A demo skill.\n---\n\nDo the demo.\n";
            let created = w.core.runtime().skills().manage_tool(
                &json!({"operations": [{"action": "create", "name": "demo", "content": skill}]}),
            );
            assert_eq!(created["success"], true, "{created}");
            std::fs::write(w._work.path().join("README.md"), "README-CONTENT\n").unwrap();
            let (composer, thread) = w.open();
            w.send(&composer, "/demo do it @file:README.md");
            w.settled(&thread, 1);
            let skills = ["demo".to_string()];
            let sent = typed_rows(&mut w.cx, &thread);
            assert_eq!(sent[0].text, "/demo do it @file:README.md");
            let editor = w.edit_first(&thread);
            let again = Typed::new("/demo do it twice @file:README.md".to_string(), &skills);
            let typed = again.clone();
            w.cx.update(|cx| editor.update(cx, |e, cx| e.send(typed, false, cx)));
            let t = thread.clone();
            w.wait("the new reply", |cx| reply_rows(cx, &t) == ["reply-1"]);
            w.settled(&thread, 1);
            assert_eq!(typed_rows(&mut w.cx, &thread), [again]);
            let requests = w._runtime.block_on(chats(&w._server));
            let body = String::from_utf8_lossy(&requests[1].body).to_string();
            for part in ["Do the demo.", "do it twice", "README-CONTENT"] {
                assert!(body.contains(part), "{part}: {body}");
            }
            assert!(!body.contains("do it @file"), "{body}");
        },
    );
}

/// Changes `notes.txt` when asked the first time, then answers.
struct Writes(AtomicUsize);

impl Respond for Writes {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        let args = json!({"path": "notes.txt", "old_string": "the user's",
            "new_string": "the agent's"})
        .to_string();
        let (delta, finish) = match n {
            0 => (
                json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "c0",
                    "type": "function", "function": {"name": "patch", "arguments": args}}]}),
                "tool_calls",
            ),
            _ => (
                json!({"role": "assistant", "content": format!("reply-{n}")}),
                "stop",
            ),
        };
        let chunk = json!({"id": format!("w{n}"), "object": "chat.completion.chunk",
            "model": "mock", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
        ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        )
    }
}

/// A thread whose first turn changed the user's `notes.txt`.
fn world_with_a_written_file() -> (World, Entity<ThreadModel>) {
    let mut w = world_with(|_| Writes(AtomicUsize::new(0)));
    w.release.take();
    w.core.runtime().checkpoints().set_enabled(true);
    std::fs::write(w._work.path().join("notes.txt"), "the user's\n").unwrap();
    let (composer, thread) = w.open();
    w.send(&composer, "write it down");
    w.settled(&thread, 1);
    assert_eq!(w.work_file("notes.txt"), "the agent's\n");
    (w, thread)
}

#[core::prelude::v1::test]
fn an_edit_puts_the_agents_file_back_on_a_real_core() {
    bounded("an_edit_puts_the_agents_file_back_on_a_real_core", || {
        let (mut w, thread) = world_with_a_written_file();
        let changed = Rc::new(RefCell::new(0));
        let seen = changed.clone();
        let _sub = w.cx.update(|cx| {
            cx.subscribe(&thread, move |_, e: &ThreadEvent, _| {
                *seen.borrow_mut() += usize::from(matches!(e, ThreadEvent::CheckoutChanged));
            })
        });
        let editor = w.edit_first(&thread);
        w.send(&editor, "only read it");
        let t = thread.clone();
        w.wait("the new reply", |cx| reply_rows(cx, &t) == ["reply-2"]);
        assert_eq!(w.work_file("notes.txt"), "the user's\n");
        assert_eq!(user_rows(&mut w.cx, &thread), ["only read it"]);
        assert!(*changed.borrow() >= 1, "the diff and the tree are told");
    });
}

#[core::prelude::v1::test]
fn a_file_changed_by_hand_is_asked_about_and_stays_on_a_real_core() {
    bounded(
        "a_file_changed_by_hand_is_asked_about_and_stays_on_a_real_core",
        || {
            let (mut w, thread) = world_with_a_written_file();
            std::fs::write(w._work.path().join("notes.txt"), "by hand since\n").unwrap();
            let before = w.typed();
            let editor = w.edit_first(&thread);
            w.send(&editor, "only read it");
            let e = editor.clone();
            w.wait("the question", |cx| {
                cx.update(|cx| e.read(cx).question().is_some())
            });
            let staying =
                w.cx.update(|cx| editor.read(cx).question().unwrap().staying.clone());
            assert_eq!(staying.len(), 1);
            assert_eq!(staying[0].path, "notes.txt");
            assert_eq!(staying[0].why, athena_core::WhyStays::ChangedSince);
            assert_eq!(w.typed(), before, "nothing was cut");
            w.cx.update(|cx| editor.update(cx, |e, cx| e.send_anyway("only read it".into(), cx)));
            let t = thread.clone();
            w.wait("the new reply", |cx| reply_rows(cx, &t) == ["reply-2"]);
            assert_eq!(w.work_file("notes.txt"), "by hand since\n");
            assert_eq!(user_rows(&mut w.cx, &thread), ["only read it"]);
        },
    );
}
