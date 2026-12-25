//! The subagents running now (`delegate_task` children), so the page can list, follow, steer
//! and stop them: the live subagent registry.
//!
//! A child registers when it starts and leaves when it ends; its activity also goes out as
//! `AgentEvent::Subagent` events (`subagent.start`, `.tool`, `.thinking`, `.progress`,
//! `.complete`), which the page's live rows follow. The registry is what a reloaded page
//! reconciles against. It also holds each child's log while it runs (`subagent_log`), so a thread
//! opened in the middle of a delegation starts from what its subagents did so far.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use athena_agent::subagent_log::SubagentLog;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::ops::SharedTurnState;

/// A child in the registry: its session and its own id. A branch has copies of its thread's
/// subagents, ids and all, and both may go on at once (CP12.3).
type Key = (String, String);

fn key(session_id: &str, subagent_id: &str) -> Key {
    (session_id.to_string(), subagent_id.to_string())
}

/// How much of a child's output `subagent.tail` keeps.
const TAIL_CHARS: usize = 16_000;

struct Live {
    goal: String,
    delegation_id: String,
    model: String,
    started_at: f64,
    tool_count: u64,
    last_tool: Option<String>,
    cancel: CancellationToken,
    /// The child's turn state: a steer waits there for its next tool results.
    state: SharedTurnState,
    tail: String,
    tail_truncated: bool,
    /// What it did so far; none for a `/bg` (it has no card in the thread).
    log: Option<Arc<Mutex<SubagentLog>>>,
    /// Its last step is over: a message now would reach nobody.
    ending: bool,
    /// It outlives the turn that started it (CP11.25), and has a card in the thread.
    background: bool,
}

/// A running background child, as the line above the composer lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundChild {
    pub subagent_id: String,
    /// The `delegate_task` call whose card it is on, and its place there.
    pub call: String,
    pub index: usize,
    /// What it is called: its title, else its goal.
    pub title: String,
    /// Unix milliseconds.
    pub started_ms: i64,
    /// Which of its runs this is, from 1 (it may go on after its end).
    pub run: u64,
}

/// One of the background children a thread may have at once, given back when dropped. It is taken
/// before the child is listed, and kept until its result is stored.
pub(crate) struct Place {
    registry: Arc<Subagents>,
    number: u64,
    /// Stops the child, also one that is not listed yet.
    pub cancel: CancellationToken,
}

/// A [`Place`] as the registry has it.
struct Taken {
    number: u64,
    session_id: String,
    /// The `delegate_task` call.
    call: String,
    cancel: CancellationToken,
    /// It had ended, and goes on because the user wrote to it.
    again: bool,
    /// The log of one that goes on after its end, which it keeps when it is listed.
    log: Option<Arc<Mutex<SubagentLog>>>,
}

impl Place {
    /// The child whose place this is goes on, with `log`: [`Subagents::log`] has it from now on.
    pub(crate) fn starts(&self, log: Arc<Mutex<SubagentLog>>) {
        let mut places = self.registry.places.lock();
        if let Some(taken) = places.iter_mut().find(|taken| taken.number == self.number) {
            taken.log = Some(log);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut places = self.registry.places.lock();
        places.retain(|taken| taken.number != self.number);
    }
}

#[derive(Default)]
pub struct Subagents {
    live: Mutex<HashMap<Key, Live>>,
    /// The background children of every session, those about to start included.
    places: Mutex<Vec<Taken>>,
    /// The places taken so far.
    taken: AtomicU64,
    /// `delegation.pause`: new delegations are refused while set.
    paused: AtomicBool,
}

/// What `register` needs about a child.
pub(crate) struct NewChild {
    pub subagent_id: String,
    pub session_id: String,
    pub goal: String,
    pub delegation_id: String,
    pub model: String,
    pub cancel: CancellationToken,
    pub state: SharedTurnState,
    pub log: Option<Arc<Mutex<SubagentLog>>>,
    pub background: bool,
}

/// A child's place in the registry, given up when this is dropped: also when the child's run is
/// dropped half-way, with its parent's call (the turn's Stop).
pub(crate) struct Listed {
    registry: Arc<Subagents>,
    key: Key,
}

impl Drop for Listed {
    fn drop(&mut self) {
        self.registry.live.lock().remove(&self.key);
    }
}

impl Subagents {
    /// [`Self::register`] for as long as the guard lives.
    pub(crate) fn list_child(self: &Arc<Self>, child: NewChild) -> Listed {
        let key = key(&child.session_id, &child.subagent_id);
        self.register(child);
        Listed {
            registry: self.clone(),
            key,
        }
    }

    pub(crate) fn register(&self, child: NewChild) {
        let started_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        // One that goes on counts on from what it did before.
        let tool_count = child.log.as_ref().map_or(0, |log| log.lock().tools);
        self.live.lock().insert(
            (child.session_id, child.subagent_id),
            Live {
                goal: child.goal,
                delegation_id: child.delegation_id,
                model: child.model,
                started_at,
                tool_count,
                last_tool: None,
                cancel: child.cancel,
                state: child.state,
                tail: String::new(),
                tail_truncated: false,
                log: child.log,
                ending: false,
                background: child.background,
            },
        );
    }

    /// `count` places for `call`'s children among the at most `max` background children of a
    /// session, or how many it has when they do not fit.
    pub(crate) fn take_places(
        self: &Arc<Self>,
        session_id: &str,
        call: &str,
        count: usize,
        max: usize,
    ) -> Result<Vec<Place>, usize> {
        self.take(session_id, call, count, max, false)
    }

    /// [`Self::take_places`] for one of `call`'s children that had ended and goes on.
    pub(crate) fn take_place_again(
        self: &Arc<Self>,
        session_id: &str,
        call: &str,
        max: usize,
    ) -> Result<Option<Place>, usize> {
        Ok(self.take(session_id, call, 1, max, true)?.pop())
    }

    fn take(
        self: &Arc<Self>,
        session_id: &str,
        call: &str,
        count: usize,
        max: usize,
        again: bool,
    ) -> Result<Vec<Place>, usize> {
        let mut places = self.places.lock();
        let running = places.iter().filter(|t| t.session_id == session_id).count();
        if running + count > max {
            return Err(running);
        }
        let new = (0..count).map(|_| {
            let place = Place {
                registry: self.clone(),
                number: self.taken.fetch_add(1, Ordering::Relaxed),
                cancel: CancellationToken::new(),
            };
            places.push(Taken {
                number: place.number,
                session_id: session_id.to_string(),
                call: call.to_string(),
                cancel: place.cancel.clone(),
                again,
                log: None,
            });
            place
        });
        Ok(new.collect())
    }

    /// The calls whose background children still run, or have not left their results yet.
    pub fn background_calls(&self, session_id: &str) -> Vec<String> {
        let places = self.places.lock();
        let of_session = places.iter().filter(|t| t.session_id == session_id);
        of_session.map(|taken| taken.call.clone()).collect()
    }

    /// The calls of which a child still runs, or has not left its result yet, that has not ended
    /// before: the results of the others are kept for one wake (`background.rs`). One that the user
    /// writes to again and again would keep them for good, so it does not count.
    pub(crate) fn unfinished_calls(&self, session_id: &str) -> HashSet<String> {
        let places = self.places.lock();
        let of_session = places.iter().filter(|t| t.session_id == session_id && !t.again);
        of_session.map(|taken| taken.call.clone()).collect()
    }

    /// The session's running background children, oldest first.
    pub fn background(&self, session_id: &str) -> Vec<BackgroundChild> {
        let logs: Vec<_> = {
            let live = self.live.lock();
            live.iter()
                .filter(|((session, _), child)| child.background && session == session_id)
                .filter_map(|((_, id), child)| Some((id.clone(), child.log.clone()?)))
                .collect()
        };
        let mut children: Vec<_> = logs
            .into_iter()
            .map(|(subagent_id, log)| {
                let log = log.lock();
                BackgroundChild {
                    subagent_id,
                    call: log.call.clone(),
                    index: log.index,
                    title: athena_tools::title_or_goal(&log.title, &log.goal).to_string(),
                    started_ms: log.started_ms as i64,
                    run: log.run(),
                }
            })
            .collect();
        children.sort_by(|a, b| (a.started_ms, a.index).cmp(&(b.started_ms, b.index)));
        children
    }

    /// Stops the session's background children whose call `which` names.
    pub(crate) fn stop_background(&self, session_id: &str, which: impl Fn(&str) -> bool) {
        let places = self.places.lock();
        for taken in places.iter().filter(|t| t.session_id == session_id) {
            if which(&taken.call) {
                taken.cancel.cancel();
            }
        }
    }

    /// A tool call the child started.
    pub(crate) fn tool_started(&self, session_id: &str, subagent_id: &str, tool: &str) -> u64 {
        let mut live = self.live.lock();
        let Some(child) = live.get_mut(&key(session_id, subagent_id)) else {
            return 0;
        };
        child.tool_count += 1;
        child.last_tool = Some(tool.to_string());
        child.tool_count
    }

    /// Output for `subagent.tail` (the newest `TAIL_CHARS`).
    pub(crate) fn append_tail(&self, session_id: &str, subagent_id: &str, text: &str) {
        let mut live = self.live.lock();
        let Some(child) = live.get_mut(&key(session_id, subagent_id)) else {
            return;
        };
        child.tail.push_str(text);
        let over = child.tail.len().saturating_sub(TAIL_CHARS);
        if over > 0 {
            let mut cut = over;
            while !child.tail.is_char_boundary(cut) {
                cut += 1;
            }
            child.tail.drain(..cut);
            child.tail_truncated = true;
        }
    }

    /// The child's run is over: the message that came too late for its last step, which it goes on
    /// with, or `None`, and from then on no message is taken for it. Both under one lock with
    /// [`Self::steer`], so a message is either read or refused. `None` too for a stopped child,
    /// whose message [`Self::end`] gives back.
    pub(crate) fn go_on(&self, session_id: &str, subagent_id: &str) -> Option<String> {
        let mut live = self.live.lock();
        let child = live.get_mut(&key(session_id, subagent_id))?;
        if child.cancel.is_cancelled() {
            return None;
        }
        let message = child.state.lock().pending_steer.take();
        child.ending = message.is_none();
        message
    }

    /// The child has nothing more to do: no message is taken for it from here on. Returns the
    /// ones it did not read.
    pub(crate) fn end(&self, session_id: &str, subagent_id: &str) -> Option<String> {
        let mut live = self.live.lock();
        let child = live.get_mut(&key(session_id, subagent_id))?;
        child.ending = true;
        child.state.lock().pending_steer.take()
    }

    /// What the running child of task `index` of the session's `call` did so far; also of one that
    /// is about to go on.
    pub fn log(&self, session_id: &str, call: &str, index: usize) -> Option<SubagentLog> {
        let mut logs: Vec<_> = {
            let live = self.live.lock();
            live.iter()
                .filter(|((session, _), _)| session == session_id)
                .filter_map(|(_, child)| child.log.clone())
                .collect()
        };
        {
            let places = self.places.lock();
            let of_session = places.iter().filter(|taken| taken.session_id == session_id);
            logs.extend(of_session.filter_map(|taken| taken.log.clone()));
        }
        logs.iter().find_map(|log| {
            let log = log.lock();
            (log.call == call && log.index == index).then(|| log.clone())
        })
    }

    /// The id of the running child of task `index` of the session's `call`.
    pub fn running(&self, session_id: &str, call: &str, index: usize) -> Option<String> {
        let live = self.live.lock();
        let mut of_session = live.iter().filter(|((session, _), _)| session == session_id);
        of_session.find_map(|((_, id), child)| {
            let log = child.log.as_ref()?.lock();
            (log.call == call && log.index == index).then(|| id.clone())
        })
    }

    fn snapshot(id: &str, child: &Live) -> Value {
        json!({
            "subagent_id": id,
            "parent_id": null,
            "depth": 1,
            "goal": child.goal,
            "delegation_id": child.delegation_id,
            "model": child.model,
            "started_at": child.started_at,
            "status": if child.cancel.is_cancelled() { "interrupted" } else { "running" },
            "tool_count": child.tool_count,
            "last_tool": child.last_tool,
            "accepting_steer": !child.ending && !child.cancel.is_cancelled(),
        })
    }

    /// `subagent.list`: the session's running children (`SubagentSnapshot`s).
    pub fn list(&self, session_id: &str) -> Vec<Value> {
        let live = self.live.lock();
        let mut rows: Vec<(f64, Value)> = live
            .iter()
            .filter(|((session, _), _)| session == session_id)
            .map(|((_, id), child)| (child.started_at, Self::snapshot(id, child)))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, row)| row).collect()
    }

    /// `delegation.status`'s `active`: every running child, with its session.
    pub fn active(&self) -> Vec<Value> {
        self.live
            .lock()
            .iter()
            .map(|((session, id), child)| {
                let mut row = Self::snapshot(id, child);
                row["owner_agent_session_id"] = json!(session);
                row
            })
            .collect()
    }

    /// `subagent.tail`: the child's recent output.
    pub fn tail(&self, session_id: &str, subagent_id: &str) -> Value {
        let live = self.live.lock();
        match live.get(&key(session_id, subagent_id)) {
            Some(child) => json!({"subagent_id": subagent_id, "available": true,
                                  "text": child.tail, "truncated": child.tail_truncated}),
            None => {
                json!({"subagent_id": subagent_id, "available": false, "text": "", "truncated": false})
            }
        }
    }

    /// `subagent.steer`: a message for the child, delivered after its next tool results, or after
    /// its last reply ([`Self::go_on`]). `false` when it isn't running.
    pub fn steer(&self, session_id: &str, subagent_id: &str, text: &str) -> bool {
        let live = self.live.lock();
        let Some(child) = live
            .get(&key(session_id, subagent_id))
            .filter(|c| !c.ending && !c.cancel.is_cancelled())
        else {
            return false;
        };
        let mut state = child.state.lock();
        state.pending_steer = Some(match state.pending_steer.take() {
            Some(earlier) => format!("{earlier}\n\n{text}"),
            None => text.to_string(),
        });
        true
    }

    /// `subagent.interrupt`: stops the child (the parent's turn goes on with its result).
    pub fn interrupt(&self, session_id: &str, subagent_id: &str) -> bool {
        let live = self.live.lock();
        match live.get(&key(session_id, subagent_id)) {
            Some(child) => {
                child.cancel.cancel();
                true
            }
            None => false,
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use athena_agent::subagent_log::SubagentState;

    use super::*;

    fn child(id: &str, session: &str) -> NewChild {
        NewChild {
            subagent_id: id.into(),
            session_id: session.into(),
            goal: "look around".into(),
            delegation_id: "dg-1".into(),
            model: "m".into(),
            cancel: CancellationToken::new(),
            state: SharedTurnState::default(),
            log: None,
            background: false,
        }
    }

    #[test]
    fn a_session_has_so_many_background_children_and_no_more() {
        let registry = Arc::new(Subagents::default());
        let first = registry.take_places("s1", "c1", 2, 3).unwrap();
        assert_eq!(registry.take_places("s1", "c2", 2, 3).err(), Some(2));
        let one = registry.take_places("s1", "c2", 1, 3).unwrap();
        assert_eq!(registry.take_places("s2", "c1", 3, 3).unwrap().len(), 3);
        assert_eq!(registry.background_calls("s1"), ["c1", "c1", "c2"]);
        assert_eq!(registry.unfinished_calls("s1"), ["c1".into(), "c2".into()].into());
        registry.stop_background("s1", |call| call == "c1");
        assert!(first.iter().all(|place| place.cancel.is_cancelled()));
        assert!(!one[0].cancel.is_cancelled());
        drop(first);
        assert_eq!(registry.take_places("s1", "c3", 3, 3).err(), Some(1));
        drop(one);
        assert!(registry.take_places("s1", "c3", 3, 3).is_ok());
        // One the user goes on with holds up nothing of its call.
        let again = registry.take_place_again("s1", "c1", 1).unwrap();
        assert_eq!(registry.background_calls("s1"), ["c1"]);
        assert!(registry.unfinished_calls("s1").is_empty());
        assert_eq!(registry.take_place_again("s1", "c1", 1).err(), Some(1));
        drop(again);
        assert!(registry.places.lock().is_empty());
    }

    #[test]
    fn background_children_are_listed_without_the_joined_ones() {
        let registry = Subagents::default();
        let log = |call: &str, started_ms| {
            Some(Arc::new(Mutex::new(SubagentLog {
                call: call.into(),
                goal: format!("for {call}"),
                started_ms,
                ..SubagentLog::default()
            })))
        };
        for (id, call, background) in [("sa-0", "c2", true), ("sa-1", "c1", true), ("sa-2", "c1", false)] {
            registry.register(NewChild {
                log: log(call, if call == "c1" { 1 } else { 2 }),
                background,
                ..child(id, "s1")
            });
        }
        let ids = |registry: &Subagents| -> Vec<String> {
            let children = registry.background("s1");
            children.into_iter().map(|c| c.subagent_id).collect()
        };
        assert_eq!(ids(&registry), ["sa-1", "sa-0"], "oldest first, joined ones not");
        assert!(registry.background("s2").is_empty());
    }

    /// Messages that come at the very moment a child ends: each one taken is read, and the first
    /// that is refused is the last.
    #[test]
    fn a_message_is_read_or_refused_never_lost() {
        for _ in 0..200 {
            let registry = Arc::new(Subagents::default());
            registry.register(child("sa-0", "s1"));
            let start = Arc::new(std::sync::Barrier::new(2));
            let sender = {
                let (registry, start) = (registry.clone(), start.clone());
                std::thread::spawn(move || {
                    // The first is there when the child ends; the others race with that.
                    let mut taken = usize::from(registry.steer("s1", "sa-0", "x"));
                    start.wait();
                    while taken < 20 && registry.steer("s1", "sa-0", "x") {
                        taken += 1;
                    }
                    taken
                })
            };
            let mut read = 0;
            start.wait();
            while let Some(text) = registry.go_on("s1", "sa-0") {
                read += text.split("\n\n").count();
            }
            assert_eq!(sender.join().unwrap(), read);
            assert_eq!(registry.end("s1", "sa-0"), None);
        }
    }

    #[test]
    fn a_stopped_child_does_not_go_on_and_gives_its_message_back() {
        let registry = Subagents::default();
        registry.register(child("sa-0", "s1"));
        assert!(registry.steer("s1", "sa-0", "and the tests"));
        assert!(registry.interrupt("s1", "sa-0"));
        assert_eq!(registry.go_on("s1", "sa-0"), None);
        assert_eq!(registry.end("s1", "sa-0").as_deref(), Some("and the tests"));
    }

    #[test]
    fn children_are_listed_steered_tailed_and_stopped_per_session() {
        let registry = Subagents::default();
        registry.register(child("sa-0", "s1"));
        registry.register(child("sa-1", "s2"));
        assert_eq!(registry.list("s1").len(), 1);
        assert_eq!(registry.tool_started("s1", "sa-0", "read_file"), 1);
        assert_eq!(registry.list("s1")[0]["last_tool"], "read_file");

        registry.append_tail("s1", "sa-0", "hello");
        assert_eq!(registry.tail("s1", "sa-0")["text"], "hello");
        assert_eq!(
            registry.tail("s2", "sa-0")["available"],
            false,
            "another session's child"
        );

        assert!(registry.steer("s1", "sa-0", "focus on tests"));
        assert!(registry.steer("s1", "sa-0", "and docs"));
        let state = registry.live.lock().get(&key("s1", "sa-0")).unwrap().state.clone();
        assert_eq!(
            state.lock().pending_steer.as_deref(),
            Some("focus on tests\n\nand docs")
        );

        assert!(registry.interrupt("s1", "sa-0"));
        assert_eq!(registry.list("s1")[0]["status"], "interrupted");
        assert!(!registry.steer("s1", "sa-0", "too late"));
        registry.live.lock().remove(&key("s1", "sa-0"));
        assert!(registry.list("s1").is_empty());
        assert!(!registry.interrupt("s1", "sa-0"));
        assert_eq!(registry.active().len(), 1);
    }

    /// A child's log is found by its call and its place in it, while it is listed; a message that
    /// comes when it has nothing more to do is refused, and one it did not read comes back.
    #[test]
    fn a_listed_child_has_its_log_and_a_dropped_one_is_gone() {
        let registry = Arc::new(Subagents::default());
        let log = |call: &str, index| {
            Some(Arc::new(Mutex::new(SubagentLog {
                call: call.into(),
                index,
                ..SubagentLog::default()
            })))
        };
        let first = registry.list_child(NewChild {
            log: log("c1", 0),
            ..child("sa-0", "s1")
        });
        let _second = registry.list_child(NewChild {
            log: log("c1", 1),
            ..child("sa-1", "s1")
        });
        assert_eq!(registry.log("s1", "c1", 1).unwrap().index, 1);
        assert_eq!(registry.log("s1", "c2", 1), None);
        assert_eq!(registry.log("s2", "c1", 1), None, "another session's");

        assert!(registry.steer("s1", "sa-0", "look in docs"));
        assert_eq!(registry.end("s1", "sa-0").as_deref(), Some("look in docs"));
        assert!(!registry.steer("s1", "sa-0", "too late"));
        assert_eq!(registry.end("s1", "sa-0"), None);
        assert!(registry.log("s1", "c1", 0).is_some(), "until it is gone");
        drop(first);
        assert_eq!(registry.log("s1", "c1", 0), None);
        assert_eq!(registry.list("s1").len(), 1);
    }

    /// CP12.3: a branch's copy of a subagent has the same id, and is another one.
    #[test]
    fn a_branchs_copy_of_a_child_is_another_child() {
        let registry = Arc::new(Subagents::default());
        let log = || Some(Arc::new(Mutex::new(SubagentLog {
            call: "c1".into(),
            tools: 3,
            ..SubagentLog::default()
        })));
        let first = registry.list_child(NewChild { log: log(), ..child("sa-0", "s1") });
        let _copy = registry.list_child(NewChild { log: log(), ..child("sa-0", "s2") });
        assert_eq!(registry.tool_started("s2", "sa-0", "read_file"), 4, "it counts on");
        assert_eq!(registry.list("s1")[0]["tool_count"], 3);
        assert!(registry.interrupt("s1", "sa-0"));
        assert!(registry.steer("s2", "sa-0", "and docs"));
        assert_eq!(registry.running("s1", "c1", 0).as_deref(), Some("sa-0"));
        assert_eq!(registry.running("s1", "c1", 1), None);
        drop(first);
        assert_eq!(registry.running("s1", "c1", 0), None);
        assert!(registry.running("s2", "c1", 0).is_some());
    }

    /// CP12.3: read before it is listed, a child that goes on is not one that was cut off.
    #[test]
    fn a_child_that_is_about_to_go_on_has_its_log() {
        let registry = Arc::new(Subagents::default());
        let place = registry.take_places("s1", "c1", 1, 3).unwrap().remove(0);
        assert_eq!(registry.log("s1", "c1", 0), None);
        let log = Arc::new(Mutex::new(SubagentLog {
            call: "c1".into(),
            again: 1,
            ..SubagentLog::default()
        }));
        place.starts(log.clone());
        assert!(registry.log("s1", "c1", 0).unwrap().is_running());
        assert_eq!(registry.log("s2", "c1", 0), None);
        assert_eq!(registry.running("s1", "c1", 0), None, "no message reaches it yet");
        // What it does is in the same log, also once it has left the list.
        let listed = registry.list_child(NewChild { log: Some(log.clone()), ..child("sa-0", "s1") });
        drop(listed);
        log.lock().finish(SubagentState::Completed, "done".into(), 5);
        assert_eq!(registry.log("s1", "c1", 0).unwrap().summary, "done");
        drop(place);
        assert_eq!(registry.log("s1", "c1", 0), None);
    }

    #[test]
    fn the_tail_keeps_the_newest_output() {
        let registry = Subagents::default();
        registry.register(child("sa-0", "s1"));
        registry.append_tail("s1", "sa-0", &"é".repeat(TAIL_CHARS));
        registry.append_tail("s1", "sa-0", "end");
        let tail = registry.tail("s1", "sa-0");
        assert_eq!(tail["truncated"], true);
        assert!(tail["text"].as_str().unwrap().ends_with("end"));
        assert!(tail["text"].as_str().unwrap().len() <= TAIL_CHARS);
    }
}
