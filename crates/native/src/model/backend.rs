//! What the app model asks of the backend, as one small trait, and its two implementations:
//! [`CoreBackend`] over `athena_core::Core` (the real one: the user's projects and sessions) and
//! [`FixtureBackend`] (fake data in memory that records every operation, for the gallery, the
//! snapshots and the tests, and for `athena --fixture`).
//!
//! The trait is the seam the tests use to check that a rename, an archive, a delete, a move or a
//! project edit reaches the right core operation: the model only ever calls [`Backend::run`] with
//! an [`Op`], and [`CoreBackend::run`] is the one place that turns an `Op` into `Core` calls (itself
//! tested against a real core on a temporary data folder).
//!
//! Every method here blocks (store reads and writes, git probes for the automatic projects): the
//! model calls them from GPUI's background executor, never from a handler or `render`
//! (ground rule 5). `delete` and `move` are async in the core; [`CoreBackend`] runs them on the
//! core's own tokio handle with `block_on`, which is allowed from a thread that is not a tokio
//! worker, as the background executor's threads are not.
//!
//! The thread view's turn footer (CP4.2) asks for two more core operations through the same seam:
//! Retry ([`Backend::retry`]: `Core::retry_prompt`, the typed prompt sent again with the conversation cut
//! before it, `Truncate::BeforeRow`, as one step, after checking that the row still holds what the
//! thread shows) and Branch ([`Backend::branch`]: `Core::branch` through the turn's last reply).
//!
//! Editing a sent message (CP11.17) is [`Backend::edit_prompt`]: `Core::edit_prompt`, the thread cut
//! before the message, the files put back and the new text sent, as one step; or, with nothing
//! changed, what would stay as it is, to ask the user about. What went with the message is read
//! again for its editor ([`Backend::sent_attachments`]).
//!
//! The thread view (CP4.1) reads a thread's history a page at a time ([`Backend::history`]: the
//! stored messages through `athena_core::transcript::entries`, read from the store, so opening a
//! thread does not wake its session in the runtime) and, in a `--dev` build of the app only, sends
//! a prompt ([`Backend::submit`]: `Core::submit`; the composer is Phase 5).
//!
//! The message navigator (CP10.4) asks for the light index of a thread's typed messages
//! ([`Backend::user_messages`]: `Core::user_messages`, a store read) so it has a mark for every
//! message, loaded or not.
//!
//! Find in the thread (CP10.7, `Ctrl+F`) asks for every match in the whole conversation
//! ([`Backend::find_in_thread`]: `Core::find_in_thread`, a store read).
//!
//! Remove project (CP11.8) asks first what it would do ([`Backend::project_removal`]), then
//! runs as an [`Op`] (`Core::remove_project`: its threads are archived, nothing is deleted).
//! A rename or an edit of an automatic project (its id is its folder) makes it the user's.
//! Checkouts and new branches go through `Core::switch_thread_branch` and
//! `Core::create_thread_branch`, which refuse them while a thread runs in that folder.
//!
//! The Subagents tab (CP12.1) lists the thread's subagents ([`Backend::delegations`]), reads what one
//! did ([`Backend::subagent_log`]), stops it
//! ([`Backend::stop_subagent`]) and gives it a message ([`Backend::message_subagent`]).
//!
//! The composer's `/compact` ([`Backend::compact`]: `Core::compact_session`) runs the runtime's
//! compression as a turn of its own; its status lines reach the timeline as any turn's do.
//!
//! The thread header (CP4.3) asks for what it shows ([`Backend::header_info`]: the thread's folder,
//! model and the git state of the folder) and for the file a save dialog writes
//! ([`Backend::export`]: `athena_core::export::document` over the stored messages).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use athena_core::{
    BranchError, BranchPoint, BranchRequest, Core, CoreEvent, EditEffects, Edited, RetryShown,
    SubmitError, SubmitTurn,
    archive::Filter,
    delegation::{BackgroundChild, KillOutcome, Messaged, ProcessSnapshot, SubagentLog},
    projects::{self, NodeKind, ProjectEdit, ProjectRemoval, TreeRow},
    workspace::MoveError,
};
use athena_llm::conversation::message::{Message, MessageContent};
use athena_runtime::ProviderConfig;
use athena_store::Project;
use tokio::sync::mpsc;

use crate::settings::{
    SettingsApi,
    editor::{Editor, EditorChoice},
};
use crate::sidebar::data::{
    IconChoice, NO_PROJECT, NO_PROJECT_LABEL, Op, ProjectItem, ProjectKind, Snapshot, ThreadItem,
};
use crate::panel::{
    backend as panel_backend,
    data::{DiffData, DiffList, DiffRequest, Entry, Scope, Status},
    folders::Place,
    fs::{Copied, FileRead, IndexSummary, Listing, Refused},
};
use crate::thread::composer::ask::{Answer, Choice};
use crate::thread::composer::attach::{self, Prepared, Refusal};
use crate::thread::composer::data::{
    AgentChoice, Controls, Mode, ModelChoices, ModelEntry, Pick, Picks, QueueOp, QueuedItem, Resent,
    SendRequest, Sent, SentMessage,
};
use crate::thread::composer::mention::{CommandOrigin, CommandSpec, Suggestion};
use crate::thread::data::{
    Attachment, FileChip, HistoryItem, HistoryPage, items_from_entries, items_of, page,
};
use athena_core::git::{Branches, DeleteError};
use athena_core::python_env::api::{PythonMenu, PythonResolved, PythonRow};
use athena_core::python_env::{Scope as PythonScope, Toolchain};
use athena_core::wake::Rest;

use crate::thread::header_data::{
    DraftPlace, Exported, GitState, GitSummary, HeaderInfo, ThreadAgent,
};
use crate::thread::recording::{REPLAY_STEP, Recording};
use super::replay::{Pace, Player, Prompt};

/// The sidebar's view of the backend. Methods block; see the module docs.
pub trait Backend: Send + Sync + 'static {
    /// The projects and the (unarchived) threads now.
    fn snapshot(&self) -> Result<Snapshot, String>;
    /// Does one edit; the message is what the user sees if it fails.
    fn run(&self, op: &Op) -> Result<(), String>;
    /// What removing project `id` would do (the threads it archives) and why it has to wait
    /// (CP11.8, `Core::project_removal`). Store reads: blocking.
    fn project_removal(&self, _id: &str) -> Result<ProjectRemoval, String> {
        Err("Removing a project is not available here.".to_string())
    }
    /// Every core event from now on (`None`: a backend with no live events).
    fn events(&self) -> Option<mpsc::UnboundedReceiver<CoreEvent>> {
        None
    }
    /// A page of a thread's history: at most `limit` items ending before item `before` (the
    /// newest when `None`).
    fn history(
        &self,
        _session: &str,
        _before: Option<usize>,
        _limit: usize,
    ) -> Result<HistoryPage, String> {
        Ok(HistoryPage::default())
    }
    /// The messages the user typed in a thread, oldest first, as a light index (stored row, first
    /// words, time): the message navigator's marks for the whole thread (CP10.4,
    /// `Core::user_messages`). A store read: blocking.
    fn user_messages(
        &self,
        _session: &str,
    ) -> Result<Vec<athena_core::transcript::UserMessage>, String> {
        Ok(Vec::new())
    }
    /// The thread's `delegate_task` calls with their results, oldest first, whether or not their
    /// pages are loaded (CP12.1, `Core::delegations`). A store read: blocking.
    fn delegations(&self, _session: &str) -> Result<Vec<HistoryItem>, String> {
        Ok(Vec::new())
    }
    /// The skills whose text the model of a thread has, with how each came in (CP11.12,
    /// `Core::loaded_skills`). A store read and a pass over the messages: blocking.
    fn loaded_skills(
        &self,
        _session: &str,
    ) -> Result<Vec<athena_core::loaded::ThreadSkill>, String> {
        Ok(Vec::new())
    }
    /// The thread's to-do list as the model last wrote it (CP12.12, `Core::todos`). A store read
    /// and a pass over the messages: blocking.
    fn todos(&self, _session: &str) -> Result<Vec<athena_tools::TodoItem>, String> {
        Ok(Vec::new())
    }
    /// Every match of `query` in a thread's whole conversation, loaded or not (find in the
    /// thread, CP10.7, `Core::find_in_thread`: typed messages and replies, not reasoning or tool
    /// calls). A store read and a pass over the text: blocking.
    fn find_in_thread(
        &self,
        _session: &str,
        _query: &str,
        _case_sensitive: bool,
    ) -> Result<athena_core::find::Found, String> {
        Ok(athena_core::find::Found::default())
    }
    /// The threads in which something with the words of `query` was said, with the line found
    /// (the command palette's "In threads", CP12.13, `Core::search_threads`). The store's index
    /// and the found threads' messages: blocking.
    fn search_threads(
        &self,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<athena_core::find::ThreadMatch>, String> {
        Ok(Vec::new())
    }
    /// Sends a prompt in a thread (the dev-only input until Phase 5's composer). The turn's
    /// events arrive through [`Backend::events`].
    fn submit(&self, _session: &str, _text: &str) -> Result<(), String> {
        Err("Sending a prompt is not available here.".to_string())
    }
    /// Retry: drops the turn whose typed prompt is stored row `user_row` and everything after it,
    /// then sends that prompt again. The new turn's events arrive through [`Backend::events`].
    /// `shown`: what the thread shows at that row; a stored row that no longer holds it (the
    /// thread was compacted or changed elsewhere since it was read) is refused.
    fn retry(
        &self,
        _session: &str,
        _user_row: usize,
        _shown: RetryShown<'_>,
    ) -> Result<(), String> {
        Err("Retry is not available here.".to_string())
    }
    /// Sends the message `sent` again as `request` (CP11.17): the thread is cut before it and the
    /// files the agent changed since are put back, or, with nothing changed, the answer says what
    /// would stay as it is. `agreed`: what the user was asked about and said yes to. A refusal
    /// changes nothing. The new turn's events arrive through [`Backend::events`].
    fn edit_prompt(
        &self,
        _sent: &SentMessage,
        _request: &SendRequest,
        _agreed: Option<&EditEffects>,
    ) -> Result<Resent, String> {
        Err("Editing a message is not available here.".to_string())
    }
    /// The images and files that went with the message `sent`, ready to go with it again, each
    /// or why it can't (its file is gone). Reads the store and decodes images: it blocks.
    fn sent_attachments(
        &self,
        _sent: &SentMessage,
    ) -> Result<Vec<Result<Prepared, Refusal>>, String> {
        Ok(Vec::new())
    }
    /// Branch from here: a new thread with the conversation through stored row `through_row`;
    /// the new thread's id.
    fn branch(&self, _session: &str, _through_row: usize) -> Result<String, String> {
        Err("Branching is not available here.".to_string())
    }
    /// What the thread header shows about a thread: its folder, model and the git state of the
    /// folder. Runs `git`, so it blocks.
    fn header_info(&self, _session: &str) -> Result<HeaderInfo, String> {
        Err("Thread details are not available here.".to_string())
    }
    /// The first stage of [`Backend::header_info`] (CP10.8): what the stored record says, at once,
    /// with the git state left [`GitState::Pending`] (the thread details show the folder, model and
    /// editor rows from it while git is read). The default is the whole of `header_info`, whose
    /// git state is then already there.
    fn header_record(&self, session: &str) -> Result<HeaderInfo, String> {
        self.header_info(session)
    }
    /// The second stage (CP10.8): the git state of `cwd`, which runs `git` and is slow. Asked only
    /// after a [`Backend::header_record`] that left it pending. Blocks.
    fn header_git(&self, _cwd: &str) -> GitState {
        GitState::NoRepo
    }
    /// Opens the thread's folder in `editor` (else the user's choice, Settings ▸ General); the
    /// name of what opened it ("Zed"). The thread details' "Open in" row (CP8.2). Starts a
    /// program: blocking.
    fn open_folder(&self, _session: &str, _editor: Option<Editor>) -> Result<String, String> {
        Err("Opening the folder is not available here.".to_string())
    }
    /// The editors installed on this machine, in the order Automatic picks them
    /// (`athena_core::editors`, kept for the session); with `refresh`, looked for again. File
    /// checks: blocking. The details card names the one it opens (CP8.2.5), its menu and Settings
    /// list them.
    fn editors(&self, _refresh: bool) -> Vec<EditorChoice> {
        Vec::new()
    }
    /// The editors already found, without looking (`None` when nobody has looked yet this
    /// session): what the model shows at once when it attaches the backend.
    fn editors_known(&self) -> Option<Vec<EditorChoice>> {
        Some(Vec::new())
    }
    /// The local and remote branches of the thread's repository, for the details card's branch
    /// selector (CP11.3, `athena_core::git::branches`). Runs `git`: blocking.
    fn branches(&self, _session: &str) -> Result<Branches, String> {
        Err("Branches are not available here.".to_string())
    }
    /// Checks a branch out in the thread's folder (`athena_core::git::switch_branch`). Refused
    /// while a turn runs in the thread. Blocking.
    fn switch_branch(&self, _session: &str, _name: &str, _remote: bool) -> Result<(), String> {
        Err("Switching branches is not available here.".to_string())
    }
    /// Makes a branch and checks it out, from `HEAD` or from the branch `base`
    /// (`athena_core::git::create_branch`). Refused while a turn runs in the thread. Blocking.
    fn create_branch(
        &self,
        _session: &str,
        _name: &str,
        _base: Option<&str>,
    ) -> Result<(), String> {
        Err("Creating a branch is not available here.".to_string())
    }
    /// Deletes a local branch (`athena_core::git::delete_branch`). Blocking.
    fn delete_branch(&self, _session: &str, _name: &str, _force: bool) -> Result<(), DeleteError> {
        Err(DeleteError::Failed(
            "Deleting a branch is not available here.".to_string(),
        ))
    }
    /// The new-thread screen's folder and its git state (CP12.10): the project's primary folder,
    /// where its first message will run. Runs `git`: blocking.
    fn draft_place(&self, _project: &str) -> DraftPlace {
        DraftPlace::default()
    }
    /// [`Backend::branches`] and its kin for the folder of a project whose thread does not exist
    /// yet. A switch or a create is refused while a thread runs in that folder. All blocking.
    fn project_branches(&self, _project: &str) -> Result<Branches, String> {
        Err("Branches are not available here.".to_string())
    }
    fn switch_project_branch(
        &self,
        _project: &str,
        _name: &str,
        _remote: bool,
    ) -> Result<(), String> {
        Err("Switching branches is not available here.".to_string())
    }
    fn create_project_branch(
        &self,
        _project: &str,
        _name: &str,
        _base: Option<&str>,
    ) -> Result<(), String> {
        Err("Creating a branch is not available here.".to_string())
    }
    fn delete_project_branch(
        &self,
        _project: &str,
        _name: &str,
        _force: bool,
    ) -> Result<(), DeleteError> {
        Err(DeleteError::Failed(
            "Deleting a branch is not available here.".to_string(),
        ))
    }
    /// Opens that folder in `editor`, as [`Backend::open_folder`]. Starts a program: blocking.
    fn open_draft_folder(&self, _project: &str, _editor: Option<Editor>) -> Result<String, String> {
        Err("Opening the folder is not available here.".to_string())
    }
    /// The thread details' Python row (CP11.4, `athena_core::python_env`): whether it shows, the
    /// chosen environment (the default is picked and kept the first time), and the agent shell's
    /// activation failure. Blocking (the search runs when nothing is chosen yet).
    fn python_row(&self, _session: &str) -> Result<PythonRow, String> {
        Ok(PythonRow::default())
    }
    /// The Python menu's lists: the added environments with their scope, then the ones found.
    /// Blocking (the search).
    fn python_menu(&self, _session: &str) -> Result<PythonMenu, String> {
        Err("Python environments are not available here.".to_string())
    }
    /// The user's pick of the thread's Python environment (`None`: the pick is forgotten); the
    /// agent's shell activates it before its next command. Blocking.
    fn python_choose(&self, _session: &str, _toolchain: Option<&Toolchain>) -> Result<(), String> {
        Err("Python environments are not available here.".to_string())
    }
    /// Resolves a path the user gave in "Add Virtual Environment" (files only; nothing runs).
    fn python_resolve(&self, _session: &str, _path: &str) -> Result<PythonResolved, String> {
        Err("Python environments are not available here.".to_string())
    }
    /// Adds a resolved environment with a name and a scope (not picked; one for this project is
    /// active where nothing is picked).
    fn python_add(
        &self,
        _session: &str,
        _toolchain: Toolchain,
        _name: &str,
        _scope: PythonScope,
    ) -> Result<Toolchain, String> {
        Err("Python environments are not available here.".to_string())
    }
    /// Removes an added environment (the menu's trash button).
    fn python_remove(
        &self,
        _session: &str,
        _toolchain: &Toolchain,
        _scope: PythonScope,
    ) -> Result<(), String> {
        Err("Python environments are not available here.".to_string())
    }
    /// Pushes the thread's branch to the upstream it already has (that branch only, never forced,
    /// no tags; see `athena_core::git_review::push_upstream`); what happened, or why it failed. The thread details' "Push" row (CP8.2). Talks to the network:
    /// blocking, and slow.
    fn git_push(&self, _session: &str) -> Result<String, String> {
        Err("Pushing is not available here.".to_string())
    }
    /// The thread as a file's content (Markdown or HTML), for the save dialog.
    fn export(
        &self,
        _session: &str,
        _format: athena_core::export::Format,
    ) -> Result<Exported, String> {
        Err("Exporting is not available here.".to_string())
    }
    /// Whether a turn of this thread is running now (a thread opened during one shows it).
    /// Reads the core's session state only; cheap.
    fn is_running(&self, _session: &str) -> bool {
        false
    }
    /// What the composer's footer shows about a thread: its model, effort and mode, the queue
    /// behind a running turn and how full the context is. Reads the store and the core's
    /// session state, so it blocks.
    fn controls(&self, _session: &str) -> Result<Controls, String> {
        Err("Thread controls are not available here.".to_string())
    }
    /// The same for a new thread: Settings' default model, effort and mode.
    fn draft_controls(&self) -> Result<Controls, String> {
        Err("Thread controls are not available here.".to_string())
    }
    /// The models the configured endpoints list (`session`'s current one is marked by the caller).
    /// Asks the endpoints over the network, so it can be slow.
    fn model_choices(&self, _session: Option<&str>) -> Result<ModelChoices, String> {
        Err("The model list is not available here.".to_string())
    }
    /// A new, empty thread in `project`'s folder (a model `(provider, model)` for it, else
    /// Settings' default); the new thread's id. Nothing is sent.
    fn create_thread(
        &self,
        _project: &str,
        _model: Option<(String, String)>,
    ) -> Result<String, String> {
        Err("Creating a thread is not available here.".to_string())
    }
    /// The agents a new thread of `project` can have (CP11.26), read from their files now.
    fn agent_choices(&self, _project: &str) -> Result<Vec<AgentChoice>, String> {
        Ok(Vec::new())
    }
    /// [`Backend::create_thread`] for a thread with the agent `agent`.
    fn create_agent_thread(
        &self,
        _project: &str,
        _model: Option<(String, String)>,
        _agent: &str,
    ) -> Result<String, String> {
        Err("Creating a thread is not available here.".to_string())
    }
    /// Sends the composer's text in a thread: `picks` (effort, mode of a new thread) are applied
    /// first; then the prompt starts a turn, waits behind the running one, or is steered into it.
    /// The turn's events arrive through [`Backend::events`].
    fn send(&self, _session: &str, _request: &SendRequest, _picks: &Picks) -> Result<Sent, String> {
        Err("Sending a prompt is not available here.".to_string())
    }
    /// Stops the thread's running turn.
    fn stop(&self, _session: &str) -> Result<(), String> {
        Err("Stopping is not available here.".to_string())
    }
    /// The failed request the thread's running turn is trying again, for a thread opened
    /// meanwhile (CP11.14, `Core::retrying`; afterwards `CoreEvent::Retry` tells). Cheap.
    fn retrying(&self, _session: &str) -> Option<athena_core::RetryEvent> {
        None
    }
    /// Retry now: ends the wait before the next try (CP11.14, `Core::retry_now`); nothing
    /// happens when the turn waits no more.
    fn retry_now(&self, _session: &str) {}
    /// What the subagent of task `index` of the `delegate_task` call `call` did (CP11.21,
    /// `Core::subagent_log`): as it is now while it runs, else as it was kept. `None` for a call
    /// from before the logs were kept.
    fn subagent_log(&self, _session: &str, _call: &str, _index: usize) -> Option<SubagentLog> {
        None
    }
    /// The thread's background commands, oldest first (CP11.24, `Core::background_processes`):
    /// the running ones, the ones that ended, and what is kept of those of earlier runs.
    fn background_processes(&self, _session: &str) -> Vec<ProcessSnapshot> {
        Vec::new()
    }
    /// The thread's subagents that run in the background now, oldest first (CP11.25,
    /// `Core::background_subagents`).
    fn background_subagents(&self, _session: &str) -> Vec<BackgroundChild> {
        Vec::new()
    }
    /// How the thread's background work stands while no turn runs in it (CP12.5,
    /// `Core::background_rest`).
    fn background_rest(&self, _session: &str) -> Rest {
        Rest::default()
    }
    /// Stops a background command of the thread (`Core::kill_process`); whether it has ended
    /// (`false` also when the thread does not have it).
    fn kill_process(&self, _session: &str, _id: &str) -> bool {
        false
    }
    /// Stops a running subagent, its parent's turn goes on; whether it was running.
    fn stop_subagent(&self, _session: &str, _id: &str) -> bool {
        false
    }
    /// A message for the subagent of task `index` of the call `call` (`Core::message_subagent`).
    /// One that runs reads it after its next tool results, and it declines those of the subagent's
    /// requests that are in `declines` (prompt ids), which it answers in their place (CP12.2). One
    /// that has ended goes on with it in the background (CP12.3). Else the reason. Blocking.
    fn message_subagent(
        &self,
        _session: &str,
        _call: &str,
        _index: usize,
        _text: &str,
        _declines: &[String],
    ) -> Messaged {
        Messaged::Refused("Subagents are not available here.".to_string())
    }
    /// The thread's subagents that went on after they had ended, by call and place in it
    /// (`Core::subagents_gone_on`): what became of them is in their logs only. Blocking.
    fn subagents_gone_on(&self, _session: &str) -> Vec<(String, usize)> {
        Vec::new()
    }
    /// `/compact [focus]`: summarizes the thread's conversation now, to free up context
    /// (`Core::compact_session`). It runs as a turn of its own: its events (the `compacting` and
    /// `compacted` status lines, its end) arrive through [`Backend::events`]. Refused while a turn
    /// runs in the thread.
    fn compact(&self, _session: &str, _focus: &str) -> Result<(), String> {
        Err("Compacting is not available here.".to_string())
    }
    /// The `@` menu's entries for `word` (`@src/ma`): the core's path completion in the folder of
    /// the thread (or, on the new-thread screen, of the project). Walks folders: it blocks.
    fn complete_path(
        &self,
        _scope: &CompletionScope,
        _word: &str,
    ) -> Result<Vec<Suggestion>, String> {
        Ok(Vec::new())
    }
    /// What is checked out in the thread's folder (a scratch folder has
    /// nothing to say), or the project's. `None` outside a repository. Runs `git`: it blocks.
    fn checkout(&self, _scope: &CompletionScope) -> Option<athena_core::git::Checkout> {
        None
    }
    /// The `/` menu's entries the core lists (the coding commands, the skills and bundles). Reads
    /// the skills' folders: it blocks.
    fn commands(&self) -> Result<Vec<CommandSpec>, String> {
        Ok(Vec::new())
    }
    /// Runs `/name argument` through the core (`Core::run_command`); `session` is the thread the
    /// composer is in (`None` on the new-thread screen), `skills` the skills that are chips in the
    /// argument (loaded into the prompt a command sends).
    fn run_command(
        &self,
        _session: Option<&str>,
        _name: &str,
        _argument: &str,
        _skills: &[String],
    ) -> Result<CommandAnswer, String> {
        Err("Commands are not available here.".to_string())
    }
    /// The prompt for `text`, a message with `skills` as chips in it: each is loaded under it
    /// (`Core::skill_prompt`). Reads the skills' files: it blocks.
    fn skill_prompt(&self, _text: &str, _skills: &[String]) -> Result<String, String> {
        Err("Skills are not available here.".to_string())
    }
    /// The text behind the chip of the skill `name`, named in the thread `session` (whose
    /// repository's skills count too; `Core::skill_document`). Reads its file: it blocks.
    fn skill_document(
        &self,
        _session: Option<&str>,
        _name: &str,
    ) -> Result<athena_core::skills::SkillDocument, String> {
        Err("Skills are not available here.".to_string())
    }
    /// Reads what an attachment holds before it is shown in the strip: its size and kind, the
    /// thumbnail of an image. The limits are the core's. Reads files and decodes images: it blocks.
    fn prepare_attachment(&self, source: &AttachmentSource) -> Result<Prepared, Refusal> {
        let limits = self.attach_limits();
        match source {
            AttachmentSource::Path(path) => attach::prepare_path(path, &limits),
            AttachmentSource::Bytes { data, name } => {
                attach::prepare_bytes(data.to_vec(), name, &limits)
            }
        }
    }
    /// The largest attachments taken.
    fn attach_limits(&self) -> attach::Limits {
        attach::Limits::default()
    }
    /// The copies sends are making, by thread (a send outlives the composer that started it).
    fn running_copies(&self) -> Option<&crate::thread::composer::data::RunningCopies> {
        None
    }
    /// Takes a queued prompt out, runs it now inside the turn, or replaces its text.
    fn queue_op(&self, _session: &str, _op: &QueueOp) -> Result<(), String> {
        Err("The queue is not available here.".to_string())
    }
    /// A footer pick for a stored thread (the model applies from the next turn, as the core
    /// defers it while a turn runs).
    fn pick(&self, _session: &str, _pick: &Pick) -> Result<(), String> {
        Err("Changing this is not available here.".to_string())
    }
    /// Makes `provider`'s `model` the default for new threads (a pick on the new-thread screen).
    fn set_default_model(&self, _provider: &str, _model: &str) -> Result<(), String> {
        Err("Changing the default model is not available here.".to_string())
    }
    /// The user's answer to an approval or a clarify question (`Core::answer_approval` /
    /// `Core::answer_clarify`). `Ok(false)`: the question is no longer open (answered elsewhere,
    /// settled), which is not an error: asking twice is harmless. `Settled` follows on the events.
    fn answer(&self, _prompt_id: &str, _answer: &Answer) -> Result<bool, String> {
        Err("Answering is not available here.".to_string())
    }
    /// The user went to this request before the others of its thread (`Core::bring_question`).
    fn bring_ask(&self, _prompt_id: &str) {}
    /// The right panel's diff: a Git-style patch of every changed file of `request.scope` in the
    /// request's folder (CP6.1). Runs `git`, so it blocks.
    fn diff(&self, _request: &DiffRequest) -> Result<DiffData, String> {
        Err("The diff is not available here.".to_string())
    }
    /// The changed files of `request.scope` with their counts, without their hunks: what the diff
    /// tab shows first (CP8.8). The default reads the whole patch ([`Self::diff`]) and keeps its
    /// sections, so opening a file reads nothing more. Blocks.
    fn diff_list(&self, request: &DiffRequest) -> Result<DiffList, String> {
        self.diff(request).map(DiffList::from_data)
    }
    /// The hunks of `files` (entries of the list `list` answered), as one patch: what the diff tab
    /// reads when files are opened. Blocks.
    fn diff_files(
        &self,
        _request: &DiffRequest,
        _list: &DiffList,
        _files: &[Entry],
    ) -> Result<String, String> {
        Err("The diff is not available here.".to_string())
    }
    /// Puts one changed file back (what [`DiffData::revert`] said the scope allows). `seen` is
    /// the file's blob id as the shown diff named it: the revert is refused when the file is no
    /// longer what the user saw (it changed after the diff was read). Blocks.
    fn revert_file(
        &self,
        _request: &DiffRequest,
        _path: &str,
        _seen: Option<&str>,
    ) -> Result<(), String> {
        Err("Reverting is not available here.".to_string())
    }
    /// What a turn that is starting is compared with when it ends: the working tree as it is now
    /// (`panel::backend::turn_base`). `None` outside a repository.
    fn turn_base(&self, _session: &str) -> Option<String> {
        None
    }
    /// Opens a changed file (a path as the diff of `folder` names it; `None`: the agent's folder)
    /// in the user's editor at `line`; the name of what opened it ("Zed", "VS Code", "the default
    /// app").
    fn open_in_editor(
        &self,
        _session: &str,
        _folder: Option<&str>,
        _path: &str,
        _line: Option<u32>,
    ) -> Result<String, String> {
        Err("Opening a file is not available here.".to_string())
    }
    /// Which of thread `session`'s folders holds the file the absolute `path` names, asked of the
    /// disk (a link may spell a folder as a junction's target does); `None`: none. Blocks.
    fn project_folder_of(&self, _session: &str, _path: &str) -> Option<String> {
        None
    }
    /// The Files tab: the entries of folder `dir` of the shown folder (empty for the folder
    /// itself); `inherit_ignored`: `dir` is itself ignored by git (CP6.2). Reads the disk, so it
    /// blocks.
    ///
    /// Each `project_*` call says which folder it is about ([`Place`], CP11.15): one of the
    /// folders of the thread's project or the thread's own, and no other.
    fn project_list(
        &self,
        _at: &Place,
        _dir: &str,
        _inherit_ignored: bool,
    ) -> Result<Listing, Refused> {
        Err(Refused::Unreadable(
            "The file tree is not available here.".to_string(),
        ))
    }
    /// The changed files of the shown folder by their path in the tree, for its marks (CP12.13,
    /// `panel::backend::tree_changes`). Runs `git`: blocking.
    fn tree_changes(&self, _at: &Place) -> HashMap<String, Status> {
        HashMap::new()
    }
    /// The Files tab: reads the file `path` names (relative to the shown folder, absolute or a
    /// `file:` link), or says why it is not shown. Blocks.
    fn project_read(&self, _at: &Place, _path: &str) -> Result<FileRead, Refused> {
        Err(Refused::Unreadable(
            "The file view is not available here.".to_string(),
        ))
    }
    /// The file view's "Copy contents": the whole file as text, or why not (too large, not text,
    /// refused). Blocks.
    fn project_copy(&self, _at: &Place, _path: &str) -> Result<Copied, String> {
        Err("Copying a file is not available here.".to_string())
    }
    /// The finder's index: every file of the shown folder that git does not ignore, in
    /// batches handed to `emit` (it returns `false` to stop). Blocks until the walk ends.
    fn project_index(
        &self,
        _at: &Place,
        _emit: &mut dyn FnMut(Vec<String>) -> bool,
    ) -> Result<IndexSummary, Refused> {
        Err(Refused::Unreadable(
            "The file finder is not available here.".to_string(),
        ))
    }
    /// Opens a file of the shown folder in the user's editor at `line` (as
    /// [`Backend::open_in_editor`], with the Files tab's path rules); the name of what opened it.
    fn project_open(
        &self,
        _at: &Place,
        _path: &str,
        _line: Option<u32>,
    ) -> Result<String, String> {
        Err("Opening a file is not available here.".to_string())
    }
    /// The Files tab's right-click menu (CP10.11): the absolute path of `path` (relative to the
    /// shown folder), for "Copy path". Same rules as the view.
    fn project_abs(&self, _at: &Place, _path: &str) -> Result<String, String> {
        Err("Copying a path is not available here.".to_string())
    }
    /// "Reveal in File Explorer": shows `path` selected in its folder (a folder opens).
    fn project_reveal(&self, _at: &Place, _path: &str) -> Result<(), String> {
        Err("Opening Explorer is not available here.".to_string())
    }
    /// "Open in default app": what Windows does with `path`, a file or folder of the shown
    /// folder. Blocks.
    fn project_open_default(&self, _at: &Place, _path: &str) -> Result<(), String> {
        Err("Opening files is not available here.".to_string())
    }
    /// A new empty file, or a folder, `name` in the folder `dir` of the shown folder; its path
    /// (`athena_core::file_ops`). Blocks.
    fn project_new(
        &self,
        _at: &Place,
        _dir: &str,
        _name: &str,
        _folder: bool,
    ) -> Result<String, String> {
        Err("Writing files is not available here.".to_string())
    }
    /// Renames `path` to `name` in the same folder; its new path. Blocks.
    fn project_rename(&self, _at: &Place, _path: &str, _name: &str) -> Result<String, String> {
        Err("Writing files is not available here.".to_string())
    }
    /// Pastes `items` into the folder `dest`: copied, or moved when `cut`; the new paths. Blocks.
    fn project_paste(
        &self,
        _at: &Place,
        _items: &[String],
        _dest: &str,
        _cut: bool,
    ) -> Result<Vec<String>, String> {
        Err("Writing files is not available here.".to_string())
    }
    /// A copy of `path` beside it; its path. Blocks.
    fn project_duplicate(&self, _at: &Place, _path: &str) -> Result<String, String> {
        Err("Writing files is not available here.".to_string())
    }
    /// Moves `path` to the Recycle Bin. Blocks.
    fn project_delete(&self, _at: &Place, _path: &str) -> Result<(), String> {
        Err("Writing files is not available here.".to_string())
    }
    /// The editor "open in editor" starts from now on (Settings ▸ General, CP7.1; the model calls
    /// it when the backend is attached and whenever the user picks another).
    fn set_editor(&self, _editor: Editor) {}
    /// What the settings screens read and write (`settings::api`): the core's typed settings
    /// operations. `None` where there are none.
    fn settings(&self) -> Option<Arc<dyn SettingsApi>> {
        None
    }
}

/// Where the `@` menu looks for files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompletionScope {
    /// The folder of this thread.
    Thread(String),
    /// The folder of this project (a new thread's).
    Project(String),
}

/// Something to attach, as the user gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentSource {
    /// A file (dropped, picked, or pasted from Explorer).
    Path(PathBuf),
    /// An image from the clipboard.
    Bytes { data: Arc<Vec<u8>>, name: String },
}

/// What running a command answered (`athena_core::commands::CommandOutcome`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandAnswer {
    /// Text for the timeline; nothing is sent to the model.
    Output(String),
    /// A prompt to send as a normal turn, shown as `display`.
    Send { message: String, display: String },
    /// A skill or bundle loaded: `message` is the prompt, `display` what the timeline shows.
    Skill { message: String, display: String },
    /// Not a command of the core's: the text is an ordinary prompt.
    NotACommand,
}

/// What [`CoreBackend::send`] wrote for a prompt's attachments: the images' paths (under the data
/// folder's `images`), the `@file:` references of the files copied into the thread's
/// `.athena/attachments`, and every file written, removed again when the prompt is not sent.
#[derive(Debug, Default)]
struct SavedAttachments {
    images: Vec<String>,
    references: Vec<String>,
    written: Vec<PathBuf>,
}

impl SavedAttachments {
    /// `text` with the lines that name the files under it.
    fn named_in(&self, text: &str) -> String {
        if self.references.is_empty() {
            text.to_string()
        } else {
            format!("{text}\n\n{}", self.references.join("\n"))
        }
    }

    /// Removes what was written (a prompt the core did not take leaves no copies behind).
    fn discard(&self) {
        for path in &self.written {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// What a turn started by the native app asks of its front end: the session's provider (the
/// `--dev-provider` one when given), the options every turn runs with, computed when the turn
/// starts (so an effort picked since applies), and, between a turn and the next queued prompt,
/// the model picked while the turn ran (the core defers such a pick; the Tauri page does this in
/// its own hooks, `gateway/turn.rs`). No title model: a new thread gets the core's provisional
/// title from its first message.
pub struct NativeHooks {
    core: Arc<Core>,
    dev_provider: Option<ProviderConfig>,
    picked: PickedRoutes,
    bases: TurnBases,
}

/// The working tree each session's latest turn started from (`panel::backend::base_of`), taken
/// in [`NativeHooks`]' `starting`, before the turn's first tool can run (read after
/// `TurnStarted`, it raced with the turn's first edit); `None` inside: not a repository. Read by
/// `Backend::turn_base` (CP8.4, finding 30).
type TurnBases = Arc<Mutex<HashMap<String, Option<String>>>>;

/// What the fixture's archive or removal took: the project with its place, and the threads.
type Taken = (Option<(usize, crate::sidebar::data::ProjectItem)>, Vec<crate::sidebar::data::ThreadItem>);

/// The model each session was given while a turn ran, until [`NativeHooks::between_turns`] has
/// applied it: the composer's footer reads it, so a read between the core taking the deferred pick
/// and storing it (the core publishes `Idle` before it applies the pick, with no event after)
/// still shows the picked model, without a timed second read.
type PickedRoutes = Arc<Mutex<HashMap<String, (String, String)>>>;

impl athena_core::TurnHooks for NativeHooks {
    fn settings(&self, record: &athena_store::SessionRecord) -> athena_core::TurnSettings {
        let provider = self.dev_provider.clone().or_else(|| {
            athena_core::providers::Settings::load(self.core.data_dir())
                .provider(&record.provider)
                .map(|p| p.runtime())
        });
        athena_core::TurnSettings {
            provider,
            titles_configured: false,
            title_model: None,
        }
    }

    fn options(&self, session_id: &str) -> athena_runtime::TurnOptions {
        athena_runtime::TurnOptions {
            // The composer's drawer shows the panel (CP11.23).
            asks_child_models: true,
            background_subagents: true,
            ..self.core.turn_options(session_id)
        }
    }

    fn starting(&self, record: &athena_store::SessionRecord) {
        let base = panel_backend::base_of(std::path::Path::new(&record.cwd));
        self.bases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(record.id.clone(), base);
    }

    fn between_turns(&self, session_id: &str) {
        // One step with a pick being made (`CoreBackend::pick` holds the lock across its switch).
        let mut picked = self.picked.lock().unwrap_or_else(|e| e.into_inner());
        self.core.apply_pending_route(session_id);
        // Stored now (or dropped by a failed move): the record says what the next turn runs on.
        picked.remove(session_id);
    }
}

/// The git state of a folder, for the header: not on disk, not in a repository, or the repository's
/// branch and changes, the changes also sorted by the kind of file (the details card's "Changes"
/// tooltip). The lines are counted by the call the diff panel makes for its working tree, so the
/// header, the card and the panel say one number. A few `git` processes and a read of every new
/// file: blocking.
pub fn git_state(cwd: &str) -> GitState {
    let folder = std::path::Path::new(cwd.trim());
    if cwd.trim().is_empty() || !folder.is_dir() {
        return GitState::NoFolder;
    }
    match athena_core::git::repo_status(folder) {
        Some(status) => {
            let mut summary = GitSummary::from_status(&status);
            if !status.files.is_empty() {
                match athena_core::git_review::review_stats(folder, "uncommitted", None, &|_| true) {
                    Ok(Some(stats)) => summary.count(&stats),
                    Ok(None) => {}
                    Err(why) => tracing::warn!("the changes in {cwd} were not counted: {why}"),
                }
            }
            GitState::Repo(summary)
        }
        None => GitState::NoRepo,
    }
}

/// The composer's name for one of the runtime's modes.
pub fn mode_of_runtime(mode: athena_tools::ApprovalMode) -> Mode {
    use athena_tools::ApprovalMode as A;
    match mode {
        A::Manual => Mode::Manual,
        A::AcceptEdits => Mode::AcceptEdits,
        A::Auto => Mode::Auto,
        A::Plan => Mode::Plan,
        A::Yolo => Mode::Yolo,
    }
}

/// The runtime's name for a mode.
pub fn approval_mode(mode: Mode) -> athena_tools::ApprovalMode {
    use athena_tools::ApprovalMode as A;
    match mode {
        Mode::Manual => A::Manual,
        Mode::AcceptEdits => A::AcceptEdits,
        Mode::Auto => A::Auto,
        Mode::Plan => A::Plan,
        Mode::Yolo => A::Yolo,
    }
}

/// The images attached to a stored message, decoded (an image whose data does not decode is
/// left out: a thumbnail of nothing helps no one).
pub fn images_of(message: Option<&Message>) -> Vec<Attachment> {
    use base64::Engine as _;
    let Some(message) = message else {
        return Vec::new();
    };
    message
        .content
        .iter()
        .filter_map(|content| match content {
            MessageContent::Image(image) => base64::engine::general_purpose::STANDARD
                .decode(image.data.as_bytes())
                .ok()
                .map(|bytes| (image.mime_type.clone(), bytes)),
            _ => None,
        })
        .enumerate()
        .map(|(ix, (mime, bytes))| Attachment {
            name: format!("image {}", ix + 1),
            mime,
            bytes: Arc::new(bytes),
        })
        .collect()
}

/// A page of a thread's history (as [`page`]) from its stored messages. Every message is turned
/// into an item (the page's place depends on all of them: the store has no ranged read), but
/// only the page's images are decoded and only its attached files looked at (in `cwd`, the
/// thread's folder). `stopped`: the ids of the prompts whose turns were stopped.
pub fn history_page(
    messages: &[Message],
    stopped: &HashSet<String>,
    cwd: Option<&Path>,
    before: Option<usize>,
    limit: usize,
) -> HistoryPage {
    let entries = athena_core::transcript::entries(messages);
    let was_stopped = |row: usize| {
        let message = row.checked_sub(1).and_then(|ix| messages.get(ix));
        message.and_then(|m| m.id.as_ref()).is_some_and(|id| stopped.contains(id))
    };
    let total = items_of(&entries, was_stopped, |_, _| Vec::new()).len();
    let end = before.unwrap_or(total).min(total);
    let wanted = end.saturating_sub(limit)..end;
    let items = items_of(&entries, was_stopped, |row, item| {
        if wanted.contains(&item) {
            images_of(row.checked_sub(1).and_then(|ix| messages.get(ix)))
        } else {
            Vec::new()
        }
    });
    let mut page = page(&items, before, limit);
    for item in &mut page.items {
        // A footer names its turn's prompt, which may be on an older page.
        let (HistoryItem::User { row: Some(row), .. }
        | HistoryItem::TurnFooter {
            user_row: Some(row),
            ..
        }) = item
        else {
            continue;
        };
        let row = *row;
        let Some(message) = row.checked_sub(1).and_then(|ix| messages.get(ix)) else {
            continue;
        };
        if let Some(id) = &message.id {
            page.message_ids.insert(row, id.clone());
        }
        if let HistoryItem::User {
            text,
            files,
            skills,
            ..
        } = item
        {
            show_typed(message, cwd, text, files, skills);
        }
    }
    page
}

/// A stored prompt as it was typed: without what the runtime put under it (the context of its
/// `@` references, where its images were saved), and its attached files as files rather than
/// the lines naming them. The core's one reading of it (`transcript::shown_prompt`), which its
/// retry check uses too.
fn show_typed(
    message: &Message,
    cwd: Option<&Path>,
    text: &mut String,
    files: &mut Vec<FileChip>,
    skills: &mut Vec<String>,
) {
    let shown = athena_core::transcript::shown_prompt(message, cwd);
    *text = shown.text;
    *skills = shown.skills;
    *files = shown
        .files
        .into_iter()
        .map(|file| FileChip {
            name: file.name,
            size: file.size,
        })
        .collect();
}

/// What a refused command says.
fn command_error(why: athena_core::commands::CommandError) -> String {
    use athena_core::commands::CommandError;
    match why {
        CommandError::Invalid(why) | CommandError::Failed(why) => why,
        CommandError::NotACommand => "There is no such command.".to_string(),
    }
}

/// One stored session as the project tree groups it.
struct Row<'a>(&'a athena_core::SessionSummary);

impl TreeRow for Row<'_> {
    fn cwd(&self) -> &str {
        &self.0.record.cwd
    }

    fn last_active(&self) -> Option<f64> {
        Some(self.0.record.updated_at as f64)
    }

    fn id(&self) -> &str {
        &self.0.record.id
    }
}

/// What places threads and draws projects beyond the store (`projects.json`, CP8.3).
#[derive(Default)]
pub struct Extras {
    /// Session id → the project the user put it in.
    pub members: HashMap<String, String>,
    /// The data folder's `scratch` folder (folderless threads' own folders are in it).
    pub scratch: Option<String>,
    /// Each project's icon.
    pub icons: HashMap<String, athena_core::project_data::ProjectIcon>,
    /// The threads kept out of any folder's project (their project was removed).
    pub kept_out: HashSet<String>,
    /// Why `projects.json` is not read, when it is broken.
    pub problem: Option<String>,
}

/// The sidebar's list from the core's projects and sessions: the core's own grouping (a thread the
/// user put in a project is there; else a project claims the sessions whose folder lies in one of
/// its folders, then one automatic project per git repository, then the rest), with the rest
/// called "No project".
pub fn build_snapshot(
    user_projects: &[Project],
    sessions: &[athena_core::SessionSummary],
    extras: &Extras,
) -> Snapshot {
    let rows: Vec<Row<'_>> = sessions.iter().map(Row).collect();
    let placement = projects::Placement {
        members: Some(&extras.members),
        scratch: extras.scratch.as_deref(),
        kept_out: Some(&extras.kept_out),
    };
    let tree = projects::tree_with(user_projects, &rows, &placement);
    let mut snapshot = Snapshot {
        scratch: extras.scratch.clone(),
        problem: extras.problem.clone(),
        ..Snapshot::default()
    };
    for node in &tree.nodes {
        let kind = match node.kind {
            NodeKind::Project => ProjectKind::User,
            NodeKind::Auto => ProjectKind::Auto,
            NodeKind::NoProject => ProjectKind::None,
        };
        let id = node.id.clone();
        let folders = match kind {
            ProjectKind::User => user_projects
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.folders.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        snapshot.projects.push(ProjectItem {
            name: if kind == ProjectKind::None {
                NO_PROJECT_LABEL.to_string()
            } else {
                node.label.clone()
            },
            path: node.path.clone(),
            kind,
            folders,
            icon: extras.icons.get(&id).cloned(),
            id: id.clone(),
        });
        for row in &node.sessions {
            let s = row.0;
            snapshot.threads.push(ThreadItem {
                id: s.record.id.clone(),
                title: s.record.title.clone().unwrap_or_default(),
                project: id.clone(),
                cwd: s.record.cwd.clone(),
                pinned: s.record.pinned,
                updated_ms: s.record.updated_at,
                working: s.live || s.running,
                waiting: s.waiting,
                asking: false,
                branch: s.git_branch.clone(),
                // The app model counts them from the events.
                subagents: 0,
                awaits: false,
            });
        }
    }
    snapshot
}

/// Whether `id` is an automatic project's (its folder), not a project row's (`prj_…`).
fn is_folder_group(id: &str) -> bool {
    Path::new(id).is_absolute()
}

/// The real backend: a [`Core`].
pub struct CoreBackend {
    core: Arc<Core>,
    /// `--dev-provider <url>`: the dev-only input's prompts go to this OpenAI-compatible endpoint
    /// (a mock provider) instead of the thread's configured one.
    dev_provider: Option<ProviderConfig>,
    /// Models picked while a turn ran, until applied between turns (shared with the hooks).
    picked: PickedRoutes,
    /// The base each session's latest turn started from (shared with the hooks).
    bases: TurnBases,
    /// The editor "open in editor" starts (Settings ▸ General).
    editor: Mutex<Editor>,
    /// The largest attachments taken.
    limits: Mutex<attach::Limits>,
    /// The copies sends are making, by thread.
    copies: crate::thread::composer::data::RunningCopies,
    /// The projects removed in this run, by the id asked, for "Undo" (CP12.13).
    removed: Mutex<HashMap<String, athena_core::projects::RemovedProject>>,
    /// The prompts discarded from queues in this run, by thread and admission id, likewise.
    discarded: Mutex<HashMap<(String, String), athena_core::Discarded>>,
}

impl CoreBackend {
    /// [`Backend::create_thread`], with `agent` for a thread that has one.
    fn new_thread(
        &self,
        project: &str,
        model: Option<(String, String)>,
        agent: Option<&str>,
    ) -> Result<String, String> {
        let core = &self.core;
        let settings = athena_core::providers::Settings::load(core.data_dir());
        let chosen = model.as_ref().and_then(|(id, _)| settings.provider(id));
        let provider = match (&self.dev_provider, chosen.or(settings.active())) {
            (Some(provider), _) => provider.clone(),
            (None, Some(provider)) => provider.runtime(),
            (None, None) => return Err("No provider is configured.".to_string()),
        };
        let model = model
            .map(|(_, model)| model)
            .or_else(|| settings.model.clone())
            .or_else(|| {
                settings
                    .active()
                    .and_then(|provider| provider.default_model.clone())
            })
            .filter(|m| !m.is_empty())
            .ok_or_else(|| "No model is chosen.".to_string())?;
        let new = |cwd: PathBuf| athena_core::NewSession {
            provider,
            model,
            cwd,
            title: None,
            seeded: Vec::new(),
            parent: None,
        };
        // A project with a folder: its primary folder. Otherwise (a project with no folder, "No
        // project") the thread's own scratch folder: never the home folder, the app's or system32.
        // A project of the user's records the thread as its member (CP10.2); an automatic
        // repository group (its id is the folder) is no project and records nothing.
        let member = core
            .projects()
            .iter()
            .any(|p| p.id == project)
            .then_some(project);
        let (record, _) = match self.folder_of(project) {
            Some(cwd) => core.create_session_as(new(cwd), member, agent),
            None => core.create_scratch_session_as(new(PathBuf::new()), member, agent),
        }
        .map_err(|e| format!("{e:#}"))?;
        Ok(record.id)
    }

    /// The project of the user's an automatic one (its folder, `id`) has become. While it is
    /// automatic there is none: a project with that folder would hold its threads.
    fn adopted(&self, id: &str) -> Option<String> {
        let folder = projects::path_key(id);
        self.core
            .projects()
            .into_iter()
            .find(|p| p.primary_folder().map(projects::path_key).as_ref() == Some(&folder))
            .map(|p| p.id)
    }

    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            dev_provider: None,
            picked: PickedRoutes::default(),
            bases: TurnBases::default(),
            editor: Mutex::default(),
            limits: Mutex::default(),
            copies: Default::default(),
            removed: Mutex::default(),
            discarded: Mutex::default(),
        }
    }

    /// Takes attachments up to `limits` instead of the defaults.
    pub fn set_attach_limits(&self, limits: attach::Limits) {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner()) = limits;
    }

    /// The provider a prompt of `session` goes to: `--dev-provider`'s, else the session's own.
    fn provider_of(&self, session: &str) -> Result<ProviderConfig, String> {
        match &self.dev_provider {
            Some(provider) => Ok(provider.clone()),
            None => self
                .core
                .session_provider(
                    session,
                    &athena_core::providers::Settings::load(self.core.data_dir()),
                )
                .map_err(|e| e.to_string()),
        }
    }

    /// Lets background work that ends start a turn in an idle thread (`athena_core::wake`,
    /// CP11.25), with the hooks of a prompt sent here. Once this is set up: the hooks are as of now.
    pub fn wake_idle(&self) {
        let dev_provider = self.dev_provider.clone();
        let (picked, bases) = (self.picked.clone(), self.bases.clone());
        self.core.wake_with(Arc::new(move |core| {
            Arc::new(NativeHooks {
                core,
                dev_provider: dev_provider.clone(),
                picked: picked.clone(),
                bases: bases.clone(),
            })
        }));
    }

    fn hooks(&self) -> Arc<NativeHooks> {
        Arc::new(NativeHooks {
            core: self.core.clone(),
            dev_provider: self.dev_provider.clone(),
            picked: self.picked.clone(),
            bases: self.bases.clone(),
        })
    }

    /// The mode a session runs in: its own while it is loaded in the runtime (a pick, `/yolo`),
    /// else the one it starts from when it is loaded, Settings' default (`SessionTools::mode`). Never a guess: an unloaded
    /// session forgets an earlier pick, and so does this.
    fn mode_of(&self, session: Option<&str>) -> Mode {
        let runtime = self.core.runtime();
        if let Some(mode) = session.and_then(|id| runtime.loaded_approval_mode(id)) {
            return mode_of_runtime(mode);
        }
        mode_of_runtime(runtime.approvals().settings_mode())
    }

    fn set_mode(&self, session: &str, mode: Mode) -> Result<(), String> {
        self.core
            .runtime()
            .set_approval_mode(session, approval_mode(mode))
            .map_err(|e| format!("{e:#}"))
    }

    /// Sends the dev-only input's prompts to `base_url` (e.g. `scripts/perf/mock_llm.py`'s
    /// `http://127.0.0.1:47900/v1`).
    pub fn with_dev_provider(mut self, base_url: Option<String>) -> Self {
        self.dev_provider = base_url.map(|base_url| ProviderConfig {
            id: "dev-mock".into(),
            base_url,
            api_key: Some("mock".into()),
        });
        self
    }

    /// Saves the images of a prompt (under the data folder) and copies its other files into the
    /// thread's folder: the images' paths, and the `@file:` references to add to the text. The
    /// core refuses what is too large or not an image with its own sentence.
    fn save_attachments(
        &self,
        session: &str,
        attachments: &[attach::Attachment],
        copy: &athena_core::attachments::CopyProgress,
    ) -> Result<SavedAttachments, String> {
        let mut saved = SavedAttachments::default();
        match self.save_into(session, attachments, copy, &mut saved) {
            Ok(()) => Ok(saved),
            Err(why) => {
                // Nothing of a prompt that was not sent stays behind.
                saved.discard();
                Err(why)
            }
        }
    }

    fn save_into(
        &self,
        session: &str,
        attachments: &[attach::Attachment],
        copy: &athena_core::attachments::CopyProgress,
        saved: &mut SavedAttachments,
    ) -> Result<(), String> {
        use base64::Engine as _;
        use athena_core::attachments::{AttachSource, image_from_base64};
        let limits = self.attach_limits();
        if attachments.is_empty() {
            return Ok(());
        }
        let cwd = self
            .core
            .runtime()
            .store()
            .session(session)
            .ok()
            .flatten()
            .map(|record| PathBuf::from(record.cwd));
        for attachment in attachments {
            let name = &attachment.name;
            if copy.is_cancelled() {
                return Err(format!("{name}: {}", athena_core::attachments::CANCELLED));
            }
            match (attachment.kind, &attachment.source) {
                (attach::Kind::Image, source) => {
                    let bytes = match source {
                        attach::Source::Bytes { data, .. } => data.to_vec(),
                        attach::Source::Path(path) => {
                            // A file that grew since it was added is not read whole to be refused.
                            let size = std::fs::metadata(path)
                                .map_err(|e| format!("{name}: Can't read it ({e})."))?
                                .len();
                            if size > limits.image {
                                return Err(attach::too_large(name, attach::Kind::Image, &limits).0);
                            }
                            std::fs::read(path)
                                .map_err(|e| format!("{name}: Can't read it ({e})."))?
                        }
                    };
                    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                    let image = image_from_base64(self.core.data_dir(), &encoded, name)
                        .map_err(|e| format!("{name}: {}", e.message()))?;
                    saved.written.push(image.path.clone());
                    saved.images.push(image.path.display().to_string());
                }
                // It went with the message being edited: named again. It is not a copy of this
                // send, so a send that fails must not remove it.
                (attach::Kind::File, attach::Source::Path(path))
                    if let Some(attached) = self.core.already_attached(session, path) =>
                {
                    copy.add(attached.bytes as u64);
                    saved.references.push(attached.ref_text);
                }
                (attach::Kind::File, source) => {
                    let attached = match source {
                        // Copied a piece at a time: the file may be as large as the limit.
                        attach::Source::Path(path) => {
                            self.core
                                .attach_path(session, name, path, limits.file, copy)
                        }
                        attach::Source::Bytes { data, .. } => self.core.attach_file(
                            session,
                            name,
                            Some(AttachSource::DataUrl(
                                base64::engine::general_purpose::STANDARD.encode(data.as_slice()),
                            )),
                        ),
                    }
                    .map_err(|e| format!("{name}: {e}"))?;
                    // `ref_path` is relative to the thread's folder (absolute when outside it).
                    let copy = cwd
                        .as_ref()
                        .map_or_else(|| PathBuf::from(&attached.ref_path), |cwd| {
                            cwd.join(&attached.ref_path)
                        });
                    saved.written.push(copy);
                    saved.references.push(attached.ref_text);
                }
            }
        }
        Ok(())
    }

    /// The folder a thread moves into when dropped on `project`: a user project's primary folder,
    /// or an automatic project's repository folder (its id).
    fn folder_of(&self, project: &str) -> Option<PathBuf> {
        if project == NO_PROJECT {
            return None;
        }
        let user = self.core.projects();
        match user.iter().find(|p| p.id == project) {
            Some(p) => p.primary_folder().map(PathBuf::from),
            None => Some(PathBuf::from(project)).filter(|p| p.is_dir()),
        }
    }
}

impl CoreBackend {
    fn project_folder(&self, project: &str) -> Result<PathBuf, String> {
        self.folder_of(project)
            .ok_or_else(|| "This project has no folder.".to_string())
    }
}

impl Backend for CoreBackend {
    fn running_copies(&self) -> Option<&crate::thread::composer::data::RunningCopies> {
        Some(&self.copies)
    }

    fn attach_limits(&self) -> attach::Limits {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn snapshot(&self) -> Result<Snapshot, String> {
        // `Core::sessions` reads an unreadable store as "no sessions"; the sidebar must not
        // show an empty list (and the first-run hero) for a database it cannot read, so the store
        // is asked once first and its error becomes the model's "Could not read your threads".
        self.core
            .runtime()
            .store()
            .list_sessions(1)
            .map_err(|e| format!("{e:#}"))?;
        let user = self.core.projects();
        let sessions = self.core.sessions(Filter::Exclude);
        let extras = Extras {
            members: self.core.project_members(),
            scratch: Some(self.core.scratch_root()),
            icons: self.core.project_icons(),
            kept_out: self.core.kept_out_sessions(),
            problem: self.core.project_data_problem(),
        };
        Ok(build_snapshot(&user, &sessions, &extras))
    }

    fn run(&self, op: &Op) -> Result<(), String> {
        let core = &self.core;
        let failed = |e: anyhow::Error| format!("{e:#}");
        match op {
            Op::Rename { id, title } => core.rename(id, title).map_err(failed),
            Op::Pin { id, pinned } => core
                .runtime()
                .store()
                .set_pinned(id, *pinned)
                .map_err(failed),
            Op::Archive { id } => match core.set_archived(id, true).map_err(failed)? {
                true => Ok(()),
                false => Err("That thread no longer exists.".to_string()),
            },
            Op::Delete { id } => core
                .handle()
                .block_on(core.delete_session(id))
                .map_err(failed),
            Op::Move { id, project } => {
                let Some(folder) = self.folder_of(project) else {
                    // A project with no folder: the thread joins it and keeps its folder.
                    if !core.projects().iter().any(|p| p.id == *project) {
                        return Err("That project has no folder to move into.".to_string());
                    }
                    return core
                        .set_session_project(id, Some(project))
                        .map_err(failed);
                };
                // A project of the user's is recorded with the move (one write), so a project that
                // shares the folder does not take the thread (CP10.2); an automatic repository
                // group is no project: the thread is placed by its folder.
                let chosen = core
                    .projects()
                    .iter()
                    .any(|p| p.id == *project)
                    .then_some(project.as_str());
                core.handle()
                    .block_on(core.move_session_in(id, folder, chosen))
                    .map(|_| ())
                    .map_err(|e| match e {
                        MoveError::InvalidFolder(folder) => {
                            format!("The folder {folder} no longer exists.")
                        }
                        MoveError::Busy => {
                            "A turn is running in this thread: move it when it finishes."
                                .to_string()
                        }
                        MoveError::Store(m) | MoveError::Stopped(m) => m,
                    })
            }
            Op::AddProject { folder, name } => core
                .create_project(name, vec![folder.clone()], Some(folder.clone()))
                .map(|_| ())
                .map_err(failed),
            // An automatic project has no row: renaming or editing it makes it the user's,
            // with its folder (CP11.8). An edit made before the list has the new project still
            // names the folder: it is that project's.
            Op::RenameProject { id, name } if is_folder_group(id) => match self.adopted(id) {
                Some(id) => self.run(&Op::RenameProject {
                    id,
                    name: name.clone(),
                }),
                None => self.run(&Op::NewProject {
                    name: name.clone(),
                    folders: vec![id.clone()],
                    icon: IconChoice::Automatic,
                }),
            },
            Op::EditProject {
                id,
                name,
                folders,
                icon,
            } if is_folder_group(id) => match self.adopted(id) {
                Some(id) => self.run(&Op::EditProject {
                    id,
                    name: name.clone(),
                    folders: folders.clone(),
                    icon: icon.clone(),
                }),
                None => self.run(&Op::NewProject {
                    name: name.clone(),
                    folders: folders.clone(),
                    icon: icon.clone().unwrap_or(IconChoice::Automatic),
                }),
            },
            Op::RenameProject { id, name } => match core
                .update_project(
                    id,
                    ProjectEdit {
                        name: Some(name.clone()),
                        ..ProjectEdit::default()
                    },
                )
                .map_err(failed)?
            {
                Some(_) => Ok(()),
                None => Err("That project no longer exists.".to_string()),
            },
            Op::RemoveProject { id } => {
                let adopted = is_folder_group(id).then(|| self.adopted(id)).flatten();
                let removed = core
                    .remove_project(adopted.as_ref().unwrap_or(id))
                    .map_err(failed)?;
                self.removed
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id.clone(), removed);
                Ok(())
            }
            Op::Restore { id, pinned } => match core.unarchive(id, *pinned).map_err(failed)? {
                true => Ok(()),
                false => Err("That thread no longer exists.".to_string()),
            },
            Op::RestoreProject { id } => {
                let mut removed = self.removed.lock().unwrap_or_else(|e| e.into_inner());
                let Some(project) = removed.get(id) else {
                    return Err("It can't be brought back any more.".to_string());
                };
                core.restore_project(project).map_err(failed)?;
                removed.remove(id);
                Ok(())
            }
            Op::NewProject {
                name,
                folders,
                icon,
            } => {
                // The dialog's rule, again here (the core's `set_project` has it too).
                if let Some(remote) = folders.iter().find(|f| {
                    !athena_core::project_data::is_local_path(std::path::Path::new(f.trim()))
                }) {
                    return Err(format!(
                        "{remote} is not a folder on this computer; network folders can't be added."
                    ));
                }
                let made = core
                    .create_project(name.trim(), folders.clone(), None)
                    .map_err(failed)?;
                if *icon != IconChoice::Automatic {
                    // The project exists either way; a refused picture is said.
                    core.set_project_icon(&made.id, icon.clone())
                        .map_err(|e| format!("The project was made, but its icon: {e:#}"))?;
                }
                Ok(())
            }
            Op::EditProject {
                id,
                name,
                folders,
                icon,
            } => {
                if let Some(icon) = icon {
                    // First: a refused picture leaves the rest of the edit undone too.
                    core.set_project_icon(id, icon.clone()).map_err(failed)?;
                }
                match core.set_project(id, name, folders.clone()).map_err(failed)? {
                    Some(_) => Ok(()),
                    None => Err("That project no longer exists.".to_string()),
                }
            }
        }
    }

    fn project_removal(&self, id: &str) -> Result<ProjectRemoval, String> {
        self.core.project_removal(id).map_err(|e| format!("{e:#}"))
    }

    fn events(&self) -> Option<mpsc::UnboundedReceiver<CoreEvent>> {
        Some(self.core.subscribe())
    }

    fn history(
        &self,
        session: &str,
        before: Option<usize>,
        limit: usize,
    ) -> Result<HistoryPage, String> {
        // From the store, not `Runtime::messages`: that opens the session in the runtime, and an
        // open session counts as live (the sidebar would show every thread looked at as working).
        let store = self.core.runtime().store();
        let messages = store
            .load_messages(session)
            .map_err(|e| format!("{e:#}"))?;
        let cwd = store
            .session(session)
            .ok()
            .flatten()
            .map(|record| PathBuf::from(record.cwd));
        let stopped = self.core.stopped_prompts(session);
        Ok(history_page(&messages, &stopped, cwd.as_deref(), before, limit))
    }

    fn user_messages(
        &self,
        session: &str,
    ) -> Result<Vec<athena_core::transcript::UserMessage>, String> {
        self.core
            .user_messages(session)
            .map_err(|e| format!("{e:#}"))
    }

    fn delegations(&self, session: &str) -> Result<Vec<HistoryItem>, String> {
        let calls = self.core.delegations(session).map_err(|e| format!("{e:#}"))?;
        let calls: Vec<_> =
            calls.into_iter().map(athena_core::transcript::Entry::Tool).collect();
        Ok(items_from_entries(&calls, |_, _| Vec::new()))
    }

    fn loaded_skills(
        &self,
        session: &str,
    ) -> Result<Vec<athena_core::loaded::ThreadSkill>, String> {
        self.core
            .loaded_skills(session)
            .map_err(|e| format!("{e:#}"))
    }

    fn todos(&self, session: &str) -> Result<Vec<athena_tools::TodoItem>, String> {
        self.core.todos(session).map_err(|e| format!("{e:#}"))
    }

    fn search_threads(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<athena_core::find::ThreadMatch>, String> {
        self.core
            .search_threads(query, limit)
            .map_err(|e| format!("{e:#}"))
    }

    fn find_in_thread(
        &self,
        session: &str,
        query: &str,
        case_sensitive: bool,
    ) -> Result<athena_core::find::Found, String> {
        self.core
            .find_in_thread(session, query, case_sensitive)
            .map_err(|e| format!("{e:#}"))
    }

    /// One step, not "rewind, then submit": `Core::retry_prompt` checks everything that can refuse
    /// before the conversation is cut (the prompt is read first, a missing provider fails there),
    /// and the cut is the submit's own, which the core refuses while a turn runs without cutting
    /// anything. A rewind followed by a failed submit would lose the turn and the prompt. The
    /// prompt's images go again (CP8.4).
    fn retry(&self, session: &str, user_row: usize, shown: RetryShown<'_>) -> Result<(), String> {
        let core = &self.core;
        if self.dev_provider.is_none() {
            core.session_provider(
                session,
                &athena_core::providers::Settings::load(core.data_dir()),
            )
            .map_err(|e| format!("Nothing was changed: {e}"))?;
        }
        let hooks = self.hooks();
        // `Core::submit` spawns the turn on the core's runtime: this is a GPUI background
        // thread, not one of its workers.
        let _runtime = core.handle().enter();
        core.retry_prompt(session, user_row, shown, hooks)
            .map(|_| ())
            .map_err(|e| match e {
                SubmitError::Busy => {
                    "A turn is running in this thread: retry when it finishes.".to_string()
                }
                other => other.message().to_string(),
            })
    }

    /// Asked first, then saved: a message that waits for the user's answer leaves no copies of
    /// its attachments behind, and neither does one the core refuses.
    fn edit_prompt(
        &self,
        sent: &SentMessage,
        request: &SendRequest,
        agreed: Option<&EditEffects>,
    ) -> Result<Resent, String> {
        let core = &self.core;
        let session = sent.session.as_str();
        self.provider_of(session)
            .map_err(|why| format!("Nothing was changed: {why}"))?;
        let refused = |why: SubmitError| match why {
            SubmitError::Busy => {
                "A turn is running in this thread: send the edit when it finishes.".to_string()
            }
            other => other.message().to_string(),
        };
        let hooks = self.hooks();
        let effects = core
            .edit_effects(session, sent.row, sent.shown(), &*hooks)
            .map_err(refused)?;
        if effects.leaves_something() && agreed != Some(&effects) {
            return Ok(Resent::Ask(Box::new(effects)));
        }
        let saved = self.save_attachments(session, &request.attachments, &request.copy.0)?;
        let turn = SubmitTurn {
            admission_id: Some(request.admission_id.clone()).filter(|id| !id.is_empty()),
            text: saved.named_in(&request.text),
            images: saved.images.clone(),
            ..SubmitTurn::default()
        };
        // The turn is spawned on the core's runtime; this is a GPUI background thread.
        let _runtime = core.handle().enter();
        match core.edit_prompt(session, sent.row, sent.shown(), turn, agreed, hooks) {
            Ok(Edited::Sent { put_back, .. }) => Ok(Resent::Sent { put_back }),
            Ok(Edited::Ask(effects)) => {
                saved.discard();
                Ok(Resent::Ask(effects))
            }
            Err(why) => {
                saved.discard();
                Err(refused(why))
            }
        }
    }

    fn sent_attachments(
        &self,
        sent: &SentMessage,
    ) -> Result<Vec<Result<Prepared, Refusal>>, String> {
        let with = self
            .core
            .sent_with(&sent.session, sent.row, sent.shown())
            .map_err(|why| why.message().to_string())?;
        let limits = self.attach_limits();
        // Named as the thread names them (`images_of`).
        let images =
            with.images.into_iter().enumerate().map(|(ix, bytes)| {
                attach::prepare_bytes(bytes, &format!("image {}", ix + 1), &limits)
            });
        let files = with
            .files
            .iter()
            .map(|path| attach::prepare_path(path, &limits));
        Ok(images.chain(files).collect())
    }

    fn branch(&self, session: &str, through_row: usize) -> Result<String, String> {
        let core = &self.core;
        let request = BranchRequest {
            parent: session.to_string(),
            point: BranchPoint::ThroughRow(through_row),
            cwd: None,
            name: None,
            idempotency_key: None,
        };
        let provider = || match &self.dev_provider {
            Some(provider) => Ok(provider.clone()),
            None => core.session_provider(
                session,
                &athena_core::providers::Settings::load(core.data_dir()),
            ),
        };
        let _runtime = core.handle().enter();
        match core.branch(request, provider) {
            Ok(branch) => Ok(branch.child),
            Err(BranchError::UnknownSession(_)) => Err("That thread no longer exists.".to_string()),
            Err(BranchError::Empty) => Err("There is nothing to branch from there.".to_string()),
            Err(BranchError::Provider(e)) => Err(e.to_string()),
            Err(BranchError::Failed(e)) => Err(format!("{e:#}")),
        }
    }

    fn header_info(&self, session: &str) -> Result<HeaderInfo, String> {
        let mut info = self.header_record(session)?;
        info.git = git_state(&info.cwd);
        Ok(info)
    }

    fn header_record(&self, session: &str) -> Result<HeaderInfo, String> {
        let record = self
            .core
            .runtime()
            .store()
            .session(session)
            .map_err(|e| format!("{e:#}"))?
            .ok_or_else(|| "That thread no longer exists.".to_string())?;
        Ok(HeaderInfo {
            git: GitState::Pending,
            agent: self
                .core
                .thread_agent(session)
                .map(|(name, description, file)| ThreadAgent {
                    name,
                    description,
                    file: file.display().to_string(),
                }),
            archived: self.core.archive().is_archived(session),
            cwd: record.cwd,
        })
    }

    fn header_git(&self, cwd: &str) -> GitState {
        git_state(cwd)
    }

    /// Masked (`redact`), as a file that may be shared should be; the page's `/save` masks only
    /// when asked.
    fn export(
        &self,
        session: &str,
        format: athena_core::export::Format,
    ) -> Result<Exported, String> {
        let store = self.core.runtime().store();
        let record = store
            .session(session)
            .map_err(|e| format!("{e:#}"))?
            .ok_or_else(|| "That thread no longer exists.".to_string())?;
        let messages = store.load_messages(session).map_err(|e| format!("{e:#}"))?;
        let entries = athena_core::transcript::entries(&messages);
        let content = athena_core::export::document(&record, &entries, format, true)
            .ok_or_else(|| "That format cannot be saved here.".to_string())?;
        Ok(Exported {
            content,
            file_name: athena_core::export::file_name(&record, format),
        })
    }

    fn submit(&self, session: &str, text: &str) -> Result<(), String> {
        let core = &self.core;
        // The `--dev-send` driver keeps its old leniency: no provider is a failed turn, not a
        // refusal.
        let hooks = self.hooks();
        let turn = SubmitTurn {
            text: text.to_string(),
            ..SubmitTurn::default()
        };
        // As in retry: the turn is spawned on the core's runtime.
        let _runtime = core.handle().enter();
        core.submit(session, turn, hooks)
            .map(|_| ())
            .map_err(|e| e.message().to_string())
    }

    fn is_running(&self, session: &str) -> bool {
        self.core.is_live(session) || self.core.runtime().is_running(session)
    }

    fn controls(&self, session: &str) -> Result<Controls, String> {
        let core = &self.core;
        let record = core
            .runtime()
            .store()
            .session(session)
            .map_err(|e| format!("{e:#}"))?
            .ok_or_else(|| "That thread no longer exists.".to_string())?;
        let settings = athena_core::providers::Settings::load(core.data_dir());
        // A model picked while a turn runs already shows (it applies from the next turn); ours
        // until the hooks applied it, so the moment between the core taking it and storing it
        // shows it too.
        let picked = self
            .picked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned();
        let (provider, model) = picked
            .or_else(|| core.pending_route(session))
            .unwrap_or((record.provider.clone(), record.model));
        let queue = core
            .queue(session)
            .into_iter()
            .map(|turn| {
                let can_steer = athena_core::turns::can_steer(&turn.text);
                // A prompt with skills waits with them loaded: it is shown as it was typed.
                let (text, skills) = match athena_core::commands::typed_queued(&turn.text) {
                    Some(typed) => (typed.text, typed.skills),
                    None => (turn.text, Vec::new()),
                };
                QueuedItem {
                    id: turn.admission_id.unwrap_or_default(),
                    steer: turn.steer == Some(true),
                    can_steer,
                    text,
                    skills,
                    shown: turn.shown,
                }
            })
            .collect();
        let usage = core.usage_snapshot(session, None);
        Ok(Controls {
            running: core.is_live(session) || core.runtime().is_running(session),
            queue,
            // A removed endpoint by the name it had.
            provider_name: settings.provider(&provider).map_or_else(
                || athena_core::endpoints::EndpointNames::load(core.data_dir()).name(&provider),
                |p| p.name.clone(),
            ),
            provider,
            model,
            effort: core.effort(session),
            mode: self.mode_of(Some(session)),
            context: usage.context.map(|c| (c.used, c.max)),
            requests: u64::try_from(usage.totals.calls).ok().filter(|n| *n > 0),
        })
    }

    fn draft_controls(&self) -> Result<Controls, String> {
        let core = &self.core;
        let settings = athena_core::providers::Settings::load(core.data_dir());
        let provider = settings.active();
        let model = settings
            .model
            .clone()
            .or_else(|| provider.and_then(|p| p.default_model.clone()))
            .unwrap_or_default();
        Ok(Controls {
            provider: provider.map(|p| p.id.clone()).unwrap_or_default(),
            provider_name: provider.map(|p| p.name.clone()).unwrap_or_default(),
            model,
            effort: core
                .config()
                .value("agent.reasoning_effort")
                .as_str()
                .unwrap_or("")
                .to_string(),
            mode: self.mode_of(None),
            ..Controls::default()
        })
    }

    fn model_choices(&self, session: Option<&str>) -> Result<ModelChoices, String> {
        let core = &self.core;
        let settings = athena_core::providers::Settings::load(core.data_dir());
        // Asks each endpoint's `/models` (async in the core): this is a background thread, not a
        // tokio worker, so `block_on` is allowed (as for `delete_session`).
        let options = core
            .handle()
            .block_on(core.model_options(&settings, session));
        let names = athena_core::endpoints::EndpointNames::load(core.data_dir());
        let ids: Vec<String> = options.providers.iter().map(|p| p.id.clone()).collect();
        let mut entries = Vec::new();
        for provider in options.providers {
            // Two endpoints of one name must not read as one in the picker.
            let apart = names.told_apart(&provider.id, ids.iter().map(String::as_str));
            let provider_name = match apart {
                Some(apart) => format!("{} ({apart})", provider.name),
                None => provider.name.clone(),
            };
            for model in provider.models {
                entries.push(ModelEntry {
                    provider: provider.id.clone(),
                    provider_name: provider_name.clone(),
                    name: provider.names.get(&model).cloned(),
                    model,
                });
            }
        }
        Ok(ModelChoices { entries })
    }

    fn agent_choices(&self, project: &str) -> Result<Vec<AgentChoice>, String> {
        Ok(self.core.agent_choices(self.folder_of(project).as_deref()))
    }

    fn create_thread(
        &self,
        project: &str,
        model: Option<(String, String)>,
    ) -> Result<String, String> {
        self.new_thread(project, model, None)
    }

    fn create_agent_thread(
        &self,
        project: &str,
        model: Option<(String, String)>,
        agent: &str,
    ) -> Result<String, String> {
        self.new_thread(project, model, Some(agent))
    }

    fn send(&self, session: &str, request: &SendRequest, picks: &Picks) -> Result<Sent, String> {
        let core = &self.core;
        // Refused before anything is changed: no provider, no turn.
        let provider = self.provider_of(session)?;
        // Images are saved for the prompt, other files copied into the thread's folder and named
        // in it (`@file:`): the core's own checks run here, and its sentence is what is shown.
        let saved = self.save_attachments(session, &request.attachments, &request.copy.0)?;
        let text = saved.named_in(&request.text);
        if let Some(effort) = &picks.effort {
            core.pick_effort(session, effort.clone());
        }
        if let Some(mode) = picks.mode
            && let Err(why) = self.set_mode(session, mode)
        {
            saved.discard();
            return Err(why);
        }
        // The turn is spawned on the core's runtime; this is a GPUI background thread.
        let _runtime = core.handle().enter();
        // A steer carries text only: with attachments the prompt waits its turn instead.
        if request.steer
            && request.attachments.is_empty()
            && core.runtime().is_running(session)
            && core.steer(session, &text)
        {
            return Ok(Sent::Steered);
        }
        let turn = SubmitTurn {
            admission_id: Some(request.admission_id.clone()).filter(|id| !id.is_empty()),
            text,
            images: saved.images.clone(),
            ..SubmitTurn::default()
        };
        let _ = provider;
        match core.submit(session, turn, self.hooks()) {
            Ok(athena_core::Submitted::Started { .. }) => Ok(Sent::Started),
            Ok(athena_core::Submitted::Queued { .. }) => Ok(Sent::Queued),
            Err(e) => {
                saved.discard();
                Err(e.message().to_string())
            }
        }
    }

    fn complete_path(
        &self,
        scope: &CompletionScope,
        word: &str,
    ) -> Result<Vec<Suggestion>, String> {
        // The thread's own folder, then the other folders of its project (the recorded
        // membership, CP10.2), or on the new-thread screen the project's folders.
        let folders = match scope {
            CompletionScope::Thread(session) => self.core.mention_folders_of_thread(session),
            CompletionScope::Project(project) if project == NO_PROJECT => Vec::new(),
            CompletionScope::Project(project) => self.core.mention_folders_of_project(project),
        };
        // A draft of a project with no folder has no files to name yet (its thread's scratch
        // folder is made when it is sent): nothing, rather than the home folder's.
        Ok(athena_core::paths::complete(word, &folders)
            .into_iter()
            .map(|item| Suggestion::from_item_in(&item.text, &item.display, &item.meta, &item.folder))
            .collect())
    }

    fn checkout(&self, scope: &CompletionScope) -> Option<athena_core::git::Checkout> {
        let folder = match scope {
            CompletionScope::Thread(session) => {
                let record = self
                    .core
                    .runtime()
                    .store()
                    .session(session)
                    .ok()
                    .flatten()?;
                // A thread with no folder works in a scratch one: git would find whatever
                // repository lies above the data folder.
                if self.core.is_scratch_session(session, &record.cwd) {
                    return None;
                }
                PathBuf::from(record.cwd)
            }
            CompletionScope::Project(project) => self.folder_of(project)?,
        };
        athena_core::git::checkout(&folder)
    }

    fn commands(&self) -> Result<Vec<CommandSpec>, String> {
        use athena_core::commands::Origin;
        Ok(self
            .core
            .commands()
            .into_iter()
            .map(|entry| {
                let origin = match entry.origin {
                    Origin::Builtin => CommandOrigin::Builtin,
                    _ => CommandOrigin::Skill,
                };
                CommandSpec {
                    last_used: entry.last_used,
                    ..CommandSpec::from_core(&entry.name, &entry.description, origin)
                }
            })
            .collect())
    }

    fn run_command(
        &self,
        session: Option<&str>,
        name: &str,
        argument: &str,
        skills: &[String],
    ) -> Result<CommandAnswer, String> {
        use athena_core::commands::{CommandError, CommandOutcome, CoreCommands};
        let settings = athena_core::providers::Settings::load(self.core.data_dir());
        let env = CoreCommands::with_settings(&self.core, settings);
        let loaded = self
            .core
            .command_argument(name, argument, skills)
            .map_err(command_error)?;
        // Called from a GPUI background thread: the core's runtime does the async part.
        let answered = self
            .core
            .handle()
            .block_on(self.core.run_command(session, name, &loaded, &env));
        // What the row shows is what was typed, not what the skills loaded.
        let typed = format!("/{name} {argument}").trim_end().to_string();
        match answered {
            Ok(CommandOutcome::Output(text)) => Ok(CommandAnswer::Output(text)),
            Ok(CommandOutcome::Send { message, display }) => Ok(CommandAnswer::Send {
                message,
                display: if skills.is_empty() { display } else { typed },
            }),
            // A skill (the composer asks here only for one its catalog did not have yet), with
            // others in its instruction.
            Ok(CommandOutcome::Skill { .. }) if !skills.is_empty() => {
                let mut named = skills.to_vec();
                named.push(name.to_string());
                Ok(CommandAnswer::Skill {
                    message: self.skill_prompt(&typed, &named)?,
                    display: typed,
                })
            }
            Ok(CommandOutcome::Skill {
                message, display, ..
            }) => Ok(CommandAnswer::Skill { message, display }),
            Err(CommandError::NotACommand) => Ok(CommandAnswer::NotACommand),
            Err(why) => Err(command_error(why)),
        }
    }

    fn skill_prompt(&self, text: &str, skills: &[String]) -> Result<String, String> {
        self.core.skill_prompt(text, skills).map_err(command_error)
    }

    fn skill_document(
        &self,
        session: Option<&str>,
        name: &str,
    ) -> Result<athena_core::skills::SkillDocument, String> {
        self.core
            .skill_document(session, name)
            .map_err(|why| why.message().to_string())
    }

    fn stop(&self, session: &str) -> Result<(), String> {
        self.core.stop(session);
        Ok(())
    }

    fn retrying(&self, session: &str) -> Option<athena_core::RetryEvent> {
        self.core.retrying(session)
    }

    fn retry_now(&self, session: &str) {
        self.core.retry_now(session);
    }

    fn subagent_log(&self, session: &str, call: &str, index: usize) -> Option<SubagentLog> {
        self.core.subagent_log(session, call, index)
    }

    fn background_processes(&self, session: &str) -> Vec<ProcessSnapshot> {
        self.core.background_processes(session)
    }

    fn background_subagents(&self, session: &str) -> Vec<BackgroundChild> {
        self.core.background_subagents(session)
    }

    fn background_rest(&self, session: &str) -> Rest {
        self.core.background_rest(session)
    }

    fn kill_process(&self, session: &str, id: &str) -> bool {
        // This is a GPUI background thread, not one of the core's.
        let stopping = self.core.kill_process(session, id);
        !matches!(
            self.core.handle().block_on(stopping),
            KillOutcome::NotFound | KillOutcome::StillRunning
        )
    }

    fn stop_subagent(&self, session: &str, id: &str) -> bool {
        self.core.interrupt_subagent(session, id)
    }

    fn message_subagent(
        &self,
        session: &str,
        call: &str,
        index: usize,
        text: &str,
        declines: &[String],
    ) -> Messaged {
        self.core.message_subagent(session, call, index, text, declines, &*self.hooks())
    }

    fn subagents_gone_on(&self, session: &str) -> Vec<(String, usize)> {
        self.core.subagents_gone_on(session)
    }

    fn compact(&self, session: &str, focus: &str) -> Result<(), String> {
        let core = &self.core;
        // The compaction runs on the core's runtime: this is a GPUI background thread, not one
        // of its workers.
        let _runtime = core.handle().enter();
        core.compact_session(session, Some(focus.to_string()), self.hooks())
            .map(|_| ())
            .map_err(|e| match e {
                SubmitError::Busy => {
                    "A turn is running in this thread: compact it when it finishes.".to_string()
                }
                other => other.message().to_string(),
            })
    }

    fn queue_op(&self, session: &str, op: &QueueOp) -> Result<(), String> {
        let core = &self.core;
        let hooks = self.hooks();
        match op {
            QueueOp::Remove(id) => {
                let discarded = core
                    .discard_queued(session, id, &*hooks)
                    .ok_or_else(|| "That prompt has already started.".to_string())?;
                self.discarded
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((session.to_string(), id.clone()), discarded);
                Ok(())
            }
            QueueOp::Restore(id) => {
                let key = (session.to_string(), id.clone());
                let mut held = self.discarded.lock().unwrap_or_else(|e| e.into_inner());
                let Some(discarded) = held.get(&key) else {
                    return Err("It can't be brought back any more.".to_string());
                };
                if !core.restore_queued(session, discarded, &*hooks) {
                    return Err("The thread could not take it back.".to_string());
                }
                held.remove(&key);
                Ok(())
            }
            QueueOp::SetSteer { id, on } => core
                .set_queued_steer(session, id, *on, &*hooks)
                .then_some(())
                .ok_or_else(|| "That prompt has already started.".to_string()),
            QueueOp::SendNow(id) => {
                // It may start a turn: spawned on the core's runtime (this is a GPUI
                // background thread).
                let _runtime = core.handle().enter();
                match core.send_now(session, id, hooks.clone()) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("That prompt has already started.".to_string()),
                    Err(e) => Err(e.message().to_string()),
                }
            }
            QueueOp::Replace { id, text, new_id } => core
                .replace_queued(
                    session,
                    id,
                    text.clone(),
                    Some(new_id.clone()).filter(|id| !id.is_empty()),
                    &*hooks,
                )
                .map(|_| ())
                .ok_or_else(|| "That prompt has already started.".to_string()),
        }
    }

    fn pick(&self, session: &str, pick: &Pick) -> Result<(), String> {
        let core = &self.core;
        match pick {
            Pick::Model { provider, model } => {
                let settings = athena_core::providers::Settings::load(core.data_dir());
                // Held across the switch: the hooks applying a pick between turns wait for it, so
                // the two are one after the other (never a pick remembered after it was applied).
                let mut picked = self.picked.lock().unwrap_or_else(|e| e.into_inner());
                core.switch_model(
                    &athena_core::settings::ModelSwitch {
                        model: model.clone(),
                        provider: Some(provider.clone()),
                        // A thread's pick is the thread's; the new-thread screen sets the default.
                        session_only: true,
                        session_id: Some(session.to_string()),
                    },
                    &settings,
                    &|_| {},
                )?;
                // Deferred (a turn runs): remembered until the hooks apply it between turns. Not
                // deferred (applied now, or the running model picked again): nothing pending.
                match core.pending_route(session) {
                    Some(route) => picked.insert(session.to_string(), route),
                    None => picked.remove(session),
                };
                Ok(())
            }
            Pick::Effort(effort) => {
                core.pick_effort(session, effort.clone());
                Ok(())
            }
            Pick::Mode(mode) => self.set_mode(session, *mode),
        }
    }

    fn set_default_model(&self, provider: &str, model: &str) -> Result<(), String> {
        athena_core::providers::save_default(self.core.data_dir(), provider, model)
            .map_err(|e| format!("{e:#}"))
    }

    fn diff(&self, request: &DiffRequest) -> Result<DiffData, String> {
        panel_backend::read_diff(&self.core, request)
    }

    fn diff_list(&self, request: &DiffRequest) -> Result<DiffList, String> {
        panel_backend::read_list(&self.core, request)
    }

    fn diff_files(
        &self,
        request: &DiffRequest,
        list: &DiffList,
        files: &[Entry],
    ) -> Result<String, String> {
        panel_backend::read_files(&self.core, request, list, files)
    }

    fn revert_file(
        &self,
        request: &DiffRequest,
        path: &str,
        seen: Option<&str>,
    ) -> Result<(), String> {
        panel_backend::revert(&self.core, request, path, seen)
    }

    fn turn_base(&self, session: &str) -> Option<String> {
        // Taken as the turn started; read now only for a session no turn has started in here.
        let taken = self.bases.lock().unwrap_or_else(|e| e.into_inner()).get(session).cloned();
        match taken {
            Some(base) => base,
            None => panel_backend::turn_base(&self.core, session),
        }
    }

    fn open_in_editor(
        &self,
        session: &str,
        folder: Option<&str>,
        path: &str,
        line: Option<u32>,
    ) -> Result<String, String> {
        let editor = self.editor.lock().unwrap_or_else(|e| e.into_inner()).clone();
        panel_backend::open_in_editor(&self.core, session, folder, path, line, &editor)
    }

    fn project_folder_of(&self, session: &str, path: &str) -> Option<String> {
        panel_backend::project_folder_of(&self.core, session, path)
    }

    fn project_list(
        &self,
        at: &Place,
        dir: &str,
        inherit_ignored: bool,
    ) -> Result<Listing, Refused> {
        panel_backend::project_list(&self.core, at, dir, inherit_ignored)
    }

    fn tree_changes(&self, at: &Place) -> HashMap<String, Status> {
        panel_backend::tree_changes(&self.core, at).unwrap_or_else(|why| {
            tracing::warn!("the tree's changes: {why}");
            HashMap::new()
        })
    }

    fn project_read(&self, at: &Place, path: &str) -> Result<FileRead, Refused> {
        panel_backend::project_read(&self.core, at, path)
    }

    fn project_copy(&self, at: &Place, path: &str) -> Result<Copied, String> {
        panel_backend::project_copy(&self.core, at, path)
    }

    fn project_index(
        &self,
        at: &Place,
        emit: &mut dyn FnMut(Vec<String>) -> bool,
    ) -> Result<IndexSummary, Refused> {
        panel_backend::project_index(&self.core, at, emit)
    }

    fn project_open(
        &self,
        at: &Place,
        path: &str,
        line: Option<u32>,
    ) -> Result<String, String> {
        let editor = self.editor.lock().unwrap_or_else(|e| e.into_inner()).clone();
        panel_backend::project_open(&self.core, at, path, line, &editor)
    }

    fn project_abs(&self, at: &Place, path: &str) -> Result<String, String> {
        panel_backend::project_abs(&self.core, at, path)
    }

    fn project_reveal(&self, at: &Place, path: &str) -> Result<(), String> {
        panel_backend::project_reveal(&self.core, at, path)
    }

    fn project_open_default(&self, at: &Place, path: &str) -> Result<(), String> {
        panel_backend::project_open_default(&self.core, at, path)
    }

    fn project_new(
        &self,
        at: &Place,
        dir: &str,
        name: &str,
        folder: bool,
    ) -> Result<String, String> {
        panel_backend::project_new(&self.core, at, dir, name, folder)
    }

    fn project_rename(&self, at: &Place, path: &str, name: &str) -> Result<String, String> {
        panel_backend::project_rename(&self.core, at, path, name)
    }

    fn project_paste(
        &self,
        at: &Place,
        items: &[String],
        dest: &str,
        cut: bool,
    ) -> Result<Vec<String>, String> {
        panel_backend::project_paste(&self.core, at, items, dest, cut)
    }

    fn project_duplicate(&self, at: &Place, path: &str) -> Result<String, String> {
        panel_backend::project_duplicate(&self.core, at, path)
    }

    fn project_delete(&self, at: &Place, path: &str) -> Result<(), String> {
        panel_backend::project_delete(&self.core, at, path)
    }

    fn open_folder(&self, session: &str, editor: Option<Editor>) -> Result<String, String> {
        let editor = editor
            .unwrap_or_else(|| self.editor.lock().unwrap_or_else(|e| e.into_inner()).clone());
        panel_backend::open_folder(&self.core, session, &editor)
    }

    fn git_push(&self, session: &str) -> Result<String, String> {
        panel_backend::push(&self.core, session)
    }

    fn branches(&self, session: &str) -> Result<Branches, String> {
        athena_core::git::branches(&self.core.thread_branch_folder(session)?)
    }

    fn switch_branch(&self, session: &str, name: &str, remote: bool) -> Result<(), String> {
        self.core.switch_thread_branch(session, name, remote)
    }

    fn create_branch(&self, session: &str, name: &str, base: Option<&str>) -> Result<(), String> {
        self.core.create_thread_branch(session, name, base)
    }

    fn delete_branch(&self, session: &str, name: &str, force: bool) -> Result<(), DeleteError> {
        let folder = self
            .core
            .thread_branch_folder(session)
            .map_err(DeleteError::Failed)?;
        athena_core::git::delete_branch(&folder, name, force)
    }

    fn draft_place(&self, project: &str) -> DraftPlace {
        let folder = self.folder_of(project).map(|f| f.display().to_string());
        let git = folder.as_deref().map_or(GitState::NoFolder, git_state);
        DraftPlace { folder, git }
    }

    fn project_branches(&self, project: &str) -> Result<Branches, String> {
        athena_core::git::branches(&self.project_folder(project)?)
    }

    fn switch_project_branch(&self, project: &str, name: &str, remote: bool) -> Result<(), String> {
        self.core.switch_folder_branch(&self.project_folder(project)?, name, remote)
    }

    fn create_project_branch(
        &self,
        project: &str,
        name: &str,
        base: Option<&str>,
    ) -> Result<(), String> {
        self.core.create_folder_branch(&self.project_folder(project)?, name, base)
    }

    fn delete_project_branch(&self, project: &str, name: &str, force: bool) -> Result<(), DeleteError> {
        let folder = self.project_folder(project).map_err(DeleteError::Failed)?;
        athena_core::git::delete_branch(&folder, name, force)
    }

    fn open_draft_folder(&self, project: &str, editor: Option<Editor>) -> Result<String, String> {
        let folder = self.project_folder(project)?;
        let editor = editor
            .unwrap_or_else(|| self.editor.lock().unwrap_or_else(|e| e.into_inner()).clone());
        panel_backend::open_project_folder(&self.core, &folder, &editor)
    }

    fn python_row(&self, session: &str) -> Result<PythonRow, String> {
        self.core.python_row(session).map_err(|e| format!("{e:#}"))
    }

    fn python_menu(&self, session: &str) -> Result<PythonMenu, String> {
        self.core.python_menu(session).map_err(|e| format!("{e:#}"))
    }

    fn python_choose(&self, session: &str, toolchain: Option<&Toolchain>) -> Result<(), String> {
        self.core
            .python_choose(session, toolchain)
            .map_err(|e| format!("{e:#}"))
    }

    fn python_resolve(&self, session: &str, path: &str) -> Result<PythonResolved, String> {
        self.core.python_resolve(session, path)
    }

    fn python_add(
        &self,
        session: &str,
        toolchain: Toolchain,
        name: &str,
        scope: PythonScope,
    ) -> Result<Toolchain, String> {
        self.core
            .python_add(session, toolchain, name, scope)
            .map_err(|e| format!("{e:#}"))
    }

    fn python_remove(
        &self,
        session: &str,
        toolchain: &Toolchain,
        scope: PythonScope,
    ) -> Result<(), String> {
        self.core
            .python_remove(session, toolchain, scope)
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
    }

    fn editors(&self, refresh: bool) -> Vec<EditorChoice> {
        crate::settings::editor::choices(&self.core.editors(refresh))
    }

    fn editors_known(&self) -> Option<Vec<EditorChoice>> {
        athena_core::editors::cached().map(|apps| crate::settings::editor::choices(&apps))
    }

    fn set_editor(&self, editor: Editor) {
        *self.editor.lock().unwrap_or_else(|e| e.into_inner()) = editor;
    }

    fn settings(&self) -> Option<Arc<dyn SettingsApi>> {
        Some(Arc::new(crate::settings::backend::CoreSettings::new(
            self.core.clone(),
        )))
    }

    fn answer(&self, prompt_id: &str, answer: &Answer) -> Result<bool, String> {
        use athena_tools::approval::ApprovalChoice;
        Ok(match answer {
            Answer::Approval(choice) => self.core.answer_approval(
                prompt_id,
                match choice {
                    Choice::Once => ApprovalChoice::Once,
                    Choice::Session => ApprovalChoice::Session,
                    Choice::Always => ApprovalChoice::Always,
                    Choice::Deny => ApprovalChoice::Deny,
                },
            ),
            Answer::Text(text) => self.core.answer_clarify(prompt_id, text.clone()),
            Answer::Models(picks) => self.core.answer_models(prompt_id, picks.clone()),
        })
    }

    fn bring_ask(&self, prompt_id: &str) {
        self.core.bring_question(prompt_id);
    }
}

/// Fake data in memory. Edits change the list as the core's would and are recorded; a failure can
/// be scripted; events are sent by hand. Threads have the fixture's histories
/// ([`super::fixture::history`]) unless given others; a prompt sent in one plays the recorded
/// turn (`--fixture --dev`, [`super::replay`]) when a recording is set, else it is only recorded.
pub struct FixtureBackend {
    state: Arc<Mutex<Snapshot>>,
    log: Mutex<Vec<Op>>,
    failure: Mutex<Option<String>>,
    /// Why the next project removals have to wait, when a test or story set one.
    removal_blocked: Mutex<Option<String>>,
    /// What an archive or a removal took, by its id, for "Undo".
    removed: Mutex<HashMap<String, Taken>>,
    /// The prompts discarded from a queue, with their places, likewise.
    discarded: Mutex<HashMap<String, (usize, QueuedItem)>>,
    sender: Arc<Mutex<Option<mpsc::UnboundedSender<CoreEvent>>>>,
    histories: Arc<Mutex<HashMap<String, Arc<Vec<HistoryItem>>>>>,
    /// The replayed turns; it shares the list, the histories, the controls and the sender.
    player: Player,
    /// What [`Backend::background_processes`] answers, by thread.
    processes: Mutex<HashMap<String, Vec<ProcessSnapshot>>>,
    /// What [`Backend::background_subagents`] answers, by thread.
    children: Mutex<HashMap<String, Vec<BackgroundChild>>>,
    /// What [`Backend::background_rest`] answers, by thread.
    rests: Mutex<HashMap<String, Rest>>,
    /// What [`Backend::subagents_gone_on`] answers.
    gone_on: Mutex<Vec<(String, usize)>>,
    /// A message to a subagent makes it go on: it has ended.
    starts_subagents: Mutex<bool>,
    /// What [`Backend::loaded_skills`] answers, by thread.
    loaded: Mutex<HashMap<String, Vec<athena_core::loaded::ThreadSkill>>>,
    /// What [`Backend::todos`] answers, by thread.
    todo_lists: Mutex<HashMap<String, Vec<athena_tools::TodoItem>>>,
    /// Pages asked for, as `(session, before)`.
    pages: Mutex<Vec<(String, Option<usize>)>>,
    sent: Mutex<Vec<(String, String)>>,
    thread_ops: Mutex<Vec<ThreadOp>>,
    /// What an edited message leaves as it is or puts back (nothing, unless a test or story says).
    edit_effects: Mutex<EditEffects>,
    /// The header's answers set by a test or a story (a thread without one gets
    /// [`FixtureBackend::default_header`]).
    headers: Mutex<HashMap<String, HeaderInfo>>,
    header_reads: Mutex<usize>,
    /// The git states the record stage held back, by folder, for the git stage to answer (CP10.8),
    /// and how many git reads were asked.
    held_git: Mutex<HashMap<String, GitState>>,
    /// The new-thread screen's folders that were set (CP12.10), by project.
    draft_places: Mutex<HashMap<String, DraftPlace>>,
    git_reads: Mutex<usize>,
    /// How many times each thread's controls were read.
    control_reads: Mutex<std::collections::HashMap<String, usize>>,
    exports: Mutex<Vec<(String, athena_core::export::Format)>>,
    /// The composer's footer: each thread's controls (a thread without set ones gets the default).
    controls: Arc<Mutex<HashMap<String, Controls>>>,
    choices: Mutex<ModelChoices>,
    /// How many times the model list was read, and whether the next reads fail (CP8.10).
    choice_reads: Mutex<usize>,
    choices_fail: Mutex<Option<String>>,
    history_fails: Mutex<HashMap<String, String>>,
    /// What [`Backend::agent_choices`] answers, and how often it was asked.
    agents: Mutex<(Vec<AgentChoice>, usize)>,
    /// What [`Backend::retrying`] answers.
    retrying: Mutex<Option<athena_core::RetryEvent>>,
    /// What [`Backend::subagent_log`] answers, by call and task, and how often it was asked.
    subagent_logs: Mutex<HashMap<(String, usize), SubagentLog>>,
    subagent_reads: Mutex<usize>,
    /// What the composer asked for, in order.
    composer_log: Mutex<Vec<ComposerOp>>,
    /// The `@` menu's entries (those whose text holds the word asked for are returned).
    paths: Mutex<Vec<Suggestion>>,
    /// The `/` menu's entries from the core.
    catalog: Mutex<Vec<CommandSpec>>,
    /// What is checked out, by thread id or project id; and how often it was asked.
    checkouts: Mutex<HashMap<String, athena_core::git::Checkout>>,
    checkout_reads: Mutex<usize>,
    limits: Mutex<attach::Limits>,
    copies: crate::thread::composer::data::RunningCopies,
    /// Answers of commands set by a test; a command without one answers with a line of output.
    answers: Mutex<HashMap<String, CommandAnswer>>,
    /// The questions [`FixtureBackend::ask`] opened and no answer closed yet, with the session
    /// and kind their `Settled` carries.
    open_asks: Mutex<HashMap<String, (String, athena_core::QuestionKind)>>,
    /// The questions an answer reached (a second answer is "no longer open").
    answered_asks: Mutex<std::collections::HashSet<String>>,
    /// The right panel's diff: what each scope answers, and what was asked of it.
    diffs: Mutex<crate::panel::fixture::FixtureDiffs>,
    /// The Files tab's project: what it answers, and what was asked of it.
    project: Mutex<crate::panel::fixture_files::FixtureFiles>,
    /// The editor the model handed over, and each editor a file was opened with.
    editor: Mutex<Editor>,
    editors_used: Mutex<Vec<Editor>>,
    /// The thread details card's operations that reached the fixture: `open <session> <editor>`
    /// and `push <session>`, and a failure the next push answers with.
    folder_ops: Mutex<Vec<String>>,
    push_failure: Mutex<Option<String>>,
    branches: Mutex<FixtureBranches>,
    /// The Python row and menu's fake data and what was asked of them (CP11.4).
    python: Mutex<FixturePython>,
    /// The editors "found on this machine" (Zed and VS Code unless a test or story sets others)
    /// and how many times they were looked for again.
    found_editors: Mutex<(Vec<EditorChoice>, usize)>,
    /// The settings screens' fake data and what was asked of it.
    settings: Arc<crate::settings::fixture::FixtureSettings>,
}

/// A composer operation that reached a [`FixtureBackend`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerOp {
    /// A send, with the picks it carried.
    Send {
        session: String,
        request: SendRequest,
        picks: Picks,
    },
    Stop(String),
    RetryNow(String),
    /// The user went to this request before the others.
    BringAsk(String),
    /// A background command's Stop.
    KillProcess { session: String, id: String },
    /// A subagent's Stop, and a message to it.
    StopSubagent { session: String, id: String },
    MessageSubagent {
        session: String,
        call: String,
        index: usize,
        text: String,
        /// The requests it declines.
        declines: Vec<String>,
    },
    /// `/compact`, with what the summary should keep.
    Compact {
        session: String,
        focus: String,
    },
    Queue {
        session: String,
        op: QueueOp,
    },
    Pick {
        session: String,
        pick: Pick,
    },
    /// A new thread in `project`, with the model chosen for it.
    Create {
        project: String,
        model: Option<(String, String)>,
    },
    /// The same with an agent (CP11.26).
    CreateAs {
        project: String,
        model: Option<(String, String)>,
        agent: String,
    },
    DefaultModel {
        provider: String,
        model: String,
    },
    /// The `@` menu asked for `word`.
    Complete {
        scope: CompletionScope,
        word: String,
    },
    /// A command was run.
    Command {
        session: Option<String>,
        name: String,
        argument: String,
    },
    /// An attachment was read for the strip.
    Prepare(AttachmentSource),
    /// An approval or a clarify question was answered.
    Answer { prompt_id: String, answer: Answer },
}

/// An action on a turn or a message that reached a [`FixtureBackend`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadOp {
    /// An edited message was sent; `agreed`: the user was asked first and said yes.
    Edit {
        sent: SentMessage,
        request: SendRequest,
        agreed: bool,
    },
    Retry { session: String, user_row: usize },
    Branch { session: String, through_row: usize },
}

/// The fixture's Python environments and what was asked of them. The row is hidden until a test
/// or story gives some ([`FixtureBackend::set_python`]).
#[derive(Default)]
pub struct FixturePython {
    row: PythonRow,
    menu: PythonMenu,
    ops: Vec<String>,
    /// What "Add Virtual Environment" resolves a path to (else: "nothing there").
    resolved: Option<PythonResolved>,
}

/// The fixture's branches and what was asked of them.
#[derive(Default)]
pub struct FixtureBranches {
    list: Branches,
    ops: Vec<String>,
    failure: Option<String>,
    unmerged: std::collections::HashSet<String>,
}

impl FixtureBackend {
    pub fn new(snapshot: Snapshot) -> Arc<Self> {
        let player = Player::default();
        *player.state.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
        Arc::new(Self {
            state: player.state.clone(),
            log: Mutex::default(),
            failure: Mutex::default(),
            removal_blocked: Mutex::default(),
            removed: Mutex::default(),
            discarded: Mutex::default(),
            sender: player.sender.clone(),
            histories: player.histories.clone(),
            processes: Mutex::default(),
            children: Mutex::default(),
            rests: Mutex::default(),
            gone_on: Mutex::default(),
            starts_subagents: Mutex::default(),
            loaded: Mutex::default(),
            todo_lists: Mutex::default(),
            pages: Mutex::default(),
            sent: Mutex::default(),
            thread_ops: Mutex::default(),
            edit_effects: Mutex::default(),
            headers: Mutex::default(),
            header_reads: Mutex::default(),
            held_git: Mutex::default(),
            draft_places: Mutex::default(),
            git_reads: Mutex::default(),
            control_reads: Mutex::default(),
            exports: Mutex::default(),
            controls: player.controls.clone(),
            choices: Mutex::new(Self::default_choices()),
            choice_reads: Mutex::new(0),
            choices_fail: Mutex::new(None),
            history_fails: Mutex::default(),
            agents: Mutex::default(),
            composer_log: Mutex::default(),
            retrying: Mutex::default(),
            subagent_logs: Mutex::default(),
            subagent_reads: Mutex::default(),
            paths: Mutex::new(Self::default_paths()),
            catalog: Mutex::new(Self::default_catalog()),
            checkouts: Mutex::new(HashMap::new()),
            checkout_reads: Mutex::new(0),
            limits: Mutex::default(),
            copies: Default::default(),
            answers: Mutex::default(),
            open_asks: Mutex::default(),
            answered_asks: Mutex::default(),
            diffs: Mutex::new(crate::panel::fixture::FixtureDiffs::sample()),
            project: Mutex::new(crate::panel::fixture_files::FixtureFiles::sample()),
            editor: Mutex::default(),
            editors_used: Mutex::default(),
            folder_ops: Mutex::default(),
            push_failure: Mutex::default(),
            branches: Mutex::new(FixtureBranches {
                list: Self::sample_branches(),
                ..FixtureBranches::default()
            }),
            python: Mutex::default(),
            found_editors: Mutex::new((vec![EditorChoice::zed(), EditorChoice::vs_code()], 0)),
            settings: Arc::new(crate::settings::fixture::FixtureSettings::sample()),
            player,
        })
    }

    /// The settings screens' fake data and what was asked of it.
    pub fn settings_fixture(&self) -> &Arc<crate::settings::fixture::FixtureSettings> {
        &self.settings
    }

    /// The editor the model last handed over.
    pub fn editor(&self) -> Editor {
        self.editor.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The thread details' operations that reached the fixture, in order (`open t1 zed`,
    /// `push t1`).
    pub fn folder_ops(&self) -> Vec<String> {
        self.folder_ops.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The editors the fixture "finds" from now on.
    pub fn set_editors(&self, editors: Vec<EditorChoice>) {
        self.found_editors.lock().unwrap_or_else(|e| e.into_inner()).0 = editors;
    }

    /// How many times the editors were looked for again (the menu opening, Settings opening).
    pub fn editor_refreshes(&self) -> usize {
        self.found_editors.lock().unwrap_or_else(|e| e.into_inner()).1
    }

    /// The branches the fixture lists from now on (the default is [`Self::sample_branches`]).
    pub fn set_branches(&self, branches: Branches) {
        self.branches.lock().unwrap_or_else(|e| e.into_inner()).list = branches;
    }

    /// The Python row and menu from now on (the row shows when `row.visible`).
    pub fn set_python(&self, row: PythonRow, menu: PythonMenu) {
        let mut python = self.python.lock().unwrap_or_else(|e| e.into_inner());
        python.row = row;
        python.menu = menu;
    }

    /// What "Add Virtual Environment" resolves any path to.
    pub fn set_python_resolved(&self, resolved: Option<PythonResolved>) {
        self.python.lock().unwrap_or_else(|e| e.into_inner()).resolved = resolved;
    }

    /// The Python calls that reached the fixture (`choose t1 <name>`, `add t1 <name> Project`,
    /// `remove t1 <name>`, `resolve t1 <path>`).
    pub fn python_ops(&self) -> Vec<String> {
        self.python.lock().unwrap_or_else(|e| e.into_inner()).ops.clone()
    }

    /// A sample: a uv project's environment chosen, one added for the project, a conda one.
    pub fn sample_python() -> (PythonRow, PythonMenu) {
        let toolchain = |name: &str, path: &str, kind| Toolchain {
            name: name.to_string(),
            path: path.to_string(),
            environment: athena_core::python_env::Environment {
                kind: Some(kind),
                executable: Some(PathBuf::from(path)),
                ..Default::default()
            },
        };
        use athena_core::python_env::Kind;
        let uv = toolchain(
            "Python 3.12.7 (athena; uv)",
            r"C:\Users\me\code\athena\.venv\Scripts\python.exe",
            Kind::Uv,
        );
        let tools = toolchain(
            "Tools env",
            r"C:\Users\me\code\athena\tools\env\Scripts\python.exe",
            Kind::Venv,
        );
        let conda = toolchain(
            "Python 3.11.9 (ml; Conda)",
            r"C:\Users\me\miniconda3\envs\ml\python.exe",
            Kind::Conda,
        );
        let base = toolchain(
            "Python 3.12.2 (base; Conda)",
            r"C:\Users\me\miniconda3\python.exe",
            Kind::Conda,
        );
        let row = PythonRow {
            visible: true,
            active: Some(uv.clone()),
            suggested: None,
            warning: None,
        };
        let menu = PythonMenu {
            placeholder: "Select a virtual environment for the project root…".into(),
            root: r"C:\Users\me\code\athena".into(),
            subproject: String::new(),
            added: vec![(tools, PythonScope::Project)],
            found: vec![uv.clone(), conda, base],
            active: Some(uv),
            suggested: None,
        };
        (row, menu)
    }

    /// The branch calls that reached the fixture, in order (`switch t1 main`, `create t1 x`,
    /// `delete t1 x`).
    pub fn branch_ops(&self) -> Vec<String> {
        self.branches.lock().unwrap_or_else(|e| e.into_inner()).ops.clone()
    }

    /// The next switch or create fails with `why`.
    pub fn fail_switch(&self, why: &str) {
        self.branches.lock().unwrap_or_else(|e| e.into_inner()).failure = Some(why.to_string());
    }

    /// `name` holds work of its own: only a forced delete removes it.
    pub fn set_unmerged(&self, name: &str) {
        self.branches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unmerged
            .insert(name.to_string());
    }

    /// The sample list: two local branches with `main` current, one remote.
    pub fn sample_branches() -> Branches {
        let day = 86_400;
        let now = crate::model::fixture::NOW_MS / 1000;
        let branch = |name: &str, remote: bool, current: bool, ago: i64, subject: &str| {
            athena_core::git::Branch {
                name: name.to_string(),
                remote,
                current,
                committed: now - ago,
                subject: subject.to_string(),
            }
        };
        Branches {
            branches: vec![
                branch("main", false, true, 7_200, "Keep the header in step with git"),
                branch("feature/search", false, false, day, "Search the whole thread"),
                branch("fix/scroll-jump", false, false, 9 * day, "Hold the reading position"),
                branch("origin/release", true, false, 3 * day, "Version 0.5.5"),
            ],
            default_branch: Some("main".to_string()),
        }
    }

    /// Checks `name` out in the thread's fixture header, as a real checkout would show.
    fn check_out(&self, session: &str, name: &str) -> Result<(), String> {
        if let Some(why) = self
            .branches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .failure
            .take()
        {
            return Err(why);
        }
        {
            let mut branches = self.branches.lock().unwrap_or_else(|e| e.into_inner());
            for b in &mut branches.list.branches {
                b.current = b.name == name;
            }
        }
        let known = self
            .headers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .or_else(|| self.default_header(session));
        if let Some(mut info) = known {
            if let GitState::Repo(git) = &mut info.git {
                git.branch = Some(name.to_string());
                git.detached = false;
                (git.upstream, git.ahead, git.behind) = (None, 0, 0);
            }
            self.set_header(session, info);
        }
        Ok(())
    }

    /// The checkout of a new thread's folder: the refusal once, else its branch changes.
    fn check_out_draft(&self, project: &str, name: &str) -> Result<(), String> {
        let why = self.branches.lock().unwrap_or_else(|e| e.into_inner()).failure.take();
        if let Some(why) = why {
            return Err(why);
        }
        for b in &mut self.branches.lock().unwrap_or_else(|e| e.into_inner()).list.branches {
            b.current = b.name == name;
        }
        let mut places = self.draft_places.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(DraftPlace { git: GitState::Repo(git), .. }) = places.get_mut(project) {
            git.branch = Some(name.to_string());
        }
        Ok(())
    }

    /// Gives a project's new-thread screen this folder and git state.
    pub fn set_draft_place(&self, project: &str, place: DraftPlace) {
        self.draft_places
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(project.to_string(), place);
    }

    fn log_branch(&self, op: String) {
        self.branches.lock().unwrap_or_else(|e| e.into_inner()).ops.push(op);
    }

    /// The next push fails with `why`.
    pub fn fail_push(&self, why: &str) {
        *self.push_failure.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_string());
    }

    /// The editor each opened file used, in order.
    pub fn editors_used(&self) -> Vec<Editor> {
        self.editors_used.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The right panel's fake repository (what each scope answers, what was asked of it).
    pub fn diffs(&self) -> std::sync::MutexGuard<'_, crate::panel::fixture::FixtureDiffs> {
        self.diffs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The Files tab's fake project (what it answers, what was asked of it).
    pub fn project(&self) -> std::sync::MutexGuard<'_, crate::panel::fixture_files::FixtureFiles> {
        self.project.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The models a fixture offers: two providers, a handful of models.
    pub fn default_choices() -> ModelChoices {
        let entry = |provider: &str, name: &str, model: &str| ModelEntry {
            provider: provider.into(),
            provider_name: name.into(),
            model: model.into(),
            name: None,
        };
        ModelChoices {
            entries: vec![
                entry("fixture", "Fixture", "fixture-model"),
                entry("fixture", "Fixture", "fixture-large"),
                entry("local", "Local", "qwen3-coder"),
                entry("local", "Local", "llama-3.3-70b"),
            ],
        }
    }

    /// The files the `@` menu offers in the fixture.
    pub fn default_paths() -> Vec<Suggestion> {
        let items = [
            ("@file:src/main.rs", "main.rs", "src"),
            ("@file:src/lib.rs", "lib.rs", "src"),
            ("@file:README.md", "README.md", ""),
            ("@file:Cargo.toml", "Cargo.toml", ""),
            ("@folder:src/", "src/", "dir"),
            ("@folder:docs/", "docs/", "dir"),
        ];
        items
            .iter()
            .map(|(text, display, meta)| Suggestion::from_item(text, display, meta))
            .collect()
    }

    /// The core's commands in the fixture.
    pub fn default_catalog() -> Vec<CommandSpec> {
        vec![
            CommandSpec::from_core(
                "plan",
                "Write a markdown implementation plan without executing anything",
                CommandOrigin::Builtin,
            ),
            CommandSpec::from_core(
                "review",
                "Spawn an independent subagent to review the work just discussed",
                CommandOrigin::Builtin,
            ),
            CommandSpec::from_core(
                "init",
                "Generate or update AGENTS.md project instructions from a repo scan",
                CommandOrigin::Builtin,
            ),
            CommandSpec::from_core(
                "deploy-checklist",
                "Walk through the release checklist",
                CommandOrigin::Skill,
            ),
        ]
    }

    /// The `@` menu's entries.
    pub fn set_paths(&self, paths: Vec<Suggestion>) {
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = paths;
    }

    /// What is checked out for a thread or a project (`None`: no repository).
    pub fn set_checkout(&self, key: &str, checkout: Option<athena_core::git::Checkout>) {
        let mut checkouts = self.checkouts.lock().unwrap_or_else(|e| e.into_inner());
        match checkout {
            Some(checkout) => checkouts.insert(key.to_string(), checkout),
            None => checkouts.remove(key),
        };
    }

    /// Takes attachments up to `limits` instead of the defaults.
    pub fn set_attach_limits(&self, limits: attach::Limits) {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner()) = limits;
    }

    /// How often the checkout was asked.
    pub fn checkout_reads(&self) -> usize {
        *self
            .checkout_reads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The `/` menu's entries from the core.
    pub fn set_catalog(&self, catalog: Vec<CommandSpec>) {
        *self.catalog.lock().unwrap_or_else(|e| e.into_inner()) = catalog;
    }

    /// What `/name` answers.
    pub fn set_answer(&self, name: &str, answer: CommandAnswer) {
        self.answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_string(), answer);
    }

    /// What a thread's controls read before a test sets them: the fixture model, medium effort,
    /// the default mode, nothing queued, nothing running.
    pub fn default_controls() -> Controls {
        Controls {
            provider: "fixture".into(),
            provider_name: "Fixture".into(),
            model: "fixture-model".into(),
            effort: "medium".into(),
            ..Controls::default()
        }
    }

    /// Gives a thread these controls (the key `""` is the new-thread screen's).
    pub fn set_controls(&self, session: &str, controls: Controls) {
        self.controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), controls);
    }

    /// Changes a thread's controls in place.
    pub fn update_controls(&self, session: &str, f: impl FnOnce(&mut Controls)) {
        let mut all = self.controls.lock().unwrap_or_else(|e| e.into_inner());
        f(all
            .entry(session.to_string())
            .or_insert_with(Self::default_controls));
    }

    /// The model list the picker gets.
    pub fn set_choices(&self, choices: ModelChoices) {
        *self.choices.lock().unwrap_or_else(|e| e.into_inner()) = choices;
    }

    /// The agents the new-thread screen offers (CP11.26).
    pub fn set_agents(&self, agents: Vec<AgentChoice>) {
        self.agents.lock().unwrap_or_else(|e| e.into_inner()).0 = agents;
    }

    pub fn agent_reads(&self) -> usize {
        self.agents.lock().unwrap_or_else(|e| e.into_inner()).1
    }

    /// How many times the endpoints' models were read.
    pub fn choice_reads(&self) -> usize {
        *self.choice_reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes the next reads of the models fail with `why` (`None`: answer again).
    pub fn fail_choices(&self, why: Option<&str>) {
        *self.choices_fail.lock().unwrap_or_else(|e| e.into_inner()) = why.map(str::to_string);
    }

    /// Makes every read of `session`'s history fail with `why`, or succeed again (stories and
    /// tests).
    pub fn fail_history(&self, session: &str, why: Option<&str>) {
        let mut fails = self.history_fails.lock().unwrap_or_else(|e| e.into_inner());
        match why {
            Some(why) => fails.insert(session.to_string(), why.to_string()),
            None => fails.remove(session),
        };
    }

    /// What the composer asked for so far, in order.
    pub fn composer_ops(&self) -> Vec<ComposerOp> {
        self.composer_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn log_composer(&self, op: ComposerOp) {
        self.composer_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(op);
    }

    fn scripted_failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Gives a thread this header (folder, model, git state).
    pub fn set_header(&self, session: &str, info: HeaderInfo) {
        self.headers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), info);
    }

    /// How many times the header was read (the "not per frame" tests count it).
    pub fn control_reads(&self, session: &str) -> usize {
        self.control_reads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .copied()
            .unwrap_or(0)
    }

    pub fn header_reads(&self) -> usize {
        *self.header_reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How many git states were read (the second stage of the header, CP10.8).
    pub fn git_reads(&self) -> usize {
        *self.git_reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The exports asked for so far, as `(session, format)`.
    pub fn exports(&self) -> Vec<(String, athena_core::export::Format)> {
        self.exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// What a thread without a set header answers: its listed folder and branch, a model.
    pub fn default_header(&self, session: &str) -> Option<HeaderInfo> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let thread = state.threads.iter().find(|t| t.id == session)?;
        Some(HeaderInfo {
            cwd: thread.cwd.clone(),
            archived: false,
            agent: None,
            git: match &thread.branch {
                Some(branch) => GitState::Repo(GitSummary {
                    branch: Some(branch.clone()),
                    ..GitSummary::default()
                }),
                None => GitState::NoRepo,
            },
        })
    }

    /// Gives a thread this to-do list.
    pub fn set_todos(&self, session: &str, todos: Vec<athena_tools::TodoItem>) {
        self.todo_lists
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), todos);
    }

    /// Gives a thread these loaded skills.
    pub fn set_loaded_skills(&self, session: &str, skills: Vec<athena_core::loaded::ThreadSkill>) {
        self.loaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), skills);
    }

    /// What a thread opened during a turn is told of its failed request (CP11.14).
    pub fn set_retrying(&self, retry: Option<athena_core::RetryEvent>) {
        *self.retrying.lock().unwrap_or_else(|e| e.into_inner()) = retry;
    }

    /// Gives a `delegate_task` call's subagent this log ([`Backend::subagent_log`]).
    pub fn set_subagent_log(&self, log: SubagentLog) {
        self.subagent_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((log.call.clone(), log.index), log);
    }

    /// Gives a thread these background commands.
    pub fn set_background_processes(&self, session: &str, processes: Vec<ProcessSnapshot>) {
        self.processes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), processes);
    }

    /// Gives a thread these background subagents.
    pub fn set_background_subagents(&self, session: &str, children: Vec<BackgroundChild>) {
        self.children
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), children);
    }

    /// Says how a thread's background work stands.
    pub fn set_background_rest(&self, session: &str, rest: Rest) {
        let mut rests = self.rests.lock().unwrap_or_else(|e| e.into_inner());
        rests.insert(session.to_string(), rest);
    }

    /// These subagents went on after they had ended.
    pub fn set_gone_on(&self, children: Vec<(String, usize)>) {
        *self.gone_on.lock().unwrap_or_else(|e| e.into_inner()) = children;
    }

    /// Whether a message to a subagent makes it go on, or is read by it as it runs (tests).
    pub fn starts_subagents(&self, starts: bool) {
        *self.starts_subagents.lock().unwrap_or_else(|e| e.into_inner()) = starts;
    }

    /// How many times a subagent's log was read.
    pub fn subagent_reads(&self) -> usize {
        *self.subagent_reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Gives a thread this history.
    pub fn set_history(&self, session: &str, items: Vec<HistoryItem>) {
        self.histories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.to_string(), Arc::new(items));
    }

    /// The pages asked for so far, as `(session, before)`.
    pub fn pages(&self) -> Vec<(String, Option<usize>)> {
        self.pages.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The prompts sent so far, as `(session, text)`.
    pub fn sent(&self) -> Vec<(String, String)> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Makes a sent prompt play `recording`'s turn, one event every
    /// [`REPLAY_STEP`], as a mock provider's turn would arrive.
    pub fn replay_on_submit(&self, recording: Recording) {
        self.player.set_recording(recording, Pace::Every(REPLAY_STEP));
    }

    /// The same, but the turn goes on only with [`Self::play`] (tests).
    pub fn replay_by_hand(&self, recording: Recording) {
        self.player.set_recording(recording, Pace::ByHand);
    }

    /// Plays the next `events` events of `session`'s replayed turn; false once it has ended.
    pub fn play(&self, session: &str, events: usize) -> bool {
        (0..events).all(|_| self.player.step(session))
    }

    /// Records a sent prompt, and with a replay set starts its turn.
    fn submit_prompt(&self, session: &str, text: &str, prompt: Prompt) -> Result<(), String> {
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((session.to_string(), text.to_string()));
        if let Some(message) = &*self.failure.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(message.clone());
        }
        self.player.start(session, prompt);
        Ok(())
    }

    /// What the next edited messages do besides cutting the thread.
    pub fn set_edit_effects(&self, effects: EditEffects) {
        *self.edit_effects.lock().unwrap_or_else(|e| e.into_inner()) = effects;
    }

    /// The fixture's history of `session`, each typed message with its row.
    fn items_of(&self, session: &str) -> Vec<HistoryItem> {
        let histories = self.histories.lock().unwrap_or_else(|e| e.into_inner());
        super::fixture::with_rows(match histories.get(session) {
            Some(items) => items.to_vec(),
            None => super::fixture::history(session),
        })
    }

    /// The actions received so far (Retry, Branch, an edited message), in order.
    pub fn thread_ops(&self) -> Vec<ThreadOp> {
        self.thread_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The edits received so far, in order.
    pub fn ops(&self) -> Vec<Op> {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Makes project removals wait for `why` (`None`: nothing runs), as a thread with
    /// background work would.
    pub fn block_removal(&self, why: Option<&str>) {
        *self.removal_blocked.lock().unwrap_or_else(|e| e.into_inner()) = why.map(str::to_string);
    }

    /// Makes the next edits fail with `message` (`None`: work again).
    pub fn fail_with(&self, message: Option<&str>) {
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = message.map(str::to_string);
    }

    /// Opens a question as the core would: sends its `ApprovalRequested`, `ClarifyRequested` or
    /// `ModelsRequested` event and remembers it, so [`Backend::answer`] closes it with a `Settled` and a second
    /// answer finds it closed.
    pub fn ask(&self, event: CoreEvent) {
        let kind = match &event {
            CoreEvent::ApprovalRequested { .. } => athena_core::QuestionKind::Approval,
            CoreEvent::ClarifyRequested { .. } => athena_core::QuestionKind::Clarify,
            CoreEvent::ModelsRequested { .. } => athena_core::QuestionKind::Models,
            _ => return,
        };
        let prompt_id = match &event {
            CoreEvent::ApprovalRequested { prompt_id, .. }
            | CoreEvent::ClarifyRequested { prompt_id, .. }
            | CoreEvent::ModelsRequested { prompt_id, .. } => prompt_id.clone(),
            _ => return,
        };
        self.open_asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(prompt_id, (event.session_id().to_string(), kind));
        self.emit(event);
    }

    /// Sends a core event to whoever subscribed ([`Backend::events`]).
    pub fn emit(&self, event: CoreEvent) {
        if let Some(sender) = &*self.sender.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = sender.send(event);
        }
    }

    /// Replaces the list (a thread started working, a new one appeared).
    pub fn set_snapshot(&self, snapshot: Snapshot) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
    }

    /// Changes the stored list in place.
    pub fn update(&self, f: impl FnOnce(&mut Snapshot)) {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

impl FixtureBackend {
    /// What a replayed turn of `request` starts from.
    fn prompt_of(request: &SendRequest) -> Prompt {
        Prompt {
            admission_id: request.admission_id.clone(),
            text: request.shown_text().to_string(),
            skills: request.skills.clone(),
            images: crate::thread::composer::ComposerModel::row_images(&request.attachments),
            files: crate::thread::composer::ComposerModel::row_files(&request.attachments),
            stored: false,
        }
    }

    /// The thread a fixture's create makes.
    fn add_thread(&self, project: &str) -> Result<String, String> {
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let id = format!("new-{}", state.threads.len() + 1);
        let cwd = state
            .project(project)
            .and_then(|p| p.path.clone())
            .unwrap_or_default();
        state.threads.push(crate::sidebar::data::ThreadItem {
            id: id.clone(),
            title: String::new(),
            project: project.to_string(),
            cwd,
            pinned: false,
            updated_ms: crate::model::fixture::NOW_MS,
            working: false,
            waiting: false,
            asking: false,
            branch: None,
            subagents: 0,
            awaits: false,
        });
        drop(state);
        self.set_history(&id, Vec::new());
        Ok(id)
    }
}

impl Backend for FixtureBackend {
    fn snapshot(&self) -> Result<Snapshot, String> {
        Ok(self.state.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn run(&self, op: &Op) -> Result<(), String> {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(op.clone());
        if let Some(message) = &*self.failure.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(message.clone());
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut removed = self.removed.lock().unwrap_or_else(|e| e.into_inner());
        match op {
            Op::Archive { id } => {
                let threads = state.threads.iter().filter(|t| t.id == *id);
                removed.insert(id.clone(), (None, threads.cloned().collect()));
            }
            Op::RemoveProject { id } => {
                let at = state.projects.iter().position(|p| p.id == *id);
                let project = at.map(|at| (at, state.projects[at].clone()));
                let threads = state.threads.iter().filter(|t| t.project == *id);
                removed.insert(id.clone(), (project, threads.cloned().collect()));
            }
            Op::Restore { id, .. } | Op::RestoreProject { id } => {
                let Some((project, threads)) = removed.remove(id) else {
                    return Err("It can't be brought back any more.".to_string());
                };
                if let Some((at, project)) = project {
                    let at = at.min(state.projects.len());
                    state.projects.insert(at, project);
                }
                state.threads.extend(threads);
                // Newest first, as the list is read.
                state.threads.sort_by_key(|t| std::cmp::Reverse(t.updated_ms));
            }
            _ => {}
        }
        state.apply(op);
        Ok(())
    }

    fn project_removal(&self, id: &str) -> Result<ProjectRemoval, String> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let threads = || state.threads.iter().filter(|t| t.project == id);
        // As the core does: a running thread first, then the background work a test set.
        let running = threads().find(|t| t.working || t.waiting).map(|t| {
            format!(
                "\"{}\" is running. Stop it, then remove the project.",
                t.display_title()
            )
        });
        let blocked = running.or_else(|| {
            self.removal_blocked
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        });
        Ok(ProjectRemoval {
            threads: threads().count(),
            blocked,
        })
    }

    fn events(&self) -> Option<mpsc::UnboundedReceiver<CoreEvent>> {
        let (sender, receiver) = mpsc::unbounded_channel();
        *self.sender.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender);
        Some(receiver)
    }

    fn history(
        &self,
        session: &str,
        before: Option<usize>,
        limit: usize,
    ) -> Result<HistoryPage, String> {
        self.pages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((session.to_string(), before));
        if let Some(why) = self
            .history_fails
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
        {
            return Err(why.clone());
        }
        let items = self
            .histories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .unwrap_or_else(|| Arc::new(super::fixture::history(session)));
        Ok(page(
            &super::fixture::with_rows(items.to_vec()),
            before,
            limit,
        ))
    }

    fn todos(&self, session: &str) -> Result<Vec<athena_tools::TodoItem>, String> {
        Ok(self
            .todo_lists
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .unwrap_or_default())
    }

    fn loaded_skills(
        &self,
        session: &str,
    ) -> Result<Vec<athena_core::loaded::ThreadSkill>, String> {
        Ok(self
            .loaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .unwrap_or_default())
    }

    fn delegations(&self, session: &str) -> Result<Vec<HistoryItem>, String> {
        let mut items = self.items_of(session);
        items.retain(|item| {
            matches!(item, HistoryItem::Tool { name, .. } if name == "delegate_task")
        });
        Ok(items)
    }

    /// The typed messages of the fixture history, as the core's index lists them.
    fn user_messages(
        &self,
        session: &str,
    ) -> Result<Vec<athena_core::transcript::UserMessage>, String> {
        let items = self.items_of(session);
        let compaction = items
            .iter()
            .rposition(|item| matches!(item, HistoryItem::Compaction { .. }));
        Ok(items
            .into_iter()
            .enumerate()
            .filter_map(|(ix, item)| match item {
                HistoryItem::User {
                    text,
                    at_ms,
                    row: Some(row),
                    ..
                } => Some(athena_core::transcript::UserMessage {
                    row,
                    text,
                    at_ms,
                    compacted: compaction.is_some_and(|at| at >= ix),
                }),
                _ => None,
            })
            .collect())
    }

    /// The first message of each fixture thread that holds the query, newest thread first.
    fn search_threads(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<athena_core::find::ThreadMatch>, String> {
        let query = query.trim();
        if query.chars().count() < athena_core::find::MIN_QUERY_CHARS {
            return Ok(Vec::new());
        }
        let mut threads = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .threads
            .clone();
        threads.sort_by_key(|t| std::cmp::Reverse(t.updated_ms));
        let found = threads.into_iter().filter_map(|thread| {
            let hit = self
                .find_in_thread(&thread.id, query, false)
                .ok()?
                .hits
                .into_iter()
                .next()?;
            Some(athena_core::find::ThreadMatch {
                session_id: thread.id,
                speaker: hit.speaker,
                query: query.to_string(),
                turn_row: hit.turn_row,
                reply: hit.reply,
                line: hit.line,
                line_range: hit.line_range,
            })
        });
        Ok(found.take(limit).collect())
    }

    /// The core's search over the fixture history's messages, placed as the core places them
    /// (a reply by its turn's typed message and its place among the turn's replies).
    fn find_in_thread(
        &self,
        session: &str,
        query: &str,
        case_sensitive: bool,
    ) -> Result<athena_core::find::Found, String> {
        use athena_core::{find::Shown, transcript::Speaker};
        let items = self
            .histories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .unwrap_or_else(|| Arc::new(super::fixture::history(session)));
        let (mut turn, mut reply) = (None, 0);
        let mut shown = Vec::new();
        for item in super::fixture::with_rows(items.to_vec()) {
            match item {
                HistoryItem::User { text, row, .. } => {
                    (turn, reply) = (row, 0);
                    shown.push(Shown {
                        speaker: Speaker::User,
                        text,
                        turn_row: turn,
                        reply: None,
                    });
                }
                HistoryItem::Assistant { text, .. } if !text.trim().is_empty() => {
                    shown.push(Shown {
                        speaker: Speaker::Assistant,
                        text,
                        turn_row: turn,
                        reply: Some(reply),
                    });
                    reply += 1;
                }
                _ => {}
            }
        }
        Ok(athena_core::find::search(&shown, query, case_sensitive))
    }

    /// Records the retry and, as the core does, keeps the history up to the retried prompt (the
    /// prompt is stored again by the new turn).
    fn retry(&self, session: &str, user_row: usize, _shown: RetryShown<'_>) -> Result<(), String> {
        self.thread_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(ThreadOp::Retry {
                session: session.to_string(),
                user_row,
            });
        if let Some(message) = &*self.failure.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(message.clone());
        }
        let mut items = self.items_of(session);
        if let Some(at) = items
            .iter()
            .position(|i| matches!(i, HistoryItem::User { row: Some(r), .. } if *r == user_row))
        {
            items.truncate(at + 1);
        }
        self.set_history(session, items);
        let prompt = Prompt {
            admission_id: "replay".into(),
            stored: true,
            ..Prompt::default()
        };
        self.player.start(session, prompt);
        Ok(())
    }

    /// Records the edit and, as the core does, asks first about what stays as it is; else the
    /// history is cut before the message and ends in the new one.
    fn edit_prompt(
        &self,
        sent: &SentMessage,
        request: &SendRequest,
        agreed: Option<&EditEffects>,
    ) -> Result<Resent, String> {
        self.thread_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(ThreadOp::Edit {
                sent: sent.clone(),
                request: request.clone(),
                agreed: agreed.is_some(),
            });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        let effects = self
            .edit_effects
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if effects.leaves_something() && agreed != Some(&effects) {
            return Ok(Resent::Ask(Box::new(effects)));
        }
        let mut items = self.items_of(&sent.session);
        let at = items
            .iter()
            .position(|i| matches!(i, HistoryItem::User { row: Some(r), .. } if *r == sent.row))
            .ok_or("That message is no longer in the thread.")?;
        items.truncate(at);
        items.push(HistoryItem::User {
            text: request.shown_text().to_string(),
            images: crate::thread::composer::ComposerModel::row_images(&request.attachments),
            files: crate::thread::composer::ComposerModel::row_files(&request.attachments),
            at_ms: super::fixture::NOW_MS,
            row: Some(sent.row),
            skills: request.skills.clone(),
        });
        self.set_history(&sent.session, items);
        // A replay set with `replay_on_submit` plays out; the history holds the message.
        let prompt = Prompt {
            stored: true,
            ..Self::prompt_of(request)
        };
        self.submit_prompt(&sent.session, &request.text, prompt)?;
        Ok(Resent::Sent {
            put_back: effects.put_back,
        })
    }

    fn sent_attachments(
        &self,
        sent: &SentMessage,
    ) -> Result<Vec<Result<Prepared, Refusal>>, String> {
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        let limits = self.attach_limits();
        let found = self
            .items_of(&sent.session)
            .into_iter()
            .find_map(|item| match item {
                HistoryItem::User {
                    row, images, files, ..
                } if row == Some(sent.row) => Some((images, files)),
                _ => None,
            });
        let (images, files) = found.ok_or("That message is no longer in the thread.")?;
        let images = images
            .into_iter()
            .map(|image| attach::prepare_bytes(image.bytes.to_vec(), &image.name, &limits));
        // The fixture has no such files on disk.
        let files = files.into_iter().map(|file| {
            let size = file
                .size
                .ok_or_else(|| Refusal(format!("{}: No such file.", file.name)))?;
            let source = attach::Source::Path(PathBuf::from("/fixture").join(&file.name));
            Ok(Prepared {
                key: attach::duplicate_key(&source),
                name: file.name,
                size: size as usize,
                kind: attach::Kind::File,
                source,
                thumb: None,
            })
        });
        Ok(images.chain(files).collect())
    }

    fn branch(&self, session: &str, through_row: usize) -> Result<String, String> {
        self.thread_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(ThreadOp::Branch {
                session: session.to_string(),
                through_row,
            });
        if let Some(message) = &*self.failure.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(message.clone());
        }
        // The branch is a new thread beside its parent, titled as the core would.
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let child = format!("{session}-branch");
        if let Some(parent) = state.threads.iter().find(|t| t.id == session).cloned() {
            let mut thread = parent;
            thread.id = child.clone();
            thread.title = format!("{} (branch)", thread.title);
            thread.pinned = false;
            thread.working = false;
            thread.waiting = false;
            state.threads.push(thread);
        }
        Ok(child)
    }

    fn header_info(&self, session: &str) -> Result<HeaderInfo, String> {
        *self.header_reads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        if let Some(info) = self
            .headers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
        {
            return Ok(info.clone());
        }
        self.default_header(session)
            .ok_or_else(|| "That thread no longer exists.".to_string())
    }

    fn header_record(&self, session: &str) -> Result<HeaderInfo, String> {
        let mut info = self.header_info(session)?;
        // The git state waits for its own stage, as the core's does.
        let git = std::mem::replace(&mut info.git, GitState::Pending);
        self.held_git
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(info.cwd.clone(), git);
        Ok(info)
    }

    fn header_git(&self, cwd: &str) -> GitState {
        *self.git_reads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.held_git
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(cwd)
            .cloned()
            .unwrap_or(GitState::NoRepo)
    }

    fn export(
        &self,
        session: &str,
        format: athena_core::export::Format,
    ) -> Result<Exported, String> {
        self.exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((session.to_string(), format));
        if let Some(message) = &*self.failure.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(message.clone());
        }
        let title = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .thread(session)
            .map(|t| t.display_title().to_string())
            .ok_or_else(|| "That thread no longer exists.".to_string())?;
        Ok(Exported {
            content: format!("# {title}\n"),
            file_name: format!("athena-{session}.{}", format.extension()),
        })
    }

    fn submit(&self, session: &str, text: &str) -> Result<(), String> {
        let prompt = Prompt {
            admission_id: "replay".into(),
            text: text.to_string(),
            ..Prompt::default()
        };
        self.submit_prompt(session, text, prompt)
    }

    fn is_running(&self, session: &str) -> bool {
        self.player.plays(session)
            || self
                .controls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(session)
                .is_some_and(|c| c.running)
    }

    fn controls(&self, session: &str) -> Result<Controls, String> {
        *self
            .control_reads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(session.to_string())
            .or_default() += 1;
        let mut controls = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .unwrap_or_else(Self::default_controls);
        controls.running |= self.player.plays(session);
        Ok(controls)
    }

    fn draft_controls(&self) -> Result<Controls, String> {
        Ok(self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get("")
            .cloned()
            .unwrap_or_else(Self::default_controls))
    }

    fn model_choices(&self, _session: Option<&str>) -> Result<ModelChoices, String> {
        *self.choice_reads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        if let Some(why) = self
            .choices_fail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(why);
        }
        Ok(self
            .choices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn agent_choices(&self, _project: &str) -> Result<Vec<AgentChoice>, String> {
        let mut agents = self.agents.lock().unwrap_or_else(|e| e.into_inner());
        agents.1 += 1;
        Ok(agents.0.clone())
    }

    fn create_agent_thread(
        &self,
        project: &str,
        model: Option<(String, String)>,
        agent: &str,
    ) -> Result<String, String> {
        self.log_composer(ComposerOp::CreateAs {
            project: project.to_string(),
            model,
            agent: agent.to_string(),
        });
        self.add_thread(project)
    }

    fn create_thread(
        &self,
        project: &str,
        model: Option<(String, String)>,
    ) -> Result<String, String> {
        self.log_composer(ComposerOp::Create {
            project: project.to_string(),
            model,
        });
        self.add_thread(project)
    }

    fn send(&self, session: &str, request: &SendRequest, picks: &Picks) -> Result<Sent, String> {
        self.log_composer(ComposerOp::Send {
            session: session.to_string(),
            request: request.clone(),
            picks: picks.clone(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        let running = self.is_running(session);
        if running && request.steer {
            return Ok(Sent::Steered);
        }
        if running {
            self.update_controls(session, |c| {
                c.queue.push(QueuedItem {
                    id: request.admission_id.clone(),
                    // As the core's reading of a prompt with skills: what was typed.
                    text: if request.skills.is_empty() {
                        request.text.clone()
                    } else {
                        request.shown_text().to_string()
                    },
                    skills: request.skills.clone(),
                    shown: false,
                    steer: false,
                    can_steer: true,
                })
            });
            self.emit(CoreEvent::QueueChanged {
                session_id: session.to_string(),
            });
            return Ok(Sent::Queued);
        }
        // Not running: it starts (a replay set with `replay_on_submit` plays out).
        self.submit_prompt(session, &request.text, Self::prompt_of(request))?;
        Ok(Sent::Started)
    }

    fn checkout(&self, scope: &CompletionScope) -> Option<athena_core::git::Checkout> {
        *self
            .checkout_reads
            .lock()
            .unwrap_or_else(|e| e.into_inner()) += 1;
        let (CompletionScope::Thread(key) | CompletionScope::Project(key)) = scope;
        self.checkouts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned()
    }

    fn complete_path(
        &self,
        scope: &CompletionScope,
        word: &str,
    ) -> Result<Vec<Suggestion>, String> {
        self.log_composer(ComposerOp::Complete {
            scope: scope.clone(),
            word: word.to_string(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        let lower = word.trim_start_matches('@').to_lowercase();
        let query = lower
            .strip_prefix("file:")
            .or_else(|| lower.strip_prefix("folder:"))
            .unwrap_or(&lower)
            .to_string();
        Ok(self
            .paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|s| query.is_empty() || s.text.to_lowercase().contains(&query))
            .cloned()
            .collect())
    }

    fn commands(&self) -> Result<Vec<CommandSpec>, String> {
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        Ok(self
            .catalog
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn run_command(
        &self,
        session: Option<&str>,
        name: &str,
        argument: &str,
        _skills: &[String],
    ) -> Result<CommandAnswer, String> {
        self.log_composer(ComposerOp::Command {
            session: session.map(str::to_string),
            name: name.to_string(),
            argument: argument.to_string(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        if let Some(answer) = self
            .answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
        {
            return Ok(answer.clone());
        }
        let known = self
            .catalog
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|c| c.name == name)
            || crate::thread::composer::mention::report_commands()
                .iter()
                .any(|c| c.name == name);
        Ok(if known {
            CommandAnswer::Output(
                format!("Output of /{name} {argument}")
                    .trim_end()
                    .to_string(),
            )
        } else {
            CommandAnswer::NotACommand
        })
    }

    /// The core's own form of such a message, the skills' texts made up; a skill with a scripted
    /// answer (`set_answer`) that is the whole message gives that.
    fn skill_prompt(&self, text: &str, skills: &[String]) -> Result<String, String> {
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        if let [name] = skills
            && let Some(CommandAnswer::Skill { message, .. }) = self
                .answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(name)
        {
            return Ok(message.clone());
        }
        let loaded: Vec<String> = skills.iter().map(|s| format!("[{s} loaded]")).collect();
        Ok(format!("{text}\n\n{}", loaded.join("\n")))
    }

    fn skill_document(
        &self,
        _session: Option<&str>,
        name: &str,
    ) -> Result<athena_core::skills::SkillDocument, String> {
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        super::fixture::skill_document(name)
            .ok_or_else(|| format!("There is no skill named '{name}' any more."))
    }

    fn prepare_attachment(&self, source: &AttachmentSource) -> Result<Prepared, Refusal> {
        self.log_composer(ComposerOp::Prepare(source.clone()));
        let limits = self.attach_limits();
        match source {
            AttachmentSource::Path(path) => attach::prepare_path(path, &limits),
            AttachmentSource::Bytes { data, name } => {
                attach::prepare_bytes(data.to_vec(), name, &limits)
            }
        }
    }

    fn running_copies(&self) -> Option<&crate::thread::composer::data::RunningCopies> {
        Some(&self.copies)
    }

    fn attach_limits(&self) -> attach::Limits {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stop(&self, session: &str) -> Result<(), String> {
        self.log_composer(ComposerOp::Stop(session.to_string()));
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        self.player.stop(session);
        Ok(())
    }

    fn retrying(&self, _session: &str) -> Option<athena_core::RetryEvent> {
        self.retrying.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn retry_now(&self, session: &str) {
        self.log_composer(ComposerOp::RetryNow(session.to_string()));
    }

    fn subagent_log(&self, _session: &str, call: &str, index: usize) -> Option<SubagentLog> {
        *self.subagent_reads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.subagent_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(call.to_string(), index))
            .cloned()
    }

    fn background_processes(&self, session: &str) -> Vec<ProcessSnapshot> {
        self.processes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
            .unwrap_or_default()
    }

    fn background_subagents(&self, session: &str) -> Vec<BackgroundChild> {
        let children = self.children.lock().unwrap_or_else(|e| e.into_inner());
        children.get(session).cloned().unwrap_or_default()
    }

    fn background_rest(&self, session: &str) -> Rest {
        let rests = self.rests.lock().unwrap_or_else(|e| e.into_inner());
        rests.get(session).copied().unwrap_or_default()
    }

    fn kill_process(&self, session: &str, id: &str) -> bool {
        self.log_composer(ComposerOp::KillProcess {
            session: session.to_string(),
            id: id.to_string(),
        });
        self.scripted_failure().is_none()
    }

    fn stop_subagent(&self, session: &str, id: &str) -> bool {
        self.log_composer(ComposerOp::StopSubagent {
            session: session.to_string(),
            id: id.to_string(),
        });
        self.scripted_failure().is_none()
    }

    fn subagents_gone_on(&self, _session: &str) -> Vec<(String, usize)> {
        self.gone_on.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn message_subagent(
        &self,
        session: &str,
        call: &str,
        index: usize,
        text: &str,
        declines: &[String],
    ) -> Messaged {
        self.log_composer(ComposerOp::MessageSubagent {
            session: session.to_string(),
            call: call.to_string(),
            index,
            text: text.to_string(),
            declines: declines.to_vec(),
        });
        if let Some(why) = self.scripted_failure() {
            return Messaged::Refused(why);
        }
        for prompt_id in declines {
            let mut open = self.open_asks.lock().unwrap_or_else(|e| e.into_inner());
            let asked = open.remove(prompt_id);
            drop(open);
            if let Some((session_id, kind)) = asked {
                let prompt_id = prompt_id.clone();
                self.emit(CoreEvent::Settled { session_id, prompt_id, kind });
            }
        }
        match *self.starts_subagents.lock().unwrap_or_else(|e| e.into_inner()) {
            true => Messaged::Started,
            false => Messaged::Steered(format!("sa-{index}")),
        }
    }

    /// Records the compaction and, as the core does when it works, plays its turn: started, the
    /// two status lines, ended, idle.
    fn compact(&self, session: &str, focus: &str) -> Result<(), String> {
        self.log_composer(ComposerOp::Compact {
            session: session.to_string(),
            focus: focus.to_string(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        if self.is_running(session) {
            return Err("A turn is running in this thread: compact it when it finishes.".into());
        }
        let session_id = session.to_string();
        let admission_id = "fixture-compact".to_string();
        self.emit(CoreEvent::TurnStarted {
            session_id: session_id.clone(),
            admission_id: admission_id.clone(),
        });
        for (kind, text) in [
            ("compacting", athena_core::stream::COMPACTING_ASKED_TEXT.to_string()),
            ("compacted", athena_core::stream::compacted_asked_text(1200)),
        ] {
            self.emit(CoreEvent::Status {
                session_id: session_id.clone(),
                kind: kind.into(),
                text,
            });
        }
        let status = athena_runtime::TurnStatus::Completed;
        self.emit(CoreEvent::TurnEnded {
            session_id: session_id.clone(),
            status: status.clone(),
            end: Box::new(athena_core::TurnEnd {
                session_id: session_id.clone(),
                admission_id,
                status,
                outcome: athena_core::Outcome::Complete,
                error: None,
                failure: None,
                failed_provider: String::new(),
                failed_model: String::new(),
                text: String::new(),
                partial: false,
                persisted: athena_core::transcript::PersistedTurn {
                    row_ids: Vec::new(),
                    user_row_ids: Vec::new(),
                    user_message_ids: Vec::new(),
                    final_assistant_row_id: None,
                },
                compaction: true,
                restored: false,
                files_left: Vec::new(),
            }),
        });
        self.emit(CoreEvent::Idle { session_id });
        Ok(())
    }

    fn queue_op(&self, session: &str, op: &QueueOp) -> Result<(), String> {
        self.log_composer(ComposerOp::Queue {
            session: session.to_string(),
            op: op.clone(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        // "Send now" while a replayed turn plays: it is stopped and the prompt runs.
        let next = match op {
            QueueOp::SendNow(id) if self.player.plays(session) => self
                .controls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(session)
                .and_then(|c| c.queue.iter().find(|q| &q.id == id).cloned()),
            _ => None,
        };
        self.update_controls(session, |c| match op {
            QueueOp::Remove(id) => {
                if let Some(at) = c.queue.iter().position(|q| &q.id == id) {
                    let item = c.queue.remove(at);
                    let mut held = self.discarded.lock().unwrap_or_else(|e| e.into_inner());
                    held.insert(id.clone(), (at, item));
                }
            }
            QueueOp::Restore(id) => {
                let mut held = self.discarded.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((at, item)) = held.remove(id) {
                    c.queue.insert(at.min(c.queue.len()), item);
                }
            }
            QueueOp::SendNow(id) => c.queue.retain(|q| &q.id != id),
            QueueOp::SetSteer { id, on } => {
                if let Some(item) = c.queue.iter_mut().find(|q| &q.id == id) {
                    item.steer = *on;
                }
            }
            QueueOp::Replace { id, text, new_id } => {
                if let Some(at) = c.queue.iter().position(|q| &q.id == id) {
                    let mut item = c.queue.remove(at);
                    // `skill_prompt`'s form, read back.
                    item.skills.retain(|s| text.contains(&format!("[{s} loaded]")));
                    item.text = match item.skills.first() {
                        Some(_) => text.split("\n\n[").next().unwrap_or_default().to_string(),
                        None => text.clone(),
                    };
                    item.id = new_id.clone();
                    c.queue.push(item);
                }
            }
        });
        self.emit(CoreEvent::QueueChanged {
            session_id: session.to_string(),
        });
        if let Some(queued) = next {
            self.player.interrupt(session);
            let prompt = Prompt {
                admission_id: queued.id,
                text: queued.text,
                skills: queued.skills,
                ..Prompt::default()
            };
            self.player.start(session, prompt);
        }
        Ok(())
    }

    fn pick(&self, session: &str, pick: &Pick) -> Result<(), String> {
        self.log_composer(ComposerOp::Pick {
            session: session.to_string(),
            pick: pick.clone(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        self.update_controls(session, |c| match pick {
            Pick::Model { provider, model } => {
                c.provider = provider.clone();
                c.model = model.clone();
            }
            Pick::Effort(effort) => c.effort = effort.clone().unwrap_or_default(),
            Pick::Mode(mode) => c.mode = *mode,
        });
        Ok(())
    }

    fn set_default_model(&self, provider: &str, model: &str) -> Result<(), String> {
        self.log_composer(ComposerOp::DefaultModel {
            provider: provider.to_string(),
            model: model.to_string(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        self.update_controls("", |c| {
            c.provider = provider.to_string();
            c.model = model.to_string();
        });
        Ok(())
    }

    fn diff(&self, request: &DiffRequest) -> Result<DiffData, String> {
        self.diffs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(request)
    }

    fn diff_list(&self, request: &DiffRequest) -> Result<DiffList, String> {
        self.diffs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read_list(request)
    }

    fn diff_files(
        &self,
        request: &DiffRequest,
        list: &DiffList,
        files: &[Entry],
    ) -> Result<String, String> {
        self.diffs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read_files(request, list, files)
    }

    fn revert_file(
        &self,
        request: &DiffRequest,
        path: &str,
        seen: Option<&str>,
    ) -> Result<(), String> {
        self.diffs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .revert(request, path, seen)
    }

    fn turn_base(&self, _session: &str) -> Option<String> {
        self.diffs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .head
            .clone()
    }

    fn open_in_editor(
        &self,
        session: &str,
        _folder: Option<&str>,
        path: &str,
        line: Option<u32>,
    ) -> Result<String, String> {
        let editor = self.editor();
        self.editors_used.lock().unwrap_or_else(|e| e.into_inner()).push(editor);
        let mut diffs = self.diffs.lock().unwrap_or_else(|e| e.into_inner());
        diffs.opened.push((session.to_string(), path.to_string(), line));
        Ok("the fixture editor".to_string())
    }

    // The fixture has one fake project whatever folder is asked for; it records what was asked.
    fn project_list(
        &self,
        at: &Place,
        dir: &str,
        inherit_ignored: bool,
    ) -> Result<Listing, Refused> {
        self.project().list(&at.session, dir, inherit_ignored)
    }

    /// The files of the fixture's working-tree diff.
    fn tree_changes(&self, at: &Place) -> HashMap<String, Status> {
        let request = DiffRequest {
            session: at.session.clone(),
            folder: at.folder.clone(),
            scope: Scope::WorkingTree,
            turn: Default::default(),
        };
        self.diff_list(&request)
            .map(|list| {
                list.entries
                    .into_iter()
                    .map(|entry| (entry.path, entry.status))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn project_read(&self, at: &Place, path: &str) -> Result<FileRead, Refused> {
        self.project().read(&at.session, path)
    }

    fn project_copy(&self, at: &Place, path: &str) -> Result<Copied, String> {
        self.project().copy(&at.session, path)
    }

    fn project_index(
        &self,
        _at: &Place,
        emit: &mut dyn FnMut(Vec<String>) -> bool,
    ) -> Result<IndexSummary, Refused> {
        // The lock is not held while the walk emits: a disk project can take a while.
        let source = {
            let mut project = self.project();
            project.indexed += 1;
            project.source.clone()
        };
        match source {
            crate::panel::fixture_files::Source::Virtual(project) => Ok(project.index(emit)),
            crate::panel::fixture_files::Source::Disk(root) => {
                crate::panel::fs::index_files(&root, crate::panel::fs::INDEX_LIMIT, emit)
            }
        }
    }

    fn project_abs(&self, _at: &Place, path: &str) -> Result<String, String> {
        self.project().abs(path)
    }

    fn project_reveal(&self, _at: &Place, path: &str) -> Result<(), String> {
        self.project().reveal(path)
    }

    fn project_open_default(&self, _at: &Place, path: &str) -> Result<(), String> {
        self.project().open_default(path)
    }

    fn project_new(
        &self,
        _at: &Place,
        dir: &str,
        name: &str,
        folder: bool,
    ) -> Result<String, String> {
        self.project().new_entry(dir, name, folder)
    }

    fn project_rename(&self, _at: &Place, path: &str, name: &str) -> Result<String, String> {
        self.project().rename(path, name)
    }

    fn project_paste(
        &self,
        _at: &Place,
        items: &[String],
        dest: &str,
        cut: bool,
    ) -> Result<Vec<String>, String> {
        self.project().paste(items, dest, cut)
    }

    fn project_duplicate(&self, _at: &Place, path: &str) -> Result<String, String> {
        self.project().duplicate(path)
    }

    fn project_delete(&self, _at: &Place, path: &str) -> Result<(), String> {
        self.project().delete(path)
    }

    fn project_open(
        &self,
        at: &Place,
        path: &str,
        line: Option<u32>,
    ) -> Result<String, String> {
        let editor = self.editor();
        self.editors_used.lock().unwrap_or_else(|e| e.into_inner()).push(editor);
        self.project().open(&at.session, path, line)
    }

    fn draft_place(&self, project: &str) -> DraftPlace {
        if let Some(place) = self.draft_places.lock().unwrap_or_else(|e| e.into_inner()).get(project)
        {
            return place.clone();
        }
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let folder = state.project(project).and_then(|p| p.path.clone());
        let git = if folder.is_some() { GitState::NoRepo } else { GitState::NoFolder };
        DraftPlace { folder, git }
    }

    fn project_branches(&self, project: &str) -> Result<Branches, String> {
        self.log_branch(format!("list {project}"));
        Ok(self.branches.lock().unwrap_or_else(|e| e.into_inner()).list.clone())
    }

    fn switch_project_branch(&self, project: &str, name: &str, remote: bool) -> Result<(), String> {
        let kind = if remote { "switch-remote" } else { "switch" };
        self.log_branch(format!("{kind} {project} {name}"));
        let local = match name.split_once('/') {
            Some((_, local)) if remote => local,
            _ => name,
        };
        self.check_out_draft(project, local)
    }

    fn create_project_branch(
        &self,
        project: &str,
        name: &str,
        base: Option<&str>,
    ) -> Result<(), String> {
        let from = base.map(|b| format!(" from {b}")).unwrap_or_default();
        self.log_branch(format!("create {project} {name}{from}"));
        self.check_out_draft(project, name)
    }

    fn delete_project_branch(&self, project: &str, name: &str, force: bool) -> Result<(), DeleteError> {
        self.delete_branch(project, name, force)
    }

    fn open_draft_folder(&self, project: &str, editor: Option<Editor>) -> Result<String, String> {
        self.open_folder(project, editor)
    }

    fn open_folder(&self, session: &str, editor: Option<Editor>) -> Result<String, String> {
        let editor = editor.unwrap_or_else(|| self.editor());
        self.folder_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("open {session} {}", editor.key()));
        Ok("the fixture editor".to_string())
    }

    fn editors(&self, refresh: bool) -> Vec<EditorChoice> {
        let mut found = self.found_editors.lock().unwrap_or_else(|e| e.into_inner());
        found.1 += usize::from(refresh);
        found.0.clone()
    }

    fn editors_known(&self) -> Option<Vec<EditorChoice>> {
        Some(self.found_editors.lock().unwrap_or_else(|e| e.into_inner()).0.clone())
    }

    fn git_push(&self, session: &str) -> Result<String, String> {
        self.folder_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("push {session}"));
        match self.push_failure.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(why) => Err(why),
            None => Ok("Pushed the branch.".to_string()),
        }
    }

    fn branches(&self, session: &str) -> Result<Branches, String> {
        self.log_branch(format!("list {session}"));
        Ok(self.branches.lock().unwrap_or_else(|e| e.into_inner()).list.clone())
    }

    fn switch_branch(&self, session: &str, name: &str, remote: bool) -> Result<(), String> {
        let kind = if remote { "switch-remote" } else { "switch" };
        self.log_branch(format!("{kind} {session} {name}"));
        let local = match name.split_once('/') {
            Some((_, local)) if remote => local,
            _ => name,
        };
        self.check_out(session, local)
    }

    fn create_branch(&self, session: &str, name: &str, base: Option<&str>) -> Result<(), String> {
        let from = base.map(|b| format!(" from {b}")).unwrap_or_default();
        self.log_branch(format!("create {session} {name}{from}"));
        self.check_out(session, name)
    }

    fn delete_branch(&self, session: &str, name: &str, force: bool) -> Result<(), DeleteError> {
        let force_word = if force { " force" } else { "" };
        self.log_branch(format!("delete {session} {name}{force_word}"));
        let mut branches = self.branches.lock().unwrap_or_else(|e| e.into_inner());
        if !force && branches.unmerged.contains(name) {
            return Err(DeleteError::NotMerged);
        }
        branches.list.branches.retain(|b| b.name != name);
        Ok(())
    }

    fn python_row(&self, _session: &str) -> Result<PythonRow, String> {
        Ok(self.python.lock().unwrap_or_else(|e| e.into_inner()).row.clone())
    }

    fn python_menu(&self, session: &str) -> Result<PythonMenu, String> {
        let mut python = self.python.lock().unwrap_or_else(|e| e.into_inner());
        python.ops.push(format!("list {session}"));
        Ok(python.menu.clone())
    }

    fn python_choose(&self, session: &str, toolchain: Option<&Toolchain>) -> Result<(), String> {
        let mut python = self.python.lock().unwrap_or_else(|e| e.into_inner());
        let name = toolchain.map_or("none".to_string(), |t| t.name.clone());
        python.ops.push(format!("choose {session} {name}"));
        python.row.active = toolchain.cloned();
        python.menu.active = toolchain.cloned();
        if toolchain.is_some() {
            python.row.suggested = None;
            python.menu.suggested = None;
        }
        Ok(())
    }

    fn python_resolve(&self, session: &str, path: &str) -> Result<PythonResolved, String> {
        let mut python = self.python.lock().unwrap_or_else(|e| e.into_inner());
        python.ops.push(format!("resolve {session} {path}"));
        python
            .resolved
            .clone()
            .ok_or_else(|| format!("No Python environment was found at {path}."))
    }

    fn python_add(
        &self,
        session: &str,
        mut toolchain: Toolchain,
        name: &str,
        scope: PythonScope,
    ) -> Result<Toolchain, String> {
        let mut python = self.python.lock().unwrap_or_else(|e| e.into_inner());
        python.ops.push(format!("add {session} {name} {}", scope.label()));
        toolchain.name = name.to_string();
        python.menu.added.push((toolchain.clone(), scope));
        Ok(toolchain)
    }

    fn python_remove(
        &self,
        session: &str,
        toolchain: &Toolchain,
        scope: PythonScope,
    ) -> Result<(), String> {
        let mut python = self.python.lock().unwrap_or_else(|e| e.into_inner());
        python.ops.push(format!("remove {session} {}", toolchain.name));
        python
            .menu
            .added
            .retain(|(t, s)| !(t.same(toolchain) && *s == scope));
        Ok(())
    }

    fn set_editor(&self, editor: Editor) {
        *self.editor.lock().unwrap_or_else(|e| e.into_inner()) = editor;
    }

    fn settings(&self) -> Option<Arc<dyn SettingsApi>> {
        Some(self.settings.clone())
    }

    fn bring_ask(&self, prompt_id: &str) {
        self.log_composer(ComposerOp::BringAsk(prompt_id.to_string()));
    }

    fn answer(&self, prompt_id: &str, answer: &Answer) -> Result<bool, String> {
        self.log_composer(ComposerOp::Answer {
            prompt_id: prompt_id.to_string(),
            answer: answer.clone(),
        });
        if let Some(message) = self.scripted_failure() {
            return Err(message);
        }
        // A second answer, or one for a question the core settled meanwhile, finds it closed.
        if !self
            .answered_asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(prompt_id.to_string())
        {
            return Ok(false);
        }
        let open = self
            .open_asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(prompt_id);
        if let Some((session_id, kind)) = open {
            self.emit(CoreEvent::Settled {
                session_id,
                prompt_id: prompt_id.to_string(),
                kind,
            });
        }
        Ok(true)
    }
}
