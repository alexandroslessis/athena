//! What the thread is doing now, at the end of the conversation (CP12.4): after the last message,
//! plain, scrolling with it. It took the place of the strip above the composer (CP11.24).
//!
//! - **A request of a subagent that waits** has its line first ("2 subagents need approval"); a name
//!   or "Open approval" leads to it: it comes to the front above the message box and its subagent
//!   opens in the right panel. The thread's own agent's request is above the message box already.
//! - **The background work**: "Waiting on 1 subagent and 1 command" and their names; "Running"
//!   instead of "Waiting on" while the agent works. It lists what runs in the background (a command,
//!   a subagent sent away), not what the turn itself waits for, which its own lines in the
//!   conversation show. Details opens the list in place (`now_details.rs`), Stop ends all of it and
//!   not the agent's turn.
//!
//! - **What waits for the user** (CP12.5): "2 results wait for your next message" where no turn starts
//!   by itself to tell the agent (waking is off, the limit is reached, the user stopped the turn),
//!   and, while subagents run there, that it will be so. Not while the agent works: it is told at
//!   its next step.
//!
//! It is its own view, drawn under the newest row (`view::render_row`), so it keeps what is opened
//! while rows come and go. A change of its height has that row measured again; the list follows its
//! end, so the end of the thread stays in view while the line grows.
//!
//! t3code: `apps/web/src/components/chat/ThreadNow.tsx` (the line: icon, title, muted names, then
//! the actions as text), `ThreadActivityBanners.tsx` (`backgroundWorkNowItem`, `childInputNowItem`:
//! the words and the icons).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use athena_core::wake::Rest;
use athena_tools::background_results::job_name;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, FontWeight, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, TextAlign,
    UniformListScrollHandle, Window, assets::IconName, canvas, component::ActiveTheme as _, div,
    point, prelude::FluentBuilder as _, px,
};

use super::cards::sized;
use super::composer::ComposerModel;
use super::composer::ask::{Ask, Request};
use super::data::duration_label;
use super::edge::{ICON_BOX, ICON_GAP};
use super::model::{JobCard, ThreadModel};
use super::tools::Output;
use super::OpenSubagent;
use crate::design::{
    a11y::AccessibleExt as _,
    tokens::{radius, text},
    tooltip::TipExt as _,
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// A background command that runs, as the lines show it.
pub(super) struct Command {
    pub id: String,
    /// Its first line.
    pub name: String,
    pub command: String,
    pub started_ms: i64,
    /// None for a command a script started: it has no card to go to.
    pub card: Option<JobCard>,
    /// The address of this machine it printed (CP12.12).
    pub address: Option<SharedString>,
}

/// A background subagent that runs.
pub(super) struct Agent {
    pub id: String,
    pub call: String,
    pub index: usize,
    /// The call here, when the thread knows it.
    pub delegation: Option<u64>,
    pub name: String,
    /// The first line of its task, when it says more than the name.
    pub task: Option<String>,
    pub started_ms: i64,
    /// What it asks the user, when it waits.
    pub asks: Option<Wants>,
}

/// What a subagent waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Approval,
    Answer,
}

impl Wants {
    fn of(request: &Request) -> Self {
        match request.ask {
            Ask::Approval(_) => Wants::Approval,
            _ => Wants::Answer,
        }
    }

    pub(super) fn open_words(self) -> &'static str {
        match self {
            Wants::Approval => "Open approval",
            Wants::Answer => "Open question",
        }
    }
}

/// The background commands of `thread` that run, oldest first.
pub(super) fn commands(thread: &ThreadModel) -> Vec<Command> {
    let mut commands: Vec<Command> = thread
        .running_processes()
        .map(|process| Command {
            id: process.id.clone(),
            name: process.command.lines().next().unwrap_or_default().to_string(),
            command: process.command.clone(),
            started_ms: process.started_ms,
            card: process
                .call_id
                .as_ref()
                .map(|_| JobCard::Process(process.id.clone())),
            address: thread.address_of(&process.id).cloned(),
        })
        .collect();
    commands.sort_by(|a, b| (a.started_ms, &a.id).cmp(&(b.started_ms, &b.id)));
    commands
}

/// The background subagents of `thread` that run: those that wait for the user first, then
/// oldest first.
pub(super) fn agents(thread: &ThreadModel) -> Vec<Agent> {
    let mut agents: Vec<Agent> = thread
        .background_children()
        .iter()
        .map(|child| {
            let subagents = thread.subagents();
            let known = subagents.find(&child.call, child.index, Some(&child.subagent_id));
            let name = job_name(&child.title);
            let task = known
                .and_then(|id| subagents.get(id))
                .map(|child| job_name(&child.task.goal))
                .filter(|task| !task.is_empty() && *task != name);
            let asks = thread
                .subagent_requests()
                .find(|r| r.asker.as_ref().is_some_and(|a| a.id == child.subagent_id))
                .map(Wants::of);
            Agent {
                id: child.subagent_id.clone(),
                call: child.call.clone(),
                index: child.index,
                delegation: known.map(|id| id.call),
                name,
                task,
                started_ms: child.started_ms,
                asks,
            }
        })
        .collect();
    agents.sort_by_key(|agent| agent.asks.is_none());
    agents
}

/// Whether there is anything to say at the end of the thread.
pub(super) fn shows(thread: &ThreadModel) -> bool {
    thread.running_processes().next().is_some()
        || !thread.background_children().is_empty()
        || thread.subagent_requests().next().is_some()
        || rest_of(thread).is_some()
}

/// What waits for the user's next message, in words.
fn rest_of(thread: &ThreadModel) -> Option<String> {
    if thread.is_live() {
        return None;
    }
    rest_words(thread.rest(), thread.background_children().len())
}

/// The words for `rest`, with `running` subagents at work.
pub fn rest_words(rest: Rest, running: usize) -> Option<String> {
    let words = match (rest.waiting, rest.running && rest.asleep) {
        (0, false) => return None,
        (0, true) if running == 1 => "The result will wait for your next message",
        (0, true) => "The results will wait for your next message",
        (1, _) => "1 result waits for your next message",
        (n, _) => return Some(format!("{n} results wait for your next message")),
    };
    Some(words.to_string())
}

fn counted(n: usize, one: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    }
}

/// "Waiting on 1 subagent and 2 commands"; "Running" while the agent works.
pub fn work_words(live: bool, agents: usize, commands: usize) -> String {
    let verb = if live { "Running" } else { "Waiting on" };
    let parts = [
        (agents > 0).then(|| counted(agents, "subagent")),
        (commands > 0).then(|| counted(commands, "command")),
    ];
    let what: Vec<String> = parts.into_iter().flatten().collect();
    format!("{verb} {}", what.join(" and "))
}

/// What `subagents` of them ask: "2 subagents need approval".
pub fn attention_words(subagents: usize, approvals: bool, questions: bool) -> String {
    let who = counted(subagents, "subagent");
    let one = subagents == 1;
    let what = match (approvals, questions) {
        (true, false) if one => "needs approval",
        (true, false) => "need approval",
        (false, _) if one => "has a question",
        (false, _) => "have questions",
        _ if one => "needs input",
        _ => "need input",
    };
    format!("{who} {what}")
}

/// A subagent that waits, for its line.
struct Waiting {
    name: String,
    wants: Wants,
    prompt: String,
    /// Its call and place; none for a run that has no card.
    at: Option<(String, usize, Option<u64>)>,
}

/// The subagents that wait for the user, each once, the longest waiting first; and which kinds
/// of request they have.
fn waiting(thread: &ThreadModel) -> (Vec<Waiting>, bool, bool) {
    let (mut list, mut seen) = (Vec::new(), Vec::new());
    let (mut approvals, mut questions) = (false, false);
    for request in thread.subagent_requests() {
        let Some(asker) = &request.asker else {
            continue;
        };
        let wants = Wants::of(request);
        approvals |= wants == Wants::Approval;
        questions |= wants == Wants::Answer;
        if seen.contains(&asker.id) {
            continue;
        }
        seen.push(asker.id.clone());
        let at = asker.call.as_ref().map(|call| {
            let known = thread.subagents().find(call, asker.index, Some(&asker.id));
            (call.clone(), asker.index, known.map(|id| id.call))
        });
        list.push(Waiting {
            name: job_name(&asker.title),
            wants,
            prompt: request.prompt_id.clone(),
            at,
        });
    }
    (list, approvals, questions)
}

/// A command's output as last read, and where its list is.
pub(super) struct Tail {
    seq: u64,
    pub output: Output,
    pub scroll: UniformListScrollHandle,
    /// It follows its end.
    pub pinned: Arc<AtomicBool>,
    /// A command of many lines scrolls in its head.
    pub command_scroll: ScrollHandle,
}

/// What the lines' height was made of.
#[derive(Default, PartialEq, Eq)]
struct Shape {
    open: bool,
    attention: usize,
    commands: Vec<String>,
    agents: Vec<String>,
    output_rows: usize,
    rest: Option<String>,
}

pub struct ThreadNow {
    pub(super) thread: Entity<ThreadModel>,
    /// Where a request is answered; none where the thread has no message box.
    composer: Option<Entity<ComposerModel>>,
    pub(super) open: bool,
    /// The running commands' output, read while the list is open.
    pub(super) outputs: HashMap<String, Tail>,
    pub(super) scroll: ScrollHandle,
    shape: Shape,
}

impl ThreadNow {
    pub fn new(
        thread: Entity<ThreadModel>,
        composer: Option<Entity<ComposerModel>>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&thread, |this, _, cx| this.follow(cx)).detach();
        let mut now = Self {
            thread,
            composer,
            open: false,
            outputs: HashMap::new(),
            scroll: ScrollHandle::new(),
            shape: Shape::default(),
        };
        now.follow(cx);
        now
    }

    /// Whether the list is open (tests).
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the list.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.open = !self.open;
        self.follow(cx);
        cx.notify();
    }

    /// Reads the output of the commands the list shows, and has the newest row measured again when
    /// the height under it changed.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let commands: Vec<String> = commands(thread).into_iter().map(|c| c.id).collect();
        let agents: Vec<String> = thread
            .background_children()
            .iter()
            .map(|child| child.subagent_id.clone())
            .collect();
        let attention = thread.subagent_requests().count();
        let rest = rest_of(thread);
        // The next work to run starts with the list closed.
        if commands.is_empty() && agents.is_empty() {
            self.open = false;
        }
        self.outputs
            .retain(|id, _| self.open && commands.contains(id));
        let mut output_rows = 0;
        if self.open {
            for process in thread.running_processes() {
                let tail = self.outputs.entry(process.id.clone()).or_insert_with(|| Tail {
                    seq: 0,
                    output: Output::new(""),
                    scroll: UniformListScrollHandle::new(),
                    pinned: Arc::new(AtomicBool::new(true)),
                    command_scroll: ScrollHandle::new(),
                });
                if tail.seq != process.seq || tail.output.lines().is_none() {
                    tail.seq = process.seq;
                    tail.output = Output::new(&process.tail);
                    tail.output.ensure();
                }
                let lines = tail.output.lines().map_or(0, |lines| lines.len());
                output_rows += lines.min(super::tools::LIVE_LINES);
            }
        }
        let shape = Shape {
            open: self.open,
            attention,
            commands,
            agents,
            output_rows,
            rest,
        };
        if shape != self.shape {
            self.shape = shape;
            self.thread.update(cx, |thread, cx| thread.remeasure_last(cx));
        }
    }

    /// Ends every command and subagent the line lists. The agent's turn goes on.
    fn stop_all(&mut self, cx: &mut Context<Self>) {
        self.thread.update(cx, |thread, cx| {
            let commands: Vec<String> = commands(thread).into_iter().map(|c| c.id).collect();
            let agents: Vec<String> = thread
                .background_children()
                .iter()
                .map(|child| child.subagent_id.clone())
                .collect();
            for id in commands {
                thread.stop_process(&id, cx);
            }
            for id in agents {
                thread.stop_child(&id, cx);
            }
        });
    }

    /// Shows the request `prompt` above the message box and its subagent in the right panel.
    fn lead_to(
        &mut self,
        prompt: &str,
        at: Option<(String, usize, Option<u64>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(composer) = &self.composer {
            composer.update(cx, |composer, cx| composer.bring_ask(prompt, cx));
        }
        if let Some((call, index, delegation)) = at {
            let open = OpenSubagent {
                call,
                index,
                delegation,
            };
            window.dispatch_action(Box::new(open), cx);
        }
    }

    /// "2 subagents need approval", their names, and the way to the first.
    fn attention_line(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (list, approvals, questions) = waiting(self.thread.read(cx));
        let first = list.first()?;
        let palette = cx.design_theme().palette;
        let words = attention_words(list.len(), approvals, questions);
        let glyph = match approvals {
            true => IconName::ShieldQuestionMark,
            false => IconName::MessageCircle,
        };
        let name_color = palette.muted_foreground.hsla();
        let ring = palette.ring.hsla();
        let (mut total, mut widths) = (0., Vec::new());
        let names = list.iter().enumerate().map(|(i, one)| {
            let (prompt, at) = (one.prompt.clone(), one.at.clone());
            let name = SharedString::from(one.name.clone());
            // As wide as it needs, the comma before it too, and never cut to less than says something.
            let full = text_width(&name, window) + if i > 0 { text_width(", ", window) } else { 0. };
            total += full;
            widths.push(full);
            let mut item = div().flex().flex_shrink(1.).flex_basis(px(NAMES_LEAST.min(full)));
            // The first names fill the line first; the last that has room is the one that is cut.
            let after = (list.len() - 1 - i).min(8) as i32;
            item.style().flex_grow = Some(1000f32.powi(after));
            let button = div()
                .id(("now-attention-name", i))
                .control(Role::Button, format!("{}: {name}", one.wants.open_words()), ring)
                .min_w_0()
                .truncate()
                .rounded(radius::SM)
                .cursor_pointer()
                .text_color(name_color)
                .hover(|s| s.text_color(palette.foreground.hsla()).underline())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.lead_to(&prompt, at.clone(), window, cx)
                }))
                .child(name.clone())
                .probe_text(name);
            // The comma is no part of a name that is cut, and goes with the name after it.
            item.min_w(px(NAMES_LEAST.min(full)))
                .max_w(px(full))
                .when(i > 0, |d| {
                    let comma = px(text_width(", ", window));
                    d.child(div().flex_shrink_0().w(comma).child(","))
                })
                .child(button)
                .into_any_element()
        });
        let names: Vec<AnyElement> = names.collect();
        let names = div()
            .id("now-attention-names")
            .flex()
            // A name that has no room is left out whole, on the line that is not shown.
            .flex_wrap()
            .w_full()
            .h(text::XS.line_height())
            .overflow_hidden()
            // Without it the first name stayed on the line at its least width, clipped with no
            // "…" where there was less room than that (CP12.14, look 1).
            .child(div().w(px(0.)).h_full())
            .children(names)
            .probe();
        let names = div()
            .relative()
            .w(px(total))
            .min_w_0()
            .child(names)
            .child(more_names(widths, name_color, window))
            .into_any_element();
        let (prompt, at) = (first.prompt.clone(), first.at.clone());
        let open = link(
            "now-attention-open",
            first.wants.open_words(),
            true,
            cx,
            cx.listener(move |this, _, window, cx| this.lead_to(&prompt, at.clone(), window, cx)),
        );
        Some(line(
            "now-attention",
            glyph,
            palette.info_foreground.hsla(),
            words,
            names,
            vec![open],
            cx,
        ))
    }

    /// "Waiting on 1 subagent and 1 command", their names, Details and Stop.
    fn work_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let (commands, agents) = (commands(thread), agents(thread));
        if commands.is_empty() && agents.is_empty() {
            return None;
        }
        let (live, now_ms) = (thread.is_live(), thread.now_ms());
        let mut ids = commands.iter().map(|c| &c.id).chain(agents.iter().map(|a| &a.id));
        let stopping = ids.all(|id| thread.is_stopping(id));
        // t3code shows the time of one job on the line; of several, each has its own in Details.
        let single = match (commands.as_slice(), agents.as_slice()) {
            ([one], []) => Some(one.started_ms),
            ([], [one]) => Some(one.started_ms),
            _ => None,
        };
        let palette = cx.design_theme().palette;
        let muted = palette.muted_foreground.hsla();
        // In the order the line counts them.
        let names = agents
            .iter()
            .map(|a| (a.name.as_str(), false))
            .chain(commands.iter().map(|c| (c.name.as_str(), true)));
        // Muted and not fainter still: they are read (t3code fades them; 4.5:1, CP12.7). The
        // mono font tells them from the words.
        let names = names_text(names, muted, cx.theme().mono_font_family.clone());
        let words = work_words(live, agents.len(), commands.len());
        let glyph = match agents.is_empty() {
            true => IconName::SquareTerminal,
            false => IconName::CircleDashed,
        };
        let mut actions = Vec::new();
        if let Some(started_ms) = single {
            let elapsed = duration_label(now_ms.saturating_sub(started_ms).max(0) as u64);
            actions.push(
                div()
                    .id("now-time")
                    .child(elapsed.clone())
                    .probe_text(elapsed)
                    .into_any_element(),
            );
        }
        // One server: "Open" here. Of several, each has its own in Details.
        let mut addresses = commands.iter().filter_map(|c| c.address.clone());
        if let (Some(url), None) = (addresses.next(), addresses.next()) {
            actions.push(open_link("now-open", url, cx));
        }
        let open = self.open;
        actions.push(link(
            "now-details",
            if open { "Hide" } else { "Details" },
            true,
            cx,
            cx.listener(|this, _, _, cx| this.toggle(cx)),
        ));
        actions.push(link(
            "now-stop",
            if stopping { "Stopping..." } else { "Stop" },
            !stopping,
            cx,
            cx.listener(|this, _, _, cx| this.stop_all(cx)),
        ));
        Some(line("now-line", glyph, muted, words, names, actions, cx))
    }

    /// "2 results wait for your next message".
    fn rest_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let words = rest_of(self.thread.read(cx))?;
        let muted = cx.design_theme().palette.muted_foreground.hsla();
        let nothing = div().into_any_element();
        Some(line("now-rest", IconName::Inbox, muted, words, nothing, Vec::new(), cx))
    }
}

/// How wide `words` are on a line, rounded up to a whole pixel.
fn text_width(words: &str, window: &Window) -> f32 {
    let run = window.text_style().to_run(words.len());
    let words = SharedString::from(words.to_string());
    let size = text::XS.size();
    let line = window.text_system().shape_line(words, size, &[run], None);
    line.width.as_f32().ceil()
}

/// The jobs' names are shown from this width on.
const NAMES_LEAST: f32 = 48.;

/// Where the first names end that have room on a line of `width`, when others do not: what the
/// request's line makes of names of these `widths`.
fn end_of_shown(widths: &[f32], width: f32) -> Option<f32> {
    let (mut least, mut end) = (0., 0.);
    for (i, full) in widths.iter().enumerate() {
        least += NAMES_LEAST.min(*full);
        if i > 0 && least > width + 0.5 {
            return Some(end);
        }
        end += full;
    }
    None
}

/// The "…" after the last name of the request's line that has room, for those that have none.
/// Decided as it is painted, when the line is laid out. A name that is itself cut says it already.
fn more_names(widths: Vec<f32>, color: Hsla, window: &Window) -> AnyElement {
    let mut run = window.text_style().to_run(0);
    run.color = color;
    let marks = [", \u{2026}", "\u{2026}"].map(|mark| {
        run.len = mark.len();
        let text = window.text_system();
        text.shape_line(mark.into(), text::XS.size(), &[run.clone()], None)
    });
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let Some(end) = end_of_shown(&widths, bounds.size.width.as_f32()) else {
                return;
            };
            let room = bounds.size.width - px(end);
            if let Some(mark) = marks.iter().find(|mark| mark.width <= room) {
                let at = point(bounds.left() + px(end), bounds.top());
                let _ = mark.paint(at, text::XS.line_height(), TextAlign::Left, None, window, cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// The names on one line, cut with "…" where they stop having room. Painted by hand: GPUI's own
/// ellipsis measures every character in the element's font, so a command in the code font lost
/// its last characters with no mark.
fn cut_line(
    shown: SharedString,
    parts: Vec<(usize, bool)>,
    color: Hsla,
    mono: SharedString,
) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let style = window.text_style();
            let run = |len: usize, code: bool| {
                let mut run = style.to_run(len);
                run.color = color;
                if code {
                    run.font.family = mono.clone();
                }
                run
            };
            let (size, line_h) = (text::XS.size(), text::XS.line_height());
            let system = window.text_system();
            let runs: Vec<_> = parts.iter().map(|(len, code)| run(*len, *code)).collect();
            let mut line = system.shape_line(shown.clone(), size, &runs, None);
            // A pixel of give: the place is measured rounded.
            if line.width > bounds.size.width + px(1.) {
                let mark = "\u{2026}";
                let measured = system.shape_line(mark.into(), size, &[run(mark.len(), false)], None);
                let room = (bounds.size.width - measured.width).max(px(0.));
                let end = line.index_for_x(room).unwrap_or(0);
                let kept = shown[..end]
                    .trim_end_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation());
                let mut left = kept.len();
                let mut runs = Vec::new();
                for (len, code) in &parts {
                    let len = (*len).min(left);
                    left -= len;
                    if len > 0 {
                        runs.push(run(len, *code));
                    }
                }
                runs.push(run(mark.len(), false));
                let cut = SharedString::from(format!("{kept}{mark}"));
                line = system.shape_line(cut, size, &runs, None);
            }
            let _ = line.paint(bounds.origin, line_h, TextAlign::Left, None, window, cx);
        },
    )
    .size_full()
    .into_any_element()
}

/// The names of the jobs after the title, a command's in the code font.
fn names_text<'a>(
    names: impl Iterator<Item = (&'a str, bool)>,
    color: Hsla,
    mono: SharedString,
) -> AnyElement {
    let mut all = String::new();
    let (mut colors, mut fonts) = (Vec::new(), Vec::new());
    // Each name and comma with its length and whether it is in the code font, for `cut_line`.
    let mut parts = Vec::new();
    for (name, command) in names {
        if !all.is_empty() {
            all.push_str(", ");
            parts.push((2, false));
        }
        let start = all.len();
        all.push_str(&name.replace('\n', " "));
        parts.push((all.len() - start, command));
        // A highlight of its own for each name makes it a run of its own, which the font
        // override needs.
        colors.push((start..all.len(), HighlightStyle::color(color)));
        if command {
            fonts.push((start..all.len(), mono.clone()));
        }
    }
    let least = NAMES_LEAST.min(all.chars().count() as f32 * 5.);
    let shown = SharedString::from(all);
    let text = || {
        StyledText::new(shown.clone())
            .with_highlights(colors.clone())
            .with_font_family_overrides(fonts.clone())
    };
    let names = div()
        .id("now-names")
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(least))
        .min_w(px(least))
        .overflow_hidden()
        .child(cut_line(shown.clone(), parts, color, mono))
        .probe_text(shown.clone());
    // With less room than that they go to the second line, which is not shown: a lone "…" says
    // nothing. The empty box is what the first line holds then. The hidden text gives the place
    // its width: a box that wraps would ask for the least alone.
    div()
        .relative()
        .min_w_0()
        .h(crate::design::tokens::text::XS.line_height())
        .child(div().truncate().invisible().child(text()))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_wrap()
                .overflow_hidden()
                .child(div().w(px(0.)).h_full())
                .child(names),
        )
        .into_any_element()
}

/// One line: the icon on the conversation's edge, the title, what it is about, then the actions.
/// At a narrow width the names are cut first; the title wraps and is never cut.
fn line(
    id: &'static str,
    glyph: IconName,
    glyph_color: Hsla,
    words: String,
    about: AnyElement,
    actions: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let (title_id, icon_id, about_id) = match id {
        "now-attention" => ("now-attention-title", "now-attention-icon", "now-attention-about"),
        "now-rest" => ("now-rest-title", "now-rest-icon", "now-rest-about"),
        _ => ("now-title", "now-icon", "now-about"),
    };
    let line_h = text::XS.line_height();
    let mut about = div().id(about_id).min_w_0().flex().ml(px(8.)).child(about);
    // Gives way long before the title does.
    about.style().flex_shrink = Some(10_000.);
    div()
        .id(id)
        .named(Role::Label, words.clone())
        .flex()
        .items_start()
        .min_w_0()
        .py(px(4.))
        .text_size(text::XS.size())
        .line_height(line_h)
        .text_color(palette.muted_foreground.hsla())
        .child(
            div()
                .id(icon_id)
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .w(px(ICON_BOX))
                .h(line_h)
                .mr(px(ICON_GAP))
                .text_color(glyph_color)
                .child(sized(glyph, 14.))
                .probe(),
        )
        .child(
            div()
                .id(title_id)
                .min_w_0()
                .child(words.clone())
                .probe_text(words),
        )
        .child(about.probe())
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .gap(px(10.))
                .ml(px(10.))
                .children(actions),
        )
        .probe()
        .into_any_element()
}

/// "Open" for the address a command printed: in the browser, on the click only.
pub(super) fn open_link(id: impl Into<ElementId>, url: SharedString, cx: &App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let tip = url.clone();
    div()
        .id(id.into())
        .flex_shrink_0()
        .rounded(radius::SM)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.foreground.hsla())
        .child("Open")
        .control(Role::Button, format!("Open {url}"), palette.ring.hsla())
        .cursor_pointer()
        .hover(|s| s.underline())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .tip(move |window, cx| crate::design::tooltip::view(tip.clone(), None, window, cx))
        .probe_text("Open")
        .into_any_element()
}

/// A line's action, or a row's: words that are a button (t3code's `InlineButton`).
pub(super) fn link(
    id: impl Into<ElementId>,
    words: &'static str,
    enabled: bool,
    cx: &App,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let base = div()
        .id(id.into())
        .flex_shrink_0()
        .rounded(radius::SM)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.foreground.hsla())
        .child(words);
    match enabled {
        true => base
            .control(Role::Button, words, palette.ring.hsla())
            .cursor_pointer()
            .hover(|s| s.underline())
            .on_click(on_click)
            .probe_text(words)
            .into_any_element(),
        false => base
            .named(Role::Button, words)
            .opacity(0.64)
            .probe_text(words)
            .into_any_element(),
    }
}

impl Render for ThreadNow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let attention = self.attention_line(window, cx);
        let work = self.work_line(cx);
        let list = (self.open && work.is_some()).then(|| self.details(cx));
        let rest = self.rest_line(cx);
        div()
            .id("now")
            .flex()
            .flex_col()
            .min_w_0()
            .when_some(attention, |d, line| d.child(line))
            .when_some(work, |d, line| d.child(line))
            .when_some(list, |d, list| d.child(list))
            .when_some(rest, |d, line| d.child(line))
            .probe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn names_without_room_leave_a_mark_after_the_last_that_has() {
        assert_eq!(end_of_shown(&[72., 80.], 152.), None, "both whole");
        assert_eq!(end_of_shown(&[72., 80.], 100.), None, "the second is cut, which says it");
        assert_eq!(end_of_shown(&[72., 80.], 90.), Some(72.));
        assert_eq!(end_of_shown(&[60., 30., 80.], 120.), Some(90.));
        // One that is cut itself has no room after it.
        assert!(end_of_shown(&[200., 80.], 90.).is_some_and(|end| end > 90.));
        assert_eq!(end_of_shown(&[200.], 60.), None);
        assert_eq!(end_of_shown(&[], 60.), None);
    }
}
