//! Subagents run in the background unless the call says `background: false` (CP12.5), and an idle
//! agent is woken once for a call: when the last of its subagents has ended, with all they came to.

use super::again::waits;
use super::*;

/// A call that says nothing of `background`.
fn plain(call: &str, goals: &[&str]) -> (String, &'static str, Value) {
    let tasks: Vec<Value> = goals.iter().map(|goal| json!({"goal": goal})).collect();
    (call.into(), "delegate_task", json!({"tasks": tasks}))
}

/// The subagents' answers: each waits for a gate first, then the answers go to those that end, in
/// that order. One more than there are answers for fails.
fn apart(gates: &[&str], answers: &[&str]) -> HashMap<&'static str, Vec<String>> {
    let waits = gates.iter().map(|gate| waits("k", gate));
    let answers = answers.iter().map(|answer| text_reply(answer));
    HashMap::from([("delegate", waits.chain(answers).collect())])
}

impl Rig {
    /// The agent has started three subagents with one call and ended its turn.
    async fn three(main: &[&str], answers: &[&str]) -> Self {
        let mut all = vec![calls(&[plain("d1", &["one", "two", "three"])])];
        all.extend(main.iter().map(|text| text_reply(text)));
        let rig = Self::slow(all, apart(&["a", "b", "c"], answers), HashMap::new()).await;
        rig.say("look").await;
        rig.children_wait(3).await;
        rig
    }

    /// Until `count` of them have made their first call.
    async fn children_wait(&self, count: usize) {
        until("they work", || requests_of(&self.h, true).len() >= count).await;
    }

    fn nothing_wakes(&self) {
        assert_eq!(self.would_wake(), Err(NotWoken::Nothing));
        assert_eq!(self.try_wake().err(), Some(NotWoken::Nothing));
    }

    fn stop_one(&self) {
        let subagents = self.h.runtime.subagents();
        let running = subagents.background(&self.session);
        assert!(subagents.interrupt(&self.session, &running[0].subagent_id));
    }

    fn ids(&self) -> Vec<String> {
        self.told_in_thread().into_iter().map(|job| job.id).collect()
    }
}

#[tokio::test]
async fn a_call_that_does_not_say_returns_at_once_and_false_waits() {
    let rig = Rig::slow(
        vec![
            calls(&[plain("d1", &["one"])]),
            text_reply("One looks."),
            text_reply("It found one."),
            calls(&[(
                "d2".into(),
                "delegate_task",
                json!({"tasks": [{"goal": "two"}], "background": false}),
            )]),
            text_reply("Done."),
        ],
        HashMap::from([(
            "delegate",
            vec![waits("k", "a"), text_reply("A bug."), text_reply("No bug.")],
        )]),
        HashMap::new(),
    )
    .await;
    rig.say("look").await;
    let result = call_result(rig.requests().last().unwrap());
    assert_eq!(result["background"], true, "{result}");
    assert!(result["note"].as_str().unwrap().contains("say what you started"), "{result}");
    rig.release("a");
    rig.ended(1).await;
    rig.wake().await;
    assert!(rig.notes()[0].contains("A bug."));

    rig.say("and there?").await;
    let result = call_result(rig.requests().last().unwrap());
    assert_eq!(result["results"][0]["summary"], "No bug.", "{result}");
    assert!(result.get("note").is_none(), "it asked for that: {result}");
    rig.ended(1).await;
}

/// Rule 6: a thread from before sends the tool as it was, and there a call that does not say waits;
/// after a restart too, and in a branch of it. `background: true` is what it was.
#[tokio::test]
async fn a_thread_from_before_keeps_its_tool_and_waits() {
    let rig = Rig::slow(
        vec![
            calls(&[plain("d1", &["one"])]),
            text_reply("Done."),
            calls(&[delegate("d2", &["two"])]),
            text_reply("It looks."),
        ],
        HashMap::from([("delegate", vec![text_reply("Found it."), text_reply("Here too.")])]),
        HashMap::new(),
    )
    .await;
    let mark = |session: &str| {
        let folder = rig.h.data.path().join("subagents").join(session);
        folder.join("background.txt")
    };
    let since = session_in(&rig.h);
    std::fs::remove_file(mark(&rig.session)).unwrap();
    let runtime = runtime_with_budget(rig.h.data.path(), rig.told.clone(), quiet_budget());
    let run = async |text: &str| {
        let turn = runtime.start_turn(&rig.session, &rig.h.provider, Rig::options(), text);
        collect(turn.unwrap()).await;
        rig.requests().last().unwrap().clone()
    };
    let request = run("look").await;
    assert_eq!(call_result(&request)["results"][0]["summary"], "Found it.");
    assert!(call_result(&request).get("note").is_none());
    assert!(rig.told.jobs.lock().is_empty());

    let tools = request["tools"].as_array().unwrap();
    let sent = tools.iter().find(|t| t["function"]["name"] == "delegate_task").unwrap();
    let said = sent["function"]["description"].as_str().unwrap();
    assert!(said.contains("returns, in this call unless `background`. Pass"), "{said}");
    let of_background = |tool: &Value| {
        let said = tool.pointer("/properties/background/description").unwrap();
        said.as_str().unwrap().to_string()
    };
    assert!(of_background(&sent["function"]["parameters"]).starts_with("Return at once;"));
    // The context breakdown counts what is sent, and a branch is as old as its thread.
    for (session, old) in [(&rig.session, true), (&since, false)] {
        let (builtin, _) = runtime.session_tool_definitions(session);
        let counted = builtin.iter().find(|t| t["name"] == "delegate_task").unwrap();
        assert_eq!(counted["description"] == said, old);
        let same = of_background(&counted["parameters"])
            == of_background(&sent["function"]["parameters"]);
        assert_eq!(same, old);
        let branch = session_in(&rig.h);
        runtime.copy_agent_list(session, &branch).unwrap();
        assert_eq!(mark(&branch).exists(), !old);
    }

    assert_eq!(call_result(&run("and there").await)["background"], true);
    rig.ended(1).await;
}

#[tokio::test]
async fn three_that_end_apart_make_one_wake() {
    let rig = Rig::three(&["They look.", "All done."], &["First.", "Second.", "Third."]).await;
    for (at, gate) in ["b", "a"].iter().enumerate() {
        rig.release(gate);
        rig.ended(at + 1).await;
        rig.nothing_wakes();
    }
    // They wait and are not lost: it is only no reason yet.
    let waiting = rig.h.runtime.background_waiting(&rig.session).unwrap();
    assert_eq!(waiting.jobs.len(), 2);
    assert!(waiting.jobs.iter().all(|job| waiting.is_held(job)) && !waiting.too_often);
    rig.release("c");
    let ended = rig.ended(3).await;
    assert_eq!(rig.would_wake(), Ok(3));
    rig.wake().await;
    let notes = rig.notes();
    assert_eq!(notes.len(), 1);
    let at = ["First.", "Second.", "Third."].map(|text| notes[0].find(text).unwrap());
    assert!(at[0] < at[1] && at[1] < at[2], "{}", notes[0]);
    assert_eq!(rig.told_in_thread(), ended);
    assert!(rig.waiting().is_empty());
    rig.nothing_wakes();
    nothing_past_changes(&rig.requests());
}

/// However the others end, the last one lets go of what waits for it.
#[tokio::test]
async fn one_that_fails_or_is_stopped_makes_no_wake_of_its_own_and_holds_nothing_up() {
    // The first ends, the next is stopped, the last fails.
    let rig = Rig::three(&["They look.", "Done."], &["First."]).await;
    rig.release("a");
    rig.ended(1).await;
    rig.stop_one();
    rig.ended(2).await;
    rig.nothing_wakes();
    for gate in ["b", "c"] {
        rig.release(gate);
    }
    let ended = rig.ended(3).await;
    let ends: Vec<_> = ended.iter().map(|job| job.end).collect();
    assert_eq!(ends, [JobEnd::Completed, JobEnd::Stopped, JobEnd::Failed]);
    assert_eq!(rig.would_wake(), Ok(3));
    rig.wake().await;
    assert_eq!(rig.told_in_thread(), ended);

    // The last is the one that is stopped.
    let rig = Rig::three(&["They look.", "Done."], &["First.", "Second."]).await;
    rig.release("a");
    rig.ended(1).await;
    rig.release("b");
    rig.ended(2).await;
    rig.nothing_wakes();
    rig.stop_one();
    rig.ended(3).await;
    rig.wake().await;
    assert_eq!(rig.told_in_thread().len(), 3);

    // All of them are.
    let rig = Rig::three(&["They look.", "So?"], &[]).await;
    for count in 1..=3 {
        rig.stop_one();
        rig.ended(count).await;
        rig.nothing_wakes();
    }
    rig.say("so?").await;
    assert_eq!(rig.told_in_thread().len(), 3);
}

/// A message from the user, or a turn's next step, takes what waits along: nothing is held from a
/// turn that runs. What is left makes the one wake.
#[tokio::test]
async fn a_message_between_two_ends_takes_what_there_is() {
    let rig = Rig::three(&["They look.", "One so far.", "The others."], &["1.", "2.", "3."]).await;
    rig.release("a");
    rig.ended(1).await;
    rig.nothing_wakes();
    rig.say("how is it going?").await;
    assert_eq!(rig.told_in_thread().len(), 1);
    rig.release("b");
    rig.ended(2).await;
    rig.nothing_wakes();
    rig.release("c");
    let ended = rig.ended(3).await;
    assert_eq!(rig.would_wake(), Ok(2));
    rig.wake().await;
    let ids: Vec<String> = ended.into_iter().map(|job| job.id).collect();
    assert_eq!(rig.ids(), ids, "each once");
    rig.nothing_wakes();
}

#[tokio::test]
async fn an_agent_that_works_is_told_of_each_at_its_next_step() {
    let rig = Rig::slow(
        vec![
            calls(&[plain("d1", &["one", "two"])]),
            calls(&[step("c1", "s1")]),
            calls(&[step("c2", "s2")]),
            text_reply("Both."),
        ],
        apart(&["a", "b"], &["First.", "Second."]),
        HashMap::new(),
    )
    .await;
    let turn = rig.start("look");
    rig.children_wait(2).await;
    for (at, (gate, step)) in [("a", "s1"), ("b", "s2")].iter().enumerate() {
        rig.release(gate);
        rig.ended(at + 1).await;
        assert!(rig.told_in_thread().len() == at);
        rig.release(step);
        until("the next step", || rig.requests().len() == at + 3).await;
        assert_eq!(rig.told_in_thread().len(), at + 1);
    }
    collect(turn).await;
    rig.nothing_wakes();
}

/// A turn that something else starts tells of those that wait for the rest of their call too.
#[tokio::test]
async fn another_reason_to_wake_takes_them_along() {
    let rig = Rig::slow(
        vec![
            calls(&[plain("d1", &["one", "two"]), background("c1", "p")]),
            text_reply("All run."),
            text_reply("Built, and one."),
            text_reply("And the other."),
        ],
        apart(&["a", "b"], &["First.", "Second."]),
        HashMap::new(),
    )
    .await;
    rig.say("build and look").await;
    rig.children_wait(2).await;
    rig.release("a");
    rig.ended(1).await;
    rig.nothing_wakes();
    rig.release("p");
    rig.ended(2).await;
    assert_eq!(rig.would_wake(), Ok(1), "the build is the reason");
    rig.wake().await;
    assert_eq!(rig.told_in_thread().len(), 2);
    rig.release("b");
    rig.ended(3).await;
    rig.wake().await;
    assert_eq!(rig.told_in_thread().len(), 3);
    rig.nothing_wakes();
}

/// CP12.3: the user may go on with one that has ended for as long as they like, so that holds up
/// nothing. What it comes to waits for its siblings' first end like any other result of the call.
#[tokio::test]
async fn a_subagent_the_user_goes_on_with_holds_nothing_up() {
    let rig = Rig::slow(
        vec![
            calls(&[plain("d1", &["one", "two"])]),
            text_reply("They look."),
            text_reply("Both, and more."),
            text_reply("And that."),
        ],
        HashMap::from([(
            "delegate",
            vec![
                waits("k", "a"),
                waits("k", "b"),
                text_reply("First."),
                text_reply("Again."),
                waits("k", "c"),
                text_reply("Second."),
                text_reply("Yet again."),
            ],
        )]),
        HashMap::new(),
    )
    .await;
    rig.say("look").await;
    rig.children_wait(2).await;
    rig.release("a");
    let first = rig.ended(1).await.remove(0);
    let write = |text: &str| {
        let runtime = &rig.h.runtime;
        let (thread, options) = (&rig.h.provider, Rig::options());
        let index = first.index;
        let yes = || Ok(());
        runtime.message_subagent(&rig.session, "d1", index, text, thread, options, &yes)
    };
    assert_eq!(write("and?"), athena_runtime::Messaged::Started);
    rig.ended(2).await;
    rig.nothing_wakes();
    // It goes on once more, and meanwhile the other ends: the call is done.
    assert_eq!(write("and now?"), athena_runtime::Messaged::Started);
    rig.children_wait(5).await;
    rig.release("b");
    rig.ended(3).await;
    assert_eq!(rig.would_wake(), Ok(3));
    rig.wake().await;
    assert_eq!(rig.told_in_thread().len(), 3);
    rig.nothing_wakes();
    rig.release("c");
    let ended = rig.ended(4).await;
    rig.wake().await;
    assert_eq!(rig.told_in_thread(), ended);
}

/// Athena is closed while two of three run: nobody is woken, and the next message tells all three.
#[tokio::test]
async fn athena_closed_while_they_run_loses_none() {
    let rig = Rig::three(&["They look.", "One of three."], &["First."]).await;
    rig.release("a");
    rig.ended(1).await;
    rig.h.runtime.close(&rig.session).await;
    until("they end", || rig.waiting().len() == 3).await;
    rig.ended(1).await;
    let restarted = runtime_with_budget(rig.h.data.path(), rig.told.clone(), quiet_budget());
    let waiting = restarted.background_waiting(&rig.session).unwrap();
    assert!(waiting.jobs.iter().all(|job| !waiting.is_held(job)), "nothing runs that holds them");
    let turn = restarted.start_turn(&rig.session, &rig.h.provider, Rig::options(), "and?");
    collect(turn.unwrap()).await;
    let ends: Vec<_> = rig.told_in_thread().iter().map(|job| job.end).collect();
    assert_eq!(ends.iter().filter(|end| **end == JobEnd::Closed).count(), 2, "{ends:?}");
    assert_eq!(ends.len(), 3);
    assert!(rig.waiting().is_empty());
}
