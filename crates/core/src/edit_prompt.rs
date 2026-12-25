//! Sending a message of a thread again in other words (CP11.17): the thread is cut before it, as a
//! retry cuts it (`turns.rs`), the files the agent changed since go back to what they held, and
//! the new text is sent as a turn.
//!
//! What cannot be undone is said first. [`Core::edit_effects`] reads it from the messages that
//! would go (commands, background processes, memory, skills, MCP tools, subagents) and from the
//! edit log
//! (`athena_tools::checkpoints::edits`: which files the agent wrote and whether each can be put
//! back). When there is any, [`Core::edit_prompt`] changes nothing and returns it as a question;
//! asked again with the same effects as agreed to, it goes ahead. Effects that are no longer the
//! ones agreed to are a new question.
//!
//! **Files** go back all together or not at all: with checkpoints off, or with one file that
//! something else changed since, every file stays as it is and the question names them.
//!
//! **Order, so that a failure loses nothing.** Everything that can refuse is checked first. Then
//! the conversation is set aside on disk (`cuts.rs`), the files go back, and the messages are cut.
//! A cut or a start that is refused writes the files and the conversation back
//! (`Core::submit_with`), so does the end of a turn that never stored its prompt
//! ([`crate::TurnEnd::restored`]), and so does the next start of a core when the app closed before
//! it was stored. That last one has each file's agent version from the checkpoint store: one that
//! checkpoints leave out by then (the agent made it too large) is in this process's memory only.
//!
//! **Not offered before a compaction** ([`compacted_after`]): the model has a summary in place of
//! what came before it, and cutting there would leave a summary of messages that are gone.
//!
//! Prompt caching: only the end of the conversation goes, no message before it is rewritten.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use athena_llm::conversation::message::{Message, MessageContent};
use athena_runtime::compress;
use athena_tools::checkpoints::edits::{FilePlan, LoggedWrite, NotKept, NotPutBack, Stays, Step};
use serde_json::{Value, json};

use crate::Core;
use crate::attachments::split_attachment_refs;
use crate::transcript::{tool_result_is_error, tool_result_text};
use crate::turns::{
    RetryShown, SubmitError, SubmitTurn, Submitted, Truncate, TurnHooks, files_left, prompt_images,
};

/// Characters of a command that a question shows.
const COMMAND_CHARS: usize = 80;

/// What the name of an MCP server's tool begins with (`mcp__server__tool`).
const MCP: &str = "mcp__";

/// What sending a message again does besides cutting the thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditEffects {
    /// The files that go back to what they held, named from the thread's folder.
    pub put_back: Vec<String>,
    /// The files the agent changed that stay as they are. Any of these: no file goes back.
    pub staying: Vec<StayingFile>,
    /// A subagent changed files that the edit log does not name (it stopped, or ran before there
    /// was a log).
    pub unknown_files: bool,
    /// The commands and scripts that ran: the first line of each, each once.
    pub commands: Vec<String>,
    /// The background processes that were started.
    pub processes: Vec<String>,
    /// How many changes to memory were made or staged.
    pub memory: usize,
    /// The skills that were written or staged.
    pub skills: Vec<String>,
    /// The tools of MCP servers that were called, as `server: tool`, each once: what they did is
    /// not known here. Not one that its server says only reads.
    pub mcp: Vec<String>,
    /// How many subagents did something besides reading and writing files.
    pub subagents: usize,
}

/// A file the agent changed that is not put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StayingFile {
    pub path: String,
    pub why: WhyStays,
}

/// Why a file is not put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyStays {
    /// Something else wrote it since the agent did.
    ChangedSince,
    /// Checkpoints are off, or were when it was written.
    CheckpointsOff,
    /// Checkpoints leave it out: the project ignores it, or it is too large.
    LeftOut,
    /// What it held before is not known.
    NotKnown,
    /// It could go back, but another file could not.
    WithTheOthers,
}

impl EditEffects {
    /// Whether something stays that the user is asked about first.
    pub fn leaves_something(&self) -> bool {
        let EditEffects {
            put_back: _,
            staying,
            unknown_files,
            commands,
            processes,
            memory,
            skills,
            mcp,
            subagents,
        } = self;
        !staying.is_empty()
            || *unknown_files
            || !commands.is_empty()
            || !processes.is_empty()
            || *memory > 0
            || !skills.is_empty()
            || !mcp.is_empty()
            || *subagents > 0
    }
}

/// What [`Core::edit_prompt`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edited {
    /// The thread was cut and the new text sent; the files that were put back.
    Sent {
        submitted: Submitted,
        put_back: Vec<String>,
    },
    /// Nothing was changed: these effects are to be agreed to first.
    Ask(Box<EditEffects>),
}

/// What went with a sent message ([`Core::sent_with`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SentWith {
    /// Its images, as the store has them.
    pub images: Vec<Vec<u8>>,
    /// Its files, where they lie in the thread's folder (one may be gone since).
    pub files: Vec<PathBuf>,
}

/// Whether the conversation was compacted after the message at `index`: a compaction's notice or
/// its summary comes after it.
pub fn compacted_after(messages: &[Message], index: usize) -> bool {
    last_compaction(messages).is_some_and(|at| at >= index)
}

/// Where the last trace of a compaction is.
pub(crate) fn last_compaction(messages: &[Message]) -> Option<usize> {
    messages
        .iter()
        .rposition(|m| compress::notice(m).is_some() || compress::is_handoff(m))
}

impl Core {
    /// What went with the message at `user_row`, for its editor: a thread shows only thumbnails
    /// of images it has just sent, so they are read from the store. Refused as
    /// [`Self::edit_prompt`] is. Blocking (the store).
    pub fn sent_with(
        &self,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
    ) -> Result<SentWith, SubmitError> {
        let (messages, at) = self.prompt_at(session_id, user_row, shown)?;
        let typed = athena_tools::references::typed_text(&messages[at]).unwrap_or_default();
        let folder = self
            .runtime
            .store()
            .session(session_id)
            .ok()
            .flatten()
            .map(|record| PathBuf::from(record.cwd))
            .unwrap_or_default();
        Ok(SentWith {
            images: prompt_images(&messages[at]),
            files: split_attachment_refs(typed)
                .1
                .iter()
                .map(|path| folder.join(path))
                .collect(),
        })
    }

    /// What sending the message at `user_row` again would do. Refused as [`Self::edit_prompt`]
    /// is. Blocking (the store, the files).
    pub fn edit_effects(
        &self,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
        hooks: &dyn TurnHooks,
    ) -> Result<EditEffects, SubmitError> {
        self.planned_edit(session_id, user_row, shown, hooks)
            .map(|planned| planned.effects)
    }

    /// Sends the message at `user_row` again as `turn` (its text and images; the cut is this
    /// method's). Everything from that message on is deleted from the thread, and the files the
    /// agent changed since are put back (see the module). `agreed`: the effects the user said yes
    /// to; what is left behind must be among them, else nothing changes and they are returned to
    /// be asked about.
    ///
    /// Refused, with nothing changed, as [`Self::retry_prompt`] is, and for a message before a
    /// compaction. Blocking: call it off the async workers.
    pub fn edit_prompt(
        self: &Arc<Self>,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
        turn: SubmitTurn,
        agreed: Option<&EditEffects>,
        hooks: Arc<dyn TurnHooks>,
    ) -> Result<Edited, SubmitError> {
        if turn.text.trim().is_empty() && turn.images.is_empty() && turn.image_data.is_empty() {
            return Err(SubmitError::Invalid(
                "There is nothing to send.".to_string(),
            ));
        }
        let planned = self.planned_edit(session_id, user_row, shown, &*hooks)?;
        let effects = planned.effects;
        if effects.leaves_something() && agreed != Some(&effects) {
            return Ok(Edited::Ask(Box::new(effects)));
        }
        let mut cut = self.begin_cut(session_id, planned.messages, planned.at)?;
        if !effects.put_back.is_empty() {
            let home = dirs::home_dir().unwrap_or_default();
            let checkpoints = self.runtime.checkpoints();
            match checkpoints.put_back(session_id, &home, &planned.files) {
                Ok(files) => cut.files = files,
                Err(NotPutBack { why, left }) => {
                    cut.drop_unused();
                    return Err(SubmitError::Failed(match files_left(&left) {
                        None => format!("Nothing was changed. {why}."),
                        Some(left) => format!("The message was not sent. {why}. {left}"),
                    }));
                }
            }
        }
        let turn = SubmitTurn {
            truncate: Some(Truncate::BeforeRow(user_row)),
            ..turn
        };
        self.user_is_back(session_id);
        let submitted = self.submit_with(session_id, turn, Some(cut), hooks)?;
        Ok(Edited::Sent {
            submitted,
            put_back: effects.put_back,
        })
    }

    fn planned_edit(
        &self,
        session_id: &str,
        user_row: usize,
        shown: RetryShown<'_>,
        hooks: &dyn TurnHooks,
    ) -> Result<PlannedEdit, SubmitError> {
        let (messages, at) = self.sendable_again(session_id, user_row, shown, hooks)?;
        if compacted_after(&messages, at) {
            return Err(SubmitError::Invalid(
                "The thread was compacted after this message, so it can't be edited.".to_string(),
            ));
        }
        let cwd = self
            .runtime
            .store()
            .session(session_id)
            .ok()
            .flatten()
            .map(|record| real(Path::new(&record.cwd)))
            .unwrap_or_default();
        let (kept, dropped) = messages.split_at(at);
        let checkpoints = self.runtime.checkpoints();
        let log = checkpoints.writes_from(session_id, at);
        let writes = not_by(&log, kept, dropped);
        let plan = checkpoints.plan_put_back(writes.iter().copied());
        let only_read: HashSet<String> = self
            .runtime
            .mcp()
            .tools()
            .into_iter()
            .filter(|tool| tool.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true))
            .map(|tool| tool.name.into_owned())
            .collect();
        let gone_on = self.subagents_gone_on(session_id);
        let traces = |call: &str, result: Value| self.traces(session_id, call, result, &gone_on);
        let mut effects = read_effects(dropped, &writes, &cwd, &only_read, &traces);
        name_files(&mut effects, &plan, &cwd);
        Ok(PlannedEdit {
            effects,
            files: plan,
            messages,
            at,
        })
    }
}

impl Core {
    /// The `result` of a `delegate_task` call as [`EditEffects::subagents_did`] reads it: with all
    /// that its subagents did. What the thread has of one that ran in the background is only that it
    /// was sent there, and of one of `gone_on` how its first run ended: those are read from their
    /// logs. Null when one is not known whole. Blocking.
    fn traces(
        &self,
        session_id: &str,
        call: &str,
        mut result: Value,
        gone_on: &[(String, usize)],
    ) -> Value {
        let trace = |index: usize| {
            let log = self.subagent_log(session_id, call, index)?;
            let steps = log.steps.iter().filter_map(|step| match step {
                crate::delegation::Step::Tool(step) => {
                    let ok = step.result.is_some() && !step.is_error;
                    let status = if ok { "ok" } else { "error" };
                    Some(json!({"tool": step.name, "status": status}))
                }
                _ => None,
            });
            let steps: Vec<Value> = steps.collect();
            (log.first == 0).then(|| json!({"tool_trace": steps}))
        };
        if let Some(sent) = result["subagents"].as_array() {
            let traces: Option<Vec<Value>> = (0..sent.len()).map(trace).collect();
            return traces.map_or(Value::Null, |traces| json!({"results": traces}));
        }
        for (_, index) in gone_on.iter().filter(|(of, _)| of == call) {
            match (result["results"].get_mut(*index), trace(*index)) {
                (Some(child), Some(whole)) => *child = whole,
                _ => return Value::Null,
            }
        }
        result
    }
}

/// An edit that nothing refuses, before anything is changed.
struct PlannedEdit {
    effects: EditEffects,
    files: Vec<FilePlan>,
    /// The thread's messages, and the edited one's place in them.
    messages: Vec<Message>,
    at: usize,
}

/// The writes that cutting `dropped` off is to undo, of those in `log`: everything since the first
/// of them was sent, also by messages that were cut off before (a retry leaves its files), so each
/// file's chain has no hole. Not the writes of the messages that stay. The time a message was sent
/// is in seconds, so one that stays may have written in the same one.
fn not_by<'a>(
    log: &'a [LoggedWrite],
    kept: &[Message],
    dropped: &[Message],
) -> Vec<&'a LoggedWrite> {
    let Some(first) = dropped.first() else {
        return Vec::new();
    };
    let since = first.created.saturating_mul(1000);
    let staying: HashSet<(&str, &str)> = kept
        .iter()
        .flat_map(|message| {
            let id = message.id.as_deref().unwrap_or_default();
            message
                .content
                .iter()
                .filter_map(MessageContent::as_tool_request)
                .map(move |request| (id, request.id.as_str()))
        })
        .collect();
    log.iter()
        .filter(|write| write.at >= since && !staying.contains(&caller(write)))
        .collect()
}

/// The message and the call of the thread a write came from (a subagent's: the call that started
/// it).
fn caller(write: &LoggedWrite) -> (&str, &str) {
    (
        &write.message,
        write.within.as_deref().unwrap_or(&write.call),
    )
}

/// What the messages say was done, besides the files of the log: a file the agent wrote that the
/// log does not know goes into `staying`. `only_read`: the MCP tools that change nothing. `traces`:
/// the result of a `delegate_task` call with all that its subagents did ([`Core::traces`]).
fn read_effects(
    dropped: &[Message],
    writes: &[&LoggedWrite],
    cwd: &Path,
    only_read: &HashSet<String>,
    traces: &dyn Fn(&str, Value) -> Value,
) -> EditEffects {
    let mut effects = EditEffects::default();
    let logged: HashSet<(&str, &str)> = writes
        .iter()
        .filter(|w| w.within.is_none() && w.after.is_some())
        .map(|w| caller(w))
        .collect();
    let mut logged_within: HashMap<(&str, &str), usize> = HashMap::new();
    for write in writes
        .iter()
        .filter(|w| w.within.is_some() && w.after.is_some())
    {
        *logged_within.entry(caller(write)).or_default() += 1;
    }
    let mut calls: HashMap<&str, (&str, &str, Value)> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for message in dropped {
        for content in &message.content {
            match content {
                MessageContent::ToolRequest(request) => {
                    if let Ok(call) = &request.tool_call {
                        let args = call.arguments.clone().map(Value::Object);
                        let id = message.id.as_deref().unwrap_or_default();
                        calls.insert(&request.id, (id, &call.name, args.unwrap_or_default()));
                        order.push(&request.id);
                    }
                }
                MessageContent::ToolResponse(response) => {
                    let Some((id, name, args)) = calls.remove(response.id.as_str()) else {
                        continue;
                    };
                    let result = Answer {
                        json: first_json(&tool_result_text(content)),
                        is_error: tool_result_is_error(content),
                    };
                    let key = (id, response.id.as_str());
                    match name {
                        _ if only_read.contains(name) => {}
                        "write_file" | "patch" => {
                            if let Some(path) = result.written_file(&args)
                                && !logged.contains(&key)
                            {
                                effects
                                    .stays(shown_path(Path::new(&path), cwd), WhyStays::NotKnown);
                            }
                        }
                        "delegate_task" => {
                            let written = logged_within.get(&key).copied().unwrap_or(0);
                            let did = traces(&response.id, result.json);
                            effects.subagents_did(&did, written, only_read);
                        }
                        _ => effects.tool_did(name, &args, Some(&result)),
                    }
                }
                _ => {}
            }
        }
    }
    // Calls with no answer were stopped: they may have run.
    for id in order {
        let Some((_, name, args)) = calls.remove(id) else {
            continue;
        };
        match name {
            // The log knows what became of the file.
            "write_file" | "patch" => {}
            _ if only_read.contains(name) => {}
            "delegate_task" => effects.subagents += 1,
            _ => effects.tool_did(name, &args, None),
        }
    }
    effects
}

/// A tool's result.
struct Answer {
    json: Value,
    is_error: bool,
}

impl Answer {
    /// The file a `write_file` or `patch` changed; `None` when it changed nothing.
    fn written_file(&self, args: &Value) -> Option<String> {
        if self.is_error || self.json["no_change"] == true {
            return None;
        }
        self.json["files_modified"][0]
            .as_str()
            .or_else(|| self.json["path"].as_str())
            .or_else(|| args["path"].as_str())
            .map(str::to_string)
    }
}

impl EditEffects {
    fn stays(&mut self, path: String, why: WhyStays) {
        if !self.staying.iter().any(|file| file.path == path) {
            self.staying.push(StayingFile { path, why });
        }
    }

    /// A call of a tool that does something no cut undoes; `None`: it was stopped.
    fn tool_did(&mut self, name: &str, args: &Value, answer: Option<&Answer>) {
        let once = |list: &mut Vec<String>, text: String| {
            if !text.is_empty() && !list.contains(&text) {
                list.push(text);
            }
        };
        let failed = answer.is_some_and(|answer| answer.is_error);
        match name {
            "terminal" | "run_script" => {
                // One that failed did run; one that was refused did not.
                if answer.is_some_and(|answer| answer.json["status"] == "blocked") {
                    return;
                }
                let text = args["command"].as_str().or_else(|| args["code"].as_str());
                let line = first_line(text.unwrap_or_default());
                if args["background"] == true {
                    if !failed {
                        once(&mut self.processes, line);
                    }
                } else {
                    once(&mut self.commands, line);
                }
            }
            "memory" if !failed => {
                let changes = args["operations"].as_array().map_or(1, |operations| {
                    operations
                        .iter()
                        .filter(|operation| operation["action"] != "note_read")
                        .count()
                });
                self.memory += changes;
            }
            "skill_manage" if !failed => {
                let names = args["operations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .chain([args])
                    .filter_map(|operation| operation["name"].as_str());
                for name in names {
                    once(&mut self.skills, name.to_string());
                }
            }
            // One that failed may have done some of it.
            _ => {
                if let Some(tool) = name.strip_prefix(MCP) {
                    once(&mut self.mcp, tool.replacen("__", ": ", 1));
                }
            }
        }
    }

    /// What the subagents of one `delegate_task` did, from its result: a trace of their tools.
    /// `logged`: how many of their writes the edit log has.
    fn subagents_did(&mut self, result: &Value, logged: usize, only_read: &HashSet<String>) {
        let Some(results) = result["results"].as_array() else {
            // Refused before a subagent started, or a result that cannot be read.
            if result.is_null() {
                self.subagents += 1;
            }
            return;
        };
        let mut written = 0;
        for child in results {
            let trace = child["tool_trace"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            let mut acted = false;
            for step in trace {
                match step["tool"].as_str().unwrap_or_default() {
                    "write_file" | "patch" => written += usize::from(step["status"] == "ok"),
                    "terminal" | "run_script" => acted = true,
                    "skill_manage" => acted |= step["status"] == "ok",
                    name => acted |= name.starts_with(MCP) && !only_read.contains(name),
                }
            }
            self.subagents += usize::from(acted);
        }
        self.unknown_files |= written > logged;
    }
}

/// The log's files into the effects: they all go back, or they all stay.
fn name_files(effects: &mut EditEffects, plan: &[FilePlan], cwd: &Path) {
    let mut back = Vec::new();
    for file in plan {
        let path = shown_path(&file.path, cwd);
        match &file.step {
            Step::AsBefore => {}
            Step::PutBack { .. } => back.push(path),
            Step::Stays(why) => effects.stays(
                path,
                match why {
                    Stays::ChangedSince => WhyStays::ChangedSince,
                    Stays::NotKept(NotKept::Off) => WhyStays::CheckpointsOff,
                    Stays::NotKept(NotKept::Ignored | NotKept::TooLarge) => WhyStays::LeftOut,
                    Stays::NotKept(NotKept::Failed) => WhyStays::NotKnown,
                },
            ),
        }
    }
    if effects.staying.is_empty() && !effects.unknown_files {
        effects.put_back = back;
    } else {
        for path in back {
            effects.stays(path, WhyStays::WithTheOthers);
        }
    }
    // The calls of one reply run at once: the log has their files in no order worth showing.
    effects.put_back.sort();
    effects.staying.sort_by(|a, b| a.path.cmp(&b.path));
}

/// The folder as the edit log spells it: links resolved, without Windows's `\\?\`.
fn real(folder: &Path) -> PathBuf {
    let Ok(real) = std::fs::canonicalize(folder) else {
        return folder.to_path_buf();
    };
    let text = real.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => real,
    }
}

/// A path as the thread shows it: from its folder when it is in it.
fn shown_path(path: &Path, cwd: &Path) -> String {
    let full = athena_tools::display_path(path);
    let base = athena_tools::display_path(cwd);
    let base = format!("{}/", base.trim_end_matches('/'));
    match full.get(..base.len()) {
        Some(start) if start.eq_ignore_ascii_case(&base) => full[base.len()..].to_string(),
        _ => full,
    }
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let mut short: String = line.chars().take(COMMAND_CHARS).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    short
}

/// The JSON a result starts with (a note may follow it).
fn first_json(text: &str) -> Value {
    serde_json::Deserializer::from_str(text.trim_start())
        .into_iter::<Value>()
        .next()
        .and_then(Result::ok)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
