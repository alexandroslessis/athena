//! The questions waiting for the user: a flagged command's approval, the agent's clarify questions,
//! and which models a call's subagents run on (CP11.23: `ModelsRequested`, `Core::answer_models`). The runtime asks through [`CoreBridge`] (its `UserBridge`); each question goes out as
//! a [`CoreEvent`] (`ApprovalRequested` / `ClarifyRequested`) and waits for the front end's answer
//! (`Core::answer_approval` / `Core::answer_clarify`), then `Settled` closes its card. A question no
//! front end shows is answered "no answer" at once: an approval is denied when
//! nobody answers.
//!
//! A subagent's questions are its thread's (CP11.22): they come with the thread's session id and an
//! [`Asker`] that names the subagent. Several can be open at once; each has its own id and its own
//! waiting call, so an answer goes to the one it was given for whatever the order. Those of a
//! background subagent (`Asker::background`, CP11.25) stay open when the turn is stopped or ends.
//!
//! A subagent's request may be drawn in two places (CP12.2: above the main composer and in its
//! pane), both under its one id: the first answer takes it, `Settled` closes it in both, and a second
//! answer finds nothing. The user may also turn it down with a message ([`Questions::decline`],
//! `Core::redirect_subagent`).
//!
//! **An approval waits [`APPROVAL_TIMEOUT`], counted while it is the first of its thread's.** A front
//! end shows them one after another, so a time counted from the asking would run out for a request the
//! user has not seen. [`Questions::bring`] tells the core that the user went to another one first.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use athena_agent::events::AgentEvent;
use athena_runtime::{ClarifyOutcome, ClarifyRequest, ProcessSnapshot};
use athena_tools::UserBridge;
use athena_tools::approval::{APPROVAL_TIMEOUT, ApprovalChoice, CommandApproval};
use athena_tools::background_results::FinishedJob;
use athena_tools::model_choice::{ModelPick, ModelTask, ModelsOutcome, ModelsRequest};
use athena_tools::{Asker, ClarifyAnswer, ClarifyResponse};
use tokio::sync::{oneshot, watch};
use tokio::time::Instant;

use crate::events::{CoreEvent, EventBus, QuestionKind};

/// The approval choices, in its order.
pub const APPROVAL_CHOICES: [&str; 4] = ["once", "session", "always", "deny"];

/// What a question asks.
#[derive(Debug, Clone)]
pub enum Ask {
    /// Run this flagged command? `choices` are the answers offered.
    Approval {
        command: String,
        description: String,
        choices: Vec<&'static str>,
    },
    /// The agent's question, with its choices (free text when there are none).
    Clarify {
        question: String,
        choices: Vec<String>,
        multi_select: bool,
    },
    /// These subagents are about to start: on which models?
    Models { tasks: Vec<ModelTask> },
}

impl Ask {
    pub fn kind(&self) -> QuestionKind {
        match self {
            Ask::Approval { .. } => QuestionKind::Approval,
            Ask::Clarify { .. } => QuestionKind::Clarify,
            Ask::Models { .. } => QuestionKind::Models,
        }
    }

    fn event(&self, session_id: &str, prompt_id: &str, asker: Option<Asker>) -> CoreEvent {
        let (session_id, prompt_id) = (session_id.to_string(), prompt_id.to_string());
        match self.clone() {
            Ask::Approval {
                command,
                description,
                choices,
            } => CoreEvent::ApprovalRequested {
                session_id,
                prompt_id,
                command,
                description,
                choices,
                asker,
            },
            Ask::Clarify {
                question,
                choices,
                multi_select,
            } => CoreEvent::ClarifyRequested {
                session_id,
                prompt_id,
                question,
                choices,
                multi_select,
                asker,
            },
            Ask::Models { tasks } => CoreEvent::ModelsRequested {
                session_id,
                prompt_id,
                tasks,
            },
        }
    }
}

/// A question still waiting, for a front end that (re)opens its session.
#[derive(Debug, Clone)]
pub struct OpenQuestion {
    pub prompt_id: String,
    pub session_id: String,
    pub ask: Ask,
    /// The subagent that asks; none: the thread's own agent.
    pub asker: Option<Asker>,
}

struct Pending {
    session_id: String,
    ask: Ask,
    asker: Option<Asker>,
    /// Its place among its session's questions: the smallest is the first.
    place: i64,
    /// The answer, or `None`: closed without one ([`Questions::decline`]).
    reply: oneshot::Sender<Option<String>>,
}

/// Why a question got no answer.
#[derive(Debug, PartialEq, Eq)]
enum Silence {
    /// No front end shows the session.
    NotShown,
    /// The question was dropped (the turn was stopped).
    Dropped,
    /// The user turned it down and said something else instead.
    Declined,
    /// The user had it in front of them for as long as it waits.
    TimedOut,
}

/// The open questions by prompt id, and the bus they are shown on.
pub struct Questions {
    events: Arc<EventBus>,
    pending: Mutex<HashMap<String, Pending>>,
    /// Told whenever another question may have become a session's first.
    moved: watch::Sender<()>,
}

impl Questions {
    pub fn new(events: Arc<EventBus>) -> Self {
        Self {
            events,
            pending: Mutex::default(),
            moved: watch::Sender::default(),
        }
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, HashMap<String, Pending>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Shows a question and waits for the answer, for `limit` once it is the session's first
    /// (`None`: for as long as it takes).
    async fn ask(
        &self,
        session_id: &str,
        ask: Ask,
        asker: Option<Asker>,
        limit: Option<Duration>,
    ) -> Result<String, Silence> {
        let prompt_id = uuid::Uuid::new_v4().to_string();
        let event = ask.event(session_id, &prompt_id, asker.clone());
        let (reply, answer) = oneshot::channel();
        {
            let mut pending = self.pending();
            let last = places(&pending, session_id).max();
            pending.insert(
                prompt_id.clone(),
                Pending {
                    session_id: session_id.to_string(),
                    ask,
                    asker,
                    place: last.map_or(0, |last| last + 1),
                    reply,
                },
            );
        }
        if !self.events.publish(event) {
            self.take(&prompt_id);
            return Err(Silence::NotShown);
        }
        // The turn may stop waiting without `Core::stop` (its cancel token drops the tool call, an
        // editor closes the thread): the card closes then, instead of staying open for good.
        let asking = Asking {
            questions: self,
            prompt_id,
        };
        tokio::select! {
            biased;
            answer = answer => answer.map_err(|_| Silence::Dropped)?.ok_or(Silence::Declined),
            () = self.first_for(&asking.prompt_id, limit) => Err(Silence::TimedOut),
        }
    }

    /// Ends when the question has been the first of its session's for `limit`, without a break.
    async fn first_for(&self, prompt_id: &str, limit: Option<Duration>) {
        let Some(limit) = limit else {
            return std::future::pending().await;
        };
        let mut moved = self.moved.subscribe();
        let mut since: Option<Instant> = None;
        loop {
            moved.borrow_and_update();
            since = self
                .is_first(prompt_id)
                .then(|| since.unwrap_or_else(Instant::now));
            let over = since.map(|since| since + limit);
            tokio::select! {
                () = tokio::time::sleep_until(over.unwrap_or_else(Instant::now)), if over.is_some() => return,
                _ = moved.changed() => {}
            }
        }
    }

    fn is_first(&self, prompt_id: &str) -> bool {
        let pending = self.pending();
        pending.get(prompt_id).is_some_and(|question| {
            places(&pending, &question.session_id).all(|place| place >= question.place)
        })
    }

    /// The user went to this question: it is its session's first now.
    pub fn bring(&self, prompt_id: &str) {
        {
            let mut pending = self.pending();
            let Some(session) = pending.get(prompt_id).map(|p| p.session_id.clone()) else {
                return;
            };
            let first = places(&pending, &session).min().unwrap_or_default();
            if let Some(question) = pending.get_mut(prompt_id)
                && question.place != first
            {
                question.place = first - 1;
            }
        }
        self.moved.send_replace(());
    }

    /// Takes a question out of the open ones; the next of its session's may be the first then.
    fn take(&self, prompt_id: &str) -> Option<Pending> {
        let taken = self.pending().remove(prompt_id);
        self.moved.send_replace(());
        taken
    }

    /// Drops a question nobody waits for any more, if it is still open, and closes its card.
    fn abandon(&self, prompt_id: &str) {
        if let Some(pending) = self.take(prompt_id) {
            self.events.publish(CoreEvent::Settled {
                session_id: pending.session_id,
                prompt_id: prompt_id.to_string(),
                kind: pending.ask.kind(),
            });
        }
    }

    /// The user's answer to a question, as text: an approval's choice (`once`, `session`,
    /// `always`, anything else denies) or a clarify answer (choices joined with commas for a
    /// multi-select; empty skips). `false` when it is no longer open.
    pub fn answer(&self, prompt_id: &str, answer: String) -> bool {
        self.take(prompt_id)
            .map(|pending| self.settle(prompt_id, pending, Some(answer)))
            .is_some()
    }

    fn settle(&self, prompt_id: &str, pending: Pending, answer: Option<String>) {
        self.events.publish(CoreEvent::Settled {
            session_id: pending.session_id,
            prompt_id: prompt_id.to_string(),
            kind: pending.ask.kind(),
        });
        let _ = pending.reply.send(answer);
    }

    /// The user told the subagent to do something else instead of answering these: its approvals
    /// are denied, and a question is closed with those that would have followed it in the same
    /// call. Only what that subagent of the session asks, whatever the ids say; the ones that are
    /// closed already are passed over.
    pub fn decline(&self, session_id: &str, subagent_id: &str, prompt_ids: &[String]) {
        for prompt_id in prompt_ids {
            let taken = {
                let mut pending = self.pending();
                let its_own = pending.get(prompt_id).is_some_and(|p| {
                    let asker = p.asker.as_ref();
                    p.session_id == session_id && asker.is_some_and(|a| a.id == subagent_id)
                });
                its_own.then(|| pending.remove(prompt_id)).flatten()
            };
            if let Some(pending) = taken {
                self.moved.send_replace(());
                self.settle(prompt_id, pending, None);
            }
        }
    }

    /// Drops a session's open questions (its turn was stopped): their cards close and the
    /// runtime hears "no answer" (an approval is denied). Not those of a subagent that runs in the
    /// background: it goes on, and its own stop drops them.
    pub fn cancel_session(&self, session_id: &str) {
        let dropped: Vec<(String, QuestionKind)> = {
            let mut pending = self.pending();
            let ids: Vec<String> = pending
                .iter()
                .filter(|(_, p)| p.session_id == session_id)
                .filter(|(_, p)| !p.asker.as_ref().is_some_and(|asker| asker.background))
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| pending.remove(&id).map(|p| (id, p.ask.kind())))
                .collect()
        };
        self.moved.send_replace(());
        for (prompt_id, kind) in dropped {
            self.events.publish(CoreEvent::Settled {
                session_id: session_id.to_string(),
                prompt_id,
                kind,
            });
        }
    }

    /// A session's open questions, the first one first.
    pub fn open(&self, session_id: &str) -> Vec<OpenQuestion> {
        let pending = self.pending();
        let mut open: Vec<_> = pending
            .iter()
            .filter(|(_, p)| p.session_id == session_id)
            .collect();
        open.sort_by_key(|(_, p)| p.place);
        open.into_iter()
            .map(|(prompt_id, p)| OpenQuestion {
                prompt_id: prompt_id.clone(),
                session_id: p.session_id.clone(),
                ask: p.ask.clone(),
                asker: p.asker.clone(),
            })
            .collect()
    }

    /// Whether the session waits for the user (an open question).
    pub fn is_waiting(&self, session_id: &str) -> bool {
        self.pending().values().any(|p| p.session_id == session_id)
    }
}

/// The places of a session's open questions.
fn places<'a>(
    pending: &'a HashMap<String, Pending>,
    session_id: &'a str,
) -> impl Iterator<Item = i64> + 'a {
    pending
        .values()
        .filter(move |p| p.session_id == session_id)
        .map(|p| p.place)
}

/// A question being waited for; dropping it (answered, or the waiting future dropped) leaves no
/// open card behind.
struct Asking<'a> {
    questions: &'a Questions,
    prompt_id: String,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.questions.abandon(&self.prompt_id);
    }
}

/// The runtime's way to the user: questions through [`Questions`], background news as events.
pub struct CoreBridge {
    pub(crate) questions: Arc<Questions>,
    pub(crate) events: Arc<EventBus>,
    /// Background processes are watched and recorded (CP11.24): set by `Core::start` for the
    /// app, not for the editor agent, which shows none and whose records the app would take for
    /// processes of its own that ended.
    pub(crate) watching: Arc<AtomicBool>,
    /// Told of work that ended by itself (`wake.rs`).
    pub(crate) wakes: Arc<crate::wake::Wakes>,
}

#[async_trait]
impl UserBridge for CoreBridge {
    async fn clarify(&self, session_id: &str, request: ClarifyRequest) -> ClarifyOutcome {
        // One question at a time, as the page answers them.
        let mut responses = Vec::new();
        for question in request.questions {
            let ask = Ask::Clarify {
                question: question.question,
                choices: question.choices,
                multi_select: question.multi_select,
            };
            let asker = request.asker.clone();
            let answer = match self.questions.ask(session_id, ask, asker, None).await {
                Ok(answer) => answer,
                Err(Silence::Declined) => return ClarifyOutcome::Cancelled,
                Err(_) if responses.is_empty() => return ClarifyOutcome::Undelivered,
                Err(_) => return ClarifyOutcome::Cancelled,
            };
            let answer = answer.trim().to_string();
            responses.push(if answer.is_empty() {
                ClarifyResponse::Skipped
            } else if question.multi_select {
                ClarifyResponse::Answered(ClarifyAnswer::Choices(
                    answer
                        .split([',', '\n'])
                        .map(|choice| choice.trim().to_string())
                        .filter(|choice| !choice.is_empty())
                        .collect(),
                ))
            } else {
                ClarifyResponse::Answered(ClarifyAnswer::Text(answer))
            });
        }
        ClarifyOutcome::Submitted(responses)
    }

    fn watches_processes(&self) -> bool {
        self.watching.load(Ordering::Relaxed)
    }

    fn process_changed(&self, session_id: &str, process: ProcessSnapshot) {
        self.events.publish(CoreEvent::ProcessChanged {
            session_id: session_id.to_string(),
            process: Arc::new(process),
        });
    }

    fn background_finished(&self, session_id: &str, job: &FinishedJob) {
        tracing::info!("{session_id}: background job {} ended: {:?}", job.id, job.end);
        // The result is saved: a turn that runs meets it at its next step, else this does.
        if job.wakes() {
            self.wakes.soon(session_id);
        }
    }

    /// Also after one that was stopped: the results of the others of its call waited for it.
    fn background_left(&self, session_id: &str) {
        self.wakes.soon(session_id);
    }

    fn background_event(&self, session_id: &str, event: AgentEvent) {
        let session_id = session_id.to_string();
        // What a turn's loop makes of the same (`turns.rs`).
        self.events.publish(match event {
            AgentEvent::Subagent { kind, payload } => CoreEvent::Subagent {
                session_id,
                kind,
                payload,
            },
            AgentEvent::SubagentSteps(steps) => CoreEvent::SubagentSteps { session_id, steps },
            AgentEvent::Status { kind, text } => CoreEvent::Status {
                session_id,
                kind: kind.to_string(),
                text,
            },
            _ => return,
        });
    }

    async fn approve_command(&self, session_id: &str, request: CommandApproval) -> ApprovalChoice {
        let choices: Vec<&'static str> = if request.once_only {
            vec!["once", "deny"]
        } else {
            APPROVAL_CHOICES.to_vec()
        };
        let ask = Ask::Approval {
            command: request.command,
            description: request.description,
            choices,
        };
        let asked = self
            .questions
            .ask(session_id, ask, request.asker, Some(APPROVAL_TIMEOUT));
        match asked.await {
            Ok(answer) => choice(Some(&answer)),
            // No front end to ask (or the card was dropped), or declined: deny.
            Err(Silence::NotShown | Silence::Dropped | Silence::Declined) => ApprovalChoice::Deny,
            Err(Silence::TimedOut) => ApprovalChoice::TimedOut,
        }
    }

    async fn choose_models(&self, session_id: &str, request: ModelsRequest) -> ModelsOutcome {
        let ask = Ask::Models {
            tasks: request.tasks,
        };
        match self.questions.ask(session_id, ask, None, None).await {
            Ok(answer) => match serde_json::from_str(&answer) {
                Ok(Some(picks)) => ModelsOutcome::Start(picks),
                // Declined, or not an answer to this question (`Core::answer` takes any text).
                Ok(None) | Err(_) => ModelsOutcome::Declined,
            },
            Err(Silence::NotShown) => ModelsOutcome::NotAsked,
            Err(Silence::Dropped | Silence::Declined | Silence::TimedOut) => ModelsOutcome::Stopped,
        }
    }

    fn review_finished(&self, session_id: &str, actions: Vec<String>, requested: bool) {
        if !actions.is_empty() || requested {
            tracing::info!("background review of {session_id}: {actions:?}");
        }
        self.events.publish(CoreEvent::ReviewFinished {
            session_id: session_id.to_string(),
            actions,
            requested,
        });
    }
}

/// The answer to [`Ask::Models`] as text: the picks, or `null` for "Don't start".
pub(crate) fn models_text(picks: Option<&[ModelPick]>) -> String {
    serde_json::to_string(&picks).unwrap_or_default()
}

/// An approval answer's text as the runtime's choice; anything else is a denial.
pub fn choice(answer: Option<&str>) -> ApprovalChoice {
    match answer {
        Some("once") => ApprovalChoice::Once,
        Some("session") => ApprovalChoice::Session,
        Some("always") => ApprovalChoice::Always,
        _ => ApprovalChoice::Deny,
    }
}

/// The text of an approval choice ([`choice`]'s inverse).
pub fn choice_text(choice: ApprovalChoice) -> &'static str {
    match choice {
        ApprovalChoice::Once => "once",
        ApprovalChoice::Session => "session",
        ApprovalChoice::Always => "always",
        ApprovalChoice::Deny | ApprovalChoice::TimedOut => "deny",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Listener;

    /// A front end following some sessions, recording what it was shown.
    struct Page {
        follows: Vec<&'static str>,
        shown: Mutex<Vec<CoreEvent>>,
    }

    impl Listener for Page {
        fn deliver(&self, event: &CoreEvent) -> bool {
            let follows = self.follows.contains(&event.session_id());
            if follows {
                self.shown.lock().unwrap().push(event.clone());
            }
            follows
        }
    }

    fn bridge(follows: Vec<&'static str>) -> (Arc<CoreBridge>, Arc<Page>) {
        let events = Arc::new(EventBus::default());
        let page = Arc::new(Page {
            follows,
            shown: Mutex::default(),
        });
        events.listen(page.clone());
        let questions = Arc::new(Questions::new(events.clone()));
        let watching = Default::default();
        (
            Arc::new(CoreBridge {
                questions,
                events,
                watching,
                wakes: Default::default(),
            }),
            page,
        )
    }

    fn shown(page: &Page) -> Vec<CoreEvent> {
        std::mem::take(&mut *page.shown.lock().unwrap())
    }

    #[tokio::test]
    async fn an_approval_is_asked_and_answered() {
        let (bridge, page) = bridge(vec!["s1"]);
        let asking = {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                bridge
                    .approve_command(
                        "s1",
                        CommandApproval {
                            command: "rm -rf build".into(),
                            description: "recursive delete".into(),
                            once_only: false,
                            asker: None,
                        },
                    )
                    .await
            })
        };
        // The card goes out, and stays open for a front end that reopens the session.
        let prompt_id = loop {
            if let Some(CoreEvent::ApprovalRequested {
                prompt_id,
                command,
                choices,
                ..
            }) = shown(&page).into_iter().next()
            {
                assert_eq!(command, "rm -rf build");
                assert_eq!(choices, APPROVAL_CHOICES);
                break prompt_id;
            }
            tokio::task::yield_now().await;
        };
        assert_eq!(bridge.questions.open("s1").len(), 1);
        assert!(bridge.questions.is_waiting("s1"));
        assert!(bridge.questions.answer(&prompt_id, "session".into()));
        assert!(matches!(asking.await.unwrap(), ApprovalChoice::Session));
        assert!(matches!(
            shown(&page).as_slice(),
            [CoreEvent::Settled {
                kind: QuestionKind::Approval,
                ..
            }]
        ));
        assert!(bridge.questions.open("s1").is_empty());
        // A second answer to the same card finds nothing.
        assert!(!bridge.questions.answer(&prompt_id, "once".into()));
    }

    #[tokio::test]
    async fn manual_modes_offer_once_and_deny_only() {
        let (bridge, page) = bridge(vec!["s1"]);
        let asking = {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                bridge
                    .approve_command(
                        "s1",
                        CommandApproval {
                            command: "x".into(),
                            description: "y".into(),
                            once_only: true,
                            asker: None,
                        },
                    )
                    .await
            })
        };
        let open = loop {
            let open = bridge.questions.open("s1");
            if !open.is_empty() {
                break open;
            }
            tokio::task::yield_now().await;
        };
        let Ask::Approval { choices, .. } = &open[0].ask else {
            panic!("an approval")
        };
        assert_eq!(choices, &["once", "deny"]);
        // Stopping the turn drops the card: denied, and settled for the page.
        bridge.questions.cancel_session("s1");
        assert!(matches!(asking.await.unwrap(), ApprovalChoice::Deny));
        assert!(
            shown(&page)
                .iter()
                .any(|e| matches!(e, CoreEvent::Settled { .. }))
        );
    }

    /// CP11.25: a Stop ends the turn's questions, not those of a subagent that goes on.
    #[tokio::test]
    async fn a_stop_leaves_a_background_subagents_request_open() {
        let (bridge, _page) = bridge(vec!["s1"]);
        let ask = |background: bool| {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                let asker = Asker {
                    id: "sa".into(),
                    call: Some("d1".into()),
                    index: 0,
                    of: 1,
                    title: "g".into(),
                    background,
                };
                let request = CommandApproval {
                    command: "x".into(),
                    description: "y".into(),
                    once_only: false,
                    asker: Some(asker),
                };
                bridge.approve_command("s1", request).await
            })
        };
        let (of_turn, behind) = (ask(false), ask(true));
        while bridge.questions.open("s1").len() < 2 {
            tokio::task::yield_now().await;
        }
        bridge.questions.cancel_session("s1");
        assert_eq!(of_turn.await.unwrap(), ApprovalChoice::Deny);
        let left = bridge.questions.open("s1");
        assert_eq!(left.len(), 1);
        assert!(bridge.questions.answer(&left[0].prompt_id, "once".into()));
        assert_eq!(behind.await.unwrap(), ApprovalChoice::Once);
    }

    /// CP11.22: two subagents of one thread ask at once. Each request names its own, and an answer
    /// reaches the call it was given for, the last asked first.
    #[tokio::test]
    async fn two_subagents_requests_get_their_own_answers() {
        let (bridge, page) = bridge(vec!["s1"]);
        let ask = |index: usize| {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                let asker = Asker {
                    id: format!("sa-{index}"),
                    call: Some("d1".into()),
                    index,
                    of: 2,
                    title: "g".into(),
                    background: false,
                };
                bridge
                    .approve_command(
                        "s1",
                        CommandApproval {
                            command: format!("rm -rf b{index}"),
                            description: "recursive delete".into(),
                            once_only: false,
                            asker: Some(asker),
                        },
                    )
                    .await
            })
        };
        let (first, second) = (ask(0), ask(1));
        while bridge.questions.open("s1").len() < 2 {
            tokio::task::yield_now().await;
        }
        let mut open = bridge.questions.open("s1");
        open.sort_by_key(|q| q.asker.as_ref().unwrap().index);
        for (index, question) in open.iter().enumerate() {
            let Ask::Approval { command, .. } = &question.ask else {
                panic!("an approval")
            };
            assert_eq!(*command, format!("rm -rf b{index}"));
        }
        // What the front ends are told names them too.
        let named = shown(&page);
        assert!(named.iter().all(|event| matches!(
            event,
            CoreEvent::ApprovalRequested { command, asker: Some(asker), .. }
                if *command == format!("rm -rf b{}", asker.index)
        )));
        assert!(bridge.questions.answer(&open[1].prompt_id, "deny".into()));
        assert!(matches!(second.await.unwrap(), ApprovalChoice::Deny));
        assert!(!first.is_finished());
        assert!(bridge.questions.answer(&open[0].prompt_id, "once".into()));
        assert!(matches!(first.await.unwrap(), ApprovalChoice::Once));
        assert!(!bridge.questions.is_waiting("s1"));
    }

    /// CP12.2: one request drawn in two places, answered in both at the same moment: one answer is
    /// taken, the other finds nothing, and the card closes once.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn of_two_answers_at_the_same_moment_one_counts() {
        let (bridge, page) = bridge(vec!["s1"]);
        for _ in 0..50 {
            let asking = asked(&bridge, "rm -rf b").await;
            let id = line(&bridge)[0].1.clone();
            // It is in the line a moment before the page hears of it.
            while shown(&page).is_empty() {
                tokio::task::yield_now().await;
            }
            let start = Arc::new(std::sync::Barrier::new(2));
            let answers = ["once", "deny"].map(|answer| {
                let (bridge, id, start) = (bridge.clone(), id.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    bridge.questions.answer(&id, answer.into())
                })
            });
            let [once, deny] = answers.map(|answer| answer.join().unwrap());
            assert!(once != deny, "one of them");
            let expected = if once { ApprovalChoice::Once } else { ApprovalChoice::Deny };
            assert_eq!(asking.await.unwrap(), expected);
            let settled = shown(&page);
            assert!(matches!(settled.as_slice(), [CoreEvent::Settled { .. }]), "{settled:?}");
        }
    }

    /// CP12.2: a message instead of an answer turns down what its own subagent asks, whatever other
    /// ids come with it, and a call's later questions are not asked.
    #[tokio::test]
    async fn a_decline_closes_the_requests_of_its_own_subagent_only() {
        let (bridge, _page) = bridge(vec!["s1", "s2"]);
        let asker = |id: &str| Asker {
            id: id.into(),
            call: Some("d1".into()),
            index: 0,
            of: 2,
            title: "g".into(),
            background: false,
        };
        let approval = |session: &'static str, asker: Option<Asker>| {
            let bridge = bridge.clone();
            let request = CommandApproval {
                command: "x".into(),
                description: "y".into(),
                once_only: false,
                asker,
            };
            tokio::spawn(async move { bridge.approve_command(session, request).await })
        };
        let own = approval("s1", Some(asker("sa-0")));
        let others = [
            approval("s1", Some(asker("sa-1"))),
            approval("s1", None),
            approval("s2", Some(asker("sa-0"))),
        ];
        let question = |text: &str| athena_tools::ClarifyQuestion {
            question: text.into(),
            choices: vec![],
            multi_select: false,
        };
        let clarify = {
            let request = ClarifyRequest {
                questions: vec![question("One?"), question("Two?")],
                asker: Some(asker("sa-0")),
            };
            let bridge = bridge.clone();
            tokio::spawn(async move { bridge.clarify("s1", request).await })
        };
        let questions = &bridge.questions;
        while questions.open("s1").len() + questions.open("s2").len() < 5 {
            tokio::task::yield_now().await;
        }
        let mut ids: Vec<String> = ["s1", "s2"]
            .iter()
            .flat_map(|session| questions.open(session))
            .map(|question| question.prompt_id)
            .collect();
        ids.push("gone".into());
        questions.decline("s1", "sa-0", &ids);
        assert_eq!(own.await.unwrap(), ApprovalChoice::Deny);
        assert!(matches!(clarify.await.unwrap(), ClarifyOutcome::Cancelled));
        assert_eq!((questions.open("s1").len(), questions.open("s2").len()), (2, 1));
        assert!(others.iter().all(|other| !other.is_finished()));
        others.iter().for_each(|other| other.abort());
    }

    /// An approval `name` of `s1`, asked on a task of its own.
    async fn asked(bridge: &Arc<CoreBridge>, name: &str) -> tokio::task::JoinHandle<ApprovalChoice> {
        let request = CommandApproval {
            command: name.into(),
            description: "y".into(),
            once_only: false,
            asker: None,
        };
        let (task, before) = (bridge.clone(), bridge.questions.open("s1").len());
        let asking = tokio::spawn(async move { task.approve_command("s1", request).await });
        while bridge.questions.open("s1").len() == before {
            tokio::task::yield_now().await;
        }
        asking
    }

    /// The commands that wait, in order, and the first one's prompt id.
    fn line(bridge: &CoreBridge) -> Vec<(String, String)> {
        let open = bridge.questions.open("s1");
        open.into_iter()
            .map(|q| match q.ask {
                Ask::Approval { command, .. } => (command, q.prompt_id),
                Ask::Clarify { question, .. } => (question, q.prompt_id),
                Ask::Models { .. } => ("models".to_string(), q.prompt_id),
            })
            .collect()
    }

    fn names(bridge: &CoreBridge) -> Vec<String> {
        line(bridge).into_iter().map(|(name, _)| name).collect()
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// CP11.22: several subagents ask at once and the drawer shows one after another. A request's
    /// time runs only while it is the first, so none is refused that the user has not seen.
    #[tokio::test(start_paused = true)]
    async fn a_request_runs_out_of_time_only_while_it_is_the_first() {
        let (bridge, page) = bridge(vec!["s1", "s2"]);
        let first = asked(&bridge, "a").await;
        let second = asked(&bridge, "b").await;
        let third = asked(&bridge, "c").await;
        tokio::time::sleep(APPROVAL_TIMEOUT - SECOND).await;
        assert_eq!(names(&bridge), ["a", "b", "c"]);
        shown(&page);
        tokio::time::sleep(2 * SECOND).await;
        assert_eq!(first.await.unwrap(), ApprovalChoice::TimedOut);
        assert!(matches!(shown(&page)[..], [CoreEvent::Settled { .. }]), "its card closes");
        // The second has all of its time from here; the user answers it at the last moment.
        tokio::time::sleep(APPROVAL_TIMEOUT - 2 * SECOND).await;
        assert_eq!(names(&bridge), ["b", "c"]);
        assert!(bridge.questions.answer(&line(&bridge)[0].1, "once".into()));
        assert_eq!(second.await.unwrap(), ApprovalChoice::Once);
        tokio::time::sleep(APPROVAL_TIMEOUT - SECOND).await;
        assert_eq!(names(&bridge), ["c"]);
        tokio::time::sleep(2 * SECOND).await;
        assert_eq!(third.await.unwrap(), ApprovalChoice::TimedOut);
        assert!(!bridge.questions.is_waiting("s1"));
    }

    /// The user goes to another request first: that one's time runs, the others' stands.
    #[tokio::test(start_paused = true)]
    async fn the_request_the_user_went_to_is_the_first() {
        let (bridge, _page) = bridge(vec!["s1"]);
        let mut waiting = Vec::new();
        for name in ["a", "b", "c"] {
            waiting.push(asked(&bridge, name).await);
        }
        tokio::time::sleep(APPROVAL_TIMEOUT - SECOND).await;
        bridge.questions.bring(&line(&bridge)[2].1);
        bridge.questions.bring("gone");
        assert_eq!(names(&bridge), ["c", "a", "b"]);
        // What comes later is behind them all.
        waiting.push(asked(&bridge, "d").await);
        tokio::time::sleep(APPROVAL_TIMEOUT - SECOND).await;
        assert_eq!(names(&bridge), ["c", "a", "b", "d"], "the time \"a\" had used is given back");
        tokio::time::sleep(2 * SECOND).await;
        assert_eq!(waiting.remove(2).await.unwrap(), ApprovalChoice::TimedOut);
        assert_eq!(names(&bridge), ["a", "b", "d"]);
        tokio::time::sleep(APPROVAL_TIMEOUT - 3 * SECOND).await;
        assert_eq!(names(&bridge), ["a", "b", "d"]);
    }

    /// A question waits for as long as it takes, and an approval behind it with it.
    #[tokio::test(start_paused = true)]
    async fn an_approval_behind_a_question_keeps_its_time() {
        let (bridge, _page) = bridge(vec!["s1"]);
        let asking = {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                let question = athena_runtime::ClarifyQuestion {
                    question: "q".into(),
                    choices: vec![],
                    multi_select: false,
                };
                let request = ClarifyRequest {
                    questions: vec![question],
                    asker: None,
                };
                bridge.clarify("s1", request).await
            })
        };
        while !bridge.questions.is_waiting("s1") {
            tokio::task::yield_now().await;
        }
        let behind = asked(&bridge, "a").await;
        tokio::time::sleep(20 * APPROVAL_TIMEOUT).await;
        assert_eq!(names(&bridge), ["q", "a"]);
        assert!(bridge.questions.answer(&line(&bridge)[0].1, "yes".into()));
        assert!(matches!(asking.await.unwrap(), ClarifyOutcome::Submitted(_)));
        tokio::time::sleep(APPROVAL_TIMEOUT - SECOND).await;
        assert_eq!(names(&bridge), ["a"]);
        tokio::time::sleep(2 * SECOND).await;
        assert_eq!(behind.await.unwrap(), ApprovalChoice::TimedOut);
    }

    #[tokio::test]
    async fn a_question_its_turn_stopped_waiting_for_closes() {
        let (bridge, page) = bridge(vec!["s1"]);
        let asking = {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                bridge
                    .approve_command(
                        "s1",
                        CommandApproval {
                            command: "x".into(),
                            description: "y".into(),
                            once_only: false,
                            asker: None,
                        },
                    )
                    .await
            })
        };
        while !bridge.questions.is_waiting("s1") {
            tokio::task::yield_now().await;
        }
        // The turn's tool call is dropped (cancelled without `Core::stop`).
        asking.abort();
        assert!(asking.await.unwrap_err().is_cancelled());
        assert!(!bridge.questions.is_waiting("s1"), "no card left open");
        assert!(matches!(
            shown(&page).last(),
            Some(CoreEvent::Settled {
                kind: QuestionKind::Approval,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn a_multi_select_answer_is_split_into_choices() {
        let (bridge, _page) = bridge(vec!["s1"]);
        let asking = {
            let bridge = bridge.clone();
            tokio::spawn(async move {
                bridge
                    .clarify(
                        "s1",
                        ClarifyRequest {
                            questions: vec![athena_tools::ClarifyQuestion {
                                question: "Which?".into(),
                                choices: vec!["a".into(), "b".into()],
                                multi_select: true,
                            }],
                            asker: None,
                        },
                    )
                    .await
            })
        };
        let prompt_id = loop {
            if let Some(open) = bridge.questions.open("s1").pop() {
                break open.prompt_id;
            }
            tokio::task::yield_now().await;
        };
        assert!(bridge.questions.answer(&prompt_id, "a, b\n".into()));
        match asking.await.unwrap() {
            ClarifyOutcome::Submitted(responses) => assert!(matches!(
                responses.as_slice(),
                [ClarifyResponse::Answered(ClarifyAnswer::Choices(c))] if c == &["a", "b"]
            )),
            _ => panic!("submitted"),
        }
    }

    #[tokio::test]
    async fn nobody_to_ask_denies_and_skips() {
        let (bridge, _page) = bridge(vec![]);
        let request = CommandApproval {
            command: "x".into(),
            description: "y".into(),
            once_only: false,
            asker: None,
        };
        assert!(matches!(
            bridge.approve_command("none", request).await,
            ApprovalChoice::Deny
        ));
        let outcome = bridge
            .clarify(
                "none",
                ClarifyRequest {
                    questions: vec![athena_tools::ClarifyQuestion {
                        question: "Which?".into(),
                        choices: vec![],
                        multi_select: false,
                    }],
                    asker: None,
                },
            )
            .await;
        assert!(matches!(outcome, ClarifyOutcome::Undelivered));
        assert!(bridge.questions.open("none").is_empty());
    }

    #[test]
    fn choices_round_trip() {
        for c in [
            ApprovalChoice::Once,
            ApprovalChoice::Session,
            ApprovalChoice::Always,
            ApprovalChoice::Deny,
        ] {
            assert_eq!(choice_text(choice(Some(choice_text(c)))), choice_text(c));
        }
        assert!(matches!(choice(Some("bogus")), ApprovalChoice::Deny));
    }
}
