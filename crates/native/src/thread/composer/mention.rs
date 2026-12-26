//! What the composer's `@` and `/` menus work from, with no window in them: where in the text the
//! user is typing a mention or a command ([`trigger`]), the entries the menus offer
//! ([`Suggestion`], from the core's path completion; [`CommandSpec`], from its command catalog and
//! the commands that are ours), what a picked mention becomes in the text ([`Chip`]: the reference
//! the runtime expands, `@file:src/a.rs`), and how a text's references are found again to be
//! shown as chips when a draft is loaded or text is pasted ([`reference_chips`]).
//!
//! A chip is only a way to draw and to delete a reference: the text under it IS the reference
//! (`@file:src/a.rs`), exactly what the Tauri page sends (it inserts the completion's `text`), so
//! a draft, a copy and the prompt the runtime reads need no other format. A draft saved before
//! chips existed is plain text and loads as it was.
//!
//! A skill's chip is the one that needs more than its text (`/deploy`): the same words pasted from
//! somewhere are a path or a sentence, and must load nothing. So a text with skill chips travels
//! as [`Typed`], the text and the names of the skills that are chips in it, through the draft, the
//! queue, the send and the sent message; [`skill_spans`] says where they stand, by the same rule
//! the core loads them by.
//!
//! The command catalog is the core's (`Core::commands`: the coding commands and the skills and
//! bundles). The core's reports (`/usage`, `/diff`, ...) run through `Core::run_command` but are
//! not listed in that catalog (the Tauri page knows them itself), and the app's own commands
//! (`/new`, `/settings`, `/compact`, ...) are no business of the core: both lists are here, with the
//! argument hints the core has no field for.
//!
//! t3code: `apps/web/src/composer-logic.ts` (`detectComposerTrigger`: a trigger is the word before
//! the caret that starts with `@` or `/`), `composer-editor-mentions.ts` (a reference becomes a
//! chip), `components/chat/ComposerCommandMenu.tsx` (the entries: icon, label, description).

use std::ops::Range;

use athena_tools::references::{format_value, spans};
use athena_tools::skill_mentions;
use serde::{Deserialize, Serialize};

/// A text and the skills that are chips in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Typed {
    pub text: String,
    /// The skills' (and bundles') names, each once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
}

impl Typed {
    /// `text` with those of `skills` it still names.
    pub fn new(text: impl Into<String>, skills: &[String]) -> Self {
        let text = text.into();
        let mut named: Vec<String> = Vec::new();
        for (_, name) in skill_spans(&text, skills) {
            if !named.contains(&name) {
                named.push(name);
            }
        }
        Self {
            text,
            skills: named,
        }
    }
}

impl From<&str> for Typed {
    fn from(text: &str) -> Self {
        Self::new(text, &[])
    }
}

impl From<String> for Typed {
    fn from(text: String) -> Self {
        Self::new(text, &[])
    }
}

/// Where `text` names one of `skills` as `/name`, a word of its own: the core's own rule
/// ([`athena_tools::skill_mentions::named_in`]), so what is drawn as a chip is what is loaded.
pub fn skill_spans(text: &str, skills: &[String]) -> Vec<(Range<usize>, String)> {
    skill_mentions::named_in(text, skills)
}

/// `text` whose skill chips are at `chips` (in order), as it is kept and sent: a chip the user
/// wrote right up against (`fix/deploy`) gets a space on that side, or its name would no longer be
/// a word and the skill would not load. What may stand against a name (`/deploy.`) stays there.
pub fn typed_with_chips(text: &str, chips: &[(Range<usize>, String)]) -> Typed {
    let names: Vec<String> = chips.iter().map(|(_, name)| name.clone()).collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (range, _) in chips {
        if range.start < copied || range.end > text.len() {
            continue;
        }
        out.push_str(&text[copied..range.start]);
        if !skill_mentions::starts_word(out.chars().next_back()) {
            out.push(' ');
        }
        out.push_str(&text[range.clone()]);
        if !skill_mentions::ends_word(&text[range.end..]) {
            out.push(' ');
        }
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    Typed::new(out, &names)
}

/// Moves `ranges` of a text along with an edit of it: `old` and `new` are its lengths before and
/// after, `cursor` the caret after. What is put inside a range splits it.
pub fn shift_ranges(ranges: &mut Vec<Range<usize>>, old: usize, new: usize, cursor: usize) {
    if new > old {
        let added = new - old;
        let at = cursor.saturating_sub(added);
        *ranges = std::mem::take(ranges)
            .into_iter()
            .flat_map(|r| {
                if r.end <= at {
                    [r, 0..0]
                } else if r.start >= at {
                    [r.start + added..r.end + added, 0..0]
                } else {
                    [r.start..at, at + added..r.end + added]
                }
            })
            .collect();
    } else {
        let gone = old - new;
        let place = |at: usize| if at <= cursor { at } else { at.saturating_sub(gone).max(cursor) };
        for r in ranges.iter_mut() {
            *r = place(r.start)..place(r.end);
        }
    }
    ranges.retain(|r| r.start < r.end);
}

/// What the clipboard carries beside a copied text: which of its `/name`s are skill chips. Only
/// this app writes it, so a `/name` from anywhere else stays text when it is pasted.
#[derive(Serialize, Deserialize)]
struct CopiedSkills {
    athena_skills: Vec<String>,
}

/// `typed` as a clipboard item: its text for every program, its chips for this one.
pub fn clipboard_item(typed: &Typed) -> gpui_kit::ClipboardItem {
    if typed.skills.is_empty() {
        return gpui_kit::ClipboardItem::new_string(typed.text.clone());
    }
    gpui_kit::ClipboardItem::new_string_with_json_metadata(
        typed.text.clone(),
        CopiedSkills {
            athena_skills: typed.skills.clone(),
        },
    )
}

/// The skills a clipboard item's text has as chips.
pub fn copied_skills(item: &gpui_kit::ClipboardItem) -> Vec<String> {
    item.metadata()
        .and_then(|m| serde_json::from_str::<CopiedSkills>(m).ok())
        .map(|copied| copied.athena_skills)
        .unwrap_or_default()
}

// --- where the user is typing ----------------------------------------------------------------

/// What the text before the caret asks a menu for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The caret ends a word that starts with `@`: `range` is the word (it is replaced by the
    /// pick), `word` its text (what the core completes).
    Mention { range: Range<usize>, word: String },
    /// The caret is in a word that starts with `/`: `range` is the whole word (it is replaced by
    /// the pick), `query` what follows the slash up to the caret. `leading`: nothing but white
    /// space is before it, so it can be a command, which means the whole message; anywhere else
    /// only a skill can be named.
    Command {
        range: Range<usize>,
        query: String,
        leading: bool,
    },
}

impl Trigger {
    /// Where the trigger starts, to tell one trigger from the next (a dismissed menu stays
    /// closed until the trigger changes).
    pub fn key(&self) -> (u8, usize) {
        match self {
            Trigger::Mention { range, .. } => (0, range.start),
            Trigger::Command { range, .. } => (1, range.start),
        }
    }
}

/// The trigger at `cursor` in `text`. `tokens` are the byte ranges of the chips: a caret inside
/// one, or a word that starts in one, is no trigger. A word starts at the text's start or after
/// white space (so nothing opens after punctuation, in `a/b` or in `https://`), and a word with
/// another slash or a backslash in it, before or after the caret, is a path or a comment
/// (`/home/me`, `//`), not a name.
pub fn trigger(text: &str, cursor: usize, tokens: &[Range<usize>]) -> Option<Trigger> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    if tokens.iter().any(|t| t.start < cursor && cursor < t.end) {
        return None;
    }
    // The caret before the first slash: the word it is about to be in.
    if cursor == 0 {
        return text.starts_with('/').then(|| trigger(text, 1, tokens)).flatten();
    }
    let before = &text[..cursor];
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(ix, c)| ix + c.len_utf8());
    let word = &before[start..];
    if tokens.iter().any(|t| t.contains(&start)) {
        return None;
    }
    if let Some(query) = word.strip_prefix('/') {
        let after = &text[cursor..];
        let mut end = cursor + after.find(char::is_whitespace).unwrap_or(after.len());
        if let Some(chip) = tokens.iter().map(|t| t.start).filter(|s| *s >= cursor).min() {
            end = end.min(chip);
        }
        if text[start + 1..end].contains(['/', '\\']) {
            return None;
        }
        return Some(Trigger::Command {
            range: start..end,
            query: query.to_string(),
            leading: text[..start].trim().is_empty(),
        });
    }
    if !word.starts_with('@') {
        return None;
    }
    Some(Trigger::Mention {
        range: start..cursor,
        word: word.to_string(),
    })
}

/// The command a text is, if it starts with `/`: its name and the rest.
pub fn parse_command(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..name_end];
    // A path (`/home/me/file`, `/c/x`) is text, not a command.
    let is_name = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'));
    is_name.then(|| (name, rest[name_end..].trim()))
}

// --- the entries of the `@` menu ----------------------------------------------------------------

/// What an entry of the `@` menu is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionKind {
    File,
    Folder,
    /// `@diff`, `@staged`: a reference with nothing to name.
    Directive,
    /// `@file:`, `@folder:`, `@url:`, `@git:`: the start of a reference, finished by typing.
    Prefix,
}

/// One entry of the `@` menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: MentionKind,
    /// The core's completion text (`@file:src/a.rs`, `@folder:src/`, `@diff`, `@file:`).
    pub text: String,
    /// The name (`a.rs`, `src/`).
    pub label: String,
    /// Where it is (`src`) or what it does (`git diff`).
    pub description: String,
}

impl Suggestion {
    /// An entry from the core's `PathItem` fields.
    pub fn from_item(text: &str, display: &str, meta: &str) -> Self {
        Self::from_item_in(text, display, meta, "")
    }

    /// [`Suggestion::from_item`] for a result of a project with several folders: `folder` is the
    /// one it is in and `meta` where in it, shown as `folder / path` (the folder alone at its
    /// top).
    pub fn from_item_in(text: &str, display: &str, meta: &str, folder: &str) -> Self {
        if !folder.is_empty() {
            let mut suggestion = Self::from_item_in(text, display, meta, "");
            suggestion.description = if meta.is_empty() {
                folder.to_string()
            } else {
                format!("{folder} / {meta}")
            };
            return suggestion;
        }
        let note = || reference_note(text).map_or_else(|| meta.to_string(), str::to_string);
        let (kind, description) = if text.ends_with(':') {
            (MentionKind::Prefix, note())
        } else if let Some(path) = text.strip_prefix("@folder:") {
            (MentionKind::Folder, parent_of(path.trim_end_matches('/')))
        } else if let Some(path) = text.strip_prefix("@file:") {
            (MentionKind::File, parent_of(path))
        } else {
            (MentionKind::Directive, note())
        };
        let label = match kind {
            MentionKind::Prefix | MentionKind::Directive => text.to_string(),
            _ if display.is_empty() => text.to_string(),
            _ => display.to_string(),
        };
        Self {
            kind,
            text: text.to_string(),
            label,
            description,
        }
    }

    /// What picking it with Tab does to a folder: walk into it (`@src/`), so the next entries
    /// are its own. Everything else is picked as a chip.
    pub fn drill_text(&self) -> Option<String> {
        match self.kind {
            MentionKind::Folder => self
                .text
                .strip_prefix("@folder:")
                .map(|path| format!("@{path}")),
            _ => None,
        }
    }

    /// The chip a pick makes; `None` for a prefix (it is typed on, not picked).
    pub fn chip(&self) -> Option<Chip> {
        match self.kind {
            MentionKind::Prefix => None,
            MentionKind::Directive => Some(Chip::directive(&self.text)),
            MentionKind::File => self
                .text
                .strip_prefix("@file:")
                .map(|path| Chip::of(ChipKind::File, path)),
            MentionKind::Folder => self
                .text
                .strip_prefix("@folder:")
                .map(|path| Chip::of(ChipKind::Folder, path)),
        }
    }
}

fn parent_of(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_default()
}

// --- chips --------------------------------------------------------------------------------------

/// What a chip refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipKind {
    File,
    Folder,
    /// A skill or a bundle: `/deploy`.
    Skill,
    /// `@diff`, `@staged`, `@git:3`, `@url:https://...`.
    Other,
}

/// A mention shown as one unit in the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub kind: ChipKind,
    /// The text it stands for, the reference the runtime reads: `@file:src/a.rs`.
    pub text: String,
    /// What it shows: `a.rs`, `src/`, `diff`.
    pub label: String,
}

impl Chip {
    /// The chip of a path (quoted in the text when it holds a space).
    pub fn of(kind: ChipKind, path: &str) -> Self {
        let tag = if kind == ChipKind::Folder {
            "folder"
        } else {
            "file"
        };
        let trimmed = path.trim_end_matches('/');
        let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
        Self {
            kind,
            text: format!("@{tag}:{}", format_value(path)),
            label: if kind == ChipKind::Folder {
                format!("{name}/")
            } else {
                name.to_string()
            },
        }
    }

    /// The chip of a skill (or bundle).
    pub fn skill(name: &str) -> Self {
        Self {
            kind: ChipKind::Skill,
            text: format!("/{name}"),
            label: name.to_string(),
        }
    }

    fn directive(text: &str) -> Self {
        Self {
            kind: ChipKind::Other,
            text: text.to_string(),
            label: text.trim_start_matches('@').to_string(),
        }
    }

    /// The id the input's token carries (`file:src/a.rs`): what it names, not how it looks.
    pub fn id(&self) -> String {
        let tag = match self.kind {
            ChipKind::File => "file",
            ChipKind::Folder => "folder",
            ChipKind::Skill => "skill",
            ChipKind::Other => "ref",
        };
        format!("{tag}:{}", self.text)
    }

    /// The kind an input token's id names.
    pub fn kind_of_id(id: &str) -> ChipKind {
        match id.split(':').next() {
            Some("file") => ChipKind::File,
            Some("folder") => ChipKind::Folder,
            Some("skill") => ChipKind::Skill,
            _ => ChipKind::Other,
        }
    }

    /// The skill an input token's id names (`skill:/deploy`), `None` for another chip.
    pub fn skill_of_id(id: &str) -> Option<&str> {
        id.strip_prefix("skill:/")
    }
}

/// Every chip of `typed`, with its range, in order: its references and its skills.
pub fn chips_of(typed: &Typed) -> Vec<(Range<usize>, Chip)> {
    let mut chips = reference_chips(&typed.text);
    for (range, name) in skill_spans(&typed.text, &typed.skills) {
        // A name inside a quoted path is the path's.
        if !chips
            .iter()
            .any(|(taken, _)| taken.start < range.end && range.start < taken.end)
        {
            chips.push((range, Chip::skill(&name)));
        }
    }
    chips.sort_by_key(|(range, _)| range.start);
    chips
}

/// The hint for what may follow the command `text` is, while nothing does yet: `text` is one
/// command of `all` that takes arguments, and a space (`/diff `).
pub fn pending_hint(text: &str, all: &[CommandSpec]) -> Option<String> {
    let typed = text.trim_start();
    let name = typed.trim_end().strip_prefix('/')?;
    if typed.trim_end() == typed || typed.contains('\n') {
        return None;
    }
    all.iter().find(|c| c.name == name)?.hint.clone()
}

/// The longest text scanned for references, in bytes.
const MAX_SCANNED: usize = 200_000;

/// The references in `text`, each with the byte range it fills, as chips: for a draft that is
/// loaded and for text that was pasted (a manual `@file:x` stays plain text while it is typed).
pub fn reference_chips(text: &str) -> Vec<(Range<usize>, Chip)> {
    // No `@`, no reference; and a giant paste is left as the plain text it is (the reference
    // pattern is not cheap, and nothing waits on a chip in a megabyte).
    if text.len() > MAX_SCANNED || !text.contains('@') {
        return Vec::new();
    }
    spans(text)
        .into_iter()
        .filter_map(|(range, reference)| {
            let slice = text.get(range.clone())?;
            if slice.chars().any(|c| c.is_control()) || slice.is_empty() {
                return None;
            }
            let chip = match reference.kind.as_str() {
                "file" => {
                    let mut chip = Chip::of(ChipKind::File, &reference.target);
                    if let Some(start) = reference.line_start {
                        let end = reference.line_end.unwrap_or(start);
                        chip.label = if end == start {
                            format!("{}:{start}", chip.label)
                        } else {
                            format!("{}:{start}-{end}", chip.label)
                        };
                    }
                    chip
                }
                "folder" => Chip::of(ChipKind::Folder, &reference.target),
                "diff" | "staged" => Chip::directive(slice),
                "git" | "url" => Chip {
                    kind: ChipKind::Other,
                    text: slice.to_string(),
                    label: slice.trim_start_matches('@').to_string(),
                },
                _ => return None,
            };
            // The token's text is the text it replaces, byte for byte.
            Some((
                range,
                Chip {
                    text: slice.to_string(),
                    ..chip
                },
            ))
        })
        .collect()
}

// --- the commands ---------------------------------------------------------------------------------

/// Where a `/` entry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOrigin {
    /// One of the core's coding commands (`/plan`, `/init`, `/review`, `/learn`, ...).
    Builtin,
    /// A report on the thread, answered in the timeline (`/usage`, `/diff`, ...).
    Report,
    /// An action of the app (`/new`, `/settings`, ...).
    App,
    /// A skill or bundle: what it loads is sent as the prompt.
    Skill,
}

impl CommandOrigin {
    /// The badge on the entry (`None`: built in, no badge).
    pub fn badge(self) -> Option<&'static str> {
        match self {
            CommandOrigin::Skill => Some("Skill"),
            _ => None,
        }
    }
}

/// One entry of the `/` menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// Without the slash.
    pub name: String,
    pub description: String,
    /// What follows the name (`[focus]`), shown in muted text after it until something does.
    pub hint: Option<String>,
    pub origin: CommandOrigin,
    /// When a skill was last used (the core's text, RFC 3339: later sorts after).
    pub last_used: Option<String>,
}

impl CommandSpec {
    /// A command of the core's catalog; the hint is ours.
    pub fn from_core(name: &str, description: &str, origin: CommandOrigin) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            hint: argument_hint(name, origin).map(str::to_string),
            origin,
            last_used: None,
        }
    }

    /// `/name [hint]`.
    pub fn usage(&self) -> String {
        match &self.hint {
            Some(hint) => format!("/{} {hint}", self.name),
            None => format!("/{}", self.name),
        }
    }

    /// Whether anything can follow the name.
    pub fn takes_arguments(&self) -> bool {
        self.hint.is_some()
    }
}

/// The hint for what follows a command's name (`None`: nothing does).
fn argument_hint(name: &str, origin: CommandOrigin) -> Option<&'static str> {
    if origin == CommandOrigin::Skill {
        return Some("[what to do with it]");
    }
    Some(match name {
        "plan" => "[what to plan]",
        "review" => "[what to look at]",
        "learn" => "<what to learn>",
        "sandbox" => "[remove-labels]",
        "insights" => "[days]",
        "diff" => "[git diff arguments]",
        "refine" => "[what to look for]",
        _ => return None,
    })
}

/// The reports the core answers through `Core::run_command` that its catalog does not list.
pub fn report_commands() -> Vec<CommandSpec> {
    let report = |name: &str, description: &str| {
        CommandSpec::from_core(name, description, CommandOrigin::Report)
    };
    vec![
        report("status", "The thread, its model and folder, tokens so far"),
        report("context", "What fills the context window now"),
        report("usage", "Tokens and cost of this thread"),
        report("insights", "Usage across your threads"),
        report("diff", "What this thread changed in the folder"),
        report("tools", "The tools the agent has"),
        report("memory", "What the agent remembers"),
        report(
            "refine",
            "Review this thread for lessons to save to memory and skills",
        ),
    ]
}

/// What an app command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppCommand {
    /// A new thread in the project of this one.
    New,
    /// Opens the model picker.
    Model,
    /// Opens the settings.
    Settings,
    /// Summarizes the thread's conversation now (`/compact [what to keep]`): the composer's model
    /// runs it through the backend, as a turn of its own.
    Compact,
}

impl AppCommand {
    /// The command called `name`.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "new" => Self::New,
            "model" => Self::Model,
            "settings" => Self::Settings,
            "compact" => Self::Compact,
            _ => return None,
        })
    }

    /// The workspace command it runs (`keymap::COMMANDS`); the model picker and `/compact` are
    /// the composer's.
    pub fn workspace_id(self) -> Option<&'static str> {
        match self {
            Self::New => Some("chat.new"),
            Self::Settings => Some("settings.open"),
            Self::Model | Self::Compact => None,
        }
    }
}

/// What `/compact` says it does in the `/` menu.
pub const COMPACT_DESCRIPTION: &str = "Summarize the conversation so far to free up context";
/// What may follow `/compact`: what the summary should keep in full.
pub const COMPACT_HINT: &str = "[what to keep]";

/// The app's own commands.
pub fn app_commands() -> Vec<CommandSpec> {
    let app = |name: &str, description: &str| CommandSpec {
        name: name.to_string(),
        description: description.to_string(),
        hint: None,
        origin: CommandOrigin::App,
        last_used: None,
    };
    vec![
        app("new", "Start a new thread here"),
        app("model", "Pick the model and the reasoning effort"),
        app("settings", "Open the settings"),
        CommandSpec {
            hint: Some(COMPACT_HINT.to_string()),
            ..app("compact", COMPACT_DESCRIPTION)
        },
    ]
}

/// The core's catalog with the reports and the app's commands. A name the core lists wins: a
/// skill called `status` cannot be run by name anyway (`entries` drops it the same way for the
/// coding commands).
pub fn merged(core: Vec<CommandSpec>) -> Vec<CommandSpec> {
    let mut all = core;
    for extra in report_commands().into_iter().chain(app_commands()) {
        match all.iter().position(|c| c.name == extra.name) {
            // A skill with a built-in's name: the built-in runs.
            Some(ix) if all[ix].origin == CommandOrigin::Skill => all[ix] = extra,
            Some(_) => {}
            None => all.push(extra),
        }
    }
    all
}

/// What the `/` menu lists for `query`. With nothing typed: the commands by name, then the skills,
/// the ones used recently first. Typed: everything whose name contains it, the best match first
/// (the name itself, then a name that starts with it, then one that contains it), by name.
pub fn filter_commands<'a>(all: &'a [CommandSpec], query: &str) -> Vec<&'a CommandSpec> {
    let query = query.to_lowercase();
    if query.is_empty() {
        let mut listed: Vec<&CommandSpec> = all.iter().collect();
        listed.sort_by(|a, b| {
            let skill = |c: &CommandSpec| c.origin == CommandOrigin::Skill;
            skill(a)
                .cmp(&skill(b))
                // The latest use first; never used comes after every use.
                .then_with(|| b.last_used.cmp(&a.last_used))
                .then_with(|| a.name.cmp(&b.name))
        });
        return listed;
    }
    let mut matches: Vec<(u8, &CommandSpec)> = all
        .iter()
        .filter_map(|c| {
            let name = c.name.to_lowercase();
            let rank = if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else if name.contains(&query) {
                2
            } else {
                return None;
            };
            Some((rank, c))
        })
        .collect();
    matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    matches.into_iter().map(|(_, c)| c).collect()
}

/// What a directive or a prefix of the `@` menu attaches, in words; the core says the command
/// behind it ("git log"), which is not what the user looks for.
pub fn reference_note(text: &str) -> Option<&'static str> {
    Some(match text {
        "@diff" => "Changes not staged yet",
        "@staged" => "Changes staged for a commit",
        "@file:" => "A file",
        "@folder:" => "A folder",
        "@url:" => "A web page",
        "@git:" => "The last commits",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_that_starts_with_at_is_a_mention() {
        let t = trigger("look at @src/ma", 15, &[]).unwrap();
        assert_eq!(
            t,
            Trigger::Mention {
                range: 8..15,
                word: "@src/ma".into()
            }
        );
        // At the start, after a new line, and the bare `@`.
        assert!(matches!(
            trigger("@", 1, &[]),
            Some(Trigger::Mention { .. })
        ));
        assert!(matches!(
            trigger("a\n@x", 4, &[]),
            Some(Trigger::Mention { range, .. }) if range == (2..4)
        ));
    }

    #[test]
    fn an_email_or_a_finished_word_is_not_a_mention() {
        assert_eq!(trigger("mail me@example.com", 19, &[]), None);
        assert_eq!(trigger("@src/main.rs ", 13, &[]), None);
        assert_eq!(trigger("plain", 5, &[]), None);
        // The caret in the middle of the word: what is before it is asked.
        assert!(matches!(
            trigger("@abcdef", 4, &[]),
            Some(Trigger::Mention { word, .. }) if word == "@abc"
        ));
    }

    #[test]
    fn a_caret_in_or_after_a_chip_is_not_a_trigger() {
        let text = "@file:a.rs";
        let chip = [0..10];
        assert_eq!(trigger(text, 4, &chip), None);
        // Right after the chip, with no space: the chip is not a word being typed.
        assert_eq!(trigger(text, 10, &chip), None);
    }

    #[test]
    fn a_slash_that_starts_a_word_is_a_command_at_the_start_and_a_skill_elsewhere() {
        // (text with the caret at `|`, what the menu is asked: range, query, leading)
        let table: &[(&str, Option<(Range<usize>, &str, bool)>)] = &[
            ("/|", Some((0..1, "", true))),
            ("|/us", Some((0..3, "", true))),
            ("/us|", Some((0..3, "us", true))),
            ("/u|s", Some((0..3, "u", true))),
            ("  /us|", Some((2..5, "us", true))),
            ("\n/us|", Some((1..4, "us", true))),
            ("use /de|", Some((4..7, "de", false))),
            ("use /d|e now", Some((4..7, "d", false))),
            ("use\n/de|", Some((4..7, "de", false))),
            ("use\t/|", Some((4..5, "", false))),
            // The arguments of a command are text like any other.
            ("/diff HEAD~1|", None),
            ("/diff |", None),
            ("/plan with /de|", Some((11..14, "de", false))),
            // After punctuation, in a path, in a URL, in a comment.
            ("(/de|", None),
            ("so,/de|", None),
            ("a/b|", None),
            ("a/|", None),
            ("https://|", None),
            ("see https://x/y|", None),
            ("/home/me|", None),
            ("/ho|me/me", None),
            ("in /usr/bin|", None),
            ("//|", None),
            ("/a\\b|", None),
        ];
        for (marked, expected) in table {
            let cursor = marked.find('|').unwrap();
            let text = marked.replace('|', "");
            let expected = expected.clone().map(|(range, query, leading)| Trigger::Command {
                range,
                query: query.into(),
                leading,
            });
            assert_eq!(trigger(&text, cursor, &[]), expected, "{marked}");
        }
        // A mention in a command's arguments is one.
        assert!(matches!(
            trigger("/diff @sr", 9, &[]),
            Some(Trigger::Mention { .. })
        ));
        // A chip is no word being typed, and a word ends where a chip starts.
        assert_eq!(trigger("/demo", 5, std::slice::from_ref(&(0..5))), None);
        assert!(matches!(
            trigger("/de@diff", 3, std::slice::from_ref(&(3..8))),
            Some(Trigger::Command { range, .. }) if range == (0..3)
        ));
    }

    #[test]
    fn a_text_keeps_the_skills_it_names_and_its_chips_are_in_order() {
        let skills = ["demo".to_string(), "gone".to_string()];
        let typed = Typed::new("see @file:a.rs and /demo, not x/demo", &skills);
        assert_eq!(typed.skills, ["demo"]);
        let chips = chips_of(&typed);
        assert_eq!(chips.len(), 2);
        assert_eq!(chips[1].0, 19..24);
        let chip = &chips[1].1;
        assert_eq!((chip.text.as_str(), chip.label.as_str()), ("/demo", "demo"));
        assert_eq!(Chip::kind_of_id(&chip.id()), ChipKind::Skill);
        assert_eq!(Chip::skill_of_id(&chip.id()), Some("demo"));
        assert_eq!(Chip::skill_of_id("file:@file:a.rs"), None);
        // The same text with no chip in it has none.
        assert_eq!(chips_of(&"use /demo".into()), []);
        // A name in a quoted path is the path's.
        let quoted = Typed::new("@file:`a /demo b` x", &skills);
        assert_eq!(chips_of(&quoted).len(), 1);
        // A draft kept before there were skill chips loads.
        let old: Typed = serde_json::from_str(r#"{"text":"/demo"}"#).unwrap();
        assert_eq!(old, "/demo".into());
    }

    #[test]
    fn a_chip_written_against_gets_a_space_only_where_its_name_needs_one() {
        for (text, at, kept) in [
            ("fix/demo.", 3, "fix /demo."),
            ("(/demofoo)", 1, "(/demo foo)"),
            ("x/demoy", 1, "x /demo y"),
            ("\u{e9}/demo, then", 2, "\u{e9} /demo, then"),
            ("(/demo)", 1, "(/demo)"),
        ] {
            let typed = typed_with_chips(text, &[(at..at + 5, "demo".to_string())]);
            assert_eq!(typed.text, kept);
            assert_eq!(typed.skills, ["demo"], "{text}");
        }
    }

    #[test]
    fn ranges_follow_the_edits_around_them() {
        let after = |old: usize, new: usize, cursor: usize| {
            let mut ranges = vec![10..20];
            shift_ranges(&mut ranges, old, new, cursor);
            ranges
        };
        assert_eq!(after(30, 32, 7), [12..22], "typed before");
        assert_eq!(after(30, 31, 11), [11..21], "right before");
        assert_eq!(after(30, 31, 21), [10..20], "right after");
        assert_eq!(after(30, 33, 18), [10..15, 18..23], "inside");
        assert_eq!(after(30, 25, 5), [5..15], "deleted before");
        assert_eq!(after(30, 24, 8), [8..14], "across its start");
        assert_eq!(after(30, 10, 5), [] as [Range<usize>; 0], "all of it");
        assert_eq!(after(30, 30, 3), [10..20]);
    }

    #[test]
    fn the_hint_of_a_command_shows_until_something_follows_it() {
        let all = merged(vec![CommandSpec::from_core("demo", "", CommandOrigin::Skill)]);
        assert_eq!(pending_hint("/diff ", &all).as_deref(), Some("[git diff arguments]"));
        assert_eq!(pending_hint("/demo ", &all).as_deref(), Some("[what to do with it]"));
        for text in ["/diff", "/diff x", "/usage ", "/nothing ", "see /demo ", "", " ", "/demo \n"] {
            assert_eq!(pending_hint(text, &all), None, "{text:?}");
        }
    }

    #[test]
    fn a_typed_text_is_split_into_the_command_and_its_argument() {
        assert_eq!(parse_command("/diff HEAD~1"), Some(("diff", "HEAD~1")));
        assert_eq!(parse_command("/usage"), Some(("usage", "")));
        assert_eq!(
            parse_command("  /plan  a thing "),
            Some(("plan", "a thing"))
        );
        assert_eq!(parse_command("hello /usage"), None);
        assert_eq!(parse_command("/"), None);
        // A path is no command.
        assert_eq!(parse_command("/home/me/file is broken"), None);
    }

    #[test]
    fn the_cores_completions_become_entries() {
        let file = Suggestion::from_item("@file:src/main.rs", "main.rs", "src");
        assert_eq!(file.kind, MentionKind::File);
        assert_eq!(file.label, "main.rs");
        assert_eq!(file.description, "src");
        let folder = Suggestion::from_item("@folder:src/ui/", "ui/", "dir");
        assert_eq!(folder.kind, MentionKind::Folder);
        assert_eq!(folder.description, "src");
        assert_eq!(folder.drill_text().as_deref(), Some("@src/ui/"));
        let prefix = Suggestion::from_item("@file:", "@file:", "attach file");
        assert_eq!(prefix.kind, MentionKind::Prefix);
        assert!(prefix.chip().is_none());
        let diff = Suggestion::from_item("@diff", "@diff", "git diff");
        assert_eq!(diff.kind, MentionKind::Directive);
        assert_eq!(diff.chip().unwrap().text, "@diff");
    }

    #[test]
    fn a_chip_is_the_reference_the_runtime_reads() {
        let chip = Suggestion::from_item("@file:src/main.rs", "main.rs", "src")
            .chip()
            .unwrap();
        assert_eq!(chip.text, "@file:src/main.rs");
        assert_eq!(chip.label, "main.rs");
        assert_eq!(chip.kind, ChipKind::File);
        // A path with a space is quoted so the reference reads back whole.
        let spaced = Chip::of(ChipKind::File, "my docs/a b.txt");
        assert_eq!(spaced.text, "@file:`my docs/a b.txt`");
        assert_eq!(spaced.label, "a b.txt");
        let folder = Chip::of(ChipKind::Folder, "src/ui/");
        assert_eq!(folder.text, "@folder:src/ui/");
        assert_eq!(folder.label, "ui/");
        assert_eq!(Chip::kind_of_id(&folder.id()), ChipKind::Folder);
    }

    #[test]
    fn references_in_a_text_are_found_with_their_ranges() {
        let text = "fix @file:src/a.rs:10-20 and see @folder:docs/ then @diff, ok";
        let chips = reference_chips(text);
        let labels: Vec<_> = chips.iter().map(|(_, c)| c.label.as_str()).collect();
        assert_eq!(labels, ["a.rs:10-20", "docs/", "diff"]);
        for (range, chip) in &chips {
            assert_eq!(
                &text[range.clone()],
                chip.text,
                "the token's text is its range's"
            );
        }
        // Plain text, an email and a url-less mention have none.
        assert!(reference_chips("no references here, me@x.com").is_empty());
        // A quoted path keeps its quotes in the text.
        let quoted = reference_chips("see @file:`a b/c d.txt` now");
        assert_eq!(quoted.len(), 1);
        assert_eq!(quoted[0].1.text, "@file:`a b/c d.txt`");
        assert_eq!(quoted[0].1.label, "c d.txt");
    }

    #[test]
    fn commands_filter_by_prefix_then_by_containing() {
        let all = merged(vec![
            CommandSpec::from_core("plan", "Write a plan", CommandOrigin::Builtin),
            CommandSpec::from_core("review", "Review", CommandOrigin::Builtin),
            CommandSpec::from_core("deploy-plan", "A skill", CommandOrigin::Skill),
        ]);
        let names = |q: &str| -> Vec<String> {
            filter_commands(&all, q)
                .iter()
                .map(|c| c.name.clone())
                .collect()
        };
        assert_eq!(names("pl"), ["plan", "deploy-plan"]);
        assert_eq!(names("us"), ["usage", "status"]);
        assert!(names("zzz").is_empty());
        // The bare slash lists everything, by name.
        assert_eq!(names("").len(), all.len());
    }

    #[test]
    fn the_merged_catalog_has_the_reports_and_the_apps_commands_once() {
        let all = merged(vec![
            CommandSpec::from_core(
                "status",
                "A skill named like a report",
                CommandOrigin::Skill,
            ),
            CommandSpec::from_core("plan", "Plan", CommandOrigin::Builtin),
        ]);
        let status: Vec<_> = all.iter().filter(|c| c.name == "status").collect();
        assert_eq!(status.len(), 1);
        assert_eq!(status[0].origin, CommandOrigin::Report, "the built-in runs");
        for name in ["usage", "diff", "new", "model", "settings"] {
            assert!(all.iter().any(|c| c.name == name), "{name}");
        }
        assert_eq!(AppCommand::named("new"), Some(AppCommand::New));
        assert_eq!(AppCommand::named("plan"), None);
        assert_eq!(AppCommand::Settings.workspace_id(), Some("settings.open"));
        // `/compact` is listed with its hint and run by the composer, not the frame.
        let compact = all.iter().find(|c| c.name == "compact").unwrap();
        assert_eq!(compact.usage(), "/compact [what to keep]");
        assert_eq!(compact.description, COMPACT_DESCRIPTION);
        assert_eq!(AppCommand::named("compact"), Some(AppCommand::Compact));
        assert_eq!(AppCommand::Compact.workspace_id(), None);
    }

    #[test]
    fn arguments_have_hints_and_a_usage_line() {
        let diff = CommandSpec::from_core("diff", "", CommandOrigin::Report);
        assert_eq!(diff.usage(), "/diff [git diff arguments]");
        assert!(diff.takes_arguments());
        let usage = CommandSpec::from_core("usage", "", CommandOrigin::Report);
        assert_eq!(usage.usage(), "/usage");
        assert!(!usage.takes_arguments());
        let skill = CommandSpec::from_core("deploy", "", CommandOrigin::Skill);
        assert!(skill.takes_arguments());
    }
}
