//! A thread's agent and a subagent's (CP11.26): the definitions come from
//! `athena_tools::agent_files`, this is what the runtime does with one.
//!
//! **A thread's agent** is chosen before the first message. What was read then is kept with the
//! thread (`<data>/thread-agents/<session>.json`), because the system prompt that holds its text is
//! frozen (ground rule 6): a file changed or deleted later changes nothing for that thread. A
//! record that is there but cannot be read fails the turn, rather than giving the thread every tool.
//!
//! **It only narrows** ([`ToolGate`]): every call of the thread and of its subagents passes the
//! tools the user switched off, the thread agent's rules and the subagent's own, whatever a list or
//! a `tool_search` offered. The permission mode and the path rules are not the agent's to say.
//!
//! **Subagents' agents are listed** in `delegate_task`'s description as the thread started
//! (`subagents/<session>/agents.txt`), like the models; a file is read when a subagent starts.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use athena_tools::agent_files::AgentDef;

/// Where `delegate_task`'s description says which agents there are, before its last sentence.
const POINTER: &str = "Details: skill_view";
/// How many agents the description names, and a refusal.
const LISTED: usize = 20;
/// How much of an agent's description it says.
const LINE_CHARS: usize = 100;

/// The tools a turn may not use: the ones the user switched off (Settings ▸ Tools) and, with an
/// agent, the ones its file leaves out. It only ever takes tools away.
#[derive(Clone, Debug, Default)]
pub struct ToolGate {
    off: Arc<HashSet<String>>,
    /// The thread's agent and, for a subagent, its own: a tool must pass each.
    agents: Vec<Arc<AgentDef>>,
}

impl ToolGate {
    pub fn new(off: Arc<HashSet<String>>) -> Self {
        Self {
            off,
            agents: Vec::new(),
        }
    }

    /// Also within `agent`'s rules.
    pub fn within(mut self, agent: Option<Arc<AgentDef>>) -> Self {
        self.agents.extend(agent);
        self
    }

    /// Whether `tool` may not be used.
    pub fn contains(&self, tool: &str) -> bool {
        self.off.contains(tool) || self.agents.iter().any(|agent| !agent.tools.allows(tool))
    }

    /// Whether the user switched `tool` off (and not an agent's file).
    pub fn switched_off(&self, tool: &str) -> bool {
        self.off.contains(tool)
    }

    /// What a call to a tool that may not be used reads.
    pub fn refusal(&self, tool: &str) -> String {
        match self.agents.iter().find(|agent| !agent.tools.allows(tool)) {
            Some(agent) if !self.off.contains(tool) => format!(
                "{tool} is not one of the tools of the agent \"{}\"; do without it.",
                agent.name
            ),
            _ => format!("{tool} is turned off by the user (Settings ▸ Tools); do without it."),
        }
    }
}

fn file(data_dir: &Path, session: &str) -> PathBuf {
    let safe: String = session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    data_dir.join("thread-agents").join(format!("{safe}.json"))
}

/// Keeps the thread's agent. Blocking.
pub fn save(data_dir: &Path, session: &str, agent: &AgentDef) -> Result<()> {
    let path = file(data_dir, session);
    std::fs::create_dir_all(path.parent().context("no folder for the agent")?)?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, serde_json::to_vec(agent)?)?;
    std::fs::rename(&temp, &path)?;
    Ok(())
}

/// The thread's agent, `None` without one; `Err`: it has one that cannot be read. Blocking.
pub fn load(data_dir: &Path, session: &str) -> Result<Option<Arc<AgentDef>>> {
    let path = file(data_dir, session);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).context("the agent of this thread cannot be read");
        }
    };
    let agent: AgentDef = serde_json::from_slice(&bytes).with_context(|| {
        format!(
            "the agent of this thread cannot be read (the file {} is damaged)",
            path.display()
        )
    })?;
    Ok(Some(Arc::new(agent)))
}

/// Blocking.
pub fn forget(data_dir: &Path, session: &str) {
    let _ = std::fs::remove_file(file(data_dir, session));
}

/// The part of the system prompt that holds the agent's text; `None` when it has none.
pub fn prompt_section(agent: &AgentDef) -> Option<String> {
    let text = agent.prompt.trim();
    (!text.is_empty()).then(|| {
        format!(
            "# Agent: {}\n\nYou work as this agent. Follow its instructions below, within the tools you are given.\n\n{text}",
            agent.name
        )
    })
}

/// The agents a `delegate_task` task may name, as its description says them; empty without any.
pub fn listed_text(agents: &[AgentDef]) -> String {
    let mut lines: Vec<String> = agents
        .iter()
        .take(LISTED)
        .map(|agent| {
            let mut said: String = agent.description.chars().take(LINE_CHARS).collect();
            if said.len() < agent.description.len() {
                said.push('…');
            }
            format!("{} ({})", agent.name, said.trim_end_matches('.'))
        })
        .collect();
    if agents.len() > LISTED {
        lines.push(format!("and {} more", agents.len() - LISTED));
    }
    lines.join("; ")
}

/// The names for a refusal.
pub fn names_text(names: &[&str]) -> String {
    let mut shown = names[..names.len().min(LISTED)].to_vec();
    if names.len() > LISTED {
        shown.push("…");
    }
    shown.join(", ")
}

/// `delegate_task`'s description with the agents a task may name.
pub fn describe(description: &str, listed: &str) -> String {
    if listed.is_empty() {
        return description.to_string();
    }
    let list = format!("Agents (`agent`): {listed}. ");
    match description.rfind(POINTER) {
        Some(at) => format!("{}{list}{}", &description[..at], &description[at..]),
        None => format!("{description} {}", list.trim_end()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_tools::agent_files::{Mode, Pattern, Rule, ToolRules};

    fn agent(name: &str, refused: &[&str]) -> AgentDef {
        AgentDef {
            name: name.into(),
            description: format!("Does {name}."),
            prompt: "Work.".into(),
            mode: Mode::Both,
            model: None,
            tools: ToolRules(
                refused
                    .iter()
                    .map(|tool| Rule {
                        pattern: Pattern::Tool(tool.to_string()),
                        allow: false,
                    })
                    .collect(),
            ),
            unknown_tools: Vec::new(),
            ignored: Vec::new(),
            path: PathBuf::from("made-up.md"),
            project: false,
        }
    }

    #[test]
    fn the_gate_takes_what_any_of_them_takes_and_says_who() {
        let gate = ToolGate::new(Arc::new(HashSet::from(["terminal".to_string()])))
            .within(Some(Arc::new(agent("a", &["patch"]))))
            .within(Some(Arc::new(agent("b", &["memory", "terminal"]))))
            .within(None);
        for refused in ["terminal", "patch", "memory"] {
            assert!(gate.contains(refused), "{refused}");
        }
        assert!(!gate.contains("read_file"));
        assert!(gate.refusal("terminal").contains("turned off by the user"));
        assert!(gate.refusal("patch").contains("agent \"a\""));
        assert!(gate.refusal("memory").contains("agent \"b\""));
    }

    #[test]
    fn a_record_is_kept_and_forgotten_and_a_damaged_one_is_an_error() {
        let dir = athena_testdir::tempdir().unwrap();
        assert!(load(dir.path(), "ses_1").unwrap().is_none());
        save(dir.path(), "ses_1", &agent("a", &["patch"])).unwrap();
        assert_eq!(
            *load(dir.path(), "ses_1").unwrap().unwrap(),
            agent("a", &["patch"])
        );
        save(dir.path(), "ses_2", &agent("a", &[])).unwrap();
        forget(dir.path(), "ses_1");
        assert!(load(dir.path(), "ses_1").unwrap().is_none());
        assert!(load(dir.path(), "ses_2").unwrap().is_some());
        std::fs::write(file(dir.path(), "ses_2"), b"{").unwrap();
        assert!(load(dir.path(), "ses_2").is_err());
    }

    #[test]
    fn the_description_lists_agents_before_its_pointer() {
        let long = AgentDef {
            description: "x".repeat(300),
            ..agent("long", &[])
        };
        let listed = listed_text(&[agent("a", &[]), long]);
        assert!(listed.starts_with("a (Does a); long (xxx"), "{listed}");
        assert!(listed.len() < 250, "{listed}");
        assert_eq!(
            describe("Spawn. Details: skill_view athena-tools-guide", "a (A)"),
            "Spawn. Agents (`agent`): a (A). Details: skill_view athena-tools-guide"
        );
        assert_eq!(describe("Spawn.", ""), "Spawn.");
        let many: Vec<AgentDef> = (0..LISTED + 2)
            .map(|n| agent(&format!("a{n}"), &[]))
            .collect();
        assert!(listed_text(&many).ends_with("; and 2 more"));
        let names: Vec<&str> = many.iter().map(|a| a.name.as_str()).collect();
        assert!(names_text(&names).ends_with("a19, …"));
    }

    #[test]
    fn an_agent_without_text_adds_nothing_to_the_prompt() {
        assert!(
            prompt_section(&agent("a", &[]))
                .unwrap()
                .starts_with("# Agent: a\n\n")
        );
        let empty = AgentDef {
            prompt: "  ".into(),
            ..agent("a", &[])
        };
        assert_eq!(prompt_section(&empty), None);
    }
}
