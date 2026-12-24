//! `--dev-send <prompt>` (DEV ONLY, with `--dev`): the app drives one turn by itself, for the
//! Phase 4 live check (`scripts/perf/native-thread-check.ps1`): once the list is read it opens the
//! first listed thread, sends the prompt as the dev strip would (`ThreadModel::submit`, so
//! `Backend::submit` = `Core::submit`), waits for the turn to stream and end, prints what the thread
//! shows on stderr (`dev-send: reply <n> chars: <head>`), writes the `--dump` if one was asked
//! for, reopens the thread from the store and prints the stored reply the same way
//! (`dev-send: stored <n> chars: <head>`), then quits. Every stage has a deadline; a stage that
//! does not finish prints `dev-send: failed: <why>` and quits. No pointer or keyboard is used: the
//! user's input is never touched.
//!
//! While the turn runs it also prints what the running command cards show (CP10.3, the live check
//! `scripts/perf/native-live-output-check.ps1`): `dev-send: live <tool> lines=<n> open=<bool>`
//! whenever a running command's output grows, and `dev-send: card <tool> <status> lines=<n>
//! open=<bool>` for every command card when the turn has ended.
//!
//! Background commands (CP11.24, `scripts/perf/native-background-check.ps1`): those the thread
//! already has when it opens are printed (`dev-send: earlier <name> state=... card=...`); those
//! the turn started, once each has printed (`dev-send: background ...`). `dev` and `flood` are
//! then stopped as Stop on their cards would (`dev-send: stopped ...`, then `stop-done`), the
//! rest are left as they are.
//!
//! The cards of a turn's subagents too (CP11.21, `scripts/perf/native-subagents-check.ps1`):
//! `dev-send: subagent <i> steps=<n> chars=<n> live=<n> open=<bool>` whenever one shows more
//! (`live`: the output lines of its running commands), and for each `dev-send: subagent-card ...`
//! when the turn has ended and `dev-send: subagent-kept ...` once it was opened in the reopened
//! thread. Meanwhile the driver writes "look in src" in the card of a subagent whose goal says
//! "told", and presses Stop on one whose goal says "stopped", once their scripts run.
//!
//! Background subagents (CP11.25, `scripts/perf/native-wake-check.ps1`): when the turn left some
//! running, the driver waits until they and the background commands (but one named `left`) have
//! ended and the agent, woken for them, is at rest again. The thread's rows from the prompt on are
//! printed (`dev-send: rows ...`; `footer(woken)` ends a turn that started by itself), and those
//! read back from the store the same way (`dev-send: stored-rows ...`).
//!
//! `--dev-answer <choice>` (CP5.3, the approval check `scripts/perf/native-approval-check.ps1`):
//! while the turn runs, whatever it asks is answered through the open thread's composer model
//! (the same call the panel's buttons and keys make): an approval with `<choice>`, a question
//! with its first choice. When `--dump <file>` is given, the element dump of each panel is written
//! first, to `<file>.approval` or `<file>.question`, so the check can see the panel on screen.

use std::time::{Duration, Instant};

use gpui_kit::{AnyWindowHandle, App, Entity};

use athena_core::delegation::{ProcessState, Step};

use crate::model::{AppModel, Phase, Selection};
use crate::thread::composer::ask::{Answer, Ask, Choice};
use crate::thread::ThreadModel;
use crate::thread::model::{RowKind, ThreadPhase};
use crate::thread::subagent::ChildKind;
use crate::thread::tools::{Detail, Status};

/// How long the whole drive may take.
const DEADLINE: Duration = Duration::from_secs(120);
const TICK: Duration = Duration::from_millis(100);

/// The newest assistant reply of `thread`, as the copy button would give it.
fn last_reply(thread: &Entity<ThreadModel>, cx: &App) -> Option<String> {
    let thread = thread.read(cx);
    let key = thread
        .rows()
        .iter()
        .rev()
        .find(|r| matches!(r.kind, RowKind::Assistant { .. }))?
        .key;
    thread.copy_text(key, cx)
}

/// What the thread's command cards show: (tool name, status, output lines, drawn open).
fn command_cards(thread: &Entity<ThreadModel>, cx: &App) -> Vec<(String, Status, usize, bool)> {
    thread
        .read(cx)
        .rows()
        .iter()
        .filter_map(|row| match &row.kind {
            RowKind::Work(group) => Some(group.entries.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| match &entry.card.detail {
            Detail::Command { output, .. } => Some((
                entry.card.name.clone(),
                entry.card.status,
                // The raw text: a finished card has not parsed its lines while it is closed.
                output.raw.lines().count(),
                entry.shown_open(),
            )),
            _ => None,
        })
        .collect()
}

/// A background command's name: the word after the last `#` of its command line, else the line.
fn tag(command: &str) -> &str {
    command.rsplit('#').next().unwrap_or(command).trim()
}

/// Each background command of the thread: its id, its name and a line about it and its card.
fn background(thread: &Entity<ThreadModel>, cx: &App) -> Vec<(String, String, String)> {
    let thread = thread.read(cx);
    let entries = thread
        .rows()
        .iter()
        .filter_map(|row| match &row.kind {
            RowKind::Work(group) => Some(group.entries.iter()),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    thread
        .processes()
        .iter()
        .map(|process| {
            let card = entries
                .iter()
                .find(|e| e.card.process.as_ref().is_some_and(|p| p.id == process.id));
            let state = match process.state {
                ProcessState::Running => "running".to_string(),
                ProcessState::Exited { code } => format!("exited({})", code.unwrap_or(-1)),
                ProcessState::Stopped => "stopped".to_string(),
                ProcessState::Closed => "closed".to_string(),
            };
            let card = match card {
                Some(e) => format!(
                    "label={:?} live={} open={}",
                    e.card.process_label().unwrap_or(""),
                    e.card.is_live(),
                    e.shown_open()
                ),
                None => "label=none".to_string(),
            };
            let name = tag(&process.command).to_string();
            let line = format!(
                "{name} state={state} lines={} {card} last={}",
                process.lines,
                head(process.tail.lines().last().unwrap_or_default()),
            );
            (process.id.clone(), name, line)
        })
        .collect()
}

/// The thread's rows from the last message that reads `prompt` on, a word for each: what a job the
/// agent was told of is, how it ended and its name; a footer says whether it offers Retry.
fn rows_since(thread: &Entity<ThreadModel>, prompt: &str, cx: &App) -> String {
    let rows = thread.read(cx).rows();
    let start = rows
        .iter()
        .rposition(|r| matches!(&r.kind, RowKind::User { text, .. } if text.as_ref() == prompt));
    let words = rows[start.unwrap_or(0)..].iter().filter_map(|row| {
        Some(match &row.kind {
            RowKind::User { .. } => "user".to_string(),
            RowKind::Assistant { .. } => "reply".to_string(),
            RowKind::Work(group) => format!("work({})", group.entries.len()),
            RowKind::Background(job) => {
                format!("told({:?} {:?} {})", job.kind, job.end, tag(&job.name))
            }
            RowKind::Footer(footer) if footer.woken => "footer(woken)".to_string(),
            RowKind::Footer(_) => "footer".to_string(),
            RowKind::Notice { text, .. } => format!("notice({})", head(text)),
            _ => return None,
        })
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Whether the agent works, or something in the background is still to end by itself.
fn busy(thread: &Entity<ThreadModel>, cx: &App) -> bool {
    let thread = thread.read(cx);
    thread.is_live()
        || !thread.background_children().is_empty()
        || thread.running_processes().any(|p| tag(&p.command) != "left")
}

/// What a subagent's card shows.
#[derive(Clone, PartialEq)]
struct SubagentCard {
    /// The keys of its timeline row and its call, and its place among the call's.
    at: (u64, u64, usize),
    goal: String,
    status: Status,
    stopped: bool,
    steps: usize,
    /// The words it wrote.
    chars: usize,
    /// The output lines of its running commands, as the card's own tool cards have them.
    live: usize,
    tools: usize,
    open: bool,
    summary: String,
}

impl SubagentCard {
    /// The line printed when it has ended.
    fn end(&self) -> String {
        format!(
            "{} {:?} stopped={} steps={} chars={} tools={} open={} summary={}",
            self.goal,
            self.status,
            self.stopped,
            self.steps,
            self.chars,
            self.tools,
            self.open,
            head(&self.summary)
        )
    }
}

fn subagent_cards(thread: &Entity<ThreadModel>, cx: &App) -> Vec<SubagentCard> {
    let mut cards = Vec::new();
    for row in thread.read(cx).rows() {
        let RowKind::Work(group) = &row.kind else {
            continue;
        };
        for entry in &group.entries {
            let Detail::Delegate(tasks) = &entry.card.detail else {
                continue;
            };
            for (i, (task, run)) in tasks.iter().zip(&entry.runs).enumerate() {
                let steps = run.log.steps.iter();
                let live = run.rows.iter().filter_map(|row| match &row.kind {
                    ChildKind::Tool(entry) if entry.card.status == Status::Running => Some(entry),
                    _ => None,
                });
                cards.push(SubagentCard {
                    at: (row.key, entry.key, i),
                    goal: task.goal.clone(),
                    status: task.status,
                    stopped: task.stopped,
                    steps: run.log.steps.len(),
                    chars: steps
                        .map(|step| match step {
                            Step::Text { text } => text.len(),
                            _ => 0,
                        })
                        .sum(),
                    live: live
                        .map(|entry| match &entry.card.detail {
                            Detail::Command { output, .. } => output.raw.lines().count(),
                            _ => 0,
                        })
                        .sum(),
                    tools: task.count,
                    open: run.shown(task),
                    summary: task.summary.clone(),
                });
            }
        }
    }
    cards
}

/// Does to a subagent's card what its goal asks for.
fn act(
    thread: &Entity<ThreadModel>,
    window: AnyWindowHandle,
    card: &SubagentCard,
    cx: &mut App,
) {
    let (row, entry, i) = card.at;
    if card.goal.contains("stopped") {
        eprintln!("dev-send: stopping subagent {i}");
        thread.update(cx, |t, cx| t.stop_subagent(entry, i, cx));
    } else if card.goal.contains("told") {
        eprintln!("dev-send: telling subagent {i}");
        let _ = window.update(cx, |_, window, cx| {
            thread.update(cx, |t, cx| {
                t.open_message(row, entry, i, window, cx);
                t.write_message(entry, i, "look in src", window, cx);
                t.send_message(row, entry, i, window, cx);
            })
        });
    }
}

fn head(text: &str) -> String {
    text.chars()
        .take(80)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Drives one turn in the app's window (see the module docs).
pub fn start(
    model: Entity<AppModel>,
    window: AnyWindowHandle,
    prompt: String,
    dump: Option<std::path::PathBuf>,
    answer: Option<String>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let started = Instant::now();
        let tick = || cx.background_executor().timer(TICK);
        let expired = || started.elapsed() > DEADLINE;
        let fail = |why: &str| eprintln!("dev-send: failed: {why}");

        // 1. The list is read: open the first thread.
        let session = loop {
            let ready = cx.update(|cx| {
                let m = model.read(cx);
                match m.phase() {
                    Phase::Ready => m.snapshot().threads.first().map(|t| Ok(t.id.clone())),
                    Phase::Failed(why) => Some(Err(why.clone())),
                    Phase::Starting => None,
                }
            });
            match ready {
                Some(Ok(id)) => break id,
                Some(Err(why)) => {
                    fail(&format!("the core did not start: {why}"));
                    return quit(cx);
                }
                None if expired() => {
                    fail("no thread was listed");
                    return quit(cx);
                }
                None => tick().await,
            }
        };
        cx.update(|cx| model.update(cx, |m, cx| m.open(&session, cx)));

        // 2. The thread's history is read: send the prompt.
        let thread = loop {
            let ready = cx.update(|cx| {
                let m = model.read(cx);
                let open = matches!(m.selected(), Selection::Thread(id) if *id == session);
                m.thread()
                    .filter(|t| open && *t.read(cx).phase() == ThreadPhase::Ready)
                    .cloned()
            });
            match ready {
                Some(thread) => break thread,
                None if expired() => {
                    fail("the thread did not open");
                    return quit(cx);
                }
                None => tick().await,
            }
        };
        // What the thread kept of background commands of an earlier run (they are read just
        // after the history).
        tick().await;
        cx.background_executor().timer(Duration::from_secs(1)).await;
        for (_, _, line) in cx.update(|cx| background(&thread, cx)) {
            eprintln!("dev-send: earlier {line}");
        }
        let earlier: std::collections::HashSet<String> = cx.update(|cx| {
            background(&thread, cx)
                .into_iter()
                .map(|(id, ..)| id)
                .collect()
        });
        // The prompt is printed whole, so a check sees it arrived in one piece (a shell that split
        // it at its spaces once sent only the first word).
        eprintln!("dev-send: sending to {session}: {prompt:?}");
        cx.update(|cx| thread.update(cx, |t, cx| t.submit(&prompt, cx)));

        // 3. The turn streams, then ends. With `--dev-answer`, what it asks is answered from the
        // composer's model while the panel is on screen (the dump of each panel is written first).
        let mut seen_live = false;
        let mut asked = std::collections::HashSet::new();
        let mut shown_lines = 0;
        let mut subagents: Vec<SubagentCard> = Vec::new();
        let mut acted = std::collections::HashSet::new();
        loop {
            let cards = cx.update(|cx| subagent_cards(&thread, cx));
            for (i, card) in cards.iter().enumerate() {
                if subagents.get(i) != Some(card) && card.status == Status::Running {
                    let SubagentCard { steps, chars, live, open, .. } = card;
                    eprintln!(
                        "dev-send: subagent {i} steps={steps} chars={chars} live={live} open={open}"
                    );
                }
                if card.status == Status::Running && card.tools > 0 && acted.insert(card.at) {
                    cx.update(|cx| act(&thread, window, card, cx));
                }
            }
            subagents = cards;
            // A running command's card: its lines as they grow.
            let running = cx.update(|cx| command_cards(&thread, cx));
            if let Some((name, _, lines, open)) =
                running.iter().rev().find(|c| c.1 == Status::Running)
                && *lines != shown_lines
            {
                shown_lines = *lines;
                eprintln!("dev-send: live {name} lines={lines} open={open}");
            }
            if cx.update(|cx| thread.read(cx).is_live()) {
                seen_live = true;
            } else if seen_live {
                break;
            }
            if let Some(choice) = answer.as_deref() {
                let waiting = cx.update(|cx| {
                    let composer = model.read(cx).composer().cloned()?;
                    let request = composer.read(cx).current_ask().cloned()?;
                    Some((composer, request))
                });
                if let Some((composer, request)) = waiting
                    && asked.insert(request.prompt_id.clone())
                {
                    let (kind, what, reply) = match &request.ask {
                        Ask::Approval(a) => {
                            let reply = Choice::parse(choice).unwrap_or(Choice::Deny);
                            ("approval", a.command.clone(), Answer::Approval(reply))
                        }
                        Ask::Clarify(q) => (
                            "question",
                            q.text.clone(),
                            Answer::Text(
                                q.choices
                                    .first()
                                    .cloned()
                                    .unwrap_or_else(|| "dev answer".to_string()),
                            ),
                        ),
                        // As they were filled in: what Enter does.
                        Ask::Models(tasks) => {
                            let picks: Vec<_> = tasks.iter().map(|t| t.pick.clone()).collect();
                            let names: Vec<_> = picks.iter().map(|pick| pick.name()).collect();
                            ("models", names.join(" "), Answer::Models(Some(picks)))
                        }
                    };
                    let by = request.asker.as_ref().map(|asker| format!(" by {}", asker.label()));
                    eprintln!("dev-send: asked {kind}{}: {}", by.unwrap_or_default(), head(&what));
                    #[cfg(feature = "dev")]
                    if let Some(path) = dump.clone() {
                        let path = std::path::PathBuf::from(format!("{}.{kind}", path.display()));
                        // Let the panel draw, then write what is on screen.
                        cx.background_executor()
                            .timer(Duration::from_millis(600))
                            .await;
                        cx.update(|cx| crate::dev::dump_after(window, Duration::ZERO, path, cx));
                        cx.background_executor()
                            .timer(Duration::from_millis(400))
                            .await;
                    }
                    eprintln!("dev-send: answering {kind} with {reply:?}");
                    cx.update(|cx| {
                        composer.update(cx, |c, cx| c.answer(&request.prompt_id, reply, cx))
                    });
                }
            }
            if expired() {
                fail(if seen_live {
                    "the turn did not end"
                } else {
                    "no turn started"
                });
                return quit(cx);
            }
            tick().await;
        }
        // The turn's background commands: once each has printed, stop the two that are to be.
        let started_now = |cx: &App| {
            let mut all = background(&thread, cx);
            all.retain(|(id, ..)| !earlier.contains(id));
            all
        };
        let behind = !cx.update(|cx| thread.read(cx).background_children().is_empty());
        if behind {
            // At rest: nothing for longer than a wake takes to come.
            let mut quiet = Instant::now();
            while quiet.elapsed() < Duration::from_secs(4) && !expired() {
                if cx.update(|cx| busy(&thread, cx)) {
                    quiet = Instant::now();
                }
                tick().await;
            }
        } else if !cx.update(|cx| started_now(cx)).is_empty() {
            while cx.update(|cx| thread.read(cx).processes().iter().any(|p| p.lines == 0))
                && !expired()
            {
                tick().await;
            }
            // Long enough for the flood to have flooded and the build to have ended.
            cx.background_executor().timer(Duration::from_secs(4)).await;
            for (_, _, line) in cx.update(|cx| started_now(cx)) {
                eprintln!("dev-send: background {line}");
            }
            let to_stop: Vec<String> = cx
                .update(|cx| started_now(cx))
                .into_iter()
                .filter(|(_, name, _)| name == "dev" || name == "flood")
                .map(|(id, ..)| id)
                .collect();
            for id in &to_stop {
                cx.update(|cx| thread.update(cx, |t, cx| t.stop_process(id, cx)));
            }
            let pressed = Instant::now();
            while cx.update(|cx| {
                thread
                    .read(cx)
                    .running_processes()
                    .any(|p| to_stop.contains(&p.id))
            }) && !expired()
            {
                tick().await;
            }
            for (id, _, line) in cx.update(|cx| started_now(cx)) {
                if to_stop.contains(&id) {
                    eprintln!("dev-send: stopped {line}");
                }
            }
            eprintln!(
                "dev-send: stop-done after {}ms",
                pressed.elapsed().as_millis()
            );
            // The check looks at the `.alive` files while the app still runs.
            cx.background_executor().timer(Duration::from_secs(5)).await;
            for (_, _, line) in cx.update(|cx| started_now(cx)) {
                eprintln!("dev-send: at-quit {line}");
            }
        }
        for (name, status, lines, open) in cx.update(|cx| command_cards(&thread, cx)) {
            eprintln!("dev-send: card {name} {status:?} lines={lines} open={open}");
        }
        for card in cx.update(|cx| subagent_cards(&thread, cx)) {
            eprintln!("dev-send: subagent-card {}", card.end());
        }
        eprintln!("dev-send: rows {}", cx.update(|cx| rows_since(&thread, &prompt, cx)));
        let shown = cx.update(|cx| last_reply(&thread, cx));
        match &shown {
            Some(text) => eprintln!("dev-send: reply {} chars: {}", text.len(), head(text)),
            None => {
                fail("the turn ended without a reply");
                return quit(cx);
            }
        }
        #[cfg(feature = "dev")]
        if let Some(path) = dump.clone() {
            cx.update(|cx| crate::dev::dump_after(window, Duration::ZERO, path, cx));
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
        }
        #[cfg(not(feature = "dev"))]
        let _ = &dump;

        // 4. The same thread read back from the store.
        cx.update(|cx| thread.update(cx, |t, cx| t.restart(cx)));
        let mut stored = None;
        while !expired() {
            let read = cx.update(|cx| {
                (*thread.read(cx).phase() == ThreadPhase::Ready)
                    .then(|| last_reply(&thread, cx))
                    .flatten()
            });
            if let Some(text) = read {
                stored = Some(text);
                break;
            }
            tick().await;
        }
        match stored {
            Some(text) => eprintln!("dev-send: stored {} chars: {}", text.len(), head(&text)),
            None => fail("the reply was not read back from the store"),
        }
        eprintln!("dev-send: stored-rows {}", cx.update(|cx| rows_since(&thread, &prompt, cx)));
        // Its subagents' cards, opened: what was kept of them.
        let cards = cx.update(|cx| subagent_cards(&thread, cx));
        for SubagentCard { at: (row, entry, i), .. } in cards.clone() {
            cx.update(|cx| thread.update(cx, |t, cx| t.toggle_subtask(row, entry, i, cx)));
        }
        while !cards.is_empty() && !expired() {
            tick().await;
            let cards = cx.update(|cx| subagent_cards(&thread, cx));
            if cards.iter().all(|card| card.steps > 0) {
                for card in cards {
                    eprintln!("dev-send: subagent-kept {}", card.end());
                }
                break;
            }
        }
        quit(cx)
    })
    .detach();
}

fn quit(cx: &mut gpui_kit::AsyncApp) {
    cx.update(|cx| cx.quit());
}
