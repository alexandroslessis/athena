//! One wake for a call, and what the thread says of itself until then ([`Rest`]; CP12.5).

use super::*;

/// The children's script: each waits for its gate, then the answers go to those that end, in order.
fn apart(gates: &[&'static str], answers: &[&'static str]) -> Vec<Say> {
    let wait = |gate: &&str| Say::Call("k", "terminal", json!({"command": until(gate)}));
    let waits = gates.iter().map(wait);
    waits.chain(answers.iter().map(|answer| Say::Text(answer))).collect()
}

/// A call of three that says nothing of `background`.
fn three() -> Say {
    let tasks = json!([{"title": "Parser"}, {"title": "Docs"}, {"title": "Styles"}]);
    let mut args = json!({"tasks": tasks});
    for task in args["tasks"].as_array_mut().unwrap() {
        task["goal"] = json!("look");
    }
    Say::Call("d1", "delegate_task", args)
}

pub(super) fn rests(events: &[CoreEvent]) -> Vec<Rest> {
    let rest = |e: &CoreEvent| match e {
        CoreEvent::BackgroundRest { rest, .. } => Some(*rest),
        _ => None,
    };
    events.iter().filter_map(rest).collect()
}

const RUNS: Rest = Rest { running: true, turn_due: false, waiting: 0, asleep: false };

impl Fixture {
    /// Until `count` subagents wait at their gates.
    async fn children_work(&self, count: usize) {
        let asked = || self.bodies.lock().unwrap().iter().filter(|b| b["child"] == true).count();
        for _ in 0..1500 {
            if asked() >= count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("only {} of them work", asked());
    }

    fn stop_child(&self) {
        let running = self.core.background_subagents(&self.session);
        assert!(self.core.interrupt_subagent(&self.session, &running[0].subagent_id));
    }

    fn rest(&self) -> Rest {
        self.core.background_rest(&self.session)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn three_that_end_apart_wake_the_agent_once_also_when_the_last_is_stopped() {
    if !has_git_bash() {
        return;
    }
    let agent = vec![three(), Say::Text("They look."), Say::Text("All done.")];
    let mut f = fixture(agent, apart(&["a", "b", "c"], &["One.", "Two."]), false).await;
    // The end of the turn is not the end of the thread, and it says so before it is idle.
    assert_eq!(rests(&f.say("look").await), [RUNS]);
    f.children_work(3).await;
    for (at, gate) in ["a", "b"].iter().enumerate() {
        f.release(gate);
        f.results_wait(at + 1).await;
        let events = f.quiet().await;
        assert_eq!((turns_started(&events), rests(&events).len()), (0, 0), "still the same");
    }
    assert_eq!(f.rest(), RUNS, "what waits will come by itself");
    f.stop_child();
    let events = f.idle().await;
    assert_eq!((turns_started(&events), delivered(&events)), (1, vec![(3, true)]));
    assert_eq!(end_of(&events).text, "All done.");
    assert!(rests(&events).last().is_none_or(|rest| !rest.goes_on()));
    assert!(f.quiet().await.is_empty());
    assert_eq!((f.told().len(), f.rest()), (3, Rest::default()));
    f.core.runtime().store().shutdown().unwrap();
}

/// Nobody is woken for those that were stopped. The thread says all the same that it is over, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_whose_subagents_are_all_stopped_ends_without_a_turn() {
    if !has_git_bash() {
        return;
    }
    let agent = vec![three(), Say::Text("They look.")];
    let mut f = fixture(agent, apart(&["a", "b", "c"], &[]), false).await;
    f.say("look").await;
    f.children_work(3).await;
    for left in [2, 1, 0] {
        f.stop_child();
        f.results_wait(3 - left).await;
        let events = f.quiet().await;
        let over: &[Rest] = if left == 0 { &[Rest::default()] } else { &[] };
        assert_eq!((turns_started(&events), rests(&events)), (0, over.to_vec()));
    }
    f.core.runtime().store().shutdown().unwrap();
}

/// With waking off, and after the user stopped the turn, each result waits from its end on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn where_nothing_wakes_the_agent_the_thread_says_what_waits() {
    if !has_git_bash() {
        return;
    }
    let agent = vec![three(), Say::Text("They look."), Say::Text("Thanks.")];
    let child = apart(&["a", "b", "c"], &["One.", "Two.", "Three."]);
    let mut f = fixture(agent, child, false).await;
    f.core.config().set_value(SETTING, json!(false));
    let waits = |waiting| Rest { waiting, asleep: true, ..RUNS };
    assert_eq!(rests(&f.say("look").await), [waits(0)]);
    f.children_work(3).await;
    f.release("a");
    f.results_wait(1).await;
    assert_eq!(rests(&f.quiet().await), [waits(1)]);
    // Switched on, it waits for the others again.
    f.core.config().set_value(SETTING, json!(true));
    f.core.waking_changed();
    assert_eq!(rests(&f.quiet().await), [RUNS]);
    f.core.config().set_value(SETTING, json!(false));
    f.core.waking_changed();
    assert_eq!(rests(&f.quiet().await), [waits(1)]);
    f.release("b");
    f.release("c");
    f.results_wait(3).await;
    let events = f.quiet().await;
    let over = Rest { waiting: 3, ..Rest::default() };
    assert_eq!((turns_started(&events), rests(&events).pop()), (0, Some(over)));
    assert_eq!(f.rest(), over);
    let events = f.say("and?").await;
    assert_eq!(delivered(&events), [(3, false)]);
    assert_eq!(rests(&events), [Rest::default()], "nothing waits any more");
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_stop_of_the_turn_its_subagents_run_on_and_their_results_wait() {
    if !has_git_bash() {
        return;
    }
    let step = Say::Call("c1", "terminal", json!({"command": until("never")}));
    let agent = vec![three(), step, Say::Text("Fine.")];
    let child = apart(&["a", "b", "c"], &["One.", "Two.", "Three."]);
    let mut f = fixture(agent, child, false).await;
    f.submit("look").await;
    f.until(|e| matches!(e, CoreEvent::ToolStarted { tool_id, .. } if tool_id == "c1")).await;
    f.children_work(3).await;
    assert!(f.core.stop(&f.session));
    let events = f.idle().await;
    assert_eq!(end_of(&events).outcome, Outcome::Interrupted);
    assert_eq!(rests(&events), [Rest { asleep: true, ..RUNS }]);
    assert_eq!(f.core.background_subagents(&f.session).len(), 3);
    for gate in ["a", "b", "c"] {
        f.release(gate);
    }
    f.results_wait(3).await;
    let events = f.quiet().await;
    assert_eq!(turns_started(&events), 0);
    assert_eq!(rests(&events).pop(), Some(Rest { waiting: 3, ..Rest::default() }));
    f.core.runtime().store().shutdown().unwrap();
}

/// A turn that is being started may have taken the results already: said then, the thread would look
/// finished a moment before that turn. What changed is said once the start is over or refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn while_a_turn_is_being_started_the_thread_says_nothing_of_its_rest() {
    if !has_git_bash() {
        return;
    }
    let agent = vec![three(), Say::Text("They look.")];
    let mut f = fixture(agent, apart(&["a", "b", "c"], &[]), false).await;
    f.say("look").await;
    f.children_work(3).await;
    let starting = f.core.starts.begin(&f.session);
    f.core.config().set_value(SETTING, json!(false));
    f.core.waking_changed();
    assert_eq!(rests(&f.quiet().await), []);
    drop(starting);
    assert_eq!(rests(&f.quiet().await), [Rest { asleep: true, ..RUNS }]);
    for left in [2, 1, 0] {
        f.stop_child();
        f.results_wait(3 - left).await;
    }
    f.quiet().await;
    f.core.runtime().store().shutdown().unwrap();
}

/// A retry of the message that started them, and a branch switch, say which subagents to stop.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_names_the_subagents_that_run() {
    if !has_git_bash() {
        return;
    }
    let agent = vec![three(), Say::Text("They look.")];
    let mut f = fixture(agent, apart(&["a", "b", "c"], &[]), false).await;
    f.say("look").await;
    f.children_work(3).await;
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks());
    let retry = move || core.retry_prompt(&id, 1, RetryShown::default(), hooks);
    let Err(SubmitError::Invalid(why)) = tokio::task::spawn_blocking(retry).await.unwrap() else {
        panic!("a retry with its subagents at work")
    };
    let names = why.split(['“', '”']).collect::<Vec<_>>();
    let mut named = [names[1], names[3], names[5]];
    named.sort();
    assert_eq!(named, ["Docs", "Parser", "Styles"], "{why}");
    assert!(why.ends_with("still work in the background. Stop them first, or wait for them."), "{why}");
    let why = f.core.switch_thread_branch(&f.session, "other", false).unwrap_err();
    assert!(why.starts_with("The subagents “"), "{why}");
    assert!(why.ends_with("still work in the background: stop them or wait, then switch."), "{why}");
    for _ in 0..3 {
        let left = f.core.background_subagents(&f.session).len();
        f.stop_child();
        while f.core.background_subagents(&f.session).len() == left {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    f.core.runtime().store().shutdown().unwrap();
}
