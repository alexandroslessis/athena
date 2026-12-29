//! A session's background processes (the `process` tool's list: list, kill, stop all), its
//! subagents (`delegate_task` children: list, tail, interrupt, steer, and the log of what each
//! did, live or kept) and the delegation switch.
//! The rows of both lists are the runtime's own (the process tool's and the
//! `SubagentEventPayload`), passed through.

use std::sync::Arc;

use serde_json::Value;

use crate::Core;
use crate::turns::TurnHooks;

pub use athena_runtime::subagent_log::{
    Applied, Change, Step, SubagentLog, SubagentState, SubagentSteps, ToolStep,
};
pub use athena_runtime::Messaged;
pub use athena_runtime::subagents::BackgroundChild;
pub use athena_runtime::{ProcessSnapshot, ProcessState};

/// What stopping one background process did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KillOutcome {
    /// No such process in the session.
    NotFound,
    /// It had already ended.
    AlreadyExited { exit_code: Option<i64> },
    /// Stopped now.
    Killed {
        command: Option<String>,
        exit_code: Option<i64>,
    },
    /// It was told to end and still runs after a few seconds (its job object could not be made,
    /// and something it started was missed).
    StillRunning,
}

/// The delegation switch and what runs under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Delegation {
    /// The running subagents, every session's.
    pub active: Vec<Value>,
    pub paused: bool,
    /// What a turn started now would allow (the budget profile's, with overrides).
    pub max_concurrent_children: usize,
}

impl Core {
    /// The session's background processes (the `process` tool's rows).
    pub fn processes(&self, session_id: &str) -> Vec<Value> {
        self.runtime.processes(session_id)
    }

    /// The session's background processes as a window shows them (CP11.24): the running ones,
    /// the ones that ended, and what is kept of those of earlier runs. Blocking.
    pub fn background_processes(&self, session_id: &str) -> Vec<ProcessSnapshot> {
        self.runtime.background_processes(session_id)
    }

    /// Stops one background process of the session.
    pub async fn kill_process(&self, session_id: &str, process_id: &str) -> KillOutcome {
        let before = self
            .runtime
            .processes(session_id)
            .into_iter()
            .find(|p| p["session_id"] == process_id);
        let Some(before) = before else {
            return KillOutcome::NotFound;
        };
        if before["status"] != "running" {
            return KillOutcome::AlreadyExited {
                exit_code: before["exit_code"].as_i64(),
            };
        }
        let after = self
            .runtime
            .kill_process(session_id, process_id)
            .await
            .unwrap_or_default();
        if after["status"] == "running" {
            return KillOutcome::StillRunning;
        }
        KillOutcome::Killed {
            command: before["command"].as_str().map(str::to_string),
            exit_code: after["exit_code"].as_i64(),
        }
    }

    /// Stops every background process of the session; how many.
    pub async fn stop_processes(&self, session_id: &str) -> usize {
        self.runtime.stop_processes(session_id).await
    }

    /// The session's running subagents (`delegate_task` children).
    pub fn subagents(&self, session_id: &str) -> Vec<Value> {
        self.runtime.subagents().list(session_id)
    }

    /// A subagent's recent activity.
    pub fn subagent_tail(&self, session_id: &str, subagent_id: &str) -> Value {
        self.runtime.subagents().tail(session_id, subagent_id)
    }

    /// What the subagent of task `index` of a `delegate_task` call did, step by step: as it is now
    /// while it runs (the events that follow are [`crate::CoreEvent::SubagentSteps`]), else as it was
    /// kept. `None` for a call from before the logs were kept. Blocking.
    pub fn subagent_log(&self, session_id: &str, call: &str, index: usize) -> Option<SubagentLog> {
        self.runtime.subagent_log(session_id, call, index)
    }

    /// The session's subagents that run in the background now, oldest first (CP11.25): with or
    /// without a turn, until they end or are stopped.
    pub fn background_subagents(&self, session_id: &str) -> Vec<BackgroundChild> {
        self.runtime.subagents().background(session_id)
    }

    /// The subagents of the thread's calls that `which` names that work in the background, to say
    /// so to the user; `None` when none does.
    pub(crate) fn running_subagents(
        &self,
        session_id: &str,
        which: impl Fn(&str) -> bool,
    ) -> Option<RunningSubagents> {
        let subagents = self.runtime.subagents();
        let calls = subagents.background_calls(session_id);
        let count = calls.iter().filter(|call| which(call)).count();
        if count == 0 {
            return None;
        }
        // One that is just starting or ending is counted and not listed.
        let names = subagents.background(session_id);
        let names = names.iter().filter(|child| which(&child.call));
        let names: Vec<String> = names.map(|child| short_name(&child.title)).collect();
        Some(RunningSubagents::new(&names, count))
    }

    /// Stops a subagent; whether it was found.
    pub fn interrupt_subagent(&self, session_id: &str, subagent_id: &str) -> bool {
        self.runtime.subagents().interrupt(session_id, subagent_id)
    }

    /// A message for a subagent, which reads it after its next tool results, or goes on with it
    /// when its last step is under way: `None` for an empty text, else whether it was taken.
    pub fn steer_subagent(&self, session_id: &str, subagent_id: &str, text: &str) -> Option<bool> {
        if text.is_empty() {
            return None;
        }
        Some(
            self.runtime
                .subagents()
                .steer(session_id, subagent_id, text),
        )
    }

    /// A message for a subagent that waits for the user: do this instead. It turns down those of
    /// `prompt_ids` that this subagent still asks, and is what it reads right after. The message
    /// goes in first, so it is there when the refused call returns; `false` when it was not taken
    /// (the subagent has ended, or the text is empty), and then nothing was declined.
    pub(crate) fn redirect_subagent(
        &self,
        session_id: &str,
        subagent_id: &str,
        text: &str,
        prompt_ids: &[String],
    ) -> bool {
        let taken = self.steer_subagent(session_id, subagent_id, text) == Some(true);
        if taken {
            self.questions.decline(session_id, subagent_id, prompt_ids);
        }
        taken
    }

    /// The user's message for the subagent of task `index` of a `delegate_task` call. One that runs
    /// reads it at its next step, and it turns down those of `prompt_ids` that the subagent still
    /// asks ([`Self::redirect_subagent`]). One that has ended goes on with it in the background,
    /// where and as it ran (CP12.3, `athena_runtime`'s `again.rs`), under `hooks`' options for the
    /// thread; the agent is told of it like of any background work. Else the reason, for the user.
    /// Blocking.
    pub fn message_subagent(
        self: &Arc<Self>,
        session_id: &str,
        call: &str,
        index: usize,
        text: &str,
        prompt_ids: &[String],
        hooks: &dyn TurnHooks,
    ) -> Messaged {
        let refused = |why: &str| Messaged::Refused(why.to_string());
        let text = text.trim();
        if text.is_empty() {
            return refused("There is nothing to send.");
        }
        if let Some(id) = self.runtime.subagents().running(session_id, call, index)
            && self.redirect_subagent(session_id, &id, text, prompt_ids)
        {
            return Messaged::Steered(id);
        }
        let record = match self.runtime.store().session(session_id) {
            Ok(Some(record)) => record,
            Ok(None) => return refused("This thread is no longer there."),
            Err(error) => return Messaged::Refused(format!("{error:#}")),
        };
        let Some(provider) = hooks.settings(&record).provider else {
            return refused("No provider is configured.");
        };
        self.ensure_model_facts(&record.provider, &record.model);
        let options = hooks.options(session_id);
        self.apply_python(&record);
        // It starts tasks of its own.
        let _runtime = self.handle.enter();
        let messaged = self.runtime.message_subagent(
            session_id,
            call,
            index,
            text,
            &provider,
            options,
            &|| match self.cuts.is_held(session_id) {
                true => Err("A message of this thread is being sent again. Try once more when \
                             that has started."
                    .to_string()),
                false => Ok(()),
            },
        );
        // It had begun to run meanwhile.
        if let Messaged::Steered(id) = &messaged {
            self.questions.decline(session_id, id, prompt_ids);
        }
        self.say_rest_between_turns(session_id);
        messaged
    }

    /// The thread's subagents that went on after they had ended, as the call and the place in it:
    /// what became of them is in their logs, not in what the thread stores. Blocking.
    pub fn subagents_gone_on(&self, session_id: &str) -> Vec<(String, usize)> {
        self.runtime.subagents_gone_on(session_id)
    }

    /// The delegation switch and the running subagents.
    pub fn delegation(&self) -> Delegation {
        let subagents = self.runtime.subagents();
        Delegation {
            active: subagents.active(),
            paused: subagents.paused(),
            max_concurrent_children: self.runtime.budget().delegate_max_children,
        }
    }

    /// Pauses or resumes new delegations.
    pub fn pause_delegation(&self, paused: bool) {
        self.runtime.subagents().set_paused(paused);
    }
}

/// Subagents that run, in the words of a refusal.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RunningSubagents {
    /// "the subagent "Parser tests"", "the subagents "A", "B" and 2 more".
    pub names: String,
    pub one: bool,
}

/// How many are named.
const NAMED: usize = 3;

/// The words of a name that fit in a sentence.
fn short_name(title: &str) -> String {
    let name = athena_tools::background_results::job_name(title);
    match name.char_indices().nth(48) {
        Some((at, _)) => format!("{}…", name[..at].trim_end()),
        None => name,
    }
}

impl RunningSubagents {
    /// `count` of them, of which `names` are known.
    fn new(names: &[String], count: usize) -> Self {
        let count = count.max(names.len());
        if names.is_empty() {
            let names = match count {
                1 => "a subagent".to_string(),
                n => format!("{n} subagents"),
            };
            return Self { names, one: count == 1 };
        }
        // "and 1 more" is as long as the name.
        let shown = if count == NAMED + 1 { count } else { NAMED };
        let mut said: Vec<String> =
            names.iter().take(shown).map(|name| format!("\"{name}\"")).collect();
        if count > said.len() {
            said.push(format!("{} more", count - said.len()));
        }
        let last = said.pop().unwrap_or_default();
        let list = match said.is_empty() {
            true => last,
            false => format!("{} and {last}", said.join(", ")),
        };
        let what = if count == 1 { "subagent" } else { "subagents" };
        Self { names: format!("the {what} {list}"), one: count == 1 }
    }

    /// [`Self::names`] as a sentence begins.
    pub fn at_the_start(&self) -> String {
        let mut rest = self.names.chars();
        let first = rest.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(rest).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_subagents_that_run() {
        let said = |names: &[&str], count| {
            let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
            let running = RunningSubagents::new(&names, count);
            assert_eq!(running.one, count == 1);
            running.at_the_start()
        };
        assert_eq!(said(&["A"], 1), "The subagent \"A\"");
        assert_eq!(said(&["A", "B"], 2), "The subagents \"A\" and \"B\"");
        assert_eq!(said(&["A", "B", "C", "D"], 4), "The subagents \"A\", \"B\", \"C\" and \"D\"");
        assert_eq!(said(&["A", "B", "C", "D", "E"], 5), "The subagents \"A\", \"B\", \"C\" and 2 more");
        assert_eq!(said(&["A"], 2), "The subagents \"A\" and 1 more");
        assert_eq!(said(&[], 1), "A subagent");
        assert_eq!(said(&[], 3), "3 subagents");
        assert_eq!(short_name(&"word ".repeat(20)).chars().count(), 49);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_unknown_process_or_subagent_is_not_found() {
        let data = athena_testdir::tempdir().unwrap();
        let config = athena_runtime::RuntimeConfig {
            data_dir: data.path().to_path_buf(),
            ..athena_runtime::RuntimeConfig::for_current_user().unwrap()
        };
        let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
        assert_eq!(core.kill_process("s", "p").await, KillOutcome::NotFound);
        assert_eq!(core.stop_processes("s").await, 0);
        assert!(core.processes("s").is_empty() && core.subagents("s").is_empty());
        assert!(!core.interrupt_subagent("s", "c"));
        assert_eq!(core.steer_subagent("s", "c", ""), None);
        assert_eq!(core.steer_subagent("s", "c", "go"), Some(false));
        assert!(!core.redirect_subagent("s", "c", "go", &["p".into()]));
        core.pause_delegation(true);
        assert!(core.delegation().paused);
        core.pause_delegation(false);
        assert!(!core.delegation().paused);
        drop(core);
    }
}
