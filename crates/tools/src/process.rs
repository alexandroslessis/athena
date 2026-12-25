//! Background processes: `terminal(background=true)` and the `process_manage` tool.
//!
//! **What a window sees** (CP11.24): when the session's bridge watches processes
//! ([`crate::UserBridge::watches_processes`], the app's), each one reports a [`ProcessSnapshot`]
//! when it starts, at most once per [`RELAY_INTERVAL`] while it prints, and once when it ends,
//! and keeps a record of it in the data folder ([`crate::process_records`]), so its card still
//! shows after the app is restarted.
//!
//! **Bounded**: a process that prints without end holds [`MAX_BUFFERED_BYTES`] of output at most,
//! and of a line without an end only its start ([`MAX_LINE_BYTES`]) is kept. Of the ones that
//! ended, the newest [`ENDED_WHOLE`] keep all of that, older ones only their end.
//!
//! **Notify** (CP11.25): what a process started with `notify` came to waits for the agent
//! ([`crate::background_results`]); the bridge is told ([`crate::UserBridge::background_finished`]).
//!
//! **Stop** ends everything the process started: each one is put in a job object before it runs
//! ([`sandbox::spawn_contained`]), so terminating it kills them all, however they were started.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use athena_agent::operation::Emitter;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{oneshot, watch};

use crate::background_results::{BackgroundResults, FinishedJob, JobEnd, JobKind, job_name};
use crate::process_records::RecordFile;
use crate::sandbox::{self, Sandbox, Spawned, Spec, Writer};
use crate::shell::{
    LiveRelay, ProcessTree, RELAY_INTERVAL, ShellKind, command, command_for_powershell,
    encode_powershell,
};
use crate::{SessionTools, ToolOutput, UserBridge, display_path, parse_args};

const MAX_BUFFERED_LINES: usize = 5000;
const MAX_BUFFERED_BYTES: usize = 2 * 1024 * 1024;
/// Lines of output a process status list carries (its viewer's tail).
const STATUS_TAIL_LINES: usize = 200;
const DEFAULT_LOG_LINES: usize = 200;
const DEFAULT_WAIT_SECS: u64 = 180;
const MAX_WAIT_SECS: u64 = 600;
const MAX_LINE_CHARS: usize = 4000;
/// The bytes of one line that are held while it is read ([`MAX_LINE_CHARS`] of any characters).
const MAX_LINE_BYTES: usize = 4 * MAX_LINE_CHARS;
/// What the agent is given of a process's output when it is told that it ended.
const TAIL_LINES_IN_RESULT: usize = 20;
const TAIL_CHARS_IN_RESULT: usize = 4000;
/// What the agent is told of a process with `notify` that ran when Athena, or its thread, closed.
const CLOSED: &str = "Athena was closed while it ran, which ended it; how far it came is not known.";
/// This many ended processes of a session keep their whole output; an older one keeps its last
/// [`STATUS_TAIL_LINES`] lines, at most [`ENDED_TAIL_BYTES`] of them.
const ENDED_WHOLE: usize = 8;
const ENDED_TAIL_BYTES: usize = 32 * 1024;
/// What a window is sent of a process's output: its newest lines, up to this many characters.
const SNAPSHOT_TAIL_CHARS: usize = 8 * 1024;
/// How often a watched process's record is written while it prints.
const SAVE_INTERVAL: Duration = Duration::from_secs(1);

/// Where a background process is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ProcessState {
    Running,
    /// It ended by itself.
    Exited {
        code: Option<i32>,
    },
    /// The user or the agent stopped it (Stop, `process_manage` kill), or its thread was closed.
    Stopped,
    /// It ran when Athena closed: only a record read back says this.
    Closed,
}

/// A background process as a window shows it (CP11.24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessSnapshot {
    /// `proc_…`, as `process_manage` names it.
    pub id: String,
    /// The tool call that started it, whose card it is (`None`: a script started it).
    pub call_id: Option<String>,
    pub command: String,
    pub cwd: String,
    /// Unix milliseconds.
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    #[serde(flatten)]
    pub state: ProcessState,
    /// The newest lines it printed, secrets masked.
    pub tail: String,
    /// Lines printed since it started.
    pub lines: u64,
    /// Counts up with every snapshot of the process: a window keeps the newest.
    pub seq: u64,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The last `MAX_BUFFERED_LINES` lines (and at most `MAX_BUFFERED_BYTES` of them), numbered from
/// the start of the process.
#[derive(Default)]
struct OutputBuffer {
    lines: VecDeque<String>,
    total: usize,
    bytes: usize,
    /// The line each stream (stdout, stderr) has begun and not ended.
    partial: [String; 2],
}

impl OutputBuffer {
    fn push(&mut self, line: String) {
        self.bytes += line.len();
        self.lines.push_back(line);
        self.total += 1;
        self.keep(MAX_BUFFERED_LINES, MAX_BUFFERED_BYTES);
    }

    /// Drops the oldest lines past `lines` of them and `bytes` (the newest always stays).
    fn keep(&mut self, lines: usize, bytes: usize) {
        while self.lines.len() > lines || (self.bytes > bytes && self.lines.len() > 1) {
            let gone = self.lines.pop_front().unwrap_or_default();
            self.bytes -= gone.len();
        }
    }

    fn first_kept(&self) -> usize {
        self.total - self.lines.len()
    }

    /// Lines with absolute index >= `from`, and the index after the last one.
    fn since(&self, from: usize) -> (Vec<String>, usize, bool) {
        let first = self.first_kept();
        let skipped = from < first;
        let start = from.max(first) - first;
        (
            self.lines.iter().skip(start).cloned().collect(),
            self.total,
            skipped,
        )
    }

    /// What came since line `from`, for a relay that shows only its end: the newest of those
    /// lines (`chars` bytes of them or a line more), the bytes of them all, and the index after
    /// the last one. A flood since `from` is then not copied and masked whole each time.
    fn newest_since(&self, from: usize, chars: usize) -> (String, usize, usize) {
        let new = self.total - from.clamp(self.first_kept(), self.total);
        let (mut bytes, mut kept, mut left) = (0, Vec::new(), chars);
        for line in self.lines.iter().rev().take(new) {
            bytes += line.len() + 1;
            if left > 0 {
                kept.push(line.as_str());
                left = left.saturating_sub(line.len() + 1);
            }
        }
        kept.reverse();
        let mut text = kept.join("\n");
        if new > 0 {
            text.push('\n');
        }
        (text, bytes, self.total)
    }

    fn range(&self, offset: usize, limit: usize) -> Vec<String> {
        let first = self.first_kept();
        let start = offset.max(first) - first;
        self.lines.iter().skip(start).take(limit).cloned().collect()
    }

    /// The newest lines, the unfinished ones last: at most `lines` of them and `chars` characters
    /// (the newest is kept, cut at its front, when it alone is longer).
    fn tail(&self, lines: usize, chars: usize) -> String {
        let newest = self
            .partial
            .iter()
            .rev()
            .filter(|partial| !partial.is_empty())
            .chain(self.lines.iter().rev());
        let mut kept: Vec<&str> = Vec::new();
        let mut left = chars;
        for line in newest.take(lines) {
            let count = line.chars().count();
            if count > left {
                if kept.is_empty() {
                    let at = line.char_indices().nth(count - left).map_or(0, |(i, _)| i);
                    kept.push(&line[at..]);
                }
                break;
            }
            left = left.saturating_sub(count + 1);
            kept.push(line);
        }
        kept.reverse();
        kept.join("\n")
    }
}

/// The end of `text`: at most `lines` of its lines and `chars` characters, from the start of a
/// line when one starts in them.
fn newest(text: &str, lines: usize, chars: usize) -> &str {
    let mut from = match text.char_indices().rev().nth(chars.saturating_sub(1)) {
        Some((at, _)) if at > 0 && text.as_bytes()[at - 1] != b'\n' => {
            text[at..].find('\n').map_or(at, |end| at + end + 1)
        }
        Some((at, _)) => at,
        None => 0,
    };
    if let Some((at, _)) = text.rmatch_indices('\n').nth(lines.saturating_sub(1)) {
        from = from.max(at + 1);
    }
    &text[from..]
}

/// One stream of output split into lines as it arrives, holding no more than one line's start
/// ([`MAX_LINE_BYTES`]) however long a line is. A carriage return that does not end a line starts
/// it again, as a terminal shows a progress bar.
#[derive(Default)]
struct LineSplitter {
    line: Vec<u8>,
    /// The line is longer than what is held: the rest of it is dropped.
    cut: bool,
    /// A `\r` whose next byte has not come yet.
    returned: bool,
}

impl LineSplitter {
    /// Takes in `chunk`, adding the lines it ends to `done`.
    fn push(&mut self, chunk: &[u8], done: &mut Vec<String>) {
        for &byte in chunk {
            match byte {
                b'\n' => done.push(self.take()),
                b'\r' => self.returned = true,
                _ => {
                    if self.returned {
                        self.clear();
                    }
                    if self.line.len() < MAX_LINE_BYTES {
                        self.line.push(byte);
                    } else {
                        self.cut = true;
                    }
                }
            }
        }
    }

    fn clear(&mut self) {
        self.line.clear();
        self.cut = false;
        self.returned = false;
    }

    /// The line so far.
    fn unfinished(&self) -> String {
        let text = String::from_utf8_lossy(&self.line);
        match text.char_indices().nth(MAX_LINE_CHARS) {
            Some((at, _)) => format!("{}…", &text[..at]),
            None if self.cut => format!("{text}…"),
            None => text.into_owned(),
        }
    }

    /// Ends the line.
    fn take(&mut self) -> String {
        let line = self.unfinished();
        self.clear();
        line
    }
}

struct BackgroundProcess {
    id: String,
    call_id: Option<String>,
    command: String,
    cwd: PathBuf,
    tree: ProcessTree,
    started: Instant,
    started_ms: i64,
    ended_ms: Mutex<Option<i64>>,
    output: Mutex<OutputBuffer>,
    poll_cursor: Mutex<usize>,
    stdin: tokio::sync::Mutex<Option<Writer>>,
    exit: watch::Receiver<Option<Option<i32>>>,
    /// Stop was asked for, so its end is not its own.
    stopped: AtomicBool,
    /// Bumped with every chunk of output.
    changes: watch::Sender<u64>,
    /// The number of the last snapshot taken.
    seq: Mutex<u64>,
}

impl BackgroundProcess {
    fn exit_status(&self) -> Option<Option<i32>> {
        *self.exit.borrow()
    }

    /// Ends the process and everything it started. One that ended may have left a program running
    /// (its output redirected away), which is still in its job.
    fn stop(&self) {
        if self.exit_status().is_none() {
            self.stopped.store(true, Ordering::Relaxed);
            self.tree.kill();
        } else if self.tree.has_job() {
            self.tree.kill();
        }
    }

    fn status_json(&self) -> Value {
        let mut value = json!({
            "session_id": self.id,
            "command": self.command,
            "cwd": display_path(&self.cwd),
            "running_seconds": self.started.elapsed().as_secs(),
            "output_lines": self.output.lock().total,
        });
        match self.exit_status() {
            None => value["status"] = json!("running"),
            Some(code) => {
                value["status"] = json!("exited");
                value["exit_code"] = json!(code);
            }
        }
        value
    }

    /// The process as the agent is told of its end.
    fn job(&self, end: JobEnd, text: String) -> FinishedJob {
        FinishedJob {
            id: self.id.clone(),
            kind: JobKind::Process,
            name: job_name(&self.command),
            call_id: self.call_id.clone(),
            index: 0,
            ended_ms: self.ended_ms.lock().unwrap_or(self.started_ms),
            end,
            text,
            message: None,
        }
    }

    /// [`Self::job`] once it has ended with `code`.
    fn ended_job(&self, code: Option<i32>) -> FinishedJob {
        let stopped = self.stopped.load(Ordering::Relaxed);
        let (end, how) = match code {
            _ if stopped => (JobEnd::Stopped, "It was stopped.".to_string()),
            Some(0) => (JobEnd::Completed, "Exit code: 0".to_string()),
            Some(code) => (JobEnd::Failed, format!("Exit code: {code}")),
            None => (JobEnd::Failed, "It ended without an exit code.".to_string()),
        };
        let tail = self
            .output
            .lock()
            .tail(2 * TAIL_LINES_IN_RESULT, 2 * TAIL_CHARS_IN_RESULT);
        let masked = crate::redact::redact_terminal_output(&tail, &self.command);
        let last = newest(&masked, TAIL_LINES_IN_RESULT, TAIL_CHARS_IN_RESULT);
        let output = match last.trim().is_empty() {
            true => "It printed nothing.".to_string(),
            false => format!("Last output:\n{last}"),
        };
        self.job(end, format!("{how}\n{output}"))
    }

    fn snapshot(&self) -> ProcessSnapshot {
        // Held while it is made, so that a later number never carries an older state.
        let mut seq = self.seq.lock();
        *seq += 1;
        let state = match self.exit_status() {
            None => ProcessState::Running,
            Some(_) if self.stopped.load(Ordering::Relaxed) => ProcessState::Stopped,
            Some(code) => ProcessState::Exited { code },
        };
        // Set a moment before the state is.
        let ended_ms = self
            .ended_ms
            .lock()
            .filter(|_| state != ProcessState::Running);
        // Masked over twice what is sent, then cut: a secret of several lines (a private key) is
        // still seen whole when the cut falls inside it.
        let (tail, lines) = {
            let output = self.output.lock();
            (
                output.tail(2 * STATUS_TAIL_LINES, 2 * SNAPSHOT_TAIL_CHARS),
                output.total as u64,
            )
        };
        let masked = crate::redact::redact_terminal_output(&tail, &self.command);
        ProcessSnapshot {
            id: self.id.clone(),
            call_id: self.call_id.clone(),
            command: self.command.clone(),
            cwd: display_path(&self.cwd),
            started_ms: self.started_ms,
            ended_ms,
            state,
            tail: newest(&masked, STATUS_TAIL_LINES, SNAPSHOT_TAIL_CHARS).to_string(),
            lines,
            seq: *seq,
        }
    }
}

#[derive(Default)]
pub struct ProcessRegistry {
    processes: Mutex<HashMap<String, Arc<BackgroundProcess>>>,
}

impl ProcessRegistry {
    fn find(&self, prefix: &str) -> Result<Arc<BackgroundProcess>, String> {
        let processes = self.processes.lock();
        let matches: Vec<_> = processes
            .values()
            .filter(|process| {
                process.id.starts_with(prefix)
                    || process.id.trim_start_matches("proc_").starts_with(prefix)
            })
            .cloned()
            .collect();
        match matches.len() {
            1 => Ok(matches.into_iter().next().expect("one match")),
            0 => Err(format!(
                "No background process matches '{prefix}'. Use action='list' to see them."
            )),
            n => Err(format!(
                "'{prefix}' matches {n} processes; use a longer prefix."
            )),
        }
    }

    /// Every process, oldest first.
    fn all(&self) -> Vec<Arc<BackgroundProcess>> {
        let mut list: Vec<_> = self.processes.lock().values().cloned().collect();
        list.sort_by_key(|process| process.started);
        list
    }

    /// Every process's status (the `process` tool's `list`), oldest first.
    pub(crate) fn status_list(&self) -> Vec<Value> {
        self.all()
            .iter()
            .map(|process| {
                let mut status = process.status_json();
                // The last lines it printed, for a viewer of the process.
                let output = process.output.lock();
                let skip = output.lines.len().saturating_sub(STATUS_TAIL_LINES);
                status["output_tail"] = json!(
                    output
                        .lines
                        .iter()
                        .skip(skip)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                status
            })
            .collect()
    }

    /// Every process as a window shows it, oldest first.
    pub(crate) fn snapshots(&self) -> Vec<ProcessSnapshot> {
        self.all()
            .iter()
            .map(|process| process.snapshot())
            .collect()
    }

    /// Cuts the output of the ended processes but the newest [`ENDED_WHOLE`] to its end, so that
    /// a session that runs many does not hold it all.
    fn trim_ended(&self) {
        let ended = self
            .all()
            .into_iter()
            .rev()
            .filter(|process| process.exit_status().is_some());
        for process in ended.skip(ENDED_WHOLE) {
            let mut output = process.output.lock();
            output.keep(STATUS_TAIL_LINES, ENDED_TAIL_BYTES);
            output.lines.shrink_to_fit();
        }
    }

    /// How many of the processes are still running.
    pub(crate) fn running(&self) -> usize {
        self.processes
            .lock()
            .values()
            .filter(|process| process.exit_status().is_none())
            .count()
    }

    pub async fn kill_all(&self) {
        let processes: Vec<_> = self.processes.lock().values().cloned().collect();
        for process in processes {
            process.stop();
        }
    }
}

/// Reads one of a process's streams (`stream`: 0 stdout, 1 stderr) into its buffer.
fn read_output<R: AsyncRead + Unpin + Send + 'static>(
    mut reader: R,
    stream: usize,
    process: Arc<BackgroundProcess>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut chunk = vec![0u8; 8 * 1024];
        let mut lines = LineSplitter::default();
        let mut done = Vec::new();
        loop {
            let read = match reader.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(read) => read,
            };
            lines.push(&chunk[..read], &mut done);
            let unfinished = lines.unfinished();
            {
                let mut output = process.output.lock();
                done.drain(..).for_each(|line| output.push(line));
                output.partial[stream] = unfinished;
            }
            process.changes.send_modify(|n| *n += 1);
        }
        if !lines.line.is_empty() {
            let last = lines.take();
            let mut output = process.output.lock();
            output.push(last);
            output.partial[stream].clear();
        }
        process.changes.send_modify(|n| *n += 1);
    })
}

/// Resolves once the process has ended and its output has been read to the end.
async fn ended(exit: &mut watch::Receiver<Option<Option<i32>>>) {
    // The sender goes only with the app's shutdown: an end too.
    let _ = exit.wait_for(Option::is_some).await;
}

/// Tells the bridge and the record what becomes of a watched process: at most once per
/// [`RELAY_INTERVAL`] while it prints (the record once a second), and once when it ends.
///
/// The first record is written here and not by the call that started the process: a turn stopped
/// at that moment drops the call, and the process would go on unseen. `kept` says it is written.
async fn watch_process(
    process: Arc<BackgroundProcess>,
    bridge: Arc<dyn UserBridge>,
    session: String,
    mut record: Option<RecordFile>,
    mut changes: watch::Receiver<u64>,
    first: ProcessSnapshot,
    kept: oneshot::Sender<()>,
) {
    if let Some(record) = &mut record {
        record.write(first).await;
    }
    let _ = kept.send(());
    let mut exit = process.exit.clone();
    let mut saved = tokio::time::Instant::now();
    // The newest snapshot that is not in the record yet.
    let mut unsaved: Option<ProcessSnapshot> = None;
    loop {
        let news = tokio::select! {
            biased;
            () = ended(&mut exit) => break,
            Ok(()) = changes.changed() => true,
            () = tokio::time::sleep_until(saved + SAVE_INTERVAL), if unsaved.is_some() => false,
        };
        if news {
            let snapshot = process.snapshot();
            bridge.process_changed(&session, snapshot.clone());
            unsaved = Some(snapshot);
        }
        if saved.elapsed() >= SAVE_INTERVAL
            && let Some(snapshot) = unsaved.take()
        {
            if let Some(record) = &mut record {
                record.write(snapshot).await;
            }
            saved = tokio::time::Instant::now();
        }
        if news {
            tokio::select! {
                () = tokio::time::sleep(RELAY_INTERVAL) => {}
                () = ended(&mut exit) => {}
            }
        }
    }
    let last = process.snapshot();
    bridge.process_changed(&session, last.clone());
    if let Some(record) = &mut record {
        record.write(last).await;
    }
}

/// Notes that a background job runs, off the async workers.
async fn begin_job(
    results: Arc<BackgroundResults>,
    closed: FinishedJob,
) -> Option<crate::background_results::RunningJob> {
    tokio::task::spawn_blocking(move || results.begin(&closed))
        .await
        .ok()
}

pub async fn spawn(
    tools: &SessionTools,
    command_line: &str,
    workdir: Option<PathBuf>,
    notify: bool,
    call_id: Option<&str>,
) -> ToolOutput {
    let cwd = workdir.unwrap_or_else(|| tools.cwd());
    let scratch = tools.scratch_dir.clone();
    let _ = tokio::fs::create_dir_all(&scratch).await;
    let level = tools.shell.sandbox();
    // `terminal.sandbox = "low"`: folders labelled, caches redirected, and PowerShell whatever
    // the configured shell (Git Bash can't start at Low), as the terminal (`shell::run_low`).
    let low = match level {
        Sandbox::Low => Some(tools.shell.prepare_low().await),
        Sandbox::Off => None,
    };
    let mut notes: Vec<String> = Vec::new();
    let kind = match (tools.shell.kind(), level) {
        (ShellKind::GitBash(_), Sandbox::Low) => {
            notes.push(crate::shell::RAN_IN_POWERSHELL.to_string());
            &ShellKind::PowerShell
        }
        (kind, _) => kind,
    };
    notes.extend(low.iter().flat_map(|low| low.notes.iter().cloned()));
    // The thread's Python environment (`shell_python.rs`): activated at the top of the process's
    // own command line, after the approval check of `command_line` (the lines are Athena's,
    // quoted by `athena_core`).
    let python = tools.shell.python();
    let prefixed = |powershell: bool| match &python {
        Some(activation) => format!(
            "{}{command_line}",
            crate::shell_python::background_prefix(activation, powershell)
        ),
        None => command_line.to_string(),
    };
    let mut builder = match kind {
        ShellKind::GitBash(bash) => {
            let mut builder = command(bash, &cwd, &scratch);
            builder
                .args(["--noprofile", "--norc", "-c"])
                .arg(prefixed(false));
            builder
        }
        ShellKind::PowerShell => {
            let mut builder = command_for_powershell(&cwd, &scratch);
            builder
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-EncodedCommand",
                ])
                .arg(encode_powershell(&prefixed(true)));
            builder
        }
    };
    if let Some(low) = &low {
        low.apply(&mut builder);
    }
    // Background processes outlive the tool call; the registry kills them at session end.
    let spec = Spec {
        stdin_piped: true,
        kill_on_drop: false,
    };
    let Spawned {
        mut child,
        stdin,
        stdout,
        stderr,
        tree,
    } = match sandbox::spawn_contained(&mut builder, spec, level) {
        Ok(spawned) => spawned,
        Err(error) => return ToolOutput::error(format!("Could not start the process: {error}")),
    };

    let id = format!("proc_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let (exit_tx, exit_rx) = watch::channel(None);
    let process = Arc::new(BackgroundProcess {
        id: id.clone(),
        call_id: call_id.map(str::to_string),
        command: command_line.to_string(),
        cwd: cwd.clone(),
        tree,
        started: Instant::now(),
        started_ms: now_ms(),
        ended_ms: Mutex::new(None),
        output: Mutex::new(OutputBuffer::default()),
        poll_cursor: Mutex::new(0),
        stdin: tokio::sync::Mutex::new(stdin),
        exit: exit_rx,
        stopped: AtomicBool::new(false),
        changes: watch::Sender::new(0),
        seq: Mutex::new(0),
    });
    // Before the readers start, so the watcher misses none of what they read.
    let changes = process.changes.subscribe();
    let stdout = read_output(stdout, 0, process.clone());
    let stderr = read_output(stderr, 1, process.clone());
    tools
        .processes
        .processes
        .lock()
        .insert(id.clone(), process.clone());
    tools.processes.trim_ended();

    let bridge = tools.bridge.clone();
    let session_id = tools.session_id.clone();
    let waited = process.clone();
    let results = tools.results.clone().filter(|_| notify);
    let told = results.is_some();
    tokio::spawn(async move {
        let running = match results {
            Some(results) => begin_job(results, waited.job(JobEnd::Closed, CLOSED.into())).await,
            None => None,
        };
        let code = child.wait().await.ok().and_then(|status| status.code());
        let _ = stdout.await;
        let _ = stderr.await;
        *waited.ended_ms.lock() = Some(now_ms());
        let _ = exit_tx.send(Some(code));
        if let Some(running) = running {
            let job = waited.ended_job(code);
            let ended = job.clone();
            // Waits for the agent before anyone hears of it.
            let waits = tokio::task::spawn_blocking(move || running.finish(&ended)).await;
            if waits.unwrap_or(false) {
                bridge.background_finished(&session_id, &job);
            }
        }
    });

    if tools.bridge.watches_processes() {
        // Only a call has a card that reads the record back.
        let record = call_id.map(|_| RecordFile::new(&tools.data_dir, &tools.session_id, &id));
        let first = process.snapshot();
        tools
            .bridge
            .process_changed(&tools.session_id, first.clone());
        let (kept, written) = oneshot::channel();
        tokio::spawn(watch_process(
            process,
            tools.bridge.clone(),
            tools.session_id.clone(),
            record,
            changes,
            first,
            kept,
        ));
        let _ = written.await;
    }

    let hint = match (notify, told) {
        (true, true) => {
            "You are told when it ends, with its last output: at your next step while you work, else in a message of its own. Don't poll or wait for it; process_manage (poll, log, wait, kill) is there if you need it sooner."
        }
        (true, false) => {
            "notify has no effect in a subagent, whose processes end with it: use process_manage (wait, poll, log, kill)."
        }
        (false, _) => "Check on it with process_manage (poll, log, wait, kill).",
    };
    let mut value = json!({
        "session_id": id,
        "status": "running",
        "cwd": display_path(&cwd),
        "notify": told,
        "hint": hint,
    });
    if !notes.is_empty() {
        value["sandbox"] = json!(notes.join("\n"));
    }
    // The activation's own output is dropped here (`background_prefix`); a picked environment
    // whose interpreter was deleted is still told, so the process is not taken for running in it.
    if let Some(activation) = &python {
        if let Some(interpreter) = &activation.interpreter {
            let there = tokio::fs::metadata(interpreter)
                .await
                .is_ok_and(|meta| meta.is_file());
            if !there {
                value["python"] = json!(format!(
                    "The thread's Python environment, {}, has no interpreter at {} any more; this process runs without it. Ask the user to pick another in the thread details.",
                    activation.name,
                    display_path(interpreter)
                ));
            }
        }
    }
    ToolOutput::ok(value)
}

#[derive(Deserialize)]
struct ProcessArgs {
    action: String,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    timeout: Option<u64>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

/// `live`: the call's id and the turn's events, so that a `wait` shows what the process prints
/// meanwhile (CP11.24).
pub async fn process_manage(
    tools: &SessionTools,
    args: Value,
    live: Option<(&str, &Emitter)>,
) -> ToolOutput {
    let args: ProcessArgs = match parse_args("process_manage", args) {
        Ok(args) => args,
        Err(error) => return error,
    };
    if args.action == "list" {
        let list = tools.processes.all();
        return ToolOutput::ok(
            json!({"processes": list.iter().map(|p| p.status_json()).collect::<Vec<_>>()}),
        );
    }
    let Some(prefix) = args.session_id.as_deref() else {
        return ToolOutput::error(format!(
            "session_id is required for action '{}'.",
            args.action
        ));
    };
    let process = match tools.processes.find(prefix) {
        Ok(process) => process,
        Err(error) => return ToolOutput::error(error),
    };

    match args.action.as_str() {
        "poll" => {
            let mut cursor = process.poll_cursor.lock();
            let (lines, next, skipped) = process.output.lock().since(*cursor);
            *cursor = next;
            let mut value = process.status_json();
            value["new_output"] = json!(lines.join("\n"));
            if skipped {
                value["note"] =
                    json!("Some output since the last poll was dropped from the rolling buffer.");
            }
            ToolOutput::ok(value)
        }
        "log" => {
            let limit = args.limit.unwrap_or(DEFAULT_LOG_LINES);
            let (lines, offset) = {
                let output = process.output.lock();
                let offset = args
                    .offset
                    .unwrap_or_else(|| output.total.saturating_sub(limit));
                (output.range(offset, limit), offset.max(output.first_kept()))
            };
            let mut value = process.status_json();
            value["offset"] = json!(offset);
            value["output"] = json!(lines.join("\n"));
            ToolOutput::ok(value)
        }
        "wait" => {
            let timeout = Duration::from_secs(
                args.timeout
                    .unwrap_or(DEFAULT_WAIT_SECS)
                    .clamp(1, MAX_WAIT_SECS),
            );
            let relay = live.map(|(call, emit)| LiveRelay::new(call, "process_manage", emit));
            let deadline = Instant::now() + timeout;
            let mut exit = process.exit.clone();
            let mut shown = *process.poll_cursor.lock();
            let finished = loop {
                let step = deadline
                    .saturating_duration_since(Instant::now())
                    .min(RELAY_INTERVAL);
                let finished = tokio::time::timeout(step, ended(&mut exit)).await.is_ok();
                if let Some(relay) = &relay {
                    let (text, bytes, next) = process
                        .output
                        .lock()
                        .newest_since(shown, 2 * SNAPSHOT_TAIL_CHARS);
                    shown = next;
                    if !text.is_empty() {
                        let masked = crate::redact::redact_terminal_output(&text, &process.command);
                        relay.push(&masked, bytes);
                    }
                    relay.flush();
                }
                if finished || Instant::now() >= deadline {
                    break finished;
                }
            };
            let mut value = process.status_json();
            let (lines, next, _) = process.output.lock().since(*process.poll_cursor.lock());
            *process.poll_cursor.lock() = next;
            value["new_output"] = json!(lines.join("\n"));
            if !finished {
                value["note"] = json!(format!("Still running after {}s.", timeout.as_secs()));
            }
            ToolOutput::ok(value)
        }
        "kill" => {
            let running = process.exit_status().is_none();
            process.stop();
            if running {
                let mut exit = process.exit.clone();
                let _ = tokio::time::timeout(Duration::from_secs(5), ended(&mut exit)).await;
            }
            ToolOutput::ok(process.status_json())
        }
        "write" | "submit" => {
            let mut data = args.data.unwrap_or_default();
            if args.action == "submit" {
                data.push('\n');
            }
            let mut stdin = process.stdin.lock().await;
            let Some(pipe) = stdin.as_mut() else {
                return ToolOutput::error("stdin is closed for this process.");
            };
            if let Err(error) = async {
                pipe.write_all(data.as_bytes()).await?;
                pipe.flush().await
            }
            .await
            {
                return ToolOutput::error(format!("Could not write to stdin: {error}"));
            }
            ToolOutput::ok(json!({"session_id": process.id, "bytes_written": data.len()}))
        }
        "close" => {
            process.stdin.lock().await.take();
            ToolOutput::ok(json!({"session_id": process.id, "stdin": "closed"}))
        }
        other => ToolOutput::error(format!("Unknown action '{other}'.")),
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
