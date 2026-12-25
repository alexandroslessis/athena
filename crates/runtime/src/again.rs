//! A message for a subagent, whether it runs or has ended (CP12.3): [`Runtime::message_subagent`].
//!
//! - **It runs:** the message reaches it at its next step (`Subagents::steer`).
//! - **It has ended:** it goes on, as a background child of the thread. Its conversation is what
//!   its file has (`kept_child.rs`), unchanged, with the message behind it; its agent and its folder
//!   are the ones it had, its budget of steps is new, and the thread's permission mode holds as it is
//!   now. It runs on the model it ran on, by its provider's own id and with the key that provider has
//!   now: when that is not there any more it is refused, never sent to another (`child_models.rs`).
//! - **It cannot:** the reason, for the user; nothing has changed then.
//!
//! **Several runs, each told once.** A run is a job of its own among the thread's background results
//! (`background_results::run_job_id`), so the note rules of `background.rs` hold for it unchanged.
//! Its number is the log's, counted there and saved before anything else of the run is
//! (`kept_child::reopen`), under the lock that the run before gives back once its result is stored: no
//! number is used twice, not after a crash either, and the results are told in the order of the runs.
//!
//! **A cut meanwhile.** The run's place is taken before it is asked whether the thread is held. A cut
//! holds the thread and then looks at the places (`athena_core`'s `begin_cut`), so one of the two sees
//! the other; a run whose call goes all the same is stopped with it (`prune_call_files`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use athena_llm::observer::Purpose;
use athena_tools::model_choice::ModelPick;
use parking_lot::Mutex;

use crate::background::call_ids;
use crate::delegate::{Again, edit_origin};
use crate::kept_child::{self, Hold};
use crate::{ProviderConfig, Runtime, TurnOptions, subagent_log};

/// What became of a message for a subagent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Messaged {
    /// It runs, and reads it at its next step. Its id.
    Steered(String),
    /// It had ended, and goes on with it.
    Started,
    /// It was not taken: why, for the user.
    Refused(String),
}

/// How long a message waits for a run that is just ending to store what it came to.
const ENDING: Duration = Duration::from_secs(5);
const EARLIER: &str =
    "It ended in an earlier version of Athena, which did not keep its conversation.";
const BUSY: &str = "It is still finishing its last run. Send the message again in a moment.";
const CUT: &str = "The message it was started for is no longer in the thread.";

impl Runtime {
    /// Gives `text` to the subagent of task `index` of the session's `call`. `provider`, `options`:
    /// what a turn of the thread would run with. `may_start` is asked last, when the run has its
    /// place: why the thread cannot have one now. Blocking, in a runtime of tokio's.
    #[allow(clippy::too_many_arguments)]
    pub fn message_subagent(
        &self,
        session_id: &str,
        call: &str,
        index: usize,
        text: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        may_start: &dyn Fn() -> Result<(), String>,
    ) -> Messaged {
        let until = Instant::now() + ENDING;
        let hold = loop {
            if let Some(id) = self.subagents.running(session_id, call, index)
                && self.subagents.steer(session_id, &id, text)
            {
                return Messaged::Steered(id);
            }
            // Free when no run has it: one that ends keeps it until its result is stored.
            if let Some(hold) = kept_child::hold(&self.config.data_dir, session_id, call, index) {
                break hold;
            }
            if Instant::now() > until {
                return Messaged::Refused(BUSY.into());
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        let task = (session_id, call, index);
        match self.start_again(task, text, provider, options, may_start, hold) {
            Ok(()) => Messaged::Started,
            Err(why) => Messaged::Refused(why),
        }
    }

    fn start_again(
        &self,
        (session_id, call, index): (&str, &str, usize),
        text: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        may_start: &dyn Fn() -> Result<(), String>,
        hold: Hold,
    ) -> Result<(), String> {
        let failed = |error: anyhow::Error| format!("{error:#}");
        let data_dir = &self.config.data_dir;
        let max = self.budget().delegate_max_children;
        let mut places = self
            .subagents
            .take_places(session_id, call, 1, max)
            .map_err(|running| match running {
                1 => "A subagent already runs in the background, and there can be only one at \
                      once. Wait for it to end, or stop it."
                    .to_string(),
                _ => format!(
                    "{running} subagents already run in the background, the most there can be at \
                     once. Wait for one to end, or stop one."
                ),
            })?;
        let place = places.pop().ok_or(BUSY)?;
        may_start()?;
        let messages = self.messages(session_id).map_err(failed)?;
        if !call_ids(&messages).contains(call) {
            return Err(CUT.into());
        }
        drop(messages);

        let log = subagent_log::read(data_dir, session_id, call, index).ok_or(EARLIER)?;
        if !log.kept {
            return Err(EARLIER.into());
        }
        let kept = kept_child::read(data_dir, session_id, call, index)
            .ok_or("Its conversation could not be read, so it cannot go on.")?;
        let child = &kept.child;
        if !child.folder.is_dir() {
            let folder = athena_tools::display_path(&child.folder);
            return Err(format!("Its folder is no longer there:\n{folder}"));
        }
        let pick = ModelPick {
            provider: child.provider.clone(),
            model: child.model.clone(),
            effort: child.effort.clone(),
        };
        let delegator = self
            .own_delegator(session_id, provider, options, true)
            .map_err(failed)?;
        let model = delegator.models.resolve_with(&pick, &child.system_prompt)?;
        let origin = edit_origin(&delegator.parent.snapshot(), call).map(|origin| {
            athena_tools::checkpoints::edits::EditOrigin {
                within: Some(call.to_string()),
                ..origin
            }
        });

        let (log, opened) = kept_child::reopen(log, text);
        // Whoever reads it before the child is listed finds it running, and not cut off as its file
        // would say.
        let shared = Arc::new(Mutex::new(log.clone()));
        place.starts(shared.clone());
        kept_child::save_reopened(data_dir, session_id, &log)
            .map_err(|error| format!("Its files could not be written ({error})."))?;
        // Nothing can refuse it from here on.
        let again = Again {
            said: text.to_string(),
            kept,
            log: shared,
            opened,
        };
        let context = self.ledger.context(Purpose::Delegate, Some(session_id));
        tokio::spawn(athena_llm::observer::scope(context, async move {
            delegator.go_on(again, model, origin, place, hold).await;
        }));
        Ok(())
    }

    /// The session's subagents that went on after they had ended: their calls, and their places
    /// there. What the thread stores of them is how their first run ended. Blocking.
    pub fn subagents_gone_on(&self, session_id: &str) -> Vec<(String, usize)> {
        kept_child::gone_on(&self.config.data_dir, session_id)
    }
}
