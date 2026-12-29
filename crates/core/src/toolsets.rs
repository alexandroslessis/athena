//! Settings ▸ Tools: the agent's tools in the toolsets, each switchable. A toolset switched
//! off is kept in `desktop-config.json` (`disabled_toolsets`) and its tools are neither offered to the model
//! nor run, from the next turn on (subagents included).
//!
//! This keeps the disabled toolsets, not the enabled ones.

use serde_json::Value;

/// The config key the switched-off toolsets are kept under.
pub const CONFIG_KEY: &str = "disabled_toolsets";

/// `(name, label, description, tools)`: the toolsets that this runtime has tools for.
pub const TOOLSETS: [(&str, &str, &str, &[&str]); 10] = [
    (
        "web",
        "Web Search & Scraping",
        "Search the web and read pages",
        &["web_search", "web_extract"],
    ),
    (
        "terminal",
        "Terminal & Processes",
        "Run commands and scripts, and watch the ones that keep running",
        &["terminal", "run_script", "process_manage"],
    ),
    (
        "file",
        "File Operations",
        "Read, write, change and search files",
        &["read_file", "write_file", "patch", "search_files"],
    ),
    (
        "vision",
        "Vision / Image Analysis",
        "Look at pictures",
        &["vision_analyze"],
    ),
    (
        "skills",
        "Skills",
        "Read skills, and write and change them",
        &["skills_list", "skill_view", "skill_manage"],
    ),
    (
        "todo",
        "Task Planning",
        "Keep a list of the steps of a task",
        &["todo_list"],
    ),
    (
        "memory",
        "Memory",
        "Remember facts from one thread to the next",
        &["memory"],
    ),
    (
        "session_search",
        "Session Search",
        "Search past conversations",
        &["session_search"],
    ),
    (
        "clarify",
        "Clarifying Questions",
        "Ask you a question while it works",
        &["clarify"],
    ),
    (
        "delegation",
        "Task Delegation",
        "Hand parts of a task to subagents",
        &["delegate_task"],
    ),
];

/// The switched-off toolsets in `config` (`disabled_toolsets`).
pub fn disabled_toolsets(config: &Value) -> Vec<String> {
    config
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The tools of the switched-off toolsets.
pub fn disabled_tools(disabled_toolsets: &[String]) -> Vec<String> {
    TOOLSETS
        .iter()
        .filter(|(name, ..)| disabled_toolsets.iter().any(|d| d == name))
        .flat_map(|(_, _, _, tools)| tools.iter().map(|t| t.to_string()))
        .collect()
}

/// One toolset and whether it is on (`ToolsetInfo`, without the page's field names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolset {
    pub name: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub tools: &'static [&'static str],
    pub enabled: bool,
}

/// Every toolset with its switch, given the switched-off ones.
pub fn list(disabled_toolsets: &[String]) -> Vec<Toolset> {
    TOOLSETS
        .iter()
        .map(|(name, label, description, tools)| Toolset {
            name,
            label,
            description,
            tools,
            enabled: !disabled_toolsets.iter().any(|d| d == name),
        })
        .collect()
}

/// The switched-off toolsets after switching `name`; `None` for a toolset this app doesn't have.
pub fn switch(disabled_toolsets: &[String], name: &str, enabled: bool) -> Option<Vec<String>> {
    if !TOOLSETS.iter().any(|(known, ..)| *known == name) {
        return None;
    }
    let mut next: Vec<String> = disabled_toolsets
        .iter()
        .filter(|d| *d != name)
        .cloned()
        .collect();
    if !enabled {
        next.push(name.to_string());
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_belongs_to_one_toolset() {
        let mut seen: Vec<&str> = TOOLSETS
            .iter()
            .flat_map(|(_, _, _, tools)| tools.iter().copied())
            .collect();
        let total = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), total, "a tool in two toolsets");
        let mut runtime: Vec<&str> = athena_tools::SessionTools::tool_names();
        runtime.sort_unstable();
        assert_eq!(seen, runtime, "the runtime's tools and the toolsets differ");
    }

    #[test]
    fn switching_off_and_on() {
        let off = switch(&[], "terminal", false).unwrap();
        assert_eq!(off, ["terminal"]);
        assert_eq!(
            disabled_tools(&off),
            ["terminal", "run_script", "process_manage"]
        );
        assert!(!list(&off)[1].enabled);
        assert!(list(&off)[0].enabled);
        assert!(switch(&off, "terminal", true).unwrap().is_empty());
        assert!(
            switch(&off, "browser", false).is_none(),
            "not a toolset here"
        );
        assert_eq!(
            disabled_toolsets(&serde_json::json!(["web", 3, "file"])),
            ["web", "file"]
        );
        assert_eq!(disabled_toolsets(&Value::Null), Vec::<String>::new());
    }
}
