//! A queued prompt that goes into the running turn (CP11.13, "Steer"): at the agent's next step
//! (after a batch of tool results) the front of the session's queue is delivered when its Steer
//! switch is on, the way a `/steer` text is (`ops::DeliverSteer`).
//!
//! The queue stays the prompt's only home until it is delivered, so a turn that ends, is stopped
//! or fails first leaves it queued, and nothing has to be put back. It is delivered in two steps:
//! its message is built first ([`QueuedSteers::prepare`]: images and `@` references read, pages
//! fetched; that may take seconds and a Stop may drop it), then it is taken from the queue
//! ([`QueuedSteers::take`], one command of the session's actor, only if it is still the front with
//! its Steer on). Between that answer and the message joining the conversation nothing awaits.
//!
//! The message is built as a prompt of its own would be, so attached images and files go with it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use athena_llm::conversation::message::{Message, MessageContent};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::session::OpenSession;
use crate::session_actor::SessionHandle;

/// The metadata note of a delivered prompt's visible message: its admission id, under
/// [`STEER_ADMISSION`] (how a front end knows which of its queued prompts went in).
pub const STEER_NOTE: &str = "queued_steer";
/// The key of the admission id in [`STEER_NOTE`].
pub const STEER_ADMISSION: &str = "admission";

/// The folders an `@` reference of a text may name besides the session's own.
pub(crate) type Roots = Arc<dyn Fn(&str) -> Vec<PathBuf> + Send + Sync>;

/// A queued prompt ready to join the turn.
pub(crate) struct Prepared {
    pub admission: String,
    /// What the queue held.
    pub text: String,
    pub message: Message,
}

/// The queue of the session a turn runs on, as the turn's steer step sees it.
pub(crate) struct QueuedSteers {
    pub handle: SessionHandle,
    pub session: Arc<OpenSession>,
    pub web: Arc<athena_tools::web::Web>,
    pub cancel: CancellationToken,
    pub context_length: Option<usize>,
    pub roots: Roots,
    /// Prompts whose message could not be built: left for a turn of their own, which says why.
    pub refused: Mutex<HashSet<String>>,
}

impl QueuedSteers {
    /// The message of the queue's front, when its Steer is on. Takes nothing from the queue.
    pub async fn prepare(&self) -> Option<Prepared> {
        let params = self.handle.status().page.steered().cloned()?;
        let admission = params["submission_id"].as_str()?.to_string();
        if self.refused.lock().contains(&admission) {
            return None;
        }
        let text = params["text"].as_str().unwrap_or_default().to_string();
        let paths: Vec<String> = params["images"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|path| path.as_str().map(str::to_string))
            .collect();
        // The images and the project's folders are read off the async workers.
        let (roots, referring) = (self.roots.clone(), text.clone());
        let read = tokio::task::spawn_blocking(move || {
            let images = paths
                .iter()
                .map(|path| {
                    std::fs::read(path)
                        .map_err(|e| anyhow::anyhow!("the image {path} can't be read: {e}"))
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            anyhow::Ok((images, roots(&referring)))
        })
        .await
        .unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")));
        let built = match read {
            Ok((images, roots)) => {
                crate::prompt_message(
                    &self.session,
                    &self.web,
                    &self.cancel,
                    roots,
                    text.clone(),
                    self.context_length,
                    images,
                )
                .await
            }
            Err(error) => Err(error),
        };
        match built {
            Ok(message) => Some(Prepared {
                admission,
                text,
                message,
            }),
            Err(error) => {
                tracing::warn!("a queued prompt can't go in early: {error:#}");
                self.refused.lock().insert(admission);
                None
            }
        }
    }

    /// Takes `admission` out of the queue; `false` when it was removed, replaced, moved or
    /// switched off meanwhile.
    pub fn take(&self, admission: &str) -> bool {
        self.handle.take_steer(admission).unwrap_or(false)
    }
}

/// A delivered prompt as two messages: what the chat shows (the prompt's own message, marked
/// with its admission) and what the model reads (the same content between the steer's markers).
pub(crate) fn delivered(prepared: &Prepared) -> (Message, Message) {
    let body: String = prepared
        .message
        .content
        .iter()
        .filter_map(|content| match content {
            MessageContent::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect();
    let mut model = Message::user().with_text(crate::ops::steer_marked(&body));
    for content in &prepared.message.content {
        if matches!(content, MessageContent::Image(_)) {
            model = model.with_content(content.clone());
        }
    }
    let mut shown = prepared.message.clone().with_visibility(true, false);
    shown.metadata.set_operation_note(
        STEER_NOTE,
        STEER_ADMISSION,
        serde_json::Value::String(prepared.admission.clone()),
    );
    (shown, model.with_visibility(false, true))
}
