//! What a tool call looks like in the timeline, with no GPUI in it: [`ToolCard`], built from the
//! call's name, its arguments and its result text, exactly as the core sends and stores them
//! (`CoreEvent::ToolStarted { name, args }`, `ToolCompleted { text }`, the stored `ToolEntry`).
//! The same card comes out of a live call and out of the stored one ([`ToolCard::from_stored`]); a
//! test replays a real core's turn and compares them.
//!
//! A call failed when the core says so (`ToolCompleted::is_error`, the stored
//! `ToolEntry::is_error`: the harness's own error, or a result the tool flagged) or when its JSON
//! says `success: false` / a non-empty `error` (a command that timed out, a result from before the
//! flag). A command that exits non-zero ran: it shows its exit code, it is not a failed call.
//! The tools (`crates/tools`) answer with JSON text, possibly followed by the harness's notes
//! (read past: [`leading_json`]), per tool:
//! - `terminal`: `{output, exit_code, cwd, duration_ms, output_file?, note?, timed_out?}`;
//! - `patch`: `{success, diff (unified), files_modified, replacements}`; `write_file`:
//!   `{success, path, bytes_written}` (the content is in the arguments);
//! - `read_file`: `{content, total_lines, file_size}` or `{files: [..]}` for `paths`;
//! - `search_files`: `{matches | groups | files | counts, total_count}`;
//! - `web_search`: `{data: {web: [..]}}`, `web_extract`: `{results: [{url, title, content, error}]}`;
//! - `delegate_task`: `{results: [{task_index, status, summary, model, tool_trace,
//!   duration_seconds}]}`, or `{success: false, error}` when it started no subagent;
//! - `memory`, `skill_manage`: `{success, message}`.
//! Any other tool (todo, clarify, vision, process, MCP...) gets the generic card: its name, its
//! arguments and its result, as they are.
//!
//! Output is kept raw until the card is opened ([`Output::ensure`]): a thread with hundreds of
//! stored commands does not parse them all when it opens.
//!
//! **Background processes** (CP11.24): the card of a `terminal(background=true)` call is told of
//! its process ([`ToolCard::set_process`]) and goes on after the call: its newest output, its
//! state, and at the end its exit code. A `process_manage` call that brings output back (`wait`,
//! `poll`, `log`) is a command's card too.
//!
//! t3code: `apps/web/src/components/chat/TimelineWorkEntryRow.tsx` (what a row says),
//! `packages/client-runtime/src/work-log/presentation.ts` (`toolGroupAction`, the labels:
//! `Read 3 files`, `Ran 2 commands`), `CommandBlock.tsx` (`$ command`).

use std::sync::Arc;

use athena_core::delegation::{ProcessSnapshot, ProcessState};
use athena_core::words::plural;
use athena_tools::TodoItem;
use serde_json::Value;

use super::retry::RequestRetry;
use super::{ansi, diff};

/// A running command's card shows this many lines of its output, then it scrolls inside.
pub const LIVE_LINES: usize = 12;

/// A card's family: what it looks like and which actions it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Command,
    Edit,
    Read,
    Search,
    Web,
    Delegate,
    Memory,
    Skill,
    Todo,
    Generic,
}

impl ToolKind {
    /// The family of a call: a `process_manage` that brings output back reads as a command's.
    pub fn of_call(name: &str, args: &Value) -> Self {
        if name == "process_manage" && process_verb(args).is_some() {
            ToolKind::Command
        } else {
            Self::of(name)
        }
    }

    /// The family of tool `name`.
    pub fn of(name: &str) -> Self {
        match name {
            "terminal" | "run_script" => ToolKind::Command,
            "patch" | "write_file" => ToolKind::Edit,
            "read_file" => ToolKind::Read,
            "search_files" | "session_search" => ToolKind::Search,
            "web_search" | "web_extract" => ToolKind::Web,
            "delegate_task" => ToolKind::Delegate,
            "memory" => ToolKind::Memory,
            "skill_manage" => ToolKind::Skill,
            "todo_list" => ToolKind::Todo,
            _ => ToolKind::Generic,
        }
    }
}

/// Where a call is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Done,
    Failed,
}

/// Text shown as lines: kept raw, parsed into styled lines when the card is opened. Empty lines
/// at the end are not shown (CP12.8).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub raw: Arc<str>,
    lines: Option<Arc<Vec<ansi::Line>>>,
    /// The lines of a file read or a search begin with their number (`12|text`): shown in a
    /// gutter, so they are not part of the text (nor of what is copied).
    numbered: bool,
    /// Copied with the numbers: a search's say where its matches are.
    numbers_copied: bool,
    numbers: Option<Arc<Vec<Option<u32>>>>,
}

/// The most text a card keeps (a result is already limited by its tool; this bounds a hostile
/// or runaway one).
const MAX_RAW: usize = 400_000;

impl Output {
    pub fn new(raw: &str) -> Self {
        let raw = if raw.len() > MAX_RAW {
            let mut end = MAX_RAW;
            while !raw.is_char_boundary(end) {
                end -= 1;
            }
            format!(
                "{}\n[... {} more bytes not shown ...]",
                &raw[..end],
                raw.len() - end
            )
        } else {
            raw.to_string()
        };
        Self {
            raw: raw.into(),
            lines: None,
            numbered: false,
            numbers_copied: false,
            numbers: None,
        }
    }

    /// [`Self::new`] for text whose lines carry their numbers.
    pub fn numbered(raw: &str) -> Self {
        Self {
            numbered: true,
            ..Self::new(raw)
        }
    }

    /// [`Self::numbered`] for a search's matches, which are copied with their numbers.
    pub fn matches(raw: &str) -> Self {
        Self {
            numbers_copied: true,
            ..Self::numbered(raw)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.raw.trim().is_empty()
    }

    /// Parses the text if that was not done yet (when the card opens, or its live text changes
    /// while it is open).
    pub fn ensure(&mut self) {
        if self.lines.is_none() {
            let (lines, numbers) = self.parsed();
            self.lines = Some(Arc::new(lines));
            self.numbers = self.numbered.then(|| Arc::new(numbers));
        }
    }

    /// The lines to show, and the numbers taken off them.
    fn parsed(&self) -> (Vec<ansi::Line>, Vec<Option<u32>>) {
        let mut lines = ansi::parse(&self.raw);
        let numbers: Vec<Option<u32>> = match self.numbered {
            true => lines.iter_mut().map(take_number).collect(),
            false => Vec::new(),
        };
        // A numbered line stays, also when it is empty: it is a line of the file.
        while lines.last().is_some_and(|l| l.text.trim().is_empty())
            && numbers.get(lines.len() - 1).is_none_or(Option::is_none)
        {
            lines.pop();
        }
        let mut numbers = numbers;
        numbers.truncate(lines.len());
        (lines, numbers)
    }

    /// The number of each line, once [`Self::ensure`] ran, for numbered text.
    pub fn numbers(&self) -> Option<&Arc<Vec<Option<u32>>>> {
        self.numbers.as_ref()
    }

    /// The parsed lines, once [`Self::ensure`] ran.
    pub fn lines(&self) -> Option<&Arc<Vec<ansi::Line>>> {
        self.lines.as_ref()
    }

    /// The whole text without its colours and escapes, for the clipboard.
    pub fn plain(&self) -> String {
        let join = |lines: &[ansi::Line], numbers: &[Option<u32>]| {
            let line = |(ix, line): (usize, &ansi::Line)| match numbers.get(ix) {
                Some(Some(number)) if self.numbers_copied => format!("{number}|{}", line.text),
                _ => line.text.clone(),
            };
            lines.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
        };
        match &self.lines {
            Some(lines) => join(lines, self.numbers.as_ref().map_or(&[], |n| n.as_slice())),
            None => {
                let (lines, numbers) = self.parsed();
                join(&lines, &numbers)
            }
        }
    }

    /// A line count without parsing.
    pub fn line_count(&self) -> usize {
        self.lines
            .as_ref()
            .map_or_else(|| self.raw.trim_end().lines().count(), |l| l.len())
    }
}

/// Takes `12|` off the start of a line, giving the number.
fn take_number(line: &mut ansi::Line) -> Option<u32> {
    let (digits, _) = line.text.split_once('|')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = digits.parse().ok()?;
    let cut = digits.len() + 1;
    line.text.drain(..cut);
    line.spans.retain_mut(|span| {
        span.range = span.range.start.saturating_sub(cut)..span.range.end.saturating_sub(cut);
        !span.range.is_empty()
    });
    Some(number)
}

/// The subtitle of a stored call that has no result.
const NO_RESULT: &str = "No result was stored (the turn was stopped)";
const INTERRUPTED: &str = "Stopped before it finished";

/// The screen a memory or skill write links to (the settings screen's Memory, Skills and
/// Staging pages).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// `target`: `memory` or `user`.
    Memory(String),
    /// The skill's name.
    Skill(String),
    /// The write waits for the user's review.
    Staging,
}

impl Screen {
    pub fn label(&self) -> String {
        match self {
            Screen::Memory(target) if target == "user" => "Open your profile".to_string(),
            Screen::Memory(_) => "Open memory".to_string(),
            Screen::Skill(name) => format!("Open skill {name}"),
            Screen::Staging => "Review it".to_string(),
        }
    }
}

/// What the card of a failed subagent says when nothing says why (the core's own words for one
/// that ended without an answer).
const NO_ANSWER: &str = "It ended without an answer.";

/// One tool a subagent used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubTool {
    pub name: String,
    pub preview: String,
    pub failed: bool,
}

impl SubTool {
    /// What the tool did, in words: all there is of a subagent from before the logs.
    pub fn words(&self) -> String {
        let words = match self.name.as_str() {
            "terminal" => "Ran a command",
            "run_script" => "Ran a script",
            "process_manage" => "Checked a command",
            "read_file" => "Read a file",
            "search_files" => "Searched the files",
            "patch" => "Edited a file",
            "write_file" => "Wrote a file",
            "web_search" => "Searched the web",
            "web_extract" => "Fetched a page",
            "session_search" => "Searched past threads",
            "delegate_task" => "Delegated a task",
            "memory" => "Used memory",
            "skill_view" => "Read a skill",
            "skill_manage" => "Changed a skill",
            "todo_list" => "Updated the to-do list",
            // Another server's or a plugin's: its own name.
            other => return other.to_string(),
        };
        words.to_string()
    }

    /// Its words, and that it failed: the red alone does not say it (CP12.14).
    pub fn head(&self) -> String {
        match self.failed {
            true => format!("{} \u{b7} failed", self.words()),
            false => self.words(),
        }
    }

    /// Its words and what they were about, as the line reads.
    pub fn line(&self) -> String {
        match self.preview.is_empty() {
            true => self.head(),
            false => format!("{}  {}", self.head(), self.preview),
        }
    }
}

/// One task of a `delegate_task` call: what its subagent's line says (what the subagent did, step
/// by step, is [`super::subagent::ChildRun`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Subtask {
    /// The subagent's id while it runs (live events name it), `None` from a result.
    pub id: Option<String>,
    /// What the call named it (CP12.1); empty when it gave no name ([`Self::name`]).
    pub title: String,
    pub goal: String,
    /// What it was told beside its goal; may be empty.
    pub context: String,
    pub model: String,
    /// The effort it runs at, by the picker's name; empty when none was chosen (CP11.23).
    pub effort: String,
    pub status: Status,
    /// It was stopped, by itself or with its parent's turn (its status is `Failed` then).
    pub stopped: bool,
    /// What it answered, or what went wrong.
    pub summary: String,
    pub started_ms: Option<i64>,
    pub duration_s: Option<f64>,
    /// The tools it used, as the events and the result name them: shown when what it did was not
    /// kept.
    pub tools: Vec<SubTool>,
    /// How many tools it used.
    pub count: usize,
    /// Its failed request is being tried again (CP11.14); gone when it ends.
    pub retry: Option<RequestRetry>,
    /// It runs on after its call and its turn have ended (CP11.25): neither ends it here.
    pub background: bool,
    /// Which of its runs this is, from 1: it goes on when the user writes to it after its end
    /// (CP12.3). The state, the summary and the times are this run's.
    pub run: u64,
}

impl Subtask {
    pub fn new(goal: &str) -> Self {
        Self {
            id: None,
            title: String::new(),
            goal: goal.to_string(),
            context: String::new(),
            model: String::new(),
            effort: String::new(),
            status: Status::Running,
            stopped: false,
            summary: String::new(),
            started_ms: None,
            duration_s: None,
            tools: Vec::new(),
            count: 0,
            retry: None,
            background: false,
            run: 1,
        }
    }

    /// The task as the call's arguments give it.
    fn asked(task: &Value) -> Self {
        Self {
            title: athena_tools::given_title(task),
            context: str_of(task, "context").unwrap_or_default().trim().to_string(),
            ..Self::new(str_of(task, "goal").unwrap_or_default())
        }
    }

    /// What it is called: its title, else its goal's first line.
    pub fn name(&self) -> &str {
        let of = athena_tools::title_or_goal(&self.title, &self.goal);
        let mut lines = of.lines().map(str::trim);
        lines.find(|line| !line.is_empty()).unwrap_or("A subagent")
    }

    /// It ended, as a result's or an event's `status` names it.
    pub fn end(&mut self, status: &str) {
        self.retry = None;
        self.stopped = status == "interrupted";
        self.status = match status {
            "completed" | "complete" | "ok" | "success" => Status::Done,
            _ => Status::Failed,
        };
    }

    /// Why it failed; `None` for one that did not, or that was stopped. Never empty: a result
    /// written before the core gave every failure a reason may have none.
    pub fn why(&self) -> Option<&str> {
        let failed = self.status == Status::Failed && !self.stopped;
        failed.then(|| match self.summary.trim() {
            "" => NO_ANSWER,
            reason => reason,
        })
    }

    /// It goes on, as run `run`: in the background, whatever it was before.
    pub fn goes_on(&mut self, run: u64, now_ms: i64) {
        (self.status, self.stopped, self.background) = (Status::Running, false, true);
        self.run = run;
        self.started_ms = Some(now_ms);
        self.duration_s = None;
        self.summary.clear();
        self.retry = None;
    }

    /// Its parent's turn ended without it.
    pub fn stop(&mut self) {
        if self.status == Status::Running && !self.background {
            self.end("interrupted");
        }
    }
}

/// What a card shows below its line when it is opened.
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    None,
    Command {
        command: String,
        cwd: Option<String>,
        note: Option<String>,
        output: Output,
    },
    Edit {
        path: String,
        additions: u32,
        deletions: u32,
        diff: Arc<diff::Diff>,
        /// The diff is built from the arguments (the result carries none): no context lines.
        from_args: bool,
    },
    /// The result as plain text (read, search, web).
    Text(Output),
    Delegate(Vec<Subtask>),
    /// The to-do list as the call left it (CP12.12).
    Todo { steps: Vec<TodoItem> },
    Write {
        message: String,
        link: Screen,
    },
    Generic {
        args: String,
        result: Output,
    },
}

/// One tool call as a card.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCard {
    pub kind: ToolKind,
    pub name: String,
    pub args: Value,
    /// The line: what was done (`cargo test`, `Edited src/a.rs`, `Read notes.md`).
    pub title: String,
    /// After the title, quieter: counts, a range, or the error of a failed call.
    pub subtitle: String,
    pub status: Status,
    pub exit_code: Option<i64>,
    pub duration_ms: Option<u64>,
    pub detail: Detail,
    /// The call in full, for the opened card, when the head's one line may not hold it
    /// (finding 12). `None` for commands (their card shows the command), edits (the diff's
    /// header shows the path) and delegations (each task shows its goal).
    pub call: Option<Arc<str>>,
    /// A `skill_view` that read a whole skill: its name. The work log shows it as the
    /// "Skill loaded" line, not as a card (CP11.12).
    pub loaded_skill: Option<String>,
    /// The background command a `terminal(background=true)` call started, by its id, once the
    /// result named it (CP11.24).
    pub process_id: Option<String>,
    /// Where that command is, as the thread last heard; `None` when nothing is known of it.
    pub process: Option<Arc<ProcessSnapshot>>,
}

/// A call text longer than this (in characters) may be cut by the head's one line in a narrow
/// window.
const LINE_FITS: usize = 36;
/// The most of a call's text a card draws.
const MAX_CALL: usize = 20_000;

/// `text`, cut at [`MAX_CALL`] characters with a note of how much is left out.
pub fn capped(text: &str) -> String {
    match text.char_indices().nth(MAX_CALL) {
        Some((at, _)) => format!(
            "{}\n[... {} more characters not shown ...]",
            &text[..at],
            text[at..].chars().count()
        ),
        None => text.to_string(),
    }
}

/// What a command card copies (its copy button, and Copy all): the command, and its whole output
/// as plain text (the list clips long lines and scrolls; this is all of it). A shell's command
/// (`shell`) has its `$` before it, as on screen.
pub fn command_text(command: &str, output: &Output, shell: bool) -> String {
    let body = output.plain();
    if body.trim().is_empty() {
        command.to_string()
    } else if shell {
        format!("$ {command}\n{body}")
    } else {
        format!("{command}\n{body}")
    }
}

/// A command's folder as its card names it: `None` when it is the thread's (or none was given);
/// inside the thread's folder, the part after it.
pub fn shown_folder(cwd: &str, thread: Option<&str>) -> Option<String> {
    let cwd = cwd.trim().trim_end_matches(['/', '\\']);
    if cwd.is_empty() || cwd == "." {
        return None;
    }
    let slash = ['/', '\\'];
    let thread = thread.map_or("", |t| t.trim().trim_end_matches(slash));
    if thread.is_empty() {
        return Some(cwd.to_string());
    }
    // Name by name: lower case can have other lengths than the text it is of.
    let mut rest = cwd;
    for (n, name) in thread.split(slash).enumerate() {
        if n > 0 {
            match rest.strip_prefix(slash) {
                Some(after) => rest = after,
                None => return Some(cwd.to_string()),
            }
        }
        let end = rest.find(slash).unwrap_or(rest.len());
        if rest[..end].to_lowercase() != name.to_lowercase() {
            return Some(cwd.to_string());
        }
        rest = &rest[end..];
    }
    let rest = rest.trim_start_matches(slash);
    (!rest.is_empty()).then(|| rest.to_string())
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// How a `process_manage` call that brings output back reads ("Wait for `npm run dev`").
fn process_verb(args: &Value) -> Option<&'static str> {
    match str_of(args, "action")? {
        "wait" => Some("Wait for"),
        "poll" => Some("Check"),
        "log" => Some("Output of"),
        _ => None,
    }
}

/// A line of markdown as plain words, for a one-line preview: without the marks of a heading, a
/// list, a quote, bold, emphasis and code. Empty for a line that is only marks.
pub(super) fn unmarked(line: &str) -> String {
    let mut line = line.trim();
    if line.starts_with("```") || line.chars().all(|c| "-=_*|: ".contains(c)) {
        return String::new();
    }
    let heads = ["# ", "## ", "### ", "#### ", "> ", "- ", "* ", "+ "];
    while let Some(rest) = heads.iter().find_map(|head| line.strip_prefix(head)) {
        line = rest.trim_start();
    }
    let line = line.replace("**", "").replace('`', "");
    // `*word*`, but not `*.rs` or `2 * 3`.
    let mut out = String::with_capacity(line.len());
    let mut rest = line.as_str();
    while let Some(at) = rest.find('*') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        out.push_str(before);
        let opens = !before.ends_with(char::is_alphanumeric)
            && after.starts_with(char::is_alphanumeric);
        match after.find('*').filter(|_| opens) {
            Some(end) if !after[..end].ends_with(' ') => {
                out.push_str(&after[..end]);
                rest = &after[end + 1..];
            }
            _ => {
                out.push('*');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.chars().take(300).collect()
}

pub fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    line.chars().take(300).collect()
}

/// The memory tool's "Applied 2 operation(s)." is written for the model; the card says it in the
/// user's words. Any other message is left as it is.
fn in_users_words(message: &str) -> String {
    let applied = message
        .strip_prefix("Applied ")
        .and_then(|rest| rest.split_once(" operation(s)."))
        .and_then(|(n, rest)| Some((n.parse::<usize>().ok()?, rest)));
    match applied {
        Some((n, rest)) => format!("Applied {}.{rest}", plural(n, "change", "changes")),
        None => message.to_string(),
    }
}

/// The host of a URL (`https://example.com/a?b` is `example.com`), or the text as it is.
pub fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .to_string()
}

impl ToolCard {
    /// A call that has just started: what the arguments already say.
    pub fn started(name: &str, args: &Value) -> Self {
        let kind = ToolKind::of_call(name, args);
        let mut card = Self {
            kind,
            name: name.to_string(),
            args: args.clone(),
            title: String::new(),
            subtitle: String::new(),
            status: Status::Running,
            exit_code: None,
            duration_ms: None,
            detail: Detail::None,
            call: None,
            loaded_skill: None,
            process_id: None,
            process: None,
        };
        card.describe_call();
        card.describe_whole_call();
        card
    }

    /// A stored call; `result` is `None` for one that never got its result (its turn was
    /// stopped); `is_error` is the stored error flag (`transcript::ToolEntry::is_error`).
    pub fn from_stored(name: &str, args: &Value, result: Option<&str>, is_error: bool) -> Self {
        let mut card = Self::started(name, args);
        match result {
            Some(result) => {
                card.finish(result, is_error);
                // Whether they still run is not in the call's result: the log of each says it
                // (`ChildRun::tell`). Until it is read they count as ended, as most have.
                if let Detail::Delegate(tasks) = &mut card.detail {
                    for task in tasks.iter_mut().filter(|task| task.background) {
                        task.status = Status::Done;
                    }
                }
            }
            None => {
                card.interrupt();
                card.subtitle = NO_RESULT.to_string();
            }
        }
        card
    }

    /// A stored call without a result whose turn turns out to be still running (the thread was
    /// opened during it): it runs, so its progress and its result land on it.
    pub fn resume(&mut self) {
        if self.without_result() {
            // Running, as the arguments describe it (a read's range, a search's folder).
            *self = Self::started(&self.name, &self.args);
        }
    }

    /// The turn ended with this call unfinished (it was stopped): it stops spinning.
    pub fn interrupt(&mut self) {
        if self.status == Status::Running {
            self.status = Status::Failed;
            self.subtitle = INTERRUPTED.to_string();
        }
        if let Detail::Delegate(tasks) = &mut self.detail {
            tasks.iter_mut().for_each(Subtask::stop);
        }
    }

    /// Whether subagents of this call run on after it (CP11.25), or did.
    pub fn sent_to_background(&self) -> bool {
        matches!(&self.detail, Detail::Delegate(tasks) if tasks.iter().any(|t| t.background))
    }

    /// Whether this is a stored call that has no result: its subagents' own logs say what became
    /// of them.
    pub fn without_result(&self) -> bool {
        self.status == Status::Failed && self.subtitle == NO_RESULT
    }

    /// Whether the command is a shell's, shown after a `$` (a Python or PowerShell script is
    /// not).
    pub fn shell(&self) -> bool {
        self.name != "run_script" || str_of(&self.args, "language") == Some("bash")
    }

    /// What the row of an opened command says: the command itself is in the card, once. `None`
    /// for another card, whose row says the same open and closed.
    pub fn open_title(&self) -> Option<String> {
        if self.kind != ToolKind::Command || self.name == "process_manage" {
            return None;
        }
        let verb = match self.status == Status::Running || self.process_running() {
            true => "Running",
            false => "Ran",
        };
        let what = match (self.name.as_str(), str_of(&self.args, "language")) {
            ("run_script", Some("python")) => "a Python script",
            ("run_script", Some("powershell")) => "a PowerShell script",
            ("run_script", Some("bash")) => "a Bash script",
            ("run_script", _) => "a script",
            _ => "a command",
        };
        Some(format!("{verb} {what}"))
    }

    /// Whether the card has something to open.
    pub fn expandable(&self) -> bool {
        if self.call.is_some() {
            return true;
        }
        match &self.detail {
            Detail::None => false,
            // The head's line may cut the command: it can always be read in full.
            Detail::Command { .. } => true,
            Detail::Edit { diff, .. } => {
                !diff.lines.is_empty() || self.title.chars().count() > LINE_FITS
            }
            Detail::Text(output) => !output.is_empty(),
            Detail::Delegate(tasks) => !tasks.is_empty(),
            Detail::Todo { steps } => !steps.is_empty(),
            Detail::Write { message, .. } => !message.is_empty(),
            Detail::Generic { args, result } => !args.is_empty() || !result.is_empty(),
        }
    }

    /// Everything an opened card shows, as plain text: what "Copy all" copies (CP11.10). Whole,
    /// whatever the card cuts or folds (a long call, output, a diff's first lines), with a diff's
    /// `+` and `-` marks; a command reads as its copy button gives it ([`command_text`]).
    pub fn plain_text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(call) = &self.call {
            parts.push(call.to_string());
        }
        match &self.detail {
            Detail::None => {}
            // Not the folder and the notes: pasted after the output they read as part of it.
            Detail::Command {
                command, output, ..
            } => parts.push(command_text(command, output, self.shell())),
            Detail::Edit { path, diff, .. } => {
                parts.push(path.clone());
                parts.push(diff.plain());
            }
            Detail::Text(output) => parts.push(output.plain()),
            Detail::Delegate(tasks) => {
                for task in tasks {
                    parts.push(task.goal.trim().to_string());
                    parts.extend(task.tools.iter().map(SubTool::line));
                    parts.push(task.summary.clone());
                }
            }
            Detail::Write { message, .. } => parts.push(message.clone()),
            Detail::Todo { steps } => parts.push(super::todo::plain(steps)),
            Detail::Generic { args, result } => {
                parts.push(args.clone());
                parts.push(result.plain());
            }
        }
        parts.retain(|p| !p.trim().is_empty());
        parts.join("\n")
    }

    /// Makes what the card shows when open ready (parses its text).
    pub fn prepare_open(&mut self) {
        match &mut self.detail {
            Detail::Command { output, .. } | Detail::Text(output) => output.ensure(),
            Detail::Generic { result, .. } => result.ensure(),
            _ => {}
        }
    }

    /// The live output of a running command: the tail so far (each progress event carries the
    /// whole tail, a few kilobytes, at most twice a second). It is parsed at once, as the card is
    /// open on it.
    ///
    /// Returns whether the card's drawn height may have changed: the rows it shows (at most
    /// [`LIVE_LINES`]) are not the same as before, so only that row is measured again.
    pub fn progress(&mut self, tail: &str) -> bool {
        if self.status != Status::Running {
            return false;
        }
        let before = self.live_rows();
        if let Detail::Command { output, .. } = &mut self.detail {
            *output = Output::new(tail);
            output.ensure();
        }
        self.live_rows() != before
    }

    /// Whether this is a running command, or a background command that still runs: its card
    /// shows the live output (which of them open by themselves: `ToolEntry::shown_open`).
    pub fn is_live(&self) -> bool {
        self.process_running()
            || (self.status == Status::Running && matches!(self.detail, Detail::Command { .. }))
    }

    /// Whether this is the `terminal` call of a background command.
    pub fn is_background(&self) -> bool {
        self.name == "terminal"
            && self.args.get("background").and_then(Value::as_bool) == Some(true)
    }

    /// Whether this is the call of a background command, `command`, whose result has not said
    /// which process it started: it runs, or its turn was stopped meanwhile.
    pub fn awaits_process(&self, command: &str) -> bool {
        self.is_background()
            && self.process_id.is_none()
            && (self.status == Status::Running
                || self.without_result()
                || (self.status == Status::Failed && self.subtitle == INTERRUPTED))
            && str_of(&self.args, "command") == Some(command)
    }

    /// Whether its background command still runs.
    pub fn process_running(&self) -> bool {
        self.process
            .as_ref()
            .is_some_and(|p| p.state == ProcessState::Running)
    }

    /// Takes in where its background command is (CP11.24); older news than it has is ignored.
    /// Returns whether the card's drawn height may have changed.
    pub fn set_process(&mut self, process: Arc<ProcessSnapshot>) -> bool {
        // A record read as closed with the app can be passed by the same process, still running.
        let newer = self.process.as_ref().is_none_or(|had| {
            process.id != had.id
                || process.seq > had.seq
                || (had.state == ProcessState::Closed && process.state == ProcessState::Running)
        });
        if !newer {
            return false;
        }
        let before = (self.live_rows(), self.process_running(), self.shown_note());
        self.process_id = Some(process.id.clone());
        self.process = Some(process);
        self.show_process_output();
        before != (self.live_rows(), self.process_running(), self.shown_note())
    }

    /// The background command's newest output in the card's place for output.
    fn show_process_output(&mut self) {
        let Some(process) = &self.process else {
            return;
        };
        if let Detail::Command { output, .. } = &mut self.detail
            && (*output.raw != *process.tail || output.lines().is_none())
        {
            *output = Output::new(&process.tail);
            output.ensure();
        }
    }

    /// The exit code the card's head shows: the call's own, or its background command's.
    pub fn shown_exit(&self) -> Option<i64> {
        match self.process.as_deref().map(|p| p.state) {
            Some(ProcessState::Exited { code }) => code.map(i64::from),
            Some(_) => None,
            None => self.exit_code,
        }
    }

    /// How long it ran, for the head: a background command's time so far or in all (none for one
    /// that ran when Athena closed: when it ended is not known).
    pub fn shown_duration(&self, now_ms: i64) -> Option<u64> {
        let Some(process) = &self.process else {
            return self.duration_ms.filter(|_| self.status != Status::Running);
        };
        let until = match process.state {
            ProcessState::Running => now_ms,
            _ => process.ended_ms?,
        };
        Some(until.saturating_sub(process.started_ms).max(0) as u64)
    }

    /// What the head says of a background command that runs or was cut short.
    pub fn process_label(&self) -> Option<&'static str> {
        match self.process.as_deref()?.state {
            ProcessState::Running => Some("Running in background"),
            ProcessState::Stopped => Some("Stopped"),
            ProcessState::Closed => Some("Ended when Athena closed"),
            ProcessState::Exited { .. } => None,
        }
    }

    /// The note under a command's output, with what became of its background command.
    pub fn shown_note(&self) -> Option<String> {
        let Detail::Command { note, .. } = &self.detail else {
            return None;
        };
        let Some(process) = self.process.as_deref() else {
            return note.clone();
        };
        let mut lines: Vec<String> = note
            .iter()
            .flat_map(|note| note.lines())
            // The state says it now.
            .filter(|line| !line.starts_with("Running in the background"))
            .map(str::to_string)
            .collect();
        lines.push(match process.state {
            ProcessState::Running => "Running in the background.".to_string(),
            ProcessState::Exited {
                code: Some(0) | None,
            } => "Ended.".to_string(),
            ProcessState::Exited { code: Some(code) } => format!("Ended with exit code {code}."),
            ProcessState::Stopped => "Stopped.".to_string(),
            ProcessState::Closed => "Ended when Athena closed.".to_string(),
        });
        if process.lines > process.tail.lines().count() as u64 {
            lines.push(format!("The newest of {} lines are shown.", process.lines));
        }
        Some(lines.join("\n"))
    }

    /// The rows the live output shows: its lines, up to [`LIVE_LINES`] (then it scrolls).
    pub fn live_rows(&self) -> usize {
        match &self.detail {
            Detail::Command { output, .. } => output
                .lines()
                .map_or(0, |lines| lines.len().min(LIVE_LINES)),
            _ => 0,
        }
    }

    /// Sets [`Self::call`] from the arguments, when the call's text is long or has more lines
    /// than the head shows.
    fn describe_whole_call(&mut self) {
        let args = &self.args;
        let joined = |key: &str| {
            args.get(key).and_then(Value::as_array).map(|all| {
                all.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        };
        let owned = |key: &str| str_of(args, key).map(str::to_string);
        let text = match self.kind {
            ToolKind::Command | ToolKind::Edit | ToolKind::Delegate | ToolKind::Todo => None,
            ToolKind::Read => joined("paths")
                .filter(|p| !p.is_empty())
                .or_else(|| owned("path")),
            ToolKind::Search => {
                let mut text = owned("pattern")
                    .or_else(|| owned("query"))
                    .unwrap_or_default();
                if let Some(path) = str_of(args, "path").filter(|p| !p.is_empty() && *p != ".") {
                    text = format!("{text}\nin {path}");
                }
                Some(text)
            }
            ToolKind::Web => owned("query").or_else(|| joined("urls")),
            ToolKind::Memory => args.get("operations").and_then(Value::as_array).map(|ops| {
                ops.iter()
                    .filter_map(|op| str_of(op, "content").or_else(|| str_of(op, "old_text")))
                    .collect::<Vec<_>>()
                    .join("\n\n")
            }),
            ToolKind::Skill => skill_name(args),
            ToolKind::Generic => Some(self.name.clone()),
        };
        self.call = text
            .filter(|t| {
                let t = t.trim();
                // A memory entry's later lines are in no head at all.
                !t.is_empty()
                    && (t.chars().count() > LINE_FITS
                        || (self.kind == ToolKind::Memory && t.contains('\n')))
            })
            .map(Into::into);
    }

    fn describe_call(&mut self) {
        let args = &self.args;
        match self.kind {
            ToolKind::Command if self.name == "process_manage" => {
                let id = str_of(args, "session_id").unwrap_or("a process");
                self.title = format!("{} {id}", process_verb(args).unwrap_or("Check"));
                self.detail = Detail::Command {
                    command: String::new(),
                    cwd: None,
                    note: None,
                    output: Output::default(),
                };
            }
            ToolKind::Command => {
                // A script's text is its command (`run_script`: `code`); its language is the
                // subtitle.
                let command = str_of(args, "command")
                    .or_else(|| str_of(args, "code"))
                    .unwrap_or_default();
                if self.name == "run_script"
                    && let Some(language) = str_of(args, "language")
                {
                    self.subtitle = language.to_string();
                }
                self.title = first_line(command);
                if command.lines().filter(|l| !l.trim().is_empty()).count() > 1 {
                    self.title.push_str(" \u{2026}");
                }
                let background = args.get("background").and_then(Value::as_bool) == Some(true);
                self.detail = Detail::Command {
                    command: command.to_string(),
                    cwd: str_of(args, "workdir").map(str::to_string),
                    note: background.then(|| "Running in the background.".to_string()),
                    output: Output::default(),
                };
            }
            ToolKind::Edit => {
                let path = str_of(args, "path").unwrap_or("a file").to_string();
                let (diff, from_args) = if self.name == "patch" {
                    (
                        diff::from_strings(
                            str_of(args, "old_string").unwrap_or_default(),
                            str_of(args, "new_string").unwrap_or_default(),
                        ),
                        true,
                    )
                } else {
                    (
                        diff::all_added(str_of(args, "content").unwrap_or_default()),
                        false,
                    )
                };
                self.title = format!(
                    "{} {path}",
                    if self.name == "patch" {
                        "Editing"
                    } else {
                        "Writing"
                    }
                );
                self.detail = Detail::Edit {
                    path,
                    additions: diff.additions,
                    deletions: diff.deletions,
                    diff: Arc::new(diff),
                    from_args,
                };
            }
            ToolKind::Read => {
                let paths = args.get("paths").and_then(Value::as_array);
                if let Some(paths) = paths.filter(|p| !p.is_empty()) {
                    self.title = format!("Read {}", plural(paths.len(), "file", "files"));
                } else {
                    self.title = format!("Read {}", str_of(args, "path").unwrap_or("a file"));
                    let offset = args.get("offset").and_then(Value::as_u64);
                    let limit = args.get("limit").and_then(Value::as_u64);
                    self.subtitle = match (offset, limit) {
                        (Some(o), Some(l)) => format!("lines {o}\u{2013}{}", o + l.max(1) - 1),
                        (Some(o), None) => format!("from line {o}"),
                        (None, Some(l)) => format!("first {l} lines"),
                        _ => String::new(),
                    };
                }
                self.detail = Detail::Text(Output::default());
            }
            ToolKind::Search => {
                let pattern = str_of(args, "pattern")
                    .or_else(|| str_of(args, "query"))
                    .unwrap_or_default();
                let files = str_of(args, "target") == Some("files");
                self.title = format!(
                    "Searched {}\"{pattern}\"",
                    if files { "files for " } else { "" }
                );
                if let Some(path) = str_of(args, "path").filter(|p| !p.is_empty() && *p != ".") {
                    self.subtitle = format!("in {path}");
                }
                self.detail = Detail::Text(Output::default());
            }
            ToolKind::Web => {
                if self.name == "web_search" {
                    self.title = format!(
                        "Searched the web for \"{}\"",
                        str_of(args, "query").unwrap_or_default()
                    );
                } else {
                    let urls: Vec<&str> = args
                        .get("urls")
                        .and_then(Value::as_array)
                        .map(|u| u.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    self.title = match urls.as_slice() {
                        [] => "Fetched a page".to_string(),
                        [one] => format!("Fetched {}", host_of(one)),
                        [first, rest @ ..] => {
                            format!("Fetched {} and {} more", host_of(first), rest.len())
                        }
                    };
                    self.subtitle = urls.first().map(|u| (*u).to_string()).unwrap_or_default();
                }
                self.detail = Detail::Text(Output::default());
            }
            ToolKind::Delegate => {
                // `{goal, context}` alone is one task, as the tool takes it.
                let tasks = match args.get("tasks").and_then(Value::as_array) {
                    Some(tasks) => tasks.as_slice(),
                    None if args.get("goal").is_some() => std::slice::from_ref(args),
                    None => &[],
                };
                let subtasks: Vec<Subtask> = tasks.iter().map(Subtask::asked).collect();
                self.title = match subtasks.as_slice() {
                    [one] => format!("Delegated: {}", one.name()),
                    many => format!("Delegated {}", plural(many.len(), "task", "tasks")),
                };
                self.detail = Detail::Delegate(subtasks);
            }
            ToolKind::Memory => {
                self.title = memory_title(args);
            }
            ToolKind::Skill => {
                self.title = skill_title(args);
            }
            ToolKind::Todo => {
                let writes = args
                    .get("todos")
                    .and_then(Value::as_array)
                    .is_some_and(|todos| !todos.is_empty());
                self.title = match writes {
                    true => "Updated the to-do list",
                    false => "Read the to-do list",
                }
                .to_string();
                // A merge names only what changed: the list shows when the result is in.
                let merge = args.get("merge").and_then(Value::as_bool) == Some(true);
                let steps = match merge {
                    true => Vec::new(),
                    false => super::todo::steps_of(args),
                };
                self.detail = Detail::Todo { steps };
            }
            ToolKind::Generic => {
                self.title = self.name.clone();
                self.subtitle = super::data::tool_summary(&self.name, args);
                let pretty = match args {
                    Value::Object(o) if o.is_empty() => String::new(),
                    Value::Null => String::new(),
                    other => serde_json::to_string_pretty(other).unwrap_or_default(),
                };
                self.detail = Detail::Generic {
                    args: pretty,
                    result: Output::default(),
                };
            }
        }
        if matches!(self.kind, ToolKind::Memory | ToolKind::Skill) {
            self.detail = Detail::Write {
                message: String::new(),
                link: self.link(),
            };
        }
    }

    fn link(&self) -> Screen {
        match self.kind {
            ToolKind::Skill => Screen::Skill(skill_name(&self.args).unwrap_or_default()),
            _ => Screen::Memory(str_of(&self.args, "target").unwrap_or("memory").to_string()),
        }
    }

    /// Fills the card from the call's result text and the core's error flag (`is_error`: the
    /// call failed in the harness, or the tool flagged its result).
    pub fn finish(&mut self, result: &str, is_error: bool) {
        let (json, trailing) = leading_json(result);
        let failed_json = json.as_ref().is_some_and(|v| {
            v.get("success") == Some(&Value::Bool(false))
                || v
                    .get("error")
                    .and_then(Value::as_str)
                    .is_some_and(|e| !e.is_empty())
        });
        self.status = if is_error || failed_json {
            Status::Failed
        } else {
            Status::Done
        };
        if self.name == "skill_view" {
            self.loaded_skill = athena_core::loaded::viewed(&self.args, result, is_error);
        }
        let error = if self.status == Status::Failed {
            let text = json
                .as_ref()
                .and_then(|v| str_of(v, "error"))
                .unwrap_or(result);
            Some(first_line(text))
        } else {
            None
        };
        match self.kind {
            ToolKind::Command => self.finish_command(json.as_ref(), result, trailing),
            ToolKind::Edit => self.finish_edit(json.as_ref()),
            ToolKind::Read => self.finish_read(json.as_ref()),
            ToolKind::Search => self.finish_search(json.as_ref()),
            ToolKind::Web => self.finish_web(json.as_ref()),
            ToolKind::Delegate => self.finish_delegate(json.as_ref(), error.as_deref()),
            ToolKind::Todo => match (self.status, &json) {
                (Status::Done, Some(json)) => {
                    let steps = super::todo::steps_of(json);
                    if !steps.is_empty() {
                        self.subtitle = format!("{} done", super::todo::count(&steps));
                    }
                    self.detail = Detail::Todo { steps };
                }
                // A refused list is read as it came.
                _ => self.detail = Detail::Text(Output::new(result)),
            },
            ToolKind::Memory | ToolKind::Skill => {
                let message = json
                    .as_ref()
                    .and_then(|v| str_of(v, "message").or_else(|| str_of(v, "error")))
                    .unwrap_or(result);
                let message = in_users_words(message);
                // A staged write is reviewed on the Staging page, not where it would land.
                let staged = json
                    .as_ref()
                    .is_some_and(|v| v.get("staged") == Some(&Value::Bool(true)));
                let link = if staged { Screen::Staging } else { self.link() };
                self.detail = Detail::Write { message, link };
            }
            ToolKind::Generic => {
                if let Detail::Generic { result: out, .. } = &mut self.detail {
                    *out = Output::new(&pretty_result(json.as_ref(), result));
                }
            }
        }
        if let Some(error) = error {
            self.subtitle = error;
        }
        if self.is_background() {
            self.process_id = json
                .as_ref()
                .and_then(|v| str_of(v, "session_id"))
                .map(str::to_string);
            // The result knows best which process is the card's.
            self.process = self
                .process
                .take()
                .filter(|p| self.process_id.as_deref() == Some(p.id.as_str()));
        }
        if self.name == "process_manage" {
            self.name_the_process(json.as_ref());
        }
        // The process was heard of before the call's result came: its output stays.
        self.show_process_output();
    }

    /// A finished `process_manage` card says which command it looked at.
    fn name_the_process(&mut self, json: Option<&Value>) {
        let Some(command) = json.and_then(|v| str_of(v, "command")) else {
            return;
        };
        let Some(verb) = process_verb(&self.args) else {
            return;
        };
        self.title = format!("{verb} {}", first_line(command));
        if let Detail::Command { command: shown, .. } = &mut self.detail {
            *shown = command.to_string();
        }
    }

    fn finish_command(&mut self, json: Option<&Value>, raw: &str, trailing: &str) {
        let Detail::Command {
            output, note, cwd, ..
        } = &mut self.detail
        else {
            return;
        };
        match json {
            Some(v) => {
                // `process_manage`: a `log` has `output`, a `wait` and a `poll` what is new.
                let text = str_of(v, "output")
                    .or_else(|| str_of(v, "new_output"))
                    .unwrap_or_default();
                // A script's stderr comes apart from its output: shown after it.
                let text = match str_of(v, "stderr").filter(|e| !e.is_empty()) {
                    Some(stderr) if text.is_empty() => stderr.to_string(),
                    Some(stderr) => format!("{text}\n{stderr}"),
                    None => text.to_string(),
                };
                *output = Output::new(&text);
                self.exit_code = v.get("exit_code").and_then(Value::as_i64);
                self.duration_ms = v.get("duration_ms").and_then(Value::as_u64);
                if let Some(dir) = str_of(v, "cwd") {
                    *cwd = Some(dir.to_string());
                }
                let mut notes: Vec<String> = Vec::new();
                for key in ["approval", "note", "sandbox"] {
                    if let Some(n) = str_of(v, key).filter(|n| !n.is_empty()) {
                        notes.push(n.to_string());
                    }
                }
                if v.get("timed_out").and_then(Value::as_bool) == Some(true)
                    && let Some(e) = str_of(v, "error")
                {
                    notes.push(e.to_string());
                }
                if let Some(file) = str_of(v, "output_file") {
                    notes.push(format!("The full output is saved in {file}."));
                }
                // A background start: no output, a session to manage.
                if self.name == "terminal"
                    && output.is_empty()
                    && let Some(id) = str_of(v, "session_id")
                {
                    notes.push(format!("Running in the background (session {id})."));
                }
                // The harness's notes after the result (a loop warning, a repeated call).
                if !trailing.trim().is_empty() {
                    notes.push(trailing.trim().to_string());
                }
                *note = (!notes.is_empty()).then(|| notes.join("\n"));
            }
            None => *output = Output::new(raw),
        }
    }

    fn finish_edit(&mut self, json: Option<&Value>) {
        let Detail::Edit {
            additions,
            deletions,
            diff: shown,
            from_args,
            path,
        } = &mut self.detail
        else {
            return;
        };
        if self.status != Status::Failed {
            let unified = json
                .and_then(|v| str_of(v, "diff"))
                .filter(|d| !d.is_empty());
            if let Some(unified) = unified {
                let parsed = diff::parse_unified(unified);
                *additions = parsed.additions;
                *deletions = parsed.deletions;
                *shown = Arc::new(parsed);
                *from_args = false;
            }
            if let Some(modified) = json
                .and_then(|v| v.get("files_modified"))
                .and_then(Value::as_array)
                && let Some(first) = modified.first().and_then(Value::as_str)
            {
                *path = first.to_string();
            }
            if let Some(shown_path) = json.and_then(|v| str_of(v, "path")) {
                *path = shown_path.to_string();
            }
            if json
                .and_then(|v| v.get("no_change"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                *additions = 0;
                *deletions = 0;
                *shown = Arc::new(diff::Diff::default());
            }
        } else {
            *additions = 0;
            *deletions = 0;
        }
        let verb = if self.name == "patch" {
            "Edited"
        } else {
            "Wrote"
        };
        self.title = format!(
            "{} {}",
            if self.status == Status::Failed {
                "Could not edit"
            } else {
                verb
            },
            path
        );
    }

    fn finish_read(&mut self, json: Option<&Value>) {
        let mut text = String::new();
        if let Some(v) = json {
            if let Some(files) = v.get("files").and_then(Value::as_array) {
                let ok = v.get("files_read").and_then(Value::as_u64).unwrap_or(0);
                let failed = v.get("files_failed").and_then(Value::as_u64).unwrap_or(0);
                self.subtitle = if failed > 0 {
                    format!("{ok} read, {failed} failed")
                } else {
                    String::new()
                };
                for file in files {
                    text.push_str(&format!(
                        "== {} ==\n{}\n",
                        str_of(file, "path").unwrap_or("?"),
                        str_of(file, "content")
                            .or_else(|| str_of(file, "error"))
                            .unwrap_or_default()
                    ));
                }
            } else {
                if let Some(content) = str_of(v, "content") {
                    text.push_str(content);
                }
                if self.subtitle.is_empty()
                    && let Some(total) = v.get("total_lines").and_then(Value::as_u64)
                {
                    self.subtitle = plural(total as usize, "line", "lines");
                }
                if let Some(hint) = str_of(v, "hint") {
                    text.push_str(hint);
                }
            }
        }
        self.detail = Detail::Text(Output::numbered(&text));
    }

    fn finish_search(&mut self, json: Option<&Value>) {
        let mut text = String::new();
        if let Some(v) = json {
            let total = v.get("total_count").and_then(Value::as_u64).unwrap_or(0);
            let (one, many) = if v.get("files").is_some() {
                ("file", "files")
            } else {
                ("match", "matches")
            };
            let count = match total {
                0 => format!("no {many}"),
                1 => format!("1 {one}"),
                n => format!("{n} {many}"),
            };
            let tail = std::mem::take(&mut self.subtitle);
            self.subtitle = if tail.is_empty() {
                count
            } else {
                format!("{count} {tail}")
            };
            if let Some(matches) = v.get("matches").and_then(Value::as_array) {
                for m in matches {
                    text.push_str(&format!(
                        "{}:{}: {}\n",
                        str_of(m, "path").unwrap_or("?"),
                        m.get("line").and_then(Value::as_u64).unwrap_or(0),
                        str_of(m, "content").unwrap_or_default()
                    ));
                }
            } else if let Some(groups) = v.get("groups").and_then(Value::as_array) {
                for g in groups {
                    text.push_str(&format!(
                        "{}\n{}\n",
                        str_of(g, "path").unwrap_or("?"),
                        str_of(g, "text").unwrap_or_default()
                    ));
                }
            } else if let Some(files) = v.get("files").and_then(Value::as_array) {
                for f in files.iter().filter_map(Value::as_str) {
                    text.push_str(f);
                    text.push('\n');
                }
            } else if let Some(counts) = v.get("counts").and_then(Value::as_object) {
                for (path, n) in counts {
                    text.push_str(&format!("{path}: {n}\n"));
                }
            }
            // `session_search`: rows of its own.
            if text.is_empty() {
                text = pretty_result(json, "");
            }
        }
        self.detail = Detail::Text(Output::matches(&text));
    }

    fn finish_web(&mut self, json: Option<&Value>) {
        let mut text = String::new();
        if let Some(v) = json {
            if let Some(rows) = v
                .get("data")
                .and_then(|d| d.get("web"))
                .and_then(Value::as_array)
            {
                self.subtitle = plural(rows.len(), "result", "results");
                for row in rows {
                    text.push_str(&format!(
                        "{}\n{}\n{}\n\n",
                        str_of(row, "title").unwrap_or_default(),
                        str_of(row, "url").unwrap_or_default(),
                        str_of(row, "description").unwrap_or_default()
                    ));
                }
            } else if let Some(results) = v.get("results").and_then(Value::as_array) {
                let failed = results
                    .iter()
                    .filter(|r| r.get("error").is_some_and(Value::is_string))
                    .count();
                if failed > 0 && self.status == Status::Done {
                    self.status = Status::Failed;
                    self.subtitle = results
                        .iter()
                        .find_map(|r| str_of(r, "error"))
                        .map(first_line)
                        .unwrap_or_default();
                } else if self.status == Status::Done {
                    self.subtitle = plural(results.len(), "page", "pages");
                }
                for r in results {
                    text.push_str(&format!(
                        "{}\n{}\n\n",
                        str_of(r, "url").unwrap_or_default(),
                        str_of(r, "error")
                            .or_else(|| str_of(r, "content"))
                            .unwrap_or_default()
                    ));
                }
            }
        }
        self.detail = Detail::Text(Output::new(&text));
    }

    fn finish_delegate(&mut self, json: Option<&Value>, error: Option<&str>) {
        let Detail::Delegate(tasks) = &mut self.detail else {
            return;
        };
        let refused = json.is_some_and(|v| v.get("success") == Some(&Value::Bool(false)));
        if refused && tasks.iter().all(|t| t.id.is_none()) {
            // No subagent was started (delegation paused, too many tasks): an ordinary failed
            // call, with what it asked for.
            let goals: Vec<&str> = tasks.iter().map(|t| t.goal.trim()).collect();
            let goals = goals.join("\n\n");
            self.call = (!goals.trim().is_empty()).then(|| goals.into());
            // Opened, it says why in full: the line above cuts it.
            let why = json.and_then(|v| str_of(v, "error")).unwrap_or_default();
            self.detail = match why.trim() {
                "" => Detail::None,
                why => Detail::Text(Output::new(why)),
            };
            return;
        }
        // `background: true`: they have only just started.
        if let Some(sent) = json.and_then(|v| v.get("subagents")).and_then(Value::as_array) {
            for (i, sent) in sent.iter().enumerate() {
                if tasks.len() <= i {
                    tasks.push(Subtask::new(str_of(sent, "goal").unwrap_or_default()));
                }
                let task = &mut tasks[i];
                task.background = true;
                task.id = str_of(sent, "subagent_id").map(str::to_string);
                task.model = str_of(sent, "model").unwrap_or_default().to_string();
                task.effort = str_of(sent, "effort").unwrap_or_default().to_string();
            }
            return;
        }
        let results = json
            .and_then(|v| v.get("results"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (i, result) in results.iter().enumerate() {
            let index = result
                .get("task_index")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                // One that fits neither list (a damaged or imported thread) makes no cards.
                .filter(|n| *n < tasks.len().max(results.len()))
                .unwrap_or(i);
            if tasks.len() <= index {
                tasks.resize_with(index + 1, || Subtask::new(""));
            }
            let task = &mut tasks[index];
            task.end(str_of(result, "status").unwrap_or_default());
            if let Some(model) = str_of(result, "model") {
                task.model = model.to_string();
            }
            if let Some(effort) = str_of(result, "effort") {
                task.effort = effort.to_string();
            }
            // One that failed after it had written something: why, not what it wrote (its steps
            // have that).
            let (summary, error) = (str_of(result, "summary"), str_of(result, "error"));
            let said = match task.why() {
                Some(_) => [error, summary],
                None => [summary, error],
            };
            let said = said.into_iter().flatten().find(|s| !s.trim().is_empty());
            task.summary = said.unwrap_or_default().to_string();
            task.duration_s = result.get("duration_seconds").and_then(Value::as_f64);
            // The trace is the subagent's tool use: `{tool, status}`.
            if let Some(trace) = result.get("tool_trace").and_then(Value::as_array) {
                task.tools = trace
                    .iter()
                    .map(|t| SubTool {
                        name: str_of(t, "tool").unwrap_or("?").to_string(),
                        preview: String::new(),
                        failed: str_of(t, "status") == Some("error"),
                    })
                    .collect();
                task.count = trace.len();
            }
        }
        // A result that does not name a task: the call's own end is the task's.
        for task in tasks.iter_mut().filter(|t| t.status == Status::Running) {
            task.end(if error.is_some() { "failed" } else { "completed" });
            task.summary = error.unwrap_or_default().to_string();
        }
        let done = tasks.iter().filter(|t| t.status == Status::Done).count();
        let failed = tasks.iter().filter(|t| t.status == Status::Failed).count();
        self.subtitle = match (done, failed) {
            (d, 0) if d == tasks.len() => String::new(),
            (d, f) => format!("{d} done, {f} failed"),
        };
        if failed > 0 && done == 0 && !tasks.is_empty() {
            self.status = Status::Failed;
        }
    }
}

/// The JSON value a result starts with, and the text after it. The core joins a result's text
/// blocks with newlines, so a JSON result can be followed by the harness's notes (a loop warning,
/// "identical call"): the value is still read. `None` for a result that is not JSON.
fn leading_json(result: &str) -> (Option<Value>, &str) {
    let mut values = serde_json::Deserializer::from_str(result).into_iter::<Value>();
    match values.next() {
        // Objects and arrays only: plain text that starts with a number or `true` is text.
        Some(Ok(value)) if value.is_object() || value.is_array() => {
            let rest = &result[values.byte_offset()..];
            (Some(value), rest)
        }
        _ => (None, ""),
    }
}

fn pretty_result(json: Option<&Value>, raw: &str) -> String {
    match json {
        Some(Value::String(s)) => s.clone(),
        Some(v) => serde_json::to_string_pretty(v).unwrap_or_else(|_| raw.to_string()),
        None => raw.to_string(),
    }
}

/// `Remembered "..."`, `Updated memory`, `Removed from your profile`.
fn memory_title(args: &Value) -> String {
    let target = if str_of(args, "target") == Some("user") {
        "your profile"
    } else {
        "memory"
    };
    let op = args
        .get("operations")
        .and_then(Value::as_array)
        .and_then(|o| o.first());
    let many = args
        .get("operations")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let snippet = |text: Option<&str>| {
        let text = first_line(text.unwrap_or_default());
        let cut: String = text.chars().take(80).collect();
        if cut.len() < text.len() {
            format!("{cut}...")
        } else {
            cut
        }
    };
    let head = match op.and_then(|o| str_of(o, "action")) {
        Some("add") => format!(
            "Remembered: {}",
            snippet(op.and_then(|o| str_of(o, "content")))
        ),
        Some("patch") => format!(
            "Updated {target}: {}",
            snippet(op.and_then(|o| str_of(o, "content")))
        ),
        Some("remove") => format!(
            "Removed from {target}: {}",
            snippet(op.and_then(|o| str_of(o, "old_text")))
        ),
        Some("note_read") => format!("Read a note in {target}"),
        _ => format!("Changed {target}"),
    };
    if many > 1 {
        format!("{head} (+{} more)", many - 1)
    } else {
        head
    }
}

fn skill_name(args: &Value) -> Option<String> {
    args.get("operations")
        .and_then(Value::as_array)
        .and_then(|o| o.iter().find_map(|o| str_of(o, "name")))
        .map(str::to_string)
}

/// `Created skill deploy`, `Updated skill deploy`.
fn skill_title(args: &Value) -> String {
    let op = args
        .get("operations")
        .and_then(Value::as_array)
        .and_then(|o| o.first());
    let name = skill_name(args).unwrap_or_else(|| "a skill".to_string());
    let many = args
        .get("operations")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let head = match op.and_then(|o| str_of(o, "action")) {
        Some("create") => format!("Created skill {name}"),
        Some("delete") => format!("Deleted skill {name}"),
        Some("patch") | Some("edit") | Some("write_file") | Some("remove_file") => {
            format!("Updated skill {name}")
        }
        _ => format!("Changed skill {name}"),
    };
    if many > 1 {
        format!("{head} (+{} more)", many - 1)
    } else {
        head
    }
}

// --- changed files ----------------------------------------------------------------------------

/// A file a turn changed, with the lines it added and removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
}

/// The files the edit cards of a turn changed, in the order they were first touched, a file edited
/// twice once with its counts added up. A failed edit changed nothing. Paths use `/`.
pub fn changed_files<'a>(cards: impl IntoIterator<Item = &'a ToolCard>) -> Vec<ChangedFile> {
    let mut files: Vec<ChangedFile> = Vec::new();
    for card in cards {
        if card.status != Status::Done {
            continue;
        }
        let Detail::Edit {
            path,
            additions,
            deletions,
            ..
        } = &card.detail
        else {
            continue;
        };
        let path = path.replace('\\', "/");
        match files.iter_mut().find(|f| f.path == path) {
            Some(file) => {
                file.additions += additions;
                file.deletions += deletions;
            }
            None => files.push(ChangedFile {
                path,
                additions: *additions,
                deletions: *deletions,
            }),
        }
    }
    files
}

/// A node of the changed files' tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Dir {
        name: String,
        path: String,
        additions: u32,
        deletions: u32,
        children: Vec<Node>,
    },
    File {
        name: String,
        path: String,
        additions: u32,
        deletions: u32,
    },
}

impl Node {
    pub fn path(&self) -> &str {
        match self {
            Node::Dir { path, .. } | Node::File { path, .. } => path,
        }
    }
}

/// The tree of `files`: folders first, then files, each sorted by name (digits as numbers, case
/// ignored); a folder with one folder in it is joined with it (`src/thread`), with the counts of
/// the folder's files added up.
pub fn build_tree(files: &[ChangedFile]) -> Vec<Node> {
    #[derive(Default)]
    struct Dir {
        dirs: Vec<(String, Dir)>,
        files: Vec<ChangedFile>,
    }
    let mut root = Dir::default();
    for file in files {
        let parts: Vec<&str> = file.path.split('/').filter(|p| !p.is_empty()).collect();
        let Some((_, dirs)) = parts.split_last() else {
            continue;
        };
        let mut at = &mut root;
        for part in dirs {
            let ix = match at.dirs.iter().position(|(n, _)| n == part) {
                Some(ix) => ix,
                None => {
                    at.dirs.push(((*part).to_string(), Dir::default()));
                    at.dirs.len() - 1
                }
            };
            at = &mut at.dirs[ix].1;
        }
        at.files.push(ChangedFile {
            path: parts.join("/"),
            ..file.clone()
        });
    }

    fn natural(a: &str, b: &str) -> std::cmp::Ordering {
        // Digits as numbers, the rest case-insensitive.
        let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
        loop {
            match (x.peek().copied(), y.peek().copied()) {
                (None, None) => return std::cmp::Ordering::Equal,
                (None, _) => return std::cmp::Ordering::Less,
                (_, None) => return std::cmp::Ordering::Greater,
                (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                    let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                        let mut n = String::new();
                        while let Some(d) = it.peek().copied().filter(char::is_ascii_digit) {
                            n.push(d);
                            it.next();
                        }
                        n.parse::<u128>().unwrap_or(0)
                    };
                    let (m, n) = (take(&mut x), take(&mut y));
                    if m != n {
                        return m.cmp(&n);
                    }
                }
                (Some(p), Some(q)) => {
                    let (p, q) = (p.to_lowercase().next(), q.to_lowercase().next());
                    if p != q {
                        return p.cmp(&q);
                    }
                    x.next();
                    y.next();
                }
            }
        }
    }

    fn convert(dir: Dir, prefix: &str) -> Vec<Node> {
        let mut dirs = dir.dirs;
        dirs.sort_by(|a, b| natural(&a.0, &b.0));
        let mut files = dir.files;
        files.sort_by(|a, b| {
            natural(
                a.path.rsplit('/').next().unwrap_or(""),
                b.path.rsplit('/').next().unwrap_or(""),
            )
        });
        let mut nodes: Vec<Node> = dirs
            .into_iter()
            .map(|(name, dir)| {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                let children = convert(dir, &path);
                let (additions, deletions) = sum(&children);
                compact(name, path, additions, deletions, children)
            })
            .collect();
        nodes.extend(files.into_iter().map(|f| Node::File {
            name: f.path.rsplit('/').next().unwrap_or(&f.path).to_string(),
            path: f.path,
            additions: f.additions,
            deletions: f.deletions,
        }));
        nodes
    }

    /// `a` holding only `b` is `a/b`.
    fn compact(
        mut name: String,
        mut path: String,
        mut additions: u32,
        mut deletions: u32,
        mut children: Vec<Node>,
    ) -> Node {
        while children.len() == 1 && matches!(children[0], Node::Dir { .. }) {
            let Node::Dir {
                name: inner,
                path: inner_path,
                additions: a,
                deletions: d,
                children: inner_children,
            } = children.remove(0)
            else {
                unreachable!("checked above");
            };
            name = format!("{name}/{inner}");
            path = inner_path;
            additions = a;
            deletions = d;
            children = inner_children;
        }
        Node::Dir {
            name,
            path,
            additions,
            deletions,
            children,
        }
    }

    fn sum(nodes: &[Node]) -> (u32, u32) {
        nodes.iter().fold((0, 0), |(a, d), n| match n {
            Node::Dir {
                additions,
                deletions,
                ..
            }
            | Node::File {
                additions,
                deletions,
                ..
            } => (a + additions, d + deletions),
        })
    }

    convert(root, "")
}

/// One row of the tree as drawn: the node and how deep it sits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub node: Node,
    pub depth: usize,
    /// A folder that is open (its children follow).
    pub open: bool,
}

/// The rows of `nodes`, a folder's children after it unless its path is in `closed`.
pub fn tree_rows(nodes: &[Node], closed: &std::collections::HashSet<String>) -> Vec<TreeRow> {
    fn walk(
        nodes: &[Node],
        closed: &std::collections::HashSet<String>,
        depth: usize,
        out: &mut Vec<TreeRow>,
    ) {
        for node in nodes {
            match node {
                Node::Dir { path, children, .. } => {
                    let open = !closed.contains(path);
                    out.push(TreeRow {
                        node: node.clone(),
                        depth,
                        open,
                    });
                    if open {
                        walk(children, closed, depth + 1, out);
                    }
                }
                Node::File { .. } => out.push(TreeRow {
                    node: node.clone(),
                    depth,
                    open: false,
                }),
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, closed, 0, &mut out);
    out
}

/// The paths of every folder in `nodes`.
pub fn dir_paths(nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    for node in nodes {
        if let Node::Dir { path, children, .. } = node {
            out.push(path.clone());
            out.extend(dir_paths(children));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn done(name: &str, args: Value, result: Value) -> ToolCard {
        // As our tools flag it: `success: false` is an error result.
        let is_error = result.get("success") == Some(&json!(false));
        ToolCard::from_stored(name, &args, Some(&result.to_string()), is_error)
    }

    #[test]
    fn a_command_has_its_first_line_its_exit_code_and_its_output() {
        let card = done(
            "terminal",
            json!({"command": "cargo test\n--all"}),
            json!({"output": "ok\n\u{1b}[31mFAILED\u{1b}[0m\n", "exit_code": 101, "cwd": "C:/p", "duration_ms": 1200}),
        );
        assert_eq!(card.kind, ToolKind::Command);
        assert_eq!(
            (card.title.as_str(), card.exit_code, card.duration_ms),
            // The head says there are more lines.
            ("cargo test \u{2026}", Some(101), Some(1200))
        );
        assert_eq!(
            card.status,
            Status::Done,
            "a non-zero exit is not a failed call"
        );
        let Detail::Command { output, cwd, .. } = &card.detail else {
            panic!()
        };
        assert_eq!(cwd.as_deref(), Some("C:/p"));
        assert!(output.lines().is_none(), "kept raw until the card opens");
        let mut card = card;
        card.prepare_open();
        let Detail::Command { output, .. } = &card.detail else {
            panic!()
        };
        let lines = output.lines().unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].text, "FAILED");
        assert_eq!(lines[1].spans.len(), 1);
    }

    #[test]
    fn a_reads_line_numbers_are_a_column_of_their_own_and_no_empty_lines_end_an_output() {
        let mut read = Output::numbered("9|# Notes\n10|\n11|a|b\n\n\n");
        read.ensure();
        let texts: Vec<&str> = read.lines().unwrap().iter().map(|l| l.text.as_str()).collect();
        // The file's own empty line stays; the ones after the text do not.
        assert_eq!(texts, ["# Notes", "", "a|b"]);
        assert_eq!(**read.numbers().unwrap(), [Some(9), Some(10), Some(11)]);
        assert_eq!(read.plain(), "# Notes\n\na|b");
        // A search's numbers say where its matches are: copied, opened or not.
        let mut found = Output::matches("src/a.rs\n12|fn main()\n");
        assert_eq!(found.plain(), "src/a.rs\n12|fn main()");
        found.ensure();
        assert_eq!(found.lines().unwrap()[1].text, "fn main()");
        assert_eq!(found.plain(), "src/a.rs\n12|fn main()");

        let mut page = Output::new("url\ntext\n\n  \n\n");
        assert_eq!(page.line_count(), 2);
        page.ensure();
        assert_eq!(page.lines().unwrap().len(), 2);
        assert_eq!(page.numbers(), None);
        // Only a read's and a search's lines are numbered.
        assert_eq!(Output::new("1|x").plain(), "1|x");
    }

    #[test]
    fn a_commands_folder_is_named_only_when_it_is_not_the_threads() {
        let thread = Some("C:\\work\\athena");
        for same in ["C:\\work\\athena", "c:/work/athena/", "", "."] {
            assert_eq!(shown_folder(same, thread), None, "{same}");
        }
        assert_eq!(
            shown_folder("C:/work/athena/crates/core", thread).as_deref(),
            Some("crates/core")
        );
        assert_eq!(
            shown_folder("C:\\work\\athena-n12", thread).as_deref(),
            Some("C:\\work\\athena-n12")
        );
        assert_eq!(shown_folder("C:/p", None).as_deref(), Some("C:/p"));
        assert_eq!(shown_folder("C:/work", thread).as_deref(), Some("C:/work"));
        // "\u{130}" is two characters in lower case.
        assert_eq!(
            shown_folder("C:/\u{130}/src", Some("C:/\u{130}")).as_deref(),
            Some("src")
        );
    }

    #[test]
    fn only_a_shells_command_has_a_dollar_and_an_open_row_does_not_repeat_it() {
        let python = done(
            "run_script",
            json!({"language": "python", "code": "print(1)"}),
            json!({"output": "1", "exit_code": 0}),
        );
        assert!(!python.shell());
        assert_eq!(python.open_title().as_deref(), Some("Ran a Python script"));
        assert_eq!(command_text("print(1)", &Output::new("1"), false), "print(1)\n1");
        assert!(python.plain_text().starts_with("print(1)\n"));

        let shell = done(
            "terminal",
            json!({"command": "ls"}),
            json!({"output": "a", "exit_code": 0}),
        );
        assert!(shell.shell());
        assert_eq!(shell.open_title().as_deref(), Some("Ran a command"));
        assert!(shell.plain_text().starts_with("$ ls\n"));
        let running = ToolCard::started("terminal", &json!({"command": "ls"}));
        assert_eq!(running.open_title().as_deref(), Some("Running a command"));
        assert_eq!(
            ToolCard::started("read_file", &json!({"path": "a"})).open_title(),
            None
        );
    }

    #[test]
    fn a_timed_out_command_is_failed_and_keeps_its_output_and_the_reason() {
        let card = done(
            "terminal",
            json!({"command": "sleep 99"}),
            json!({"success": false, "error": "Command timed out after 1s and was killed.", "output": "partial", "exit_code": -1, "timed_out": true}),
        );
        assert_eq!(card.status, Status::Failed);
        assert_eq!(card.subtitle, "Command timed out after 1s and was killed.");
        let Detail::Command { output, note, .. } = &card.detail else {
            panic!()
        };
        assert_eq!(&*output.raw, "partial");
        assert!(note.as_deref().unwrap().contains("timed out"));
    }

    #[test]
    fn a_background_command_says_so_while_it_runs_and_after() {
        let started = ToolCard::started(
            "terminal",
            &json!({"command": "npm run dev", "background": true}),
        );
        assert!(
            matches!(&started.detail, Detail::Command { note: Some(n), .. } if n.contains("background"))
        );
        let card = done(
            "terminal",
            json!({"command": "npm run dev", "background": true}),
            json!({"session_id": "proc_1", "pid": 4}),
        );
        let Detail::Command { note, .. } = &card.detail else {
            panic!()
        };
        assert!(note.as_deref().unwrap().contains("proc_1"));
    }

    #[test]
    fn progress_replaces_the_live_output_while_the_call_runs() {
        let mut card = ToolCard::started("terminal", &json!({"command": "make"}));
        card.progress("step 1\n");
        card.progress("step 1\nstep 2\n");
        let Detail::Command { output, .. } = &card.detail else {
            panic!()
        };
        assert_eq!(output.lines().unwrap().len(), 2);
        assert_eq!(card.status, Status::Running);
        // A late progress event does not replace the result.
        card.finish(r#"{"output": "done", "exit_code": 0, "error": null}"#, false);
        card.progress("late\n");
        let Detail::Command { output, .. } = &card.detail else {
            panic!()
        };
        assert!(output.raw.contains("done"));
    }

    #[test]
    fn a_call_the_head_cannot_hold_is_kept_whole_for_the_opened_card() {
        let short = ToolCard::started("read_file", &json!({"path": "a.rs"}));
        assert_eq!(short.call, None);
        let path = format!("C:/{}/main.rs", "very-long-folder/".repeat(6));
        let read = ToolCard::started("read_file", &json!({ "path": path }));
        assert_eq!(read.call.as_deref(), Some(path.as_str()));
        assert!(read.expandable(), "before it has a result");
        let tool = format!("mcp__server__{}", "x".repeat(60));
        let other = ToolCard::started(&tool, &json!({}));
        assert_eq!(other.call.as_deref(), Some(tool.as_str()));
        let search = ToolCard::started("search_files", &json!({"pattern": "p".repeat(60), "path": "src"}));
        assert!(search.call.unwrap().ends_with("\nin src"));
        let memory = ToolCard::started(
            "memory",
            &json!({"operations": [{"action": "add", "content": "one\ntwo"}]}),
        );
        assert_eq!(memory.call.as_deref(), Some("one\ntwo"));
        // A command's card shows the command; its head says there is more, and it always opens.
        let command = ToolCard::from_stored(
            "terminal",
            &json!({"command": "echo a\necho b"}),
            Some(r#"{"output": "", "exit_code": 0, "error": null}"#),
            false,
        );
        assert_eq!(command.title, "echo a \u{2026}");
        assert!(command.expandable());
        assert!(capped(&"y".repeat(MAX_CALL + 5)).ends_with("[... 5 more characters not shown ...]"));
    }

    #[test]
    fn a_stored_call_without_a_result_runs_again_when_its_turn_does() {
        let mut card = ToolCard::from_stored("terminal", &json!({"command": "make"}), None, false);
        assert_eq!(card.status, Status::Failed);
        card.resume();
        assert_eq!(card.status, Status::Running);
        assert_eq!(card.subtitle, "");
        let mut done = ToolCard::from_stored("read_file", &json!({"path": "a"}), Some("x"), true);
        done.resume();
        assert_eq!(done.status, Status::Failed, "it has a result");
    }

    #[test]
    fn a_patch_reads_its_counts_from_the_unified_diff_and_a_running_one_from_its_arguments() {
        let args = json!({"path": "src/a.rs", "old_string": "fn b() {}", "new_string": "fn b() { todo() }\n// note"});
        let running = ToolCard::started("patch", &args);
        let Detail::Edit {
            additions,
            deletions,
            from_args,
            ..
        } = &running.detail
        else {
            panic!()
        };
        assert_eq!((*additions, *deletions, *from_args), (2, 1, true));
        let diff = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@\n fn a() {}\n-fn b() {}\n+fn b() { todo() }\n+// note\n fn c() {}\n";
        let card = done(
            "patch",
            args,
            json!({"success": true, "diff": diff, "files_modified": ["src/a.rs"], "replacements": 1}),
        );
        assert_eq!(card.title, "Edited src/a.rs");
        let Detail::Edit {
            additions,
            deletions,
            from_args,
            diff,
            ..
        } = &card.detail
        else {
            panic!()
        };
        assert_eq!((*additions, *deletions, *from_args), (2, 1, false));
        assert_eq!(diff.lines.len(), 6);
    }

    #[test]
    fn a_written_file_counts_its_lines_as_added() {
        let card = done(
            "write_file",
            json!({"path": "new.txt", "content": "a\nb\nc\n"}),
            json!({"success": true, "path": "new.txt", "bytes_written": 6, "verified": true}),
        );
        assert_eq!(card.title, "Wrote new.txt");
        let Detail::Edit {
            additions,
            deletions,
            ..
        } = &card.detail
        else {
            panic!()
        };
        assert_eq!((*additions, *deletions), (3, 0));
    }

    #[test]
    fn a_failed_edit_changes_no_file_and_says_why() {
        let card = done(
            "patch",
            json!({"path": "a.rs", "old_string": "x", "new_string": "y"}),
            json!({"success": false, "error": "old_string was not found in a.rs"}),
        );
        assert_eq!(card.status, Status::Failed);
        assert_eq!(card.subtitle, "old_string was not found in a.rs");
        assert!(changed_files([&card]).is_empty());
        let Detail::Edit {
            additions,
            deletions,
            ..
        } = &card.detail
        else {
            panic!()
        };
        assert_eq!((*additions, *deletions), (0, 0));
    }

    #[test]
    fn reads_and_searches_are_one_line_with_their_counts() {
        let read = done(
            "read_file",
            json!({"path": "notes.md", "offset": 10, "limit": 5}),
            json!({"content": "10|a\n11|b", "total_lines": 40, "file_size": 90}),
        );
        assert_eq!(
            (read.title.as_str(), read.subtitle.as_str()),
            ("Read notes.md", "lines 10\u{2013}14")
        );
        let whole = done(
            "read_file",
            json!({"path": "n.md"}),
            json!({"content": "1|a", "total_lines": 1, "file_size": 3}),
        );
        assert_eq!(whole.subtitle, "1 line");
        let many = done(
            "read_file",
            json!({"paths": ["a", "b", "c"]}),
            json!({"files": [{"path": "a", "content": "x"}, {"path": "b", "success": false, "error": "no"}], "files_read": 2, "files_failed": 1}),
        );
        assert_eq!(
            (many.title.as_str(), many.subtitle.as_str()),
            ("Read 3 files", "2 read, 1 failed")
        );
        let search = done(
            "search_files",
            json!({"pattern": "Streaming", "path": "docs"}),
            json!({"matches": [{"path": "docs/a.md", "line": 3, "content": "Streaming x"}], "total_count": 1}),
        );
        assert_eq!(
            (search.title.as_str(), search.subtitle.as_str()),
            ("Searched \"Streaming\"", "1 match in docs")
        );
        let Detail::Text(text) = &search.detail else {
            panic!()
        };
        assert_eq!(&*text.raw, "docs/a.md:3: Streaming x\n");
        let none = done(
            "search_files",
            json!({"pattern": "zzz", "target": "files"}),
            json!({"files": [], "total_count": 0}),
        );
        assert_eq!(
            (none.title.as_str(), none.subtitle.as_str()),
            ("Searched files for \"zzz\"", "no files")
        );
    }

    #[test]
    fn a_web_fetch_with_a_blocked_page_is_failed_with_the_reason() {
        let ok = done(
            "web_extract",
            json!({"urls": ["https://example.com/a?b=1", "https://other.org"]}),
            json!({"results": [{"url": "https://example.com/a?b=1", "title": "T", "content": "body", "error": null}]}),
        );
        assert_eq!(
            (ok.title.as_str(), ok.status),
            ("Fetched example.com and 1 more", Status::Done)
        );
        assert_eq!(ok.subtitle, "1 page");
        let blocked = done(
            "web_extract",
            json!({"urls": ["http://127.0.0.1:9/x"]}),
            json!({"results": [{"url": "http://127.0.0.1:9/x", "title": "", "content": "", "error": "Blocked: URL targets a private or internal network address"}]}),
        );
        assert_eq!(blocked.status, Status::Failed);
        assert!(blocked.subtitle.starts_with("Blocked"));
        let search = done(
            "web_search",
            json!({"query": "rust gpui"}),
            json!({"success": true, "data": {"web": [{"title": "GPUI", "url": "https://gpui.rs", "description": "d", "position": 1}]}}),
        );
        assert_eq!(
            (search.title.as_str(), search.subtitle.as_str()),
            ("Searched the web for \"rust gpui\"", "1 result")
        );
    }

    #[test]
    fn memory_and_skill_writes_link_to_their_screens() {
        let memory = done(
            "memory",
            json!({"target": "user", "operations": [{"action": "add", "content": "Prefers tabs"}]}),
            json!({"success": true, "message": "Entry added."}),
        );
        assert_eq!(memory.title, "Remembered: Prefers tabs");
        let Detail::Write { message, link } = &memory.detail else {
            panic!()
        };
        assert_eq!(
            (message.as_str(), link),
            ("Entry added.", &Screen::Memory("user".into()))
        );
        assert_eq!(link.label(), "Open your profile");
        let skill = done(
            "skill_manage",
            json!({"operations": [{"action": "create", "name": "deploy", "content": "..."}]}),
            json!({"success": true, "message": "Skill 'deploy' created."}),
        );
        assert_eq!(skill.title, "Created skill deploy");
        let Detail::Write { link, .. } = &skill.detail else {
            panic!()
        };
        assert_eq!(link, &Screen::Skill("deploy".into()));
        let staged = done(
            "memory",
            json!({"target": "memory", "operations": [{"action": "add", "content": "x"}]}),
            json!({"success": true, "staged": true, "message": "Saved for review by the user."}),
        );
        let Detail::Write { link, .. } = &staged.detail else {
            panic!()
        };
        assert_eq!((link, link.label().as_str()), (&Screen::Staging, "Review it"));
        let failed = done(
            "memory",
            json!({"target": "memory", "operations": [{"action": "add", "content": "x"}]}),
            json!({"success": false, "error": "Memory is full"}),
        );
        assert_eq!(
            (failed.status, failed.subtitle.as_str()),
            (Status::Failed, "Memory is full")
        );
    }

    #[test]
    fn a_delegation_lists_its_tasks_with_their_trace() {
        let args = json!({"tasks": [{"goal": "Find the parser"}, {"goal": "Find the lexer"}]});
        let running = ToolCard::started("delegate_task", &args);
        assert_eq!(running.title, "Delegated 2 tasks");
        let card = done(
            "delegate_task",
            args,
            json!({"results": [
                {"task_index": 0, "status": "completed", "summary": "It is in parse.rs", "duration_seconds": 3.5, "tool_trace": [{"tool": "read_file", "status": "ok"}, {"tool": "terminal", "status": "error"}]},
                {"task_index": 1, "status": "failed", "summary": "", "error": "model gone"}
            ], "total_duration_seconds": 4.0}),
        );
        let Detail::Delegate(tasks) = &card.detail else {
            panic!()
        };
        assert_eq!(tasks[0].status, Status::Done);
        assert_eq!(tasks[0].tools.len(), 2);
        assert!(tasks[0].tools[1].failed);
        assert_eq!(
            (tasks[1].status, tasks[1].summary.as_str()),
            (Status::Failed, "model gone")
        );
        assert_eq!((tasks[0].why(), tasks[1].why()), (None, Some("model gone")));
        assert_eq!(card.subtitle, "1 done, 1 failed");
        // It had written something before it failed; a result from before every failure had a
        // reason; one that was stopped did not fail.
        let others = done(
            "delegate_task",
            json!({"tasks": [{"goal": "a"}, {"goal": "b"}, {"goal": "c"}]}),
            json!({"results": [
                {"task_index": 0, "status": "failed", "summary": "Looking...", "error": "model gone"},
                {"task_index": 1, "status": "failed", "summary": "", "error": null},
                {"task_index": 2, "status": "interrupted", "summary": ""}
            ]}),
        );
        let Detail::Delegate(others) = &others.detail else {
            panic!()
        };
        let why: Vec<_> = others.iter().map(Subtask::why).collect();
        assert_eq!(why, [Some("model gone"), Some("It ended without an answer."), None]);
        assert_eq!((tasks[0].count, tasks[1].count), (2, 0));
        let one = ToolCard::started(
            "delegate_task",
            &json!({"tasks": [{"goal": "One thing\nmore"}]}),
        );
        assert_eq!(one.title, "Delegated: One thing");
        // The tool takes one task without the list too.
        let alone = ToolCard::started("delegate_task", &json!({"goal": "Alone", "context": "x"}));
        assert_eq!(alone.title, "Delegated: Alone");
        // CP12.1: a title names it, whatever it is asked to do.
        let titled = json!({"tasks": [{"goal": "Go on", "title": "Parser\n tests", "context": " c "}]});
        let titled = ToolCard::started("delegate_task", &titled);
        assert_eq!(titled.title, "Delegated: Parser tests");
        assert!(matches!(&titled.detail, Detail::Delegate(tasks)
            if tasks[0].goal == "Go on" && tasks[0].context == "c"));
        assert_eq!(Subtask::new(" \n Find it\nnow").name(), "Find it");
        assert_eq!(Subtask::new("").name(), "A subagent");
        assert!(matches!(&alone.detail, Detail::Delegate(tasks) if tasks[0].goal == "Alone"));
    }

    #[test]
    fn a_preview_has_no_marks() {
        assert_eq!(unmarked("## The **parser** is in `parse.rs`"), "The parser is in parse.rs");
        assert_eq!(unmarked("- > *Three* tests in *.rs, 2 * 3"), "Three tests in *.rs, 2 * 3");
        assert_eq!(unmarked("-5 is wrong"), "-5 is wrong");
        for marks in ["```rust", "---", "|---|:-:|", ""] {
            assert_eq!(unmarked(marks), "", "{marks}");
        }
    }

    /// A call that started no subagent is no subagent's card; one whose result is missing or
    /// unreadable still has its cards.
    #[test]
    fn a_refused_delegation_is_an_ordinary_failed_call() {
        let args = json!({"tasks": [{"goal": "one"}, {"goal": "two"}]});
        let refused = done(
            "delegate_task",
            args.clone(),
            json!({"success": false, "error": "Delegation is paused by the user"}),
        );
        assert_eq!(
            (refused.status, refused.subtitle.as_str()),
            (Status::Failed, "Delegation is paused by the user")
        );
        let Detail::Text(why) = &refused.detail else {
            panic!("opened, it says why: {:?}", refused.detail)
        };
        assert_eq!(why.plain(), "Delegation is paused by the user");
        assert_eq!(refused.call.as_deref(), Some("one\n\ntwo"));
        assert!(refused.expandable());

        let states = |card: &ToolCard| -> Vec<(Status, bool, String)> {
            let Detail::Delegate(tasks) = &card.detail else {
                panic!("{:?}", card.detail)
            };
            tasks
                .iter()
                .map(|t| (t.status, t.stopped, t.summary.clone()))
                .collect()
        };
        let mut stopped = ToolCard::from_stored("delegate_task", &args, None, false);
        assert!(stopped.without_result());
        assert_eq!(
            states(&stopped),
            [
                (Status::Failed, true, String::new()),
                (Status::Failed, true, String::new())
            ]
        );
        stopped.resume();
        assert!(states(&stopped).iter().all(|s| s.0 == Status::Running));
        let broken = ToolCard::from_stored("delegate_task", &args, Some("The tool broke"), true);
        assert_eq!(
            states(&broken)[1],
            (Status::Failed, false, "The tool broke".to_string())
        );
        let one_stopped = done(
            "delegate_task",
            args,
            json!({"results": [
                {"task_index": 0, "status": "interrupted", "summary": "half", "model": "m"},
                {"task_index": 1, "status": "completed", "summary": "whole", "model": "m"}
            ]}),
        );
        assert_eq!(
            states(&one_stopped),
            [
                (Status::Failed, true, "half".to_string()),
                (Status::Done, false, "whole".to_string())
            ]
        );
    }

    #[test]
    fn an_unknown_tool_shows_its_name_arguments_and_result_as_they_are() {
        let card = done(
            "clipboard",
            json!({"todos": [{"id": "1"}]}),
            json!({"todos": []}),
        );
        assert_eq!(card.kind, ToolKind::Generic);
        let Detail::Generic { args, result } = &card.detail else {
            panic!()
        };
        assert!(args.contains("todos"));
        assert_eq!(result.raw.trim(), "{\n  \"todos\": []\n}");
        let mcp = ToolCard::from_stored(
            "github__list_issues",
            &json!({"repo": "x"}),
            Some("plain text from a server"),
            false,
        );
        assert_eq!(
            mcp.status,
            Status::Done,
            "an unknown tool may answer in plain text"
        );
        let Detail::Generic { result, .. } = &mcp.detail else {
            panic!()
        };
        assert_eq!(&*result.raw, "plain text from a server");
    }

    #[test]
    fn a_call_fails_when_the_core_says_so_not_because_its_text_is_plain() {
        // The harness's own error (an unknown tool, a cancelled call): the core's flag.
        let card = ToolCard::from_stored(
            "read_file",
            &json!({"path": "a"}),
            Some("Tool call was cancelled"),
            true,
        );
        assert_eq!(
            (card.status, card.subtitle.as_str()),
            (Status::Failed, "Tool call was cancelled")
        );
        // Plain text that is not an error (a result too big for the model, replaced by a note
        // saying where it was saved): done.
        let spilled = ToolCard::from_stored(
            "read_file",
            &json!({"path": "big.log"}),
            Some("The result was 2 MB; it is saved in scratch/r1.txt."),
            false,
        );
        assert_eq!(spilled.status, Status::Done);
    }

    #[test]
    fn a_json_result_followed_by_the_harness_notes_is_still_read() {
        // `tool_result_text` joins a result's text blocks: the guardrails' notes come after.
        let text = format!(
            "{}\nYou ran this exact command 3 times; it returned the same output.",
            json!({"output": "ok", "exit_code": 0, "duration_ms": 5})
        );
        let card = ToolCard::from_stored("terminal", &json!({"command": "ls"}), Some(&text), false);
        assert_eq!((card.status, card.duration_ms), (Status::Done, Some(5)));
        let Detail::Command { output, note, .. } = &card.detail else {
            panic!()
        };
        assert_eq!(&*output.raw, "ok");
        assert!(note.as_deref().unwrap().contains("3 times"));
        let read = ToolCard::from_stored(
            "read_file",
            &json!({"path": "a"}),
            Some(&format!("{}\nnote", json!({"content": "x", "total_lines": 1}))),
            false,
        );
        assert_eq!((read.status, read.subtitle.as_str()), (Status::Done, "1 line"));
    }

    #[test]
    fn a_call_without_a_result_is_failed_not_spinning() {
        let card = ToolCard::from_stored("terminal", &json!({"command": "x"}), None, false);
        assert_eq!(card.status, Status::Failed);
        assert!(card.subtitle.contains("No result"));
    }

    #[test]
    fn changed_files_add_up_per_file_and_leave_failed_edits_out() {
        let edit = |path: &str, a: &str, b: &str| {
            done(
                "patch",
                json!({"path": path, "old_string": a, "new_string": b}),
                json!({"success": true, "diff": format!("--- a/{path}\n+++ b/{path}\n@@ -1,1 +1,1 @@\n-{a}\n+{b}\n"), "files_modified": [path]}),
            )
        };
        let failed = done(
            "patch",
            json!({"path": "z.rs"}),
            json!({"success": false, "error": "no"}),
        );
        let cards = [
            edit("src/a.rs", "x", "y"),
            edit("src/b.rs", "x", "y"),
            edit("src/a.rs", "y", "z"),
            failed,
        ];
        let files = changed_files(&cards);
        assert_eq!(
            files,
            vec![
                ChangedFile {
                    path: "src/a.rs".into(),
                    additions: 2,
                    deletions: 2
                },
                ChangedFile {
                    path: "src/b.rs".into(),
                    additions: 1,
                    deletions: 1
                },
            ]
        );
    }

    fn file(path: &str, a: u32, d: u32) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            additions: a,
            deletions: d,
        }
    }

    #[test]
    fn the_tree_puts_folders_first_joins_single_folders_and_sorts_naturally() {
        let tree = build_tree(&[
            file("README.md", 1, 0),
            file("crates/native/src/thread/b10.rs", 3, 1),
            file("crates/native/src/thread/b2.rs", 4, 0),
            file("crates/native/src/lib.rs", 1, 1),
        ]);
        let names: Vec<&str> = tree
            .iter()
            .map(|n| match n {
                Node::Dir { name, .. } | Node::File { name, .. } => name.as_str(),
            })
            .collect();
        assert_eq!(names, ["crates/native/src", "README.md"]);
        let Node::Dir {
            path,
            additions,
            deletions,
            children,
            ..
        } = &tree[0]
        else {
            panic!()
        };
        assert_eq!(path, "crates/native/src");
        assert_eq!((*additions, *deletions), (8, 2));
        let inner: Vec<&str> = children
            .iter()
            .map(|n| match n {
                Node::Dir { name, .. } | Node::File { name, .. } => name.as_str(),
            })
            .collect();
        assert_eq!(inner, ["thread", "lib.rs"]);
        let Node::Dir {
            children: thread, ..
        } = &children[0]
        else {
            panic!()
        };
        let order: Vec<&str> = thread.iter().map(|n| n.path()).collect();
        assert_eq!(
            order,
            [
                "crates/native/src/thread/b2.rs",
                "crates/native/src/thread/b10.rs"
            ]
        );
    }

    #[test]
    fn closed_folders_hide_their_children_in_the_rows() {
        let tree = build_tree(&[
            file("a/b.rs", 1, 0),
            file("a/c/d.rs", 1, 0),
            file("e.rs", 1, 0),
        ]);
        let all = tree_rows(&tree, &Default::default());
        let shown: Vec<(&str, usize)> = all.iter().map(|r| (r.node.path(), r.depth)).collect();
        assert_eq!(
            shown,
            [
                ("a", 0),
                ("a/c", 1),
                ("a/c/d.rs", 2),
                ("a/b.rs", 1),
                ("e.rs", 0)
            ]
        );
        let closed: std::collections::HashSet<String> = ["a".to_string()].into();
        let rows = tree_rows(&tree, &closed);
        assert_eq!(
            rows.iter().map(|r| r.node.path()).collect::<Vec<_>>(),
            ["a", "e.rs"]
        );
        assert!(!rows[0].open);
        assert_eq!(dir_paths(&tree), ["a", "a/c"]);
    }
}
