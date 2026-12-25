//! A session's background processes (the `process` tool's list: list, kill, stop all), its
//! subagents (`delegate_task` children: list, tail, interrupt, steer, and the log of what each
//! did, live or kept) and the delegation switch.
//! The rows of both lists are the runtime's own (the process tool's and the
//! `SubagentEventPayload`), passed through.

use serde_json::Value;

use crate::Core;

pub use athena_runtime::subagent_log::{
    Applied, Change, Step, SubagentLog, SubagentState, SubagentSteps, ToolStep,
};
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
    pub fn redirect_subagent(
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

#[cfg(test)]
mod tests {
    use super::*;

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
