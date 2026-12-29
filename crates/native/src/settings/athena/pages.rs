//! The Athena pages as data: [`super::super::spec`] groups from what was read. Text that came
//! from the agent or from files is shown with hidden characters spelled out
//! (`athena_tools::staging::display_text`); the editors hold the real text.

use athena_core::words::{plural, word};
use athena_memory::{Target, Tier, TierEntry};
use athena_tools::staging::{display_line, display_text};

use super::super::spec::{
    Block, ButtonSpec, Control, FieldKind, FieldSpec, GroupSpec, Look, RowSpec, Tone,
};
use super::data::{
    AgentFolderRow, AgentMode, AgentRow, AgentsPage, CoreStore, EntryRef, Item, Overview, Queue,
    SkillDetail, SkillFolder, SkillRow, SkillsData, Staged,
};
use super::{Editing, Athena, NEW_SKILL, Text};
use crate::model::ReviewNote;
use crate::settings::Section;
use crate::sidebar::data::relative_time;

/// A memory entry of one line and at most this many characters is its row's title; a longer or
/// multi-line one is its own title, whole and wrapped.
pub const TITLE_CHARS: usize = 90;
/// Entries of one memory store shown at first, and added by each "Show more".
pub const PAGE_ENTRIES: usize = 50;
/// A tag's badge shows at most this many characters.
const TAG_CHARS: usize = 24;
/// A skill's description in the list.
const DESCRIPTION_CHARS: usize = 220;

/// What the pages are built from.
pub struct Ctx<'a> {
    pub athena: &'a Athena,
    /// The reviews that finished since the app started, newest first.
    pub reviews: &'a [ReviewNote],
    pub now_ms: i64,
    /// The text of the skills search box.
    pub query: &'a str,
    /// The text of the open memory editor.
    pub typed: &'a str,
}

/// The groups of an Athena page; empty until it is read.
pub fn page(section: Section, ctx: &Ctx) -> Vec<GroupSpec> {
    let h = ctx.athena;
    match section {
        Section::Memory => match &h.memory {
            Some(Ok(memory)) => memory_page(ctx, memory),
            _ => Vec::new(),
        },
        Section::Skills => match (&h.open_skill, &h.skills) {
            (Some(name), _) => skill_page(ctx, name),
            (None, Some(Ok(_))) => skills_page(ctx),
            _ => Vec::new(),
        },
        Section::Agents => match &h.agents {
            Some(Ok(data)) => agents_page(data),
            _ => Vec::new(),
        },
        Section::Staging => match &h.staged {
            Some(Ok(items)) => staging_page(ctx, items),
            _ => Vec::new(),
        },
        Section::Learning => match &h.learned {
            Some(Ok(_)) => learned_page(ctx),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// `12,345`.
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `once`, `twice`, `3 times`.
fn times(n: u64) -> String {
    match n {
        1 => "once".to_string(),
        2 => "twice".to_string(),
        n => format!("{n} times"),
    }
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max).collect::<String>())
    } else {
        text.to_string()
    }
}

fn age(now_ms: i64, then_ms: i64) -> String {
    let short = relative_time(now_ms, then_ms);
    if short == "now" {
        "just now".to_string()
    } else {
        format!("{short} ago")
    }
}

fn age_of(now_ms: i64, rfc3339: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .ok()
        .map(|t| age(now_ms, t.timestamp_millis()))
}

fn button(id: &str, label: &str, look: Look) -> ButtonSpec {
    ButtonSpec::new(id, label, look)
}

fn multiline(value: &str) -> FieldSpec {
    FieldSpec::new(FieldKind::Multiline, value).form()
}

fn editor_buttons(save: &str) -> Vec<ButtonSpec> {
    vec![
        button("save", save, Look::Primary),
        button("cancel", "Cancel", Look::Ghost),
    ]
}

/// A text read on demand (already through `display_text`) as a block.
fn text_block(text: &Text, markdown: bool) -> Block {
    match text {
        None => Block::Text {
            text: "Reading…".into(),
            mono: false,
        },
        Some(Err(why)) => Block::Text {
            text: why.clone(),
            mono: false,
        },
        // Escaped when read (`Athena::files`, `Athena::notes`), not on every redraw.
        Some(Ok(text)) if markdown => Block::Markdown(text.clone()),
        Some(Ok(text)) => Block::Text {
            text: text.clone(),
            mono: true,
        },
    }
}

// --- memory ---------------------------------------------------------------------------------------

/// The row id of an entry: from what it says and where it is, so it stays when others change.
pub fn entry_id(at: &EntryRef) -> String {
    let key = format!(
        "{}|{}|{}|{}",
        at.tier.name(),
        at.target.name(),
        at.scope.as_deref().unwrap_or_default(),
        at.text
    );
    format!("mem:e:{}", athena_core::learning::fingerprint(&key))
}

fn core_ref(target: Target, text: &str) -> EntryRef {
    EntryRef {
        tier: Tier::Core,
        target,
        scope: None,
        text: text.to_string(),
    }
}

fn tier_ref(tier: Tier, scope: Option<&str>, entry: &TierEntry) -> EntryRef {
    EntryRef {
        tier,
        target: entry.target,
        scope: scope.map(str::to_string),
        text: entry.text.clone(),
    }
}

/// Every entry the page shows, with what its row needs besides: the tags and whether it has a
/// note.
fn entries(memory: &Overview) -> Vec<(EntryRef, Vec<String>, bool)> {
    let mut all = Vec::new();
    for store in &memory.core {
        all.extend(
            store
                .entries
                .iter()
                .map(|e| (core_ref(store.target, e), Vec::new(), false)),
        );
    }
    for project in &memory.projects {
        all.extend(project.entries.iter().map(|e| {
            (
                tier_ref(Tier::Project, Some(&project.scope), e),
                e.tags.clone(),
                e.has_note,
            )
        }));
    }
    all.extend(
        memory
            .archive
            .iter()
            .map(|e| (tier_ref(Tier::Archive, None, e), e.tags.clone(), e.has_note)),
    );
    all
}

/// The entry a row id names.
pub fn entry_of(memory: &Overview, row: &str) -> Option<EntryRef> {
    entries(memory)
        .into_iter()
        .map(|(at, _, _)| at)
        .find(|at| entry_id(at) == row)
}

/// Whether the entry `at` names is still there.
fn exists(memory: &Overview, at: &EntryRef) -> bool {
    match at.tier {
        Tier::Core => memory
            .core
            .iter()
            .any(|s| s.target == at.target && s.entries.contains(&at.text)),
        Tier::Project => memory.projects.iter().any(|p| {
            Some(&p.scope) == at.scope.as_ref()
                && p.entries
                    .iter()
                    .any(|e| e.target == at.target && e.text == at.text)
        }),
        Tier::Archive => memory
            .archive
            .iter()
            .any(|e| e.target == at.target && e.text == at.text),
    }
}

/// The first rows of the group `key`: [`PAGE_ENTRIES`], more once asked, then a row that asks.
fn paged<T>(ctx: &Ctx, key: &str, items: &[T], row: impl Fn(&T) -> RowSpec) -> Vec<RowSpec> {
    let shown = ctx
        .athena
        .shown
        .get(key)
        .copied()
        .unwrap_or(PAGE_ENTRIES);
    let mut rows: Vec<RowSpec> = items.iter().take(shown).map(row).collect();
    if items.len() > shown {
        rows.push(
            RowSpec::new(format!("more:{key}"), "")
                .describe(format!(
                    "{} of {} shown.",
                    count(shown),
                    count(items.len())
                ))
                .buttons(vec![button("more", "Show more", Look::Outline)]),
        );
    }
    rows
}

fn editor_rows(ctx: &Ctx, at: &EntryRef, budget: Option<(usize, usize, usize)>) -> Vec<RowSpec> {
    let typed = ctx.typed.trim().chars().count();
    let sizes = match budget {
        // used, limit, the entry's own characters
        Some((used, limit, own)) => {
            let after = used.saturating_sub(own) + typed;
            format!(
                "{} characters. With it: {} of {} characters.",
                count(typed),
                count(after),
                count(limit)
            )
        }
        None => format!("{} characters.", count(typed)),
    };
    vec![
        RowSpec::new("edit.text", "").field(multiline(&at.text)),
        RowSpec::new("edit.actions", "")
            .describe(sizes)
            .buttons(editor_buttons("Save")),
    ]
}

fn entry_row(
    ctx: &Ctx,
    at: &EntryRef,
    tags: &[String],
    has_note: bool,
    badge_target: bool,
    budget: Option<(usize, usize)>,
) -> RowSpec {
    let id = entry_id(at);
    let first = display_line(at.text.lines().next().unwrap_or_default());
    let long = at.text.lines().count() > 1 || first.chars().count() > TITLE_CHARS;
    let editing = ctx.athena.editing.as_ref() == Some(&Editing::Memory(at.clone()));
    // A short entry is its row's title; a long one is its own title too, whole and wrapped, so no
    // line of it is said twice (flaw 59).
    let mut row = match long {
        // Its editor holds the whole text: the title above it names it only.
        true if editing => RowSpec::new(&id, clip(&first, TITLE_CHARS)),
        true => RowSpec::new(&id, display_text(&at.text)).wrapping(),
        false => RowSpec::new(&id, first),
    }
    .keywords(at.text.clone());
    if badge_target {
        row = row.badge(
            if at.target == Target::User {
                "Profile"
            } else {
                "Notes"
            },
            Tone::Neutral,
        );
    }
    for tag in tags.iter().take(3) {
        row = row.badge(clip(&display_line(tag), TAG_CHARS), Tone::Neutral);
    }
    if let Some(Ok(memory)) = &ctx.athena.memory
        && let Some(why) = memory.blocked.get(&at.text)
    {
        row = row.badge("Blocked in prompts", Tone::Warn).note(why.clone());
    }
    if editing {
        let budget = budget.map(|(used, limit)| (used, limit, at.text.chars().count()));
        return row
            .badge("Editing", Tone::Good)
            .children(editor_rows(ctx, at, budget));
    }
    let mut buttons = Vec::new();
    if has_note {
        let open = ctx.athena.notes.contains_key(&id);
        buttons.push(button(
            "note",
            if open { "Hide note" } else { "Note" },
            Look::Ghost,
        ));
    }
    buttons.push(button("edit", "Edit", Look::Outline));
    buttons.push(button("delete", "Delete", Look::Ghost));
    row = row.buttons(buttons);
    if let Some(note) = ctx.athena.notes.get(&id) {
        row = row.block(text_block(note, true));
    }
    row
}

fn percent(used: usize, limit: usize) -> usize {
    if limit == 0 {
        0
    } else {
        used * 100 / limit
    }
}

fn size_row(id: &str, title: &str, description: &str, used: usize, limit: usize) -> RowSpec {
    RowSpec::new(id, title)
        .describe(description)
        .text(
            format!(
                "{} / {} characters ({}%)",
                count(used),
                count(limit),
                percent(used, limit)
            ),
            false,
        )
        .block(Block::Meter { used, limit })
}

fn core_group(ctx: &Ctx, store: &CoreStore) -> GroupSpec {
    let (id, title, description) = match store.target {
        Target::Memory => (
            "memory",
            "Memory (MEMORY.md)",
            "What the agent keeps about its work. Every new thread's prompt holds it.",
        ),
        Target::User => (
            "user",
            "Your profile (USER.md)",
            "What the agent knows about you. Every new thread's prompt holds it.",
        ),
    };
    let mut size = size_row(
        &format!("mem:budget:{id}"),
        "Size",
        description,
        store.used,
        store.limit,
    )
    .keywords(title);
    if !store.enabled {
        size = size
            .badge("Off", Tone::Warn)
            .note("Switched off in Maintenance: prompts do not carry it and the agent cannot write it.");
    }
    if !store.readable {
        size = size
            .badge("Unreadable", Tone::Warn)
            .note("The file cannot be read right now (locked, or not text). Nothing is shown or written.");
    }
    let mut rows = vec![size];
    rows.extend(paged(ctx, id, &store.entries, |e| {
        entry_row(
            ctx,
            &core_ref(store.target, e),
            &[],
            false,
            false,
            Some((store.used, store.limit)),
        )
    }));
    if store.entries.is_empty() {
        rows.push(RowSpec::new(format!("mem:none:{id}"), "").describe("No entries."));
    }
    GroupSpec::new(format!("mem-{id}"), title, rows)
}

fn memory_page(ctx: &Ctx, memory: &Overview) -> Vec<GroupSpec> {
    let mut groups = Vec::new();
    let mut top = Vec::new();
    if let Some(problem) = &memory.problem {
        top.push(
            RowSpec::new("mem:problem", "Project and archive memory are off")
                .describe(format!("memory.db: {problem}")),
        );
    }
    // The entry being edited left the lists (changed elsewhere): its text is not lost.
    if let Some(Editing::Memory(at)) = &ctx.athena.editing
        && !exists(memory, at)
    {
        top.push(
            RowSpec::new("mem:orphan", "Your unsaved edit")
                .badge("Entry changed", Tone::Warn)
                .describe("The entry changed or was removed while you edited it. Copy what you need, then cancel.")
                .children(editor_rows(ctx, at, None)),
        );
    }
    groups.push(GroupSpec::new("mem-about", "", top).about(
        "mem:about",
        "Threads started after a change see it; open threads keep the memory they started with. Delete erases an entry for good. Editing a project or archive entry keeps the replaced text in memory.db's history.",
    ));
    groups.extend(memory.core.iter().map(|store| core_group(ctx, store)));
    for (at, project) in memory.projects.iter().enumerate() {
        let mut rows = vec![size_row(
            &format!("mem:budget:project:{at}"),
            &clip(&display_line(project.folder()), TITLE_CHARS),
            "Only threads in this repository carry these.",
            project.used,
            project.limit,
        )];
        rows.extend(paged(ctx, &format!("project:{at}"), &project.entries, |e| {
            entry_row(
                ctx,
                &tier_ref(Tier::Project, Some(&project.scope), e),
                &e.tags,
                e.has_note,
                true,
                None,
            )
        }));
        let title = if at == 0 { "Project memory" } else { "" };
        groups.push(GroupSpec::new(format!("mem-project-{at}"), title, rows));
    }
    if memory.projects.is_empty() {
        groups.push(
            GroupSpec::new("mem-projects", "Project memory", Vec::new())
                .empty("No repository has project entries yet."),
        );
    }
    let archive = paged(ctx, "archive", &memory.archive, |e| {
        entry_row(
            ctx,
            &tier_ref(Tier::Archive, None, e),
            &e.tags,
            e.has_note,
            true,
            None,
        )
    });
    groups.push(
        GroupSpec::new(
            "mem-archive",
            format!("Archive ({})", count(memory.archive.len())),
            archive,
        )
        .empty("The archive is empty. It is not in prompts; matching entries are found per message."),
    );
    groups
}

// --- skills ---------------------------------------------------------------------------------------

fn provenance(provenance: &str) -> &'static str {
    match provenance {
        "bundled" => "Built in",
        "external" => "Shared folder",
        _ => "Yours",
    }
}

/// The longest folder name a skill's badge shows; a badge doesn't wrap.
const BADGE_CHARS: usize = 32;

/// A folder for a badge: a long path keeps its end, which tells folders apart.
fn folder_badge(folder: &str) -> String {
    let length = folder.chars().count();
    if length <= BADGE_CHARS {
        return folder.to_string();
    }
    let end: String = folder.chars().skip(length - (BADGE_CHARS - 1)).collect();
    format!("\u{2026}{end}")
}

fn skill_badges(mut row: RowSpec, skill: &SkillRow) -> RowSpec {
    // A skill from a shared folder is marked with that folder.
    let from = match &skill.info.folder {
        Some(folder) => folder_badge(&display_line(folder)),
        None => provenance(skill.info.provenance).to_string(),
    };
    row = row.badge(from, Tone::Neutral);
    if skill.curation.state == "stale" {
        row = row.badge("Stale", Tone::Warn);
    }
    if skill.curation.pinned {
        row = row.badge("Pinned", Tone::Good);
    }
    row
}

/// The skills the search box and the filter leave.
pub fn matching<'a>(skills: &'a [SkillRow], query: &str, filter: &str) -> Vec<&'a SkillRow> {
    let words: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    skills
        .iter()
        .filter(|s| match filter {
            "on" => s.info.enabled,
            "off" => !s.info.enabled,
            "own" => s.info.provenance == "agent",
            _ => true,
        })
        .filter(|s| {
            let text = format!(
                "{} {} {} {}",
                s.info.name,
                s.info.description,
                s.info.category,
                s.info.folder.as_deref().unwrap_or_default()
            )
            .to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .collect()
}

fn new_skill_group() -> GroupSpec {
    GroupSpec::new(
        "skill-new",
        "New skill",
        vec![
            RowSpec::new("edit.name", "Name")
                .describe("Lowercase letters, numbers, hyphens, dots and underscores.")
                .field(FieldSpec::new(FieldKind::Text, "").form().placeholder("my-skill")),
            RowSpec::new("edit.category", "Category")
                .describe("A folder to file it under; may be empty.")
                .field(FieldSpec::new(FieldKind::Text, "").form()),
            RowSpec::new("edit.content", "SKILL.md").field(multiline(NEW_SKILL)),
            RowSpec::new("edit.actions", "")
                .describe("Checked like the agent's own writes, the security scan included.")
                .buttons(editor_buttons("Create")),
        ],
    )
}

/// What a skill folder's line says it holds.
fn folder_line(folder: &SkillFolder) -> String {
    if !folder.found {
        return "The folder is not there.".into();
    }
    let mut parts = vec![plural(folder.skills, "skill", "skills")];
    if folder.hidden > 0 {
        parts.push(format!("{} hidden by a skill of the same name", folder.hidden));
    }
    if !folder.left_out.is_empty() {
        // Named, so a skill the checks drop is never silently missing (the log says why).
        const NAMED: usize = 3;
        let mut names: Vec<String> = folder
            .left_out
            .iter()
            .take(NAMED)
            .map(|name| display_line(name))
            .collect();
        if folder.left_out.len() > NAMED {
            names.push(format!("{} more", folder.left_out.len() - NAMED));
        }
        parts.push(format!("left out by the safety checks: {}", names.join(", ")));
    }
    let line = format!("{}.", parts.join("; "));
    if folder.on { line } else { format!("Off. {line}") }
}

/// Settings ▸ Skills ▸ Skill folders: the added folders, then the well-known ones that exist
/// (rows are `skill-folder:<n>`, their place in [`SkillsData::folders`]).
fn folders_group(data: &SkillsData) -> GroupSpec {
    let rows = data.folders.iter().enumerate().map(|(at, folder)| {
        let mut row = RowSpec::new(format!("skill-folder:{at}"), display_line(&folder.label))
            .describe(folder_line(folder));
        if !folder.found {
            row = row.badge("Not found", Tone::Warn);
        }
        if folder.well_known {
            row.badge("Home folder", Tone::Neutral)
                .control(Control::Toggle(folder.on))
        } else {
            row.buttons(vec![button("remove", "Remove", Look::Outline)])
        }
    });
    GroupSpec::new("skill-folders", "Skill folders", rows.collect())
        .about(
            "skillfolders.about",
            "Athena reads these folders and never writes to them. Skills in them are listed with yours; when two have the same name, yours wins, then the folder higher here. A change applies to new threads; open threads keep the list they started with, and cannot load a skill from a folder you took out.",
        )
        .action(button("add", "Add folder", Look::Outline))
}

/// What an agent folder's line says it holds.
fn agent_folder_line(folder: &AgentFolderRow) -> String {
    if !folder.found {
        return "The folder is not there.".into();
    }
    let mut parts = vec![plural(folder.agents, "agent", "agents")];
    if folder.hidden > 0 {
        parts.push(format!("{} hidden by an agent of the same name", folder.hidden));
    }
    if !folder.left_out.is_empty() {
        // Named with why, so a file that is not read is never silently missing.
        const NAMED: usize = 3;
        let mut names: Vec<String> = folder
            .left_out
            .iter()
            .take(NAMED)
            .map(|(file, why)| format!("{} ({})", display_line(file), display_line(why)))
            .collect();
        if folder.left_out.len() > NAMED {
            names.push(format!("{} more", folder.left_out.len() - NAMED));
        }
        parts.push(format!("left out: {}", names.join(", ")));
    }
    let line = format!("{}.", parts.join("; "));
    if folder.on { line } else { format!("Off. {line}") }
}

/// A list of names from a file, at most a few of them.
fn some_names(names: &[String]) -> String {
    const NAMED: usize = 6;
    let mut shown: Vec<String> = names
        .iter()
        .take(NAMED)
        .map(|name| clip(&display_line(name), TAG_CHARS))
        .collect();
    if names.len() > NAMED {
        shown.push(format!("{} more", names.len() - NAMED));
    }
    shown.join(", ")
}

fn agent_row(at: usize, agent: &AgentRow) -> RowSpec {
    let description = display_line(&agent.description);
    let shown = clip(&description, DESCRIPTION_CHARS);
    let mut row = RowSpec::new(format!("agent:{at}"), display_line(&agent.name))
        .describe(shown.clone());
    if shown != description {
        row = row.description_tip(description);
    }
    row = match agent.mode {
        AgentMode::Primary => row.badge("Threads only", Tone::Neutral),
        AgentMode::Subagent => row.badge("Subagents only", Tone::Neutral),
        AgentMode::Both => row,
    };
    let mut note = vec![format!("From {}", display_line(&agent.folder))];
    if let Some((model, here)) = &agent.model {
        let missing = if *here { "" } else { " (not set up here)" };
        note.push(format!("model {}{missing}", clip(&display_line(model), TITLE_CHARS)));
    }
    if let Some(tools) = &agent.tools {
        note.push(tools.clone());
    }
    if !agent.unknown_tools.is_empty() {
        note.push(format!("tool names not known: {}", some_names(&agent.unknown_tools)));
    }
    if !agent.ignored.is_empty() {
        note.push(format!("not used: {}", some_names(&agent.ignored)));
    }
    // An agent that is read-only elsewhere by these alone is not here: never left to be guessed.
    if agent
        .ignored
        .iter()
        .any(|key| matches!(key.as_str(), "permission" | "permissions"))
    {
        note.push("its permission rules do not limit it here".into());
    }
    row.note = Some(note.join(" · "));
    row
}

/// Settings ▸ Agents (CP11.26): the switch; while on, the folders and the agents of the ones that
/// are on (rows are `agent-folder:<n>`, their place in [`AgentsPage::folders`]).
fn agents_page(data: &AgentsPage) -> Vec<GroupSpec> {
    let mut groups = vec![GroupSpec::new(
        "agents",
        "Agents from other folders",
        vec![
            RowSpec::new("agents.use", "Use agents from other folders")
                .describe("Agents written for Claude Code or OpenCode: a Markdown file with a name, a description, instructions and, if it has them, a model and tools. A new thread can take one, and a subagent too.")
                .control(Control::Toggle(data.on)),
        ],
    )
    .about(
        "agents.limits",
        "An agent can take tools away, never add them: the permission mode and the folder rules stay the thread's. Only its tools lists limit it: OpenCode's permission rules, a temperature and other settings are not used, so an agent limited by permission rules alone has every tool of the thread.",
    )];
    if !data.on {
        return groups;
    }
    let mut rows = Vec::new();
    if data.folders.is_empty() {
        rows.push(RowSpec::new("agentfolders.none", "No folders found").describe(
            r"Add a folder, or put agent files in .claude\agents or .config\opencode\agents in your home folder.",
        ));
    }
    rows.extend(data.folders.iter().enumerate().map(|(at, folder)| {
        let mut row = RowSpec::new(format!("agent-folder:{at}"), display_line(&folder.label))
            .describe(agent_folder_line(folder));
        if !folder.found {
            row = row.badge("Not found", Tone::Warn);
        }
        if folder.added {
            return row.buttons(vec![button("remove", "Remove", Look::Outline)]);
        }
        let kind = if folder.project { "Project" } else { "Home folder" };
        row.badge(kind, Tone::Neutral)
            .control(Control::Toggle(folder.on))
    }));
    groups.push(
        GroupSpec::new("agent-folders", "Agent folders", rows)
            .about(
                "agentfolders.about",
                "Athena reads these folders and never writes to them. A project's folder is off until you switch it on: its agents come with the repository. A change applies to new threads; open threads keep the agent they started with.",
            )
            .action(button("add", "Add folder", Look::Outline)),
    );
    let mut rows: Vec<RowSpec> = data
        .agents
        .iter()
        .enumerate()
        .map(|(at, agent)| agent_row(at, agent))
        .collect();
    if rows.is_empty() {
        rows.push(
            RowSpec::new("agents.none", "No agents")
                .describe("Switch a folder on, or add one with agent files in it."),
        );
    }
    groups.push(GroupSpec::new("agent-list", "Agents", rows));
    groups
}

fn skills_page(ctx: &Ctx) -> Vec<GroupSpec> {
    let Some(Ok(data)) = &ctx.athena.skills else {
        return Vec::new();
    };
    let filter = if ctx.athena.filter.is_empty() {
        "all"
    } else {
        &ctx.athena.filter
    };
    let found = matching(&data.skills, ctx.query, filter);
    let enabled = data.skills.iter().filter(|s| s.info.enabled).count();
    let mut groups = vec![
        GroupSpec::new(
            "skills-find",
            "Skills",
            vec![
                RowSpec::new("skills.search", "Search")
                    .describe(format!(
                        "{} shown of {}; {} switched on.",
                        found.len(),
                        data.skills.len(),
                        enabled
                    ))
                    .field(
                        FieldSpec::new(FieldKind::Text, "")
                            .form()
                            .placeholder("Name, description or category"),
                    ),
                RowSpec::new("skills.filter", "Show").choice(
                    &[
                        ("all", "All"),
                        ("on", "On"),
                        ("off", "Off"),
                        ("own", "Yours"),
                    ],
                    filter,
                ),
            ],
        )
        .action(button("new", "New skill", Look::Outline)),
    ];
    if ctx.athena.editing == Some(Editing::NewSkill) {
        groups.push(new_skill_group());
    }
    // The catalog is sorted by category, then name.
    let mut at = 0;
    while at < found.len() {
        let category = found[at].info.category.clone();
        let rows: Vec<RowSpec> = found[at..]
            .iter()
            .take_while(|s| s.info.category == category)
            .map(|s| {
                let name = &s.info.name;
                skill_badges(
                    RowSpec::new(format!("skill:{name}"), display_line(name)),
                    s,
                )
                .describe(clip(&display_line(&s.info.description), DESCRIPTION_CHARS))
                .switch_and_buttons(s.info.enabled, vec![button("view", "View", Look::Outline)])
            })
            .collect();
        at += rows.len();
        let (id, title) = if category.is_empty() {
            ("skills-cat:".to_string(), "Uncategorized".to_string())
        } else {
            (format!("skills-cat:{category}"), display_line(&category))
        };
        groups.push(GroupSpec::new(id, title, rows));
    }
    if found.is_empty() {
        groups.push(
            GroupSpec::new("skills-none", "Installed", Vec::new()).empty(if data.skills.is_empty() {
                "No skills are installed."
            } else {
                "No skill matches."
            }),
        );
    }
    // The folders come after the skills: the page is about the skills (flaw 62).
    groups.push(folders_group(data));
    if !data.archived.is_empty() {
        let rows = data
            .archived
            .iter()
            .map(|a| {
                let when = a
                    .archived_at
                    .as_deref()
                    .and_then(|t| age_of(ctx.now_ms, t))
                    .map(|age| format!("Archived {age}."))
                    .unwrap_or_else(|| "In the archive.".into());
                RowSpec::new(format!("archived:{}", a.name), display_line(&a.name))
                    .describe(when)
                    .buttons(vec![button("restore", "Restore", Look::Outline)])
            })
            .collect();
        groups.push(GroupSpec::new("skills-archived", "Archived", rows));
    }
    groups
}

/// What the lines under a frontmatter name belong to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Under {
    Nothing,
    /// A list of its values.
    List,
    /// A block of text (`>`, `|`).
    Text,
}

/// `value` without the one pair of quotes around it, if it stands in one.
fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote))
        .unwrap_or(value)
}

/// A SKILL.md's frontmatter as a small markdown table of its names and values (flaw 66), or
/// `None` when it holds more than that (nested values): it is then shown as it is written.
pub fn frontmatter_table(front: &str) -> Option<String> {
    let mut rows: Vec<(&str, String)> = Vec::new();
    let mut under = Under::Nothing;
    for line in front.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        // In a block of text every indented line is text, whatever it starts with.
        if under == Under::Text && indented {
            let (_, value) = rows.last_mut()?;
            if !value.is_empty() {
                value.push(' ');
            }
            value.push_str(trimmed);
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        if indented || trimmed.starts_with("- ") {
            // Only a list's items: anything else under a name is more than a table says.
            let (_, value) = rows.last_mut().filter(|_| under == Under::List)?;
            let item = trimmed.strip_prefix("- ")?;
            if !value.is_empty() {
                value.push_str(", ");
            }
            value.push_str(unquoted(item.trim()));
            continue;
        }
        let (name, value) = line.split_once(':')?;
        let value = value.trim();
        under = match value {
            "" => Under::List,
            ">" | "|" | ">-" | "|-" => Under::Text,
            _ => Under::Nothing,
        };
        let value = match under {
            Under::Nothing => unquoted(value),
            _ => "",
        };
        rows.push((name.trim(), value.to_string()));
    }
    if rows.is_empty() {
        return None;
    }
    // Nothing in a name or a value is read as markdown.
    let plain = |text: &str| {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if "\\`*_[]<>|~#&".contains(c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let mut table = "| Field | Value |\n| --- | --- |\n".to_string();
    for (name, value) in rows {
        table.push_str(&format!("| {} | {} |\n", plain(name), plain(&value)));
    }
    Some(table)
}

/// A SKILL.md's frontmatter (without the fences) and its body.
pub fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (Some(rest[..at].trim_end()), &rest[at + line.len()..]);
        }
        at += line.len();
    }
    (None, text)
}

fn curator_line(ctx: &Ctx, detail: &SkillDetail) -> String {
    let c = &detail.curation;
    let mut parts = vec![
        match c.state {
            "stale" => "Stale",
            "archived" => "Archived",
            _ => "Active",
        }
        .to_string(),
        if c.pinned {
            "pinned (the curator leaves it alone)".to_string()
        } else if c.managed {
            "managed by the curator (stale, then archived, when unused)".to_string()
        } else {
            "not managed by the curator".to_string()
        },
        format!("loaded {} and viewed {}", times(c.uses), times(c.views)),
    ];
    if let Some(age) = c.last_activity.as_deref().and_then(|t| age_of(ctx.now_ms, t)) {
        parts.push(format!("last activity {age}"));
    }
    if let Some(rate) = c.clean_rate {
        parts.push(format!("{}% of its turns went well", (rate * 100.).round()));
    }
    format!("{}.", parts.join("; "))
}

fn skill_page(ctx: &Ctx, name: &str) -> Vec<GroupSpec> {
    let back = RowSpec::new("skill.back", "")
        .buttons(vec![button("back", "← All skills", Look::Outline)]);
    let detail = match &ctx.athena.detail {
        Some(Ok(detail)) if detail.info.name == name => detail,
        Some(Err(why)) => {
            return vec![GroupSpec::new(
                "skill-head",
                display_line(name),
                vec![
                    back,
                    RowSpec::new("skill.missing", "This skill cannot be shown").describe(why.clone()),
                ],
            )];
        }
        _ => {
            return vec![GroupSpec::new(
                "skill-head",
                display_line(name),
                vec![back, RowSpec::new("skill.loading", "").describe("Reading…")],
            )];
        }
    };
    let row = SkillRow {
        info: detail.info.clone(),
        curation: detail.curation.clone(),
    };
    let own = detail.info.provenance == "agent";
    let external = detail.info.provenance == "external";
    let editor = match &ctx.athena.editing {
        Some(Editing::Skill { name: n, initial }) if n == name => Some(initial),
        _ => None,
    };
    let editing = editor.is_some();
    let mut buttons = Vec::new();
    if own && !editing {
        buttons.push(button("edit", "Edit", Look::Outline));
    }
    if !external {
        buttons.push(if detail.curation.pinned {
            button("unpin", "Unpin", Look::Outline)
        } else {
            button("pin", "Pin", Look::Outline)
        });
    }
    if own {
        // Undone by Restore on the Skills page: never red.
        buttons.push(button("archive", "Archive", Look::Ghost).disabled(detail.curation.pinned));
    }
    let main = skill_badges(
        RowSpec::new(format!("skill:{name}"), display_line(name)),
        &row,
    )
    .describe(display_line(&detail.info.description))
    .switch_and_buttons(detail.info.enabled, buttons);
    let mut curator = RowSpec::new("skill.curator", "Curator").describe(curator_line(ctx, detail));
    if !own {
        curator = curator.note(if external {
            format!(
                "It lives in a shared folder ({}): it can be switched off, not changed here.",
                display_line(detail.info.folder.as_deref().unwrap_or("outside Athena"))
            )
        } else {
            "It came with the app: it can be pinned or switched off, not edited or archived.".into()
        });
    }
    let head = GroupSpec::new(
        "skill-head",
        "Skill",
        vec![
            back,
            main,
            curator,
            RowSpec::new("skill.path", "File").text(detail.path.clone(), true),
        ],
    );
    let text = if let Some(initial) = editor {
        RowSpec::new("skill.md", "")
            .children(vec![
                RowSpec::new("edit.content", "").field(multiline(initial)),
                RowSpec::new("edit.actions", "")
                    .describe("Checked like the agent's own writes, the security scan included.")
                    .buttons(editor_buttons("Save")),
            ])
    } else {
        let (front, body) = split_frontmatter(&detail.content);
        let mut text = RowSpec::new("skill.md", "");
        let mut shown = display_text(body);
        if let Some(front) = front {
            let front = display_text(front);
            match frontmatter_table(&front) {
                // In one markdown text, as in the Files tab: the body's first heading stands
                // apart from the table.
                Some(table) => shown = format!("{table}\n{shown}"),
                None => text = text.block(Block::Text { text: front, mono: true }),
            }
        }
        text.block(Block::Markdown(shown))
    };
    let files: Vec<RowSpec> = detail
        .files
        .iter()
        .enumerate()
        .map(|(at, file)| {
            let open = ctx.athena.files.get(file);
            let mut row = RowSpec::new(format!("file:{at}"), display_line(file)).buttons(vec![
                button(
                    "view",
                    if open.is_some() { "Hide" } else { "View" },
                    Look::Outline,
                ),
            ]);
            if let Some(content) = open {
                row = row.block(text_block(content, file.to_lowercase().ends_with(".md")));
            }
            row
        })
        .collect();
    vec![
        head,
        GroupSpec::new("skill-text", "SKILL.md", vec![text]),
        GroupSpec::new("skill-files", "Files", files).empty("No other files."),
    ]
}

// --- staging --------------------------------------------------------------------------------------

/// A staged write's row id.
pub fn staged_id(staged: &Staged) -> String {
    let queue = match staged.waiting.queue {
        Queue::Staging => "staging",
        Queue::MemoryApproval => "memory",
        Queue::SkillApproval => "skill",
    };
    format!("staged:{queue}:{}", staged.waiting.item.id)
}

/// Longest thread title in a staged write's line, in characters.
const STAGED_THREAD_CHARS: usize = 40;

/// The one line under a staged write (CP11.1): what was read, by file name or host (the tooltip
/// has them whole), the thread and the age.
pub fn staged_line(item: &Item, thread: Option<&str>, now_ms: i64) -> String {
    let why = athena_tools::taint::short_reason(&item.sources).unwrap_or_else(|| {
        let mut chars = item.reason.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    });
    let mut about = vec![why];
    if let Some(thread) = thread {
        let title = display_line(thread);
        let title = if title.chars().count() > STAGED_THREAD_CHARS {
            let cut: String = title.chars().take(STAGED_THREAD_CHARS - 1).collect();
            format!("{}…", cut.trim_end())
        } else {
            title
        };
        about.push(format!("thread \"{title}\""));
    }
    let age = relative_time(now_ms, item.created);
    about.push(if age == "now" {
        "just now".to_string()
    } else {
        age
    });
    about.join(" · ")
}

/// Where a staged write stands against the text as it is now.
fn staged_note(item: &Item) -> Option<String> {
    if item.already {
        return Some("The current text already says this. Discard it if you agree.".into());
    }
    if item.status == "stale" {
        let why = item.error.as_deref().unwrap_or("The text has changed since this was staged.");
        return Some(if item.can_adapt {
            format!("{why} Adapt has a model fit it to the current text, for you to read again.")
        } else {
            why.to_string()
        });
    }
    let mut said = Vec::new();
    if item.updated {
        said.push("Updated to the current text.".to_string());
    }
    if item.adapted {
        said.push("Written by a model to fit the current text.".to_string());
    }
    if let Some(error) = &item.error {
        said.push(format!("It could not be applied: {error}"));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// The row id of the skill whose changes a staged write is drawn with; `None` for memory.
pub fn staged_group(staged: &Staged) -> Option<String> {
    let item = &staged.waiting.item;
    match (item.skill.as_str(), item.project.as_str()) {
        ("", _) => None,
        (skill, "") => Some(format!("staged-skill:{skill}")),
        (skill, project) => Some(format!("staged-skill:{skill}@{project}")),
    }
}

/// The waiting changes of one skill under one row, in the order they are applied.
fn staged_skill(ctx: &Ctx, id: &str, items: &[&Staged]) -> RowSpec {
    let first = &items[0].waiting.item;
    let all_open = items
        .iter()
        .all(|s| ctx.athena.open_staged.contains(&staged_id(s)));
    let count = match items.len() {
        1 => "1 change left".to_string(),
        n => format!("{n} waiting, oldest first"),
    };
    let row = RowSpec::new(id, display_line(&first.skill))
        .badge("Skill", Tone::Neutral)
        .describe(if first.project.is_empty() {
            count
        } else {
            format!("{count} · {}", first.project)
        })
        .children(items.iter().map(|s| staged_row(ctx, s)).collect());
    // Everything is applied under its diff, together as one by one.
    row.buttons(if all_open {
        vec![
            button("apply", "Apply all", Look::Primary),
            button("discard", "Discard all", Look::Ghost),
            button("hide", "Hide all", Look::Ghost),
        ]
    } else {
        vec![
            button("review", "Review all", Look::Outline),
            button("discard", "Discard all", Look::Ghost),
        ]
    })
}

fn staged_row(ctx: &Ctx, staged: &Staged) -> RowSpec {
    let id = staged_id(staged);
    let item = &staged.waiting.item;
    let open = ctx.athena.open_staged.contains(&id);
    let mut row = RowSpec::new(&id, item.summary.clone())
        .badge(
            if item.kind == "memory" {
                "Memory"
            } else {
                "Skill"
            },
            Tone::Neutral,
        )
        .describe(staged_line(item, staged.thread.as_deref(), ctx.now_ms));
    if !item.sources.is_empty() {
        row = row.description_tip(item.sources.join("\n"));
    }
    if item.adapted {
        row = row.badge("Adapted", Tone::Neutral);
    }
    let conflict = item.status == "stale";
    if item.already {
        row = row.badge("Already there", Tone::Good);
    } else if conflict {
        row = row.badge("Conflict", Tone::Warn);
    }
    if let Some(note) = staged_note(item) {
        row = row.note(note);
    }
    if open {
        // What is in conflict can't be applied as it is: there is no button that would.
        let mut buttons = Vec::new();
        if item.can_adapt {
            buttons.push(button("adapt", "Adapt", Look::Primary));
        } else if !conflict {
            buttons.push(button("apply", "Apply", Look::Primary));
        }
        buttons.push(button("discard", "Discard", Look::Ghost));
        buttons.push(button("hide", "Hide", Look::Ghost));
        row.buttons(buttons)
            .block(Block::Diff(ctx.athena.diff_of(&id, &item.diff)))
    } else {
        row.buttons(vec![button("review", "Review", Look::Outline)])
    }
}

fn staging_page(ctx: &Ctx, items: &[Staged]) -> Vec<GroupSpec> {
    let mut rows: Vec<RowSpec> = Vec::new();
    for staged in items {
        let group = staged_group(staged).filter(|id| ctx.athena.grouped.contains(id));
        match group {
            None => rows.push(staged_row(ctx, staged)),
            // At the place of its oldest change.
            Some(id) if rows.iter().all(|r| r.id != id) => {
                let same: Vec<&Staged> = items
                    .iter()
                    .filter(|s| staged_group(s).as_deref() == Some(id.as_str()))
                    .collect();
                rows.push(staged_skill(ctx, &id, &same));
            }
            Some(_) => {}
        }
    }
    let mut waiting = GroupSpec::new(
        "staged",
        format!("Waiting for you ({})", items.len()),
        rows,
    )
    .empty(
        "Writes made after reading content you did not write, or that you asked to approve, wait here.",
    );
    if !items.is_empty() {
        waiting = waiting.about(
            "staged.about",
            "Apply checks the change again and writes exactly what is shown; threads started afterwards see it.",
        );
    }
    vec![waiting]
}

// --- review results -------------------------------------------------------------------------------

fn learned_page(ctx: &Ctx) -> Vec<GroupSpec> {
    let Some(Ok(learned)) = &ctx.athena.learned else {
        return Vec::new();
    };
    let reviews: Vec<RowSpec> = ctx
        .reviews
        .iter()
        .enumerate()
        .map(|(at, note)| {
            let what = if note.actions.is_empty() {
                "Nothing needed saving.".to_string()
            } else {
                note.actions
                    .iter()
                    .map(|a| display_line(a))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            let mut buttons = vec![button("thread", "Open thread", Look::Outline)];
            if note.waiting() {
                buttons.insert(0, button("staging", "Review changes", Look::Primary));
            }
            RowSpec::new(
                format!("review:{at}:{}", note.session_id),
                display_line(&note.title),
            )
            .describe(what)
            .note(age(ctx.now_ms, note.at_ms))
            .buttons(buttons)
        })
        .collect();
    let skills: Vec<RowSpec> = learned
        .skills
        .iter()
        .map(|s| {
            let by = match s.created_by.as_deref() {
                Some("agent") => "made by a review",
                Some("learn") => "made in a thread",
                _ => "used",
            };
            RowSpec::new(format!("learned:{}", s.name), display_line(&s.name))
                .describe(format!(
                    "{} · {by} · loaded {} · {}",
                    display_line(&s.category),
                    times(s.uses),
                    s.state
                ))
                .buttons(vec![button("view", "View", Look::Outline)])
        })
        .collect();
    let history: Vec<RowSpec> = learned
        .history
        .iter()
        .map(|h| {
            RowSpec::new(format!("history:{}", h.id), display_line(&h.message))
                .describe(format!("{} · {}", h.when, h.id))
        })
        .collect();
    vec![
        GroupSpec::new("learn-reviews", "Reviews since the app started", reviews).empty(
            "No review has finished since the app started. Past reviews are not listed: what they learned is below.",
        ),
        GroupSpec::new("learn-skills", "Learned skills", skills)
            .empty("No skill has been learned or used yet."),
        GroupSpec::new(
            "learn-memory",
            "Memory",
            vec![
                RowSpec::new("learn.memory", "Remembered")
                    .describe(format!(
                        "{} {} in MEMORY.md and USER.md.",
                        count(learned.memory_entries),
                        word(learned.memory_entries, "entry", "entries")
                    ))
                    .buttons(vec![button("open", "Open memory", Look::Outline)]),
            ],
        ),
        GroupSpec::new("learn-history", "Skill changes", history)
            .empty("The skills folder has no history yet."),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_is_a_table_unless_it_holds_more_than_names_and_values() {
        assert_eq!(
            frontmatter_table(
                "name: release-checklist\ndescription: >\n  Tags and builds\n  the installer.\nplatforms:\n- windows\n- linux\nversion: \"1.0\""
            )
            .unwrap(),
            "| Field | Value |\n| --- | --- |\n| name | release-checklist |\n| description | Tags and builds the installer. |\n| platforms | windows, linux |\n| version | 1.0 |\n"
        );
        // Only the quotes a value stands in go; a block of text keeps every line.
        assert!(
            frontmatter_table("description: Say \"ship it\"\nx: 'it''s'")
                .unwrap()
                .contains("| Say \"ship it\" |\n| x | it''s |")
        );
        assert!(
            frontmatter_table("description: |\n  Rules:\n  #1 never push\n  - by hand\nname: x")
                .unwrap()
                .contains("| description | Rules: \\#1 never push - by hand |\n| name | x |")
        );
        // Markdown in a value stays what it says.
        assert!(frontmatter_table("tags: [a|b]").unwrap().contains("\\[a\\|b\\]"));
        assert_eq!(frontmatter_table("metadata:\n  author: someone"), None);
        assert_eq!(frontmatter_table(""), None);
    }

    #[test]
    fn numbers_frontmatter_and_the_skill_filter() {
        assert_eq!(count(7), "7");
        assert_eq!(count(1375), "1,375");
        assert_eq!(count(1_000_000), "1,000,000");
        assert_eq!(
            split_frontmatter("---\nname: a\n---\nbody\n"),
            (Some("name: a"), "body\n")
        );
        assert_eq!(split_frontmatter("no front"), (None, "no front"));
        assert_eq!(split_frontmatter("---\nunclosed"), (None, "---\nunclosed"));
        let skills = super::super::fixture::FixtureAthena::sample().skills.skills;
        assert_eq!(matching(&skills, "", "all").len(), skills.len());
        assert_eq!(matching(&skills, "RELEASE cut", "all").len(), 1);
        assert_eq!(matching(&skills, "", "own").len(), 2);
        assert_eq!(matching(&skills, "", "off").len(), 0);
    }
}
