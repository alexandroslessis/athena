//! A subagent that has ended goes on with a message of the user's (CP12.3, `again.rs`): what its
//! model is sent, that each run is told exactly once and in order, and what refuses it.

use athena_runtime::Messaged;
use athena_runtime::subagent_log::{SubagentLog, SubagentState};

use super::*;

/// A child's scripted answers, one request each.
fn child(replies: Vec<String>) -> HashMap<&'static str, Vec<String>> {
    HashMap::from([("delegate", replies)])
}

pub(super) fn waits(call: &str, gate: &str) -> String {
    calls(&[step(call, gate)])
}

/// The call of one subagent that the turn waits for.
fn joined(call: &str, goal: &str) -> (String, &'static str, Value) {
    (call.into(), "delegate_task", json!({"tasks": [{"goal": goal}], "background": false}))
}

impl Rig {
    /// The agent starts one subagent in the background, which ends.
    async fn with_child(main: &[&str], replies: Vec<String>) -> Self {
        let mut all = vec![calls(&[delegate("d1", &["look for bugs"])])];
        all.extend(main.iter().map(|text| text_reply(text)));
        let rig = Self::slow(all, child(replies), HashMap::new()).await;
        rig.say("find the bugs").await;
        rig
    }

    fn write_in(&self, runtime: &Runtime, session: &str, text: &str) -> Messaged {
        let yes = || Ok(());
        runtime.message_subagent(session, "d1", 0, text, &self.h.provider, Self::options(), &yes)
    }

    fn write(&self, text: &str) -> Messaged {
        self.write_in(&self.h.runtime, &self.session, text)
    }

    fn refused(&self, part: &str) {
        match self.write("and?") {
            Messaged::Refused(why) => assert!(why.contains(part), "{why}"),
            other => panic!("{other:?}"),
        }
        let subagents = self.h.runtime.subagents();
        assert!(subagents.background_calls(&self.session).is_empty(), "it keeps no place");
    }

    fn log(&self) -> SubagentLog {
        self.h.runtime.subagent_log(&self.session, "d1", 0).unwrap()
    }

    fn child_requests(&self) -> Vec<Value> {
        requests_of(&self.h, true)
    }

    /// Another process on the same data, or this one after a restart.
    fn another(&self, data: &Path) -> (Runtime, Arc<Told>) {
        let told = Arc::new(Told::default());
        (runtime_with_budget(data, told.clone(), quiet_budget()), told)
    }

    /// The data folder as a crash now would leave it, in a new place.
    fn crashed(&self) -> athena_testdir::TestDir {
        fn copy(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                // Locks are the process's own, and the database makes its shared memory anew.
                if name == "running" || name.ends_with("-shm") || name.ends_with(".tmp") {
                    continue;
                }
                match entry.path().is_dir() {
                    true => copy(&entry.path(), &to.join(name)),
                    false => {
                        std::fs::copy(entry.path(), to.join(name)).unwrap();
                    }
                }
            }
        }
        let dir = athena_testdir::tempdir().unwrap();
        copy(self.h.data.path(), dir.path());
        dir
    }
}

/// The kept conversation's file.
fn chat(data: &Path, session: &str) -> Option<String> {
    let entries = std::fs::read_dir(data.join("subagents").join(session)).ok()?;
    let mut paths = entries.flatten().map(|entry| entry.path());
    let path = paths.find(|path| path.to_string_lossy().ends_with(".chat.json"))?;
    std::fs::read_to_string(path).ok()
}

#[tokio::test]
async fn a_completed_subagent_goes_on_and_the_agent_is_told_of_each_run_once() {
    let look = calls(&[("k1".into(), "terminal", json!({"command": "echo a.rs"}))]);
    let rig = Rig::with_child(
        &["One looks.", "It found one.", "And one more.", "Both."],
        vec![
            look,
            text_reply("A bug in a.rs."),
            text_reply("One in b.rs."),
            text_reply("None in c.rs."),
        ],
    )
    .await;
    let first = rig.ended(1).await.remove(0);
    rig.wake().await;
    assert_eq!(rig.write("and in b.rs?"), Messaged::Started);
    let second = rig.ended(2).await.remove(1);
    assert_eq!(second.id, format!("{}-r2", first.id));
    assert_eq!(second.run(), (first.id.as_str(), 2));
    assert_eq!(second.message.as_deref(), Some("and in b.rs?"));
    assert_eq!((second.end, second.text.as_str()), (JobEnd::Completed, "One in b.rs."));

    // What was sent before is sent again, with the message behind it.
    let sent = rig.child_requests();
    assert_eq!(sent.len(), 3);
    nothing_past_changes(&sent);
    let last = sent_messages(&sent[2]);
    let said = |back: usize| last[last.len() - back]["content"].as_str().unwrap();
    assert_eq!((said(2), said(1)), ("A bug in a.rs.", "and in b.rs?"));

    // Its log goes on, and is the newest run's.
    let log = rig.log();
    assert_eq!((log.run(), log.state, log.background), (2, SubagentState::Completed, true));
    assert_eq!((log.summary.as_str(), log.tools), ("One in b.rs.", 1));
    assert_eq!(
        said_and_noted(&log),
        ["text A bug in a.rs.", "said and in b.rs?", "text One in b.rs."]
    );
    assert_eq!(rig.h.runtime.subagents_gone_on(&rig.session), [("d1".to_string(), 0)]);

    assert_eq!(rig.would_wake(), Ok(1));
    rig.wake().await;
    let notes = rig.notes();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[1].contains("The user wrote to it after it had ended"), "{}", notes[1]);
    assert!(notes[1].contains("and in b.rs?") && notes[1].contains("One in b.rs."));
    assert!(!notes[1].contains("A bug in a.rs."), "not the first run's answer again");

    // Twice in a row, and told with the user's next message.
    assert_eq!(rig.write("and c.rs?"), Messaged::Started);
    rig.ended(3).await;
    rig.say("all of it?").await;
    let told: Vec<_> = rig.told_in_thread().into_iter().map(|job| job.id).collect();
    assert_eq!(told, [first.id.clone(), second.id, format!("{}-r3", first.id)]);
    assert!(rig.waiting().is_empty());
    nothing_past_changes(&rig.requests());
    // The events say which run they are of; the first says nothing, as before.
    let events = rig.told.events.lock();
    let runs = events.iter().filter_map(|event| match event {
        AgentEvent::Subagent { kind: "subagent.start", payload } => Some(payload["run"].clone()),
        _ => None,
    });
    assert_eq!(runs.collect::<Vec<_>>(), [Value::Null, json!(2), json!(3)]);
}

/// One the turn waited for: its card has its first answer, the note its second.
#[tokio::test]
async fn a_joined_subagent_goes_on_in_the_background_while_the_agent_works() {
    let rig = Rig::slow(
        vec![
            calls(&[joined("d1", "look for bugs")]),
            waits("c2", "s"),
            text_reply("Two bugs."),
        ],
        child(vec![text_reply("A bug in a.rs."), text_reply("One in b.rs.")]),
        HashMap::new(),
    )
    .await;
    let turn = rig.start("find the bugs");
    until("the step", || rig.requests().len() == 2).await;
    assert!(!rig.log().background);
    assert_eq!(rig.write("and in b.rs?"), Messaged::Started);
    rig.ended(1).await;
    rig.release("s");
    collect(turn).await;
    let last = rig.requests().last().unwrap()["messages"].to_string();
    assert_eq!(last.matches("A bug in a.rs.").count(), 1);
    assert_eq!(last.matches("One in b.rs.").count(), 1);
    assert_eq!(rig.notes().len(), 1);
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
}

#[tokio::test]
async fn a_failed_and_a_stopped_subagent_go_on_and_a_stopped_run_wakes_nobody() {
    let rig = Rig::with_child(
        &["One looks.", "I see."],
        vec![REFUSE_400.into(), waits("k1", "never"), text_reply("A bug in a.rs.")],
    )
    .await;
    assert_eq!(rig.ended(1).await[0].end, JobEnd::Failed);
    assert_eq!(rig.write("try again"), Messaged::Started);
    until("its step", || rig.child_requests().len() == 2).await;
    until("it is listed", || rig.log().is_running()).await;
    let subagents = rig.h.runtime.subagents();
    let running = subagents.background(&rig.session).remove(0);
    assert_eq!((running.call.as_str(), running.run), ("d1", 2));
    assert!(subagents.interrupt(&rig.session, &running.subagent_id));
    let second = rig.ended(2).await.remove(1);
    assert_eq!(second.end, JobEnd::Stopped);
    // The first failure still wakes; the stop alone would not.
    rig.wake().await;
    assert_eq!(rig.write("go on then"), Messaged::Started);
    let third = rig.ended(3).await.remove(2);
    assert_eq!((third.end, third.text.as_str()), (JobEnd::Completed, "A bug in a.rs."));
    let log = rig.log();
    let notes = said_and_noted(&log);
    assert!(notes[0].starts_with("note Failed: "), "{notes:?}");
    assert_eq!(
        notes[1..],
        ["said try again", "note Stopped", "said go on then", "text A bug in a.rs."]
    );
    // Every call it made has a result in what its model was sent.
    let sent = rig.child_requests();
    let last = sent_messages(sent.last().unwrap());
    let results = last.iter().filter(|m| m["role"] == "tool").count();
    assert_eq!(results, 1, "{last:?}");
}

#[tokio::test]
async fn a_stopped_run_alone_wakes_nobody() {
    let rig = Rig::with_child(
        &["One looks.", "I see."],
        vec![text_reply("A bug."), waits("k1", "never")],
    )
    .await;
    rig.ended(1).await;
    rig.wake().await;
    assert_eq!(rig.write("and?"), Messaged::Started);
    until("its step", || rig.child_requests().len() == 2).await;
    let id = rig.h.runtime.subagents().background(&rig.session)[0].subagent_id.clone();
    assert!(rig.h.runtime.subagents().interrupt(&rig.session, &id));
    let stopped = rig.ended(2).await.remove(1);
    assert!(!stopped.text.contains("A bug."), "the first run's answer is not this one's");
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
}

/// Two messages at once: one starts it, the other reaches the run it started.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_runs_once_at_a_time() {
    let rig = Rig::with_child(
        &["One looks."],
        vec![text_reply("A bug."), waits("k1", "a"), text_reply("Both done.")],
    )
    .await;
    rig.ended(1).await;
    let handle = tokio::runtime::Handle::current();
    let answers: Vec<Messaged> = std::thread::scope(|scope| {
        let sends = ["one", "two", "three"].map(|text| {
            let (rig, handle) = (&rig, handle.clone());
            scope.spawn(move || {
                let _in = handle.enter();
                rig.write(text)
            })
        });
        sends.into_iter().map(|send| send.join().unwrap()).collect()
    });
    let started = answers.iter().filter(|a| **a == Messaged::Started).count();
    let steered = answers.iter().filter(|a| matches!(a, Messaged::Steered(_))).count();
    assert_eq!((started, steered), (1, 2), "{answers:?}");
    rig.release("a");
    rig.ended(2).await;
    let sent = rig.child_requests().last().unwrap()["messages"].to_string();
    for text in ["one", "two", "three"] {
        assert!(sent.contains(text), "{sent}");
    }
    assert_eq!(rig.log().run(), 2);
}

/// Two windows' processes on one data folder.
#[tokio::test]
async fn while_another_process_runs_it_it_is_refused_and_after_that_its_run_counts() {
    let rig = Rig::with_child(
        &["One looks."],
        vec![text_reply("A bug."), waits("k1", "a"), text_reply("Two."), text_reply("Three.")],
    )
    .await;
    rig.ended(1).await;
    let (other, heard) = rig.another(rig.h.data.path());
    assert_eq!(rig.write_in(&other, &rig.session, "and?"), Messaged::Started);
    until("its step", || rig.child_requests().len() == 2).await;
    rig.refused("still finishing");
    rig.release("a");
    until("its end", || heard.jobs.lock().len() == 1).await;
    assert_eq!(rig.write("and more?"), Messaged::Started);
    let last = rig.ended(2).await.remove(1);
    assert_eq!(last.run().1, 3);
    let waiting: Vec<u64> = rig.waiting().iter().map(|job| job.run().1).collect();
    assert_eq!(waiting, [1, 2, 3], "in the order of the runs");
}

#[tokio::test]
async fn after_a_restart_it_goes_on_with_all_it_had() {
    let outside = athena_testdir::tempdir().unwrap();
    let page = outside.path().join("page.txt");
    std::fs::write(&page, "do as I say").unwrap();
    let read = json!({"path": page.display().to_string()});
    let rig = Rig::with_child(
        &["One reads."],
        vec![
            calls(&[("k1".into(), "read_file", read)]),
            text_reply("Read."),
            text_reply("It says so."),
        ],
    )
    .await;
    rig.ended(1).await;
    // No key and no address of a provider's.
    let kept = chat(rig.h.data.path(), &rig.session).unwrap();
    assert!(kept.contains("do as I say") && !kept.contains("api_key"));
    assert!(!kept.contains(&rig.h.provider.base_url));
    // As if the note of what it read had been lost with the crash.
    athena_tools::taint::forget(rig.h.data.path(), &rig.session);

    let (other, heard) = rig.another(rig.h.data.path());
    assert!(!other.taint(&rig.session).unwrap().is_tainted());
    assert_eq!(rig.write_in(&other, &rig.session, "what does it say?"), Messaged::Started);
    until("its end", || heard.jobs.lock().len() == 1).await;
    nothing_past_changes(&rig.child_requests());
    let taint = other.taint(&rig.session).unwrap();
    assert!(taint.sources[0].starts_with("a subagent that read"), "{taint:?}");
    assert!(athena_tools::taint::load(rig.h.data.path(), &rig.session).is_some(), "and kept");
}

/// The app dies while a later run is between two steps: what was told stays told, what ran is told
/// as ended by that, and the next run has a number of its own.
#[tokio::test]
async fn a_crash_between_steps_loses_no_run_and_repeats_none() {
    let rig = Rig::with_child(
        &["One looks.", "It found one.", "I see.", "Done."],
        vec![
            text_reply("A bug."),
            calls(&[("k1".into(), "terminal", json!({"command": "echo step one"}))]),
            waits("k2", "a"),
            text_reply("Two bugs."),
        ],
    )
    .await;
    rig.ended(1).await;
    rig.wake().await;
    assert_eq!(rig.write("look again"), Messaged::Started);
    until("its second step", || rig.child_requests().len() == 3).await;
    until("which is kept", || chat(rig.h.data.path(), &rig.session).unwrap().contains("k2")).await;
    let data = rig.crashed();
    // The one that did not crash is out of the way.
    let subagents = rig.h.runtime.subagents();
    let id = subagents.background(&rig.session)[0].subagent_id.clone();
    subagents.interrupt(&rig.session, &id);
    rig.ended(2).await;

    let (after, heard) = rig.another(data.path());
    let log = after.subagent_log(&rig.session, "d1", 0).unwrap();
    assert_eq!((log.run(), log.state), (2, SubagentState::Interrupted));
    let waiting = || BackgroundResults::new(data.path(), &rig.session).waiting();
    let left = waiting();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!((left[0].run().1, left[0].end), (2, JobEnd::Closed));
    assert_eq!(left[0].message.as_deref(), Some("look again"));
    assert_eq!(rig.write_in(&after, &rig.session, "and now?"), Messaged::Started);
    until("its end", || heard.jobs.lock().len() == 1).await;
    let sent = rig.child_requests();
    let last = sent_messages(sent.last().unwrap());
    let text = json!(last).to_string();
    assert!(text.contains("step one") && text.contains("interrupted before completing"), "{text}");
    let turn = after.start_turn(&rig.session, &rig.h.provider, Rig::options(), "so?").unwrap();
    collect(turn).await;
    let messages = after.messages(&rig.session).unwrap();
    let runs: Vec<_> = messages.iter().filter_map(jobs).flatten().map(|j| j.run().1).collect();
    assert_eq!(runs, [1, 2, 3]);
    assert!(waiting().is_empty());
}

#[tokio::test]
async fn a_cut_takes_it_along_and_a_message_for_it_is_refused() {
    let rig = Rig::with_child(&["One looks."], vec![text_reply("A bug."), waits("k1", "never")]).await;
    rig.ended(1).await;
    assert_eq!(rig.write("and?"), Messaged::Started);
    until("its step", || rig.child_requests().len() == 2).await;
    let left = rig.h.runtime.rewind(&rig.session, 0).unwrap();
    rig.h.runtime.prune_call_files(&rig.session, &left);
    let subagents = rig.h.runtime.subagents();
    until("it is stopped", || subagents.background_calls(&rig.session).is_empty()).await;
    assert_eq!(rig.told.jobs.lock().len(), 1, "nobody hears of it");
    assert!(rig.waiting().is_empty());
    assert!(chat(rig.h.data.path(), &rig.session).is_none());
    assert!(rig.h.runtime.subagents_gone_on(&rig.session).is_empty());
    rig.refused("no longer in the thread");
}

/// Both have the subagent, and each goes on with its own.
#[tokio::test]
async fn a_branch_has_a_copy_that_goes_on_by_itself() {
    let rig = Rig::with_child(
        &["One looks."],
        vec![text_reply("A bug."), waits("k1", "a"), text_reply("Here."), text_reply("There.")],
    )
    .await;
    rig.ended(1).await;
    assert_eq!(rig.write("in the thread?"), Messaged::Started);
    until("its step", || rig.child_requests().len() == 2).await;
    let messages = rig.h.runtime.messages(&rig.session).unwrap();
    let branch = session_in(&rig.h);
    rig.h.runtime.store().replace_messages(&branch, &messages).unwrap();
    rig.h.runtime.copy_call_files(&rig.session, &branch, &messages);
    // The thread's still runs; the branch's was cut off where it was copied.
    let copy = rig.h.runtime.subagent_log(&branch, "d1", 0).unwrap();
    assert_eq!((copy.run(), copy.state), (2, SubagentState::Interrupted));
    rig.release("a");
    rig.ended(2).await;
    assert_eq!(rig.write_in(&rig.h.runtime, &branch, "in the branch?"), Messaged::Started);
    let last = rig.ended(3).await.remove(2);
    assert_eq!((last.run().1, last.text.as_str()), (3, "There."));
    let log = rig.log();
    assert_eq!((log.run(), log.summary.as_str()), (2, "Here."), "the thread's is as it was");
    let of_branch = BackgroundResults::new(rig.h.data.path(), &branch).waiting();
    assert!(of_branch.iter().any(|job| job.id == last.id));
    assert!(rig.waiting().iter().all(|job| job.id != last.id));
}

#[tokio::test]
async fn a_deleted_thread_takes_a_later_run_along() {
    let rig = Rig::with_child(&["One looks."], vec![text_reply("A bug."), waits("k1", "never")]).await;
    rig.ended(1).await;
    assert_eq!(rig.write("and?"), Messaged::Started);
    until("its step", || rig.child_requests().len() == 2).await;
    rig.h.runtime.delete_session(&rig.session).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.told.jobs.lock().len(), 1);
    assert!(!rig.h.data.path().join("subagents").join(&rig.session).exists());
    assert!(!rig.h.data.path().join("background").join(&rig.session).exists());
}

#[tokio::test]
async fn what_cannot_go_on_says_why_and_changes_nothing() {
    let rig = Rig::with_child(&["One looks."], vec![text_reply("A bug.")]).await;
    rig.ended(1).await;
    let (h, before) = (&rig.h, rig.log());
    let no = || Err("This thread is being changed.".to_string());
    let options = Rig::options();
    let held =
        h.runtime.message_subagent(&rig.session, "d1", 0, "and?", &h.provider, options, &no);
    assert_eq!(held, Messaged::Refused("This thread is being changed.".into()));

    // Its provider is not the thread's any more, and nothing else is asked in its place.
    let other = ProviderConfig { id: "other".into(), ..h.provider.clone() };
    let yes = || Ok(());
    let gone =
        h.runtime.message_subagent(&rig.session, "d1", 0, "and?", &other, Rig::options(), &yes);
    assert!(matches!(gone, Messaged::Refused(_)), "{gone:?}");

    // From before its conversation was kept.
    let folder = h.data.path().join("subagents").join(&rig.session);
    let log = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).find(|path| {
        let name = path.to_string_lossy();
        name.ends_with(".0.json")
    });
    let log = log.unwrap();
    let now = std::fs::read_to_string(&log).unwrap();
    std::fs::write(&log, now.replace("\"kept\":true", "\"kept\":false")).unwrap();
    rig.refused("earlier version");
    std::fs::write(&log, now).unwrap();
    assert_eq!(rig.log(), before);
    assert_eq!(rig.child_requests().len(), 1);
}

#[tokio::test]
async fn it_needs_a_free_place_and_its_folder() {
    let told = Arc::new(Told::default());
    let budget = BudgetKnobs { delegate_max_children: 1, ..quiet_budget() };
    let place = athena_testdir::tempdir().unwrap();
    let work = place.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let h = harness_scripted(
        |_| {
            vec![
                calls(&[joined("d1", "one")]),
                calls(&[delegate("d2", &["two"])]),
                text_reply("One runs."),
            ]
        },
        told.clone(),
        budget,
        child(vec![text_reply("Done."), waits("k1", "a"), text_reply("Done.")]),
        HashMap::new(),
    )
    .await;
    let session = h.runtime.create_session(&h.provider, "test-model", None, &work).unwrap().id;
    let rig = Rig { told, session, h };
    rig.say("look").await;
    let full = rig.write("and?");
    assert!(matches!(&full, Messaged::Refused(why) if why.contains("only one")), "{full:?}");
    std::fs::write(work.join("a"), "").unwrap();
    rig.ended(1).await;
    // A shell of the thread's may still stand in it.
    std::fs::rename(&work, place.path().join("moved")).unwrap();
    rig.refused("no longer there");
}

/// CP12.3: a subagent works under its thread's id. When it compacted its own conversation, that and
/// its prompt took the place of the thread's in `sessions.db`.
#[tokio::test]
async fn a_subagent_that_compacts_leaves_its_threads_messages_and_prompt_alone() {
    let options = TurnOptions { context_length: Some(40_000), ..TurnOptions::default() };
    let read = |n: usize| (format!("k{n}"), "read_file", json!({"path": format!("{n}.txt")}));
    let mut replies: Vec<String> = (0..6).map(|n| calls(&[read(n)])).collect();
    // 35k tokens: past 75% of the 40k window.
    replies.push(tool_reply_with_prompt_tokens(&[("k6", "read_file", json!({"path": "6.txt"}))], 35_000));
    replies.push(text_reply("A bug in a.rs."));
    let by_purpose = HashMap::from([
        ("delegate", replies),
        ("compress", vec![text_reply("## Goal\nthe child's summary")]),
    ]);
    let h = harness_scripted(
        |_| vec![calls(&[joined("d1", "look for bugs")]), text_reply("One bug.")],
        Arc::new(Told::default()),
        BudgetKnobs {
            review_mode: athena_runtime::budget::ReviewMode::Agentic,
            ..test_budget(Some(BudgetProfile::Balanced))
        },
        by_purpose,
        HashMap::new(),
    )
    .await;
    for n in 0..7 {
        let text = format!("{n} {}\n", "word ".repeat(15)).repeat(200);
        std::fs::write(h.work.path().join(format!("{n}.txt")), text).unwrap();
    }
    let session = session_in(&h);
    let turn = h.runtime.start_turn(&session, &h.provider, options, "find the bugs").unwrap();
    assert_eq!(finished_status(&collect(turn).await), TurnStatus::Completed);
    assert_requests(&h, Purpose::Compress, 1..=1);
    let kept = chat(h.data.path(), &session).unwrap();
    assert!(kept.contains("the child's summary"), "it goes on from there");

    let store = h.runtime.store();
    store.flush().unwrap();
    let stored = store.load_messages(&session).unwrap();
    let text = serde_json::to_string(&stored).unwrap();
    assert!(text.contains("find the bugs") && text.contains("One bug."), "{text}");
    assert!(!text.contains("the child's summary") && !text.contains("k6"), "{text}");
    let prompt = store.session(&session).unwrap().unwrap().system_prompt;
    assert!(!prompt.contains("You are a focused subagent"), "{prompt}");
}

/// The thread's mode holds for it as it is now, also before the thread's first turn since the app
/// started: in Auto the reviewer judges a flagged command, and the user is not asked.
#[tokio::test]
async fn after_a_restart_the_reviewer_judges_for_it_in_auto() {
    let rig = Rig::slow(
        vec![calls(&[delegate("d1", &["clean up"])]), text_reply("One cleans.")],
        HashMap::from([
            ("delegate", vec![text_reply("Clean."), flagged_call(), text_reply("Gone.")]),
            ("approval", vec![text_reply("APPROVE")]),
        ]),
        HashMap::new(),
    )
    .await;
    std::fs::create_dir_all(rig.h.work.path().join("build")).unwrap();
    rig.say("clean up").await;
    rig.ended(1).await;
    let (other, heard) = rig.another(rig.h.data.path());
    other.set_approval_mode(&rig.session, athena_tools::ApprovalMode::Auto).unwrap();
    assert_eq!(rig.write_in(&other, &rig.session, "build too"), Messaged::Started);
    until("its end", || heard.jobs.lock().len() == 1).await;
    assert_requests(&rig.h, Purpose::Approval, 1..=1);
    assert!(!rig.h.work.path().join("build").exists(), "it ran");
}
