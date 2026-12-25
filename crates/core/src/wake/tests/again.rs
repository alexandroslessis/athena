//! A message to a subagent that has ended (CP12.3, `Core::message_subagent`), over the wake tests'
//! real core and scripted provider: what it answers, and that the agent is told of each run.

use super::*;
use crate::delegation::Messaged;

impl Fixture {
    async fn message(&self, call: &'static str, text: &'static str) -> Messaged {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks());
        tokio::task::spawn_blocking(move || {
            core.message_subagent(&id, call, 0, text, &[], &*hooks)
        })
        .await
        .unwrap()
    }

    /// Until the agent's answer to a result it was woken for is this one.
    async fn answered(&mut self, text: &str) -> Vec<CoreEvent> {
        self.until(|e| matches!(e, CoreEvent::TurnEnded { end, .. } if end.text == text)).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_to_an_ended_subagent_starts_it_and_its_result_wakes_the_agent() {
    let agent = vec![
        delegate("d1"),
        Say::Text("One looks."),
        Say::Text("It is blue."),
        Say::Text("It is dark blue."),
    ];
    let child = vec![Say::Text("Blue."), Say::Text("Dark blue.")];
    let mut f = fixture(agent, child, false).await;
    f.submit("look").await;
    f.answered("It is blue.").await;
    assert!(f.core.subagents_gone_on(&f.session).is_empty());
    assert_eq!(f.message("d1", "which blue?").await, Messaged::Started);
    let events = f.answered("It is dark blue.").await;
    // The thread goes on from the message on, with no turn before.
    let turn = events.iter().position(|e| matches!(e, CoreEvent::TurnStarted { .. })).unwrap();
    assert!(one_call::rests(&events[..turn]).iter().any(|rest| rest.goes_on()));
    assert_eq!(delivered(&events), [(1, true)]);
    assert_eq!(f.core.subagents_gone_on(&f.session), [("d1".to_string(), 0)]);
    let told = f.told();
    assert_eq!(told.len(), 2);
    assert_ne!(told[0].id, told[1].id);
    assert_eq!(told[1].message.as_deref(), Some("which blue?"));
    assert!(told[1].text.contains("Dark blue."), "{}", told[1].text);
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_that_cannot_start_a_subagent_says_why() {
    let agent = vec![delegate("d1"), Say::Text("One looks."), Say::Text("It is blue.")];
    let mut f = fixture(agent, vec![Say::Text("Blue.")], false).await;
    f.submit("look").await;
    f.answered("It is blue.").await;
    assert!(matches!(f.message("d1", "  ").await, Messaged::Refused(_)));
    assert!(matches!(f.message("other", "go on").await, Messaged::Refused(_)));
    // The thread's earlier message is being sent again: what the subagent was started for may go.
    let place = Default::default();
    let cut = f.core.cuts.hold(&f.session, 0, place, &[]).ok().unwrap();
    let Messaged::Refused(why) = f.message("d1", "go on").await else {
        panic!("it started in a thread that is being cut")
    };
    assert!(why.contains("sent again"), "{why}");
    drop(cut);
    assert_eq!(f.message("d1", "go on").await, Messaged::Started);
    f.core.runtime().store().shutdown().unwrap();
}

/// A cut looks at the subagents once it holds the thread: one that went on since the message was
/// chosen refuses it, and the thread is free again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_that_would_take_a_subagent_that_went_on_changes_nothing() {
    let agent = vec![delegate("d1"), Say::Text("One looks."), Say::Text("It is blue.")];
    let step = Say::Call("k1", "terminal", json!({"command": until("never")}));
    let mut f = fixture(agent, vec![Say::Text("Blue."), step], false).await;
    f.submit("look").await;
    f.answered("It is blue.").await;
    let before = f.core.runtime().messages(&f.session).unwrap();
    assert_eq!(f.message("d1", "go on").await, Messaged::Started);
    let cut = f.core.begin_cut(&f.session, before.clone(), 0);
    let why = cut.err().expect("it was cut");
    assert!(matches!(&why, SubmitError::Invalid(why) if why.contains("still works")), "{why:?}");
    assert!(!f.core.cuts.is_held(&f.session));
    // What stays may go on working.
    let all = before.len();
    f.core.begin_cut(&f.session, before, all).ok().expect("nothing of it goes").drop_unused();
    f.core.runtime().subagents().list(&f.session).iter().for_each(|child| {
        f.core.interrupt_subagent(&f.session, child["subagent_id"].as_str().unwrap());
    });
    f.core.runtime().store().shutdown().unwrap();
}

/// What a message that is edited leaves behind: also what a subagent the turn waited for did when it
/// went on, which the thread's own messages do not have.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_counts_what_a_subagent_did_after_its_end() {
    let args = json!({"tasks": [{"goal": "look"}], "background": false});
    let agent = vec![
        Say::Call("d1", "delegate_task", args),
        Say::Text("It is blue."),
        Say::Text("It is dark blue."),
    ];
    let step = Say::Call("k1", "terminal", json!({"command": "echo migrated"}));
    let mut f = fixture(agent, vec![Say::Text("Blue."), step, Say::Text("Done.")], false).await;
    f.submit("look").await;
    f.answered("It is blue.").await;
    let effects = |f: &Fixture| {
        let shown = RetryShown::default();
        f.core.edit_effects(&f.session, 1, shown, &*f.hooks()).unwrap()
    };
    assert!(!effects(&f).leaves_something());
    assert_eq!(f.message("d1", "now migrate").await, Messaged::Started);
    f.answered("It is dark blue.").await;
    assert_eq!(effects(&f).subagents, 1);
    f.core.runtime().store().shutdown().unwrap();
}
