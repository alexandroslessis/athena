//! Agent definitions from other folders (CP11.26): Markdown files with a front matter, in the form
//! of Claude Code (`.claude/agents`) and of OpenCode (`.opencode/agents`), offered as a thread's
//! agent or a `delegate_task` subagent. None is bundled, and nothing is read until "Use agents
//! from other folders" is on.
//!
//! **Folders.** The home folder's ([`HOME_FOLDERS`]) and the ones the user added are on; a
//! project's ([`PROJECT_FOLDERS`], at the repository's root, else the folder itself) come with the
//! repository and are off until switched on. Of one name the project's wins, then an added
//! folder's, then the home folder's. OpenCode's current documentation names `agents`, its earlier
//! code also reads `agent`: both are read.
//!
//! **The file.** `---` first, then YAML: `name` (else, outside Claude's folders, the file's path),
//! `description` (required), `tools` (Claude Code's list or OpenCode's map), `disallowedTools`,
//! `model`, `mode` (OpenCode: `primary`, `subagent`, `all`; without it, both), `disable`.
//! Everything else (permissions, temperature...) is ignored and named ([`AgentDef::ignored`]).
//! The text after it is the agent's prompt.
//!
//! **It can only narrow** ([`ToolRules`]): the rules take tools away from the ones the thread has,
//! never add one, and say nothing about the permission mode or the paths. A `tools` field that
//! cannot be read leaves the file out rather than giving the agent every tool; one with nothing in
//! it, or only names Athena has no tool for, grants nothing.
//!
//! **Read with care**: the files are other tools' and a repository's. No link below a folder is
//! followed, a project's folder must lie inside the project, sizes and the walk are bounded, the
//! name, the description and the text pass the threat scan, and a file that fails is left out and
//! named. All of it is file-system work: call it off the async workers.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_yaml::Value;

use crate::project_skills::{canonical, within};
use crate::skill_folders::{folder_key, well_known_path};

/// The folders under the user's home folder that hold agent files. Named in the user guide
/// (`docs/user/skills.md`) and the `athena` skill: keep them the same.
pub const HOME_FOLDERS: [&str; 4] = [
    ".claude/agents",
    ".config/opencode/agents",
    ".config/opencode/agent",
    ".agents/agents",
];
/// The same in a project.
pub const PROJECT_FOLDERS: [&str; 4] = [
    ".claude/agents",
    ".opencode/agents",
    ".opencode/agent",
    ".agents/agents",
];

const MAX_FILE_BYTES: u64 = 128 * 1024;
/// The longest prompt an agent may have: it goes into the system prompt whole.
pub const MAX_PROMPT_CHARS: usize = 32_000;
const MAX_NAME_CHARS: usize = 64;
const MAX_DESCRIPTION_CHARS: usize = 1_000;
const MAX_DEPTH: usize = 3;
/// Agent files read from one folder, and entries looked at in one walk.
const MAX_FILES: usize = 200;
const MAX_ENTRIES: usize = 4_000;
/// Ignored front matter keys and unknown tool names kept for the page.
const MAX_NOTED: usize = 12;

/// The home folder the app looks for agent folders in. `ATHENA_AGENTS_HOME` names another one
/// (empty: none); a run on another data folder (`ATHENA_HOME`, used for testing) looks in none, so
/// a test instance never reads the real ones.
pub fn user_home() -> Option<PathBuf> {
    home_from(
        std::env::var_os("ATHENA_AGENTS_HOME").map(PathBuf::from),
        std::env::var_os("ATHENA_HOME").is_some(),
        dirs::home_dir(),
    )
}

fn home_from(named: Option<PathBuf>, other_data: bool, home: Option<PathBuf>) -> Option<PathBuf> {
    match named {
        Some(path) => (!path.as_os_str().is_empty()).then_some(path),
        None if other_data => None,
        None => home,
    }
}

/// Where an agent is offered (OpenCode's `mode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// As a thread's agent and as a subagent.
    #[default]
    Both,
    Primary,
    Subagent,
}

impl Mode {
    pub fn thread(self) -> bool {
        self != Mode::Subagent
    }

    pub fn subagent(self) -> bool {
        self != Mode::Primary
    }
}

/// What a rule names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    /// Athena's tool names (`*` for any run of characters), MCP ones included (`mcp__s__t`).
    Tool(String),
    /// OpenCode's name of an MCP tool, `server_tool`.
    Mcp(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub pattern: Pattern,
    pub allow: bool,
}

/// Which tools an agent may use: the rules in order, the last that fits a tool wins, a tool none
/// fits is allowed. They only take tools away from the thread's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRules(pub Vec<Rule>);

impl ToolRules {
    pub fn allows(&self, tool: &str) -> bool {
        // How a deferred session reaches its tools: each of those is still asked about.
        if tool == "tool_search" {
            return true;
        }
        let server = tool
            .strip_prefix("mcp__")
            .map(|rest| rest.replacen("__", "_", 1));
        self.0
            .iter()
            .rev()
            .find(|rule| match &rule.pattern {
                Pattern::Tool(pattern) => glob(pattern, tool),
                Pattern::Mcp(pattern) => server.as_deref().is_some_and(|name| glob(pattern, name)),
            })
            .is_none_or(|rule| rule.allow)
    }

    /// Nothing is taken away.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What the page says of the tools among `builtin`; `None`: all of them.
    pub fn summary(&self, builtin: &[&str]) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let (allowed, denied): (Vec<&str>, Vec<&str>) =
            builtin.iter().partition(|tool| self.allows(tool));
        let mcp: Vec<&str> = self
            .0
            .iter()
            .filter(|rule| rule.allow)
            .filter_map(|rule| match &rule.pattern {
                Pattern::Tool(p) if p.starts_with("mcp__") => Some(p.as_str()),
                Pattern::Mcp(p) => Some(p.as_str()),
                _ => None,
            })
            .collect();
        if denied.is_empty() {
            return None;
        }
        // A `tools` list starts from nothing (`*` refused); a deny list starts from everything.
        let from_nothing = self
            .0
            .iter()
            .any(|rule| !rule.allow && rule.pattern == Pattern::Tool("*".into()));
        Some(if allowed.is_empty() && mcp.is_empty() {
            "No tools".to_string()
        } else if !from_nothing && denied.len() < allowed.len() {
            format!("All but {}", denied.join(", "))
        } else {
            let mut said = allowed;
            said.extend(mcp);
            format!("Only {}", said.join(", "))
        })
    }
}

/// `*` is any run of characters; everything else is itself.
fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// One agent file, as read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDef {
    pub name: String,
    pub description: String,
    /// The text after the front matter.
    pub prompt: String,
    #[serde(default)]
    pub mode: Mode,
    /// The model as the file names it (`inherit` is none).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub tools: ToolRules,
    /// Names in its tools that Athena has no tool for.
    #[serde(default)]
    pub unknown_tools: Vec<String>,
    /// Front matter that is not used.
    #[serde(default)]
    pub ignored: Vec<String>,
    pub path: PathBuf,
    /// It comes with a project.
    #[serde(default)]
    pub project: bool,
}

/// A file that is not offered, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    /// Its path below the folder (`/`-separated).
    pub file: String,
    pub why: String,
}

/// What one folder holds.
#[derive(Debug, Default)]
pub struct Inspected {
    /// One per name.
    pub agents: Vec<AgentDef>,
    pub left_out: Vec<LeftOut>,
}

/// Claude Code's tool names in Athena's tools. Athena's own names are taken as they are.
fn claude_tools(name: &str) -> Option<Vec<&'static str>> {
    let tools: &[&str] = match name {
        "Read" => &["read_file", "vision_analyze"],
        "Write" => &["write_file"],
        "Edit" | "MultiEdit" => &["patch"],
        "Bash" | "PowerShell" => &["terminal", "process_manage", "run_script"],
        "BashOutput" | "KillShell" | "KillBash" | "TaskStop" | "TaskOutput" | "Monitor" => {
            &["process_manage"]
        }
        "Glob" | "Grep" | "LS" => &["search_files"],
        "WebFetch" => &["web_extract"],
        "WebSearch" => &["web_search"],
        "Task" | "Agent" => &["delegate_task"],
        "TodoWrite" | "TodoRead" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" => {
            &["todo_list"]
        }
        "AskUserQuestion" => &["clarify"],
        "Skill" => &["skill_view", "skills_list"],
        _ => return athena_name(name).map(|n| vec![n]),
    };
    Some(tools.to_vec())
}

/// OpenCode's tool names in Athena's tools.
const OPENCODE: [(&str, &[&str]); 19] = [
    ("bash", &["terminal", "process_manage", "run_script"]),
    ("shell", &["terminal", "process_manage", "run_script"]),
    ("read", &["read_file", "vision_analyze"]),
    ("write", &["write_file"]),
    ("edit", &["patch"]),
    ("multiedit", &["patch"]),
    ("patch", FILE_CHANGES),
    ("apply_patch", FILE_CHANGES),
    ("grep", &["search_files"]),
    ("glob", &["search_files"]),
    ("list", &["search_files"]),
    ("webfetch", &["web_extract"]),
    ("websearch", &["web_search"]),
    ("task", &["delegate_task"]),
    ("subagent", &["delegate_task"]),
    ("todowrite", &["todo_list"]),
    ("todoread", &["todo_list"]),
    ("question", &["clarify"]),
    ("skill", &["skill_view", "skills_list"]),
];
const FILE_CHANGES: &[&str] = &["write_file", "patch"];

/// The rules of one name of OpenCode's, `None` for a name of no tool here. It has one permission
/// for every change of a file, so any of those names refused refuses them all; granted, each is
/// only itself.
fn opencode_rules(name: &str, allow: bool) -> Option<Vec<Rule>> {
    let known = OPENCODE.iter().find(|(known, _)| *known == name);
    let mut tools = match known {
        Some((_, tools)) => tools.to_vec(),
        None => vec![athena_name(name)?],
    };
    if !allow && known.is_some() && tools.iter().any(|tool| FILE_CHANGES.contains(tool)) {
        tools = FILE_CHANGES.to_vec();
    }
    Some(tools.into_iter().map(|tool| rule(tool, allow)).collect())
}

fn athena_name(name: &str) -> Option<&'static str> {
    athena_prompts::tools::tool_names().find(|tool| *tool == name)
}

fn rule(pattern: impl Into<String>, allow: bool) -> Rule {
    Rule {
        pattern: Pattern::Tool(pattern.into()),
        allow,
    }
}

/// A list of names: a YAML list of strings, or one comma-separated string.
fn name_list(value: &Value) -> Option<Vec<String>> {
    let split = |text: &str| {
        // A comma inside `Bash(git add, git commit)` is part of the entry.
        let (mut out, mut entry, mut depth) = (Vec::new(), String::new(), 0i32);
        for c in text.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth <= 0 => {
                    out.push(std::mem::take(&mut entry));
                    continue;
                }
                _ => {}
            }
            entry.push(c);
        }
        out.push(entry);
        out.iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
    };
    match value {
        Value::String(text) => Some(split(text.trim().trim_matches(['[', ']']))),
        Value::Sequence(items) => items
            .iter()
            .map(|item| item.as_str().map(|s| s.trim().to_string()))
            .collect::<Option<Vec<_>>>()
            .map(|list| list.into_iter().filter(|s| !s.is_empty()).collect()),
        _ => None,
    }
}

/// Claude Code's `mcp__server` (all its tools), `mcp__server__tool` and `mcp__*`.
fn claude_mcp(name: &str, allow: bool) -> Option<Vec<Rule>> {
    let rest = name.strip_prefix("mcp__")?;
    let mut rules = vec![rule(name, allow)];
    if !rest.contains("__") && !rest.ends_with('*') {
        rules.push(rule(format!("{name}__*"), allow));
    }
    Some(rules)
}

/// The rules of a `tools` list (`deny` false) or a `disallowedTools` list, and the names Athena
/// has no tool for.
fn list_rules(names: &[String], deny: bool, unknown: &mut Vec<String>) -> Vec<Rule> {
    let mut rules = Vec::new();
    for name in names {
        if name == "*" {
            rules.push(rule("*", !deny));
            continue;
        }
        // `Bash(git:*)` narrows the tool to some calls, which Athena cannot do: granted, it would
        // be all of them; refused, it is none.
        let base = name.split('(').next().unwrap_or_default().trim();
        if base != name && !deny {
            unknown.push(name.clone());
            continue;
        }
        if let Some(mcp) = claude_mcp(base, !deny) {
            rules.extend(mcp);
        } else if let Some(tools) = claude_tools(base) {
            rules.extend(tools.into_iter().map(|tool| rule(tool, !deny)));
        } else {
            unknown.push(name.clone());
        }
    }
    rules
}

/// The rules of OpenCode's `tools` map, in its order.
fn map_rules(map: &serde_yaml::Mapping, unknown: &mut Vec<String>) -> Option<Vec<Rule>> {
    let mut rules = Vec::new();
    for (key, value) in map {
        let (name, allow) = (key.as_str()?.trim(), value.as_bool()?);
        let wild = name.contains('*');
        match opencode_rules(name, allow) {
            _ if wild => {
                rules.push(rule(name, allow));
                if name != "*" {
                    // It is written for OpenCode's names (`bash*`), which are not Athena's.
                    let fits = OPENCODE.iter().filter(|(known, _)| glob(name, known));
                    rules.extend(fits.filter_map(|(known, _)| opencode_rules(known, allow)).flatten());
                    rules.push(Rule {
                        pattern: Pattern::Mcp(mcp_pattern(name)),
                        allow,
                    });
                }
            }
            Some(found) => rules.extend(found),
            // `server_tool`, an MCP tool of some server.
            None if name.contains('_') => rules.push(Rule {
                pattern: Pattern::Mcp(mcp_pattern(name)),
                allow,
            }),
            None => unknown.push(name.to_string()),
        }
    }
    Some(rules)
}

/// As the MCP client writes names (`athena_runtime::mcp`): anything else is `_`.
fn mcp_pattern(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '*') => c,
            _ => '_',
        })
        .collect()
}

/// The tool rules of a front matter; `Err`: it restricts tools in a way that cannot be read.
fn tool_rules(front: &serde_yaml::Mapping, unknown: &mut Vec<String>) -> Result<ToolRules, String> {
    let unreadable = |key: &str| format!("its `{key}` cannot be read");
    let mut rules = Vec::new();
    match front.get("tools") {
        None => {}
        // `tools:` with nothing after it is a list with nothing in it, not a field left out.
        Some(Value::Null) => rules.push(rule("*", false)),
        Some(Value::Mapping(map)) => {
            rules = map_rules(map, unknown).ok_or_else(|| unreadable("tools"))?;
        }
        Some(value) => {
            let names = name_list(value).ok_or_else(|| unreadable("tools"))?;
            // A list is the whole of what the agent has.
            if !names.iter().any(|name| name == "*") {
                rules.push(rule("*", false));
                rules.extend(list_rules(&names, false, unknown));
            }
        }
    }
    match front.get("disallowedTools") {
        None | Some(Value::Null) => {}
        Some(value) => {
            let names = name_list(value).ok_or_else(|| unreadable("disallowedTools"))?;
            rules.extend(list_rules(&names, true, unknown));
        }
    }
    Ok(ToolRules(rules))
}

/// The front matter keys that are used.
const USED: [&str; 8] = [
    "name",
    "description",
    "tools",
    "disallowedTools",
    "model",
    "mode",
    "disable",
    "disabled",
];

/// A file name or key shown in the app: one line, bounded.
fn shown(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_NAME_CHARS)
        .collect()
}

fn usable_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.starts_with('-')
        && !name.chars().any(|c| c.is_control() || "<>`\"".contains(c))
}

/// What one file's text says. `Ok(None)`: not an agent file (no front matter), or switched off.
/// `fallback`: its name where the folder's form names it by the file.
fn parse(text: &str, fallback: Option<&str>) -> Result<Option<AgentDef>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text
        .strip_prefix("---")
        .filter(|rest| rest.starts_with(['\n', '\r']))
    else {
        return Ok(None);
    };
    let (end, body) = crate::skills::find_frontmatter_end(rest)
        .ok_or("its front matter does not end with `---`")?;
    let front: Value = serde_yaml::from_str(&rest[..end])
        .map_err(|e| format!("its front matter is not valid YAML: {e}"))?;
    let front = match front {
        Value::Mapping(front) => front,
        Value::Null => Default::default(),
        _ => return Err("its front matter is not a list of fields".into()),
    };
    let text_of = |key: &str| {
        front
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    if ["disable", "disabled"]
        .iter()
        .any(|key| front.get(*key).and_then(Value::as_bool) == Some(true))
    {
        return Ok(None);
    }
    let name = text_of("name")
        .or(fallback)
        .ok_or("it has no `name`")?
        .to_string();
    if !usable_name(&name) {
        return Err(format!(
            "its name cannot be used (at most {MAX_NAME_CHARS} characters, no `<>\"` or backtick)"
        ));
    }
    let description: String = text_of("description")
        .ok_or("it has no `description`")?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_DESCRIPTION_CHARS)
        .collect();
    let prompt = rest[body..].trim().to_string();
    if prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(format!(
            "its text is longer than {MAX_PROMPT_CHARS} characters"
        ));
    }
    let mode = match text_of("mode").map(str::to_lowercase).as_deref() {
        Some("primary") => Mode::Primary,
        Some("subagent") => Mode::Subagent,
        _ => Mode::Both,
    };
    let model = text_of("model")
        .filter(|model| !model.eq_ignore_ascii_case("inherit"))
        .map(shown);
    let mut unknown = Vec::new();
    let tools = tool_rules(&front, &mut unknown)?;
    let mut unknown: Vec<String> = unknown.iter().map(|name| shown(name)).collect();
    unknown.dedup();
    unknown.truncate(MAX_NOTED);
    let ignored: Vec<String> = front
        .keys()
        .filter_map(Value::as_str)
        .filter(|key| !USED.contains(key))
        .map(shown)
        .take(MAX_NOTED)
        .collect();
    if let Some(threat) = athena_memory::threats::first_threat_message(
        &format!("{name}\n{description}\n{prompt}"),
        athena_memory::threats::Scope::All,
    ) {
        return Err(threat);
    }
    Ok(Some(AgentDef {
        name,
        description,
        prompt,
        mode,
        model,
        tools,
        unknown_tools: unknown,
        ignored,
        path: PathBuf::new(),
        project: false,
    }))
}

/// Whether a file of a folder is named after its path when it has no `name` (every folder but
/// Claude Code's, where a file without one is documentation).
fn names_by_path(folder: &Path) -> bool {
    !folder
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name.eq_ignore_ascii_case(".claude"))
}

/// The `.md` files of a folder, sorted, links left alone.
fn files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, entries_left: &mut usize) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        let mut found: Vec<(PathBuf, std::fs::FileType)> = read
            .take(*entries_left)
            .flatten()
            .filter_map(|e| Some((e.path(), e.file_type().ok()?)))
            .collect();
        *entries_left = entries_left.saturating_sub(found.len().max(1));
        found.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, kind) in found {
            if out.len() >= MAX_FILES {
                return;
            }
            // A link (or junction) is neither: its own type is what counts.
            if kind.is_file() {
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    out.push(path);
                }
            } else if kind.is_dir() && depth < MAX_DEPTH && *entries_left > 0 {
                walk(&path, depth + 1, out, entries_left);
            }
        }
    }
    let (mut out, mut entries_left) = (Vec::new(), MAX_ENTRIES);
    walk(root, 0, &mut out, &mut entries_left);
    out
}

/// Reads one folder (which may itself be a link: the user chose it). `project`: it is a
/// project's.
pub fn inspect(root: &Path, project: bool) -> Inspected {
    let mut found = Inspected::default();
    let by_path = names_by_path(root);
    for path in files(root) {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let shown_as = relative.to_string_lossy().replace('\\', "/");
        let fallback = by_path.then(|| {
            relative
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/")
        });
        let read = std::fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())
            .and_then(|meta| {
                if !meta.is_file() {
                    return Err("it is not a plain file".to_string());
                }
                if meta.len() > MAX_FILE_BYTES {
                    return Err("it is too big".to_string());
                }
                std::fs::read_to_string(&path).map_err(|e| e.to_string())
            })
            .and_then(|text| parse(&text, fallback.as_deref()));
        match read {
            Ok(None) => {}
            Ok(Some(mut agent)) => {
                if found.agents.iter().any(|a| a.name == agent.name) {
                    found.left_out.push(LeftOut {
                        file: shown(&shown_as),
                        why: "another file here has the same name".into(),
                    });
                    continue;
                }
                agent.path = path.clone();
                agent.project = project;
                found.agents.push(agent);
            }
            Err(why) => {
                tracing::warn!("agent {} not offered: {why}", path.display());
                found.left_out.push(LeftOut {
                    file: shown(&shown_as),
                    why: why
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(160)
                        .collect(),
                });
            }
        }
    }
    found
}

/// Where agents are looked for, as Settings keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentsConfig {
    /// "Use agents from other folders".
    pub enabled: bool,
    /// The home folder ([`user_home`]); `None`: its folders are not looked for.
    pub home: Option<PathBuf>,
    /// Folders the user added.
    pub added: Vec<PathBuf>,
    /// Home and added folders switched off ([`folder_key`]).
    pub off: BTreeSet<String>,
    /// Project folders switched on ([`folder_key`]).
    pub project_on: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderKind {
    Home,
    Added,
    Project,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFolder {
    pub path: PathBuf,
    pub kind: FolderKind,
    pub on: bool,
    /// It is a folder of the thread's project (also one the user added): its text is the
    /// repository's.
    pub theirs: bool,
}

/// The project a working folder belongs to for its agent folders: its repository, else the folder
/// itself (never the home folder or a drive, which are not projects).
pub fn project_root(cwd: &Path) -> Option<PathBuf> {
    crate::project_skills::find_root(cwd).or_else(|| {
        let real = canonical(cwd)?;
        real.parent()?;
        let home = dirs::home_dir().and_then(|h| canonical(&h));
        (!home.is_some_and(|home| folder_key(&home) == folder_key(&real))).then_some(real)
    })
}

/// The agent folders of a thread in `cwd` (`None`: of no folder), in the order they win a name:
/// the project's that are there, the added ones (there or not), the home folder's that are there.
/// A project's folder the user also added is an added one: on, in its own project too.
pub fn folders(config: &AgentsConfig, cwd: Option<&Path>) -> Vec<AgentFolder> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let added: BTreeSet<String> = config.added.iter().map(|path| folder_key(path)).collect();
    let mut add = |path: PathBuf, kind: FolderKind| {
        let key = folder_key(&path);
        if !seen.insert(key.clone()) {
            return;
        }
        let theirs = kind == FolderKind::Project;
        let kind = match added.contains(&key) {
            true => FolderKind::Added,
            false => kind,
        };
        let on = match kind {
            FolderKind::Project => config.project_on.contains(&key),
            _ => !config.off.contains(&key),
        };
        out.push(AgentFolder {
            path,
            kind,
            on,
            theirs,
        });
    };
    if let Some(root) = cwd.and_then(project_root) {
        for relative in PROJECT_FOLDERS {
            let path = well_known_path(&root, relative);
            // A repository's folder that leads elsewhere (a junction) is not its own.
            let inside = canonical(&path).is_some_and(|real| {
                real.is_dir() && canonical(&root).is_some_and(|r| within(&real, &r))
            });
            if inside {
                add(path, FolderKind::Project);
            }
        }
    }
    for path in &config.added {
        add(path.clone(), FolderKind::Added);
    }
    if let Some(home) = &config.home {
        for relative in HOME_FOLDERS {
            let path = well_known_path(home, relative);
            if path.is_dir() {
                add(path, FolderKind::Home);
            }
        }
    }
    out
}

/// The agents a thread in `cwd` may use: of the folders that are on, one per name.
pub fn catalog(config: &AgentsConfig, cwd: Option<&Path>) -> Vec<AgentDef> {
    if !config.enabled {
        return Vec::new();
    }
    let mut agents: Vec<AgentDef> = Vec::new();
    for folder in folders(config, cwd).into_iter().filter(|f| f.on) {
        for agent in inspect(&folder.path, folder.theirs).agents {
            if !agents.iter().any(|a| a.name == agent.name) {
                agents.push(agent);
            }
        }
    }
    agents.sort_by_key(|a| a.name.to_lowercase());
    agents
}

#[cfg(test)]
mod tests;
