//! Fake memory, skills, staged writes and review results for the fixture settings: the gallery,
//! the snapshots and the screen tests. Changes are applied to the data (with the core's threat
//! scan and the character limits for memory, so a refusal looks like the real one), so a re-read
//! shows them. All of it is made up.

use std::collections::HashMap;

use athena_core::memory::in_words;
use athena_memory::threats::{Scope, first_threat_message};
use athena_memory::{Target, Tier, TierEntry};

use super::super::api::{Done, Op};
use super::data::{
    AgentFolderRow, AgentMode, AgentRow, AgentsPage, Archived, CoreStore, Curation, EntryRef, HistoryRow, Item, Learned, LearnedSkill, Overview,
    ProjectStore, Queue, SkillDetail, SkillFolder, SkillInfo, SkillRow, SkillsData, Staged,
    Waiting,
};

/// Two hours before the fixtures' now ([`crate::model::fixture::NOW_MS`]).
const THEN_MS: i64 = crate::model::fixture::NOW_MS - 2 * 3_600_000;

/// The skill folder the fixture's shared skill comes from.
const SHARED: &str = r"D:\team\skills";

fn folder(path: &str, label: &str, well_known: bool, on: bool, skills: usize) -> SkillFolder {
    SkillFolder {
        path: path.into(),
        label: label.into(),
        well_known,
        on,
        found: true,
        skills,
        hidden: 0,
        left_out: Vec::new(),
    }
}

fn agent_folder(path: &str, label: &str, agents: usize) -> AgentFolderRow {
    AgentFolderRow {
        path: path.into(),
        label: label.into(),
        added: false,
        project: false,
        on: true,
        found: true,
        agents,
        hidden: 0,
        left_out: Vec::new(),
    }
}

/// Made-up agent folders and agents (Settings ▸ Agents).
fn sample_agents() -> AgentsPage {
    let mut project = agent_folder(
        r"C:\work\app\.claude\agents",
        r"C:\work\app\.claude\agents",
        2,
    );
    project.project = true;
    project.on = false;
    let mut team = agent_folder(r"D:\team\agents", r"D:\team\agents", 1);
    team.added = true;
    team.left_out = vec![("notes.md".into(), "no description".into())];
    let claude = agent_folder(r"C:\Users\sample\.claude\agents", r"~\.claude\agents", 1);
    let opencode = agent_folder(
        r"C:\Users\sample\.config\opencode\agents",
        r"~\.config\opencode\agents",
        1,
    );
    let agent = |name: &str, folder: &str, description: &str| AgentRow {
        name: name.into(),
        description: description.into(),
        folder: folder.into(),
        mode: AgentMode::Both,
        model: None,
        tools: None,
        unknown_tools: Vec::new(),
        ignored: Vec::new(),
    };
    let mut reviewer = agent(
        "code-reviewer",
        r"~\.claude\agents",
        "Reviews a change for bugs, style and missing tests. Use it after writing code.",
    );
    reviewer.model = Some(("sonnet".into(), false));
    reviewer.tools = Some("Only read_file, search_files, vision_analyze".into());
    reviewer.ignored = vec!["permissionMode".into()];
    let mut orchestrator = agent(
        "orchestrator",
        r"D:\team\agents",
        "Splits a task into parts, hands each to a subagent and checks what comes back before it answers.",
    );
    orchestrator.mode = AgentMode::Primary;
    let mut writer = agent(
        "docs-writer",
        r"~\.config\opencode\agents",
        "Writes and updates the documentation after a change, in the voice of the pages that are there, and never invents a feature it has not seen in the code.",
    );
    writer.mode = AgentMode::Subagent;
    writer.model = Some(("fixture-model".into(), true));
    writer.tools = Some("All but terminal, process_manage, run_script".into());
    writer.unknown_tools = vec!["lsp_diagnostics".into()];
    writer.ignored = vec!["temperature".into(), "permission".into()];
    AgentsPage {
        on: true,
        folders: vec![project, team, claude, opencode],
        agents: vec![reviewer, orchestrator, writer],
    }
}

/// The fake data of the pages.
#[derive(Clone, Debug)]
pub struct FixtureAthena {
    pub memory: Overview,
    pub skills: SkillsData,
    /// Settings ▸ Agents, with the switch on.
    pub agents: AgentsPage,
    /// SKILL.md by name.
    pub contents: HashMap<String, String>,
    /// Files by `name/relative`.
    pub files: HashMap<String, String>,
    pub staged: Vec<Staged>,
    pub learned: Learned,
}

fn core(target: Target, limit: usize, entries: &[&str]) -> CoreStore {
    CoreStore {
        target,
        enabled: true,
        used: athena_core::memory::used_chars(entries.iter().copied()),
        limit,
        entries: entries.iter().map(|e| e.to_string()).collect(),
        readable: true,
    }
}

fn entry(target: Target, text: &str, tags: &[&str], note: bool) -> TierEntry {
    TierEntry {
        target,
        text: text.into(),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        links: Vec::new(),
        has_note: note,
    }
}

fn skill(
    name: &str,
    category: &str,
    description: &str,
    provenance: &'static str,
    curation: Curation,
) -> SkillRow {
    SkillRow {
        info: SkillInfo {
            name: name.into(),
            description: description.into(),
            category: category.into(),
            enabled: true,
            usage: curation.uses + curation.views,
            provenance,
            folder: (provenance == "external").then(|| SHARED.to_string()),
        },
        curation,
    }
}

fn staged(
    queue: Queue,
    id: &str,
    kind: &'static str,
    summary: &str,
    diff: &str,
    thread: Option<&str>,
) -> Staged {
    Staged {
        waiting: Waiting {
            queue,
            item: Item {
                id: id.into(),
                kind,
                summary: summary.into(),
                diff: diff.into(),
                reason: "this turn read a web page".into(),
                session_id: if thread.is_some() { "t1".into() } else { String::new() },
                sources: vec!["https://docs.fixture.example/release".into()],
                created: THEN_MS,
                status: "pending",
                error: None,
                // The titles end with the skill's name.
                skill: match kind {
                    "skill" => summary.rsplit(' ').next().unwrap_or_default().into(),
                    _ => String::new(),
                },
                project: String::new(),
                updated: false,
                adapted: false,
                already: false,
                can_adapt: false,
            },
        },
        thread: thread.map(str::to_string),
    }
}

/// Why the fixture's change in conflict no longer fits.
pub const CONFLICT: &str = "In 'release-checklist/SKILL.md', the text this change replaces is no longer there.";

fn release_patch(id: &str, line: u32, old: &str, new: &str) -> Staged {
    let diff = format!(
        "--- a/release-checklist/SKILL.md\n+++ b/release-checklist/SKILL.md\n@@ -{line},3 +{line},3 @@\n Run the steps **in order**.\n \n-{old}\n+{new}\n"
    );
    staged(
        Queue::Staging,
        id,
        "skill",
        "Change to the skill release-checklist",
        &diff,
        Some("Port the config loader"),
    )
}

/// Three waiting changes of one skill: one as it was staged, one in conflict, and one whose diff
/// was made again on the current text.
pub fn one_skill_three_changes() -> Vec<Staged> {
    let first = release_patch("2a1b2c3d4e5f", 8, "1. Tag the commit.", "1. Tag the commit on main.");
    let mut conflict = release_patch(
        "3a1b2c3d4e5f",
        8,
        "2. Build it.",
        "2. Build the installer twice and compare.",
    );
    conflict.waiting.item.status = "stale";
    conflict.waiting.item.error = Some(CONFLICT.into());
    conflict.waiting.item.can_adapt = true;
    let mut updated = release_patch(
        "4a1b2c3d4e5f",
        16,
        "See the notes.",
        "See the notes, then tell the team.",
    );
    updated.waiting.item.updated = true;
    vec![first, conflict, updated]
}

fn with_sources(mut staged: Staged, sources: &[&str]) -> Staged {
    staged.waiting.item.sources = sources.iter().map(|s| s.to_string()).collect();
    staged
}

const RELEASE_SKILL: &str = "---\nname: release-checklist\ndescription: Use when cutting a release. Tags, builds and checks the installer.\n---\n\n# Release checklist\n\nRun the steps **in order**.\n\n1. Tag the commit.\n2. Build the installer.\n\n```powershell\ncargo build --release\n```\n\nSee [the notes](https://docs.fixture.example/release).\n";

const SKILL_DIFF: &str = "# new skill devops/deploy-preview\n--- /dev/null\n+++ b/deploy-preview/SKILL.md\n@@ -0,0 +1,6 @@\n+---\n+name: deploy-preview\n+description: Use when publishing a preview build of the site for review before it is merged into the main branch.\n+---\n+# Deploy preview\n+Run `make preview` and post the link.\n";

impl FixtureAthena {
    pub fn sample() -> Self {
        let managed = Curation {
            managed: true,
            uses: 4,
            views: 6,
            last_activity: Some("2027-01-12T09:30:00Z".into()),
            clean_rate: Some(0.75),
            ..Curation::default()
        };
        let skills = SkillsData {
            skills: vec![
                skill(
                    "release-checklist",
                    "devops",
                    "Use when cutting a release. Tags, builds and checks the installer.",
                    "agent",
                    managed.clone(),
                ),
                skill(
                    "flaky-test-triage",
                    "devops",
                    "Use when a test fails only sometimes: rerun it, bisect it, quarantine it.",
                    "agent",
                    Curation {
                        state: "stale",
                        pinned: true,
                        ..managed
                    },
                ),
                skill(
                    "code-review",
                    "software-development",
                    "Review a diff for correctness, naming and tests.",
                    "bundled",
                    Curation::default(),
                ),
                skill(
                    "team-style",
                    "writing",
                    "The team's writing rules, from a shared folder.",
                    "external",
                    Curation::default(),
                ),
            ],
            archived: vec![Archived {
                name: "old-ci-notes".into(),
                archived_at: Some("2027-01-02T10:00:00Z".into()),
            }],
            folders: vec![
                folder(SHARED, SHARED, false, true, 1),
                SkillFolder {
                    hidden: 2,
                    left_out: vec!["ops/deploy-prod".into()],
                    ..folder(r"C:\Users\fixture\.claude\skills", r"~\.claude\skills", true, true, 12)
                },
                folder(r"C:\Users\fixture\.codex\skills", r"~\.codex\skills", true, false, 3),
            ],
        };
        let memory = Overview {
            core: vec![
                core(
                    Target::Memory,
                    2200,
                    &[
                        "The app builds with cargo; use CARGO_TARGET_DIR=target/claude.",
                        "Tests make folders with athena_testdir.\nSweep them with the clean script.",
                    ],
                ),
                core(Target::User, 1375, &["Prefers short answers with file paths."]),
            ],
            projects: vec![ProjectStore {
                scope: "project:c:/users/fixture/repos/engine".into(),
                used: 43,
                limit: 1500,
                entries: vec![entry(
                    Target::Memory,
                    "Run the engine tests with `just test-engine`.",
                    &["testing"],
                    false,
                )],
            }],
            archive: vec![entry(
                Target::Memory,
                "The old installer script needed an elevated shell.",
                &["installer"],
                true,
            )],
            problem: None,
            blocked: Default::default(),
        };
        let contents = skills
            .skills
            .iter()
            .map(|s| {
                let text = if s.info.name == "release-checklist" {
                    RELEASE_SKILL.to_string()
                } else {
                    format!(
                        "---\nname: {0}\ndescription: {1}\n---\n\n# {0}\n\nSteps.\n",
                        s.info.name, s.info.description
                    )
                };
                (s.info.name.clone(), text)
            })
            .collect();
        let files = HashMap::from([(
            "release-checklist/references/signing.md".to_string(),
            "# Signing\n\nThe installer is not signed yet.\n".to_string(),
        )]);
        Self {
            memory,
            agents: sample_agents(),
            skills,
            contents,
            files,
            staged: vec![
                staged(
                    Queue::Staging,
                    "0a1b2c3d4e5f",
                    "memory",
                    "Two changes to memory",
                    "# MEMORY.md\n+ Releases are tagged from the main branch only.\n- The installer needs an elevated shell.\n",
                    Some("Port the config loader"),
                ),
                with_sources(
                    staged(
                        Queue::Staging,
                        "1a1b2c3d4e5f",
                        "skill",
                        "New skill deploy-preview",
                        SKILL_DIFF,
                        Some("Why does the build fail on the release branch after the merge?"),
                    ),
                    &[
                        r"a file outside the working folder (C:\Users\fixture\notes\release\2027\checklist-old.md)",
                        "results from MCP server notes",
                        "a web page",
                        r"a file outside the working folder (C:\Users\fixture\projects\other\deploy.ps1)",
                        "web search results",
                        r"a file outside the working folder (C:\Users\fixture\Downloads\preview-server-settings.toml)",
                        "https://docs.fixture.example/release",
                    ],
                ),
            ],
            learned: Learned {
                skills: vec![
                    LearnedSkill {
                        name: "release-checklist".into(),
                        category: "devops".into(),
                        uses: 4,
                        state: "active".into(),
                        created_by: Some("agent".into()),
                    },
                    LearnedSkill {
                        name: "flaky-test-triage".into(),
                        category: "devops".into(),
                        uses: 1,
                        state: "stale".into(),
                        created_by: Some("learn".into()),
                    },
                ],
                memory_entries: 3,
                history: vec![
                    HistoryRow {
                        id: "3f2a9c1".into(),
                        when: "2 days ago".into(),
                        message: "agent: patch release-checklist".into(),
                    },
                    HistoryRow {
                        id: "9b01d44".into(),
                        when: "5 days ago".into(),
                        message: "agent: create flaky-test-triage".into(),
                    },
                ],
            },
        }
    }

    fn row(&mut self, name: &str) -> Result<&mut SkillRow, String> {
        self.skills
            .skills
            .iter_mut()
            .find(|s| s.info.name == name)
            .ok_or_else(|| format!("Skill '{name}' not found."))
    }

    pub fn detail(&self, name: &str) -> Result<SkillDetail, String> {
        let row = self
            .skills
            .skills
            .iter()
            .find(|s| s.info.name == name)
            .ok_or_else(|| format!("Skill '{name}' not found."))?;
        let prefix = format!("{name}/");
        let mut files: Vec<String> = self
            .files
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix).map(str::to_string))
            .collect();
        files.sort();
        Ok(SkillDetail {
            info: row.info.clone(),
            curation: row.curation.clone(),
            content: self.contents.get(name).cloned().unwrap_or_default(),
            path: format!(
                r"C:\Users\fixture\AppData\Roaming\athena\skills\{}\{name}\SKILL.md",
                row.info.category
            ),
            files,
        })
    }

    /// The entry list `at` is in.
    fn rewrite(&mut self, at: &EntryRef, new: Option<&str>) -> Result<(), String> {
        const STALE: &str = "This entry changed or was removed since it was read, so nothing was written. The list has been read again.";
        if let Some(new) = new {
            if new.trim().is_empty() {
                return Err("An entry cannot be empty. Delete it instead.".into());
            }
            if let Some(threat) = first_threat_message(new, Scope::Strict) {
                return Err(in_words(&threat));
            }
        }
        if at.tier == Tier::Core {
            let store = self
                .memory
                .core
                .iter_mut()
                .find(|s| s.target == at.target)
                .ok_or(STALE)?;
            let index = store.entries.iter().position(|e| *e == at.text).ok_or(STALE)?;
            let mut next = store.entries.clone();
            match new {
                Some(new) => next[index] = new.trim().to_string(),
                None => {
                    next.remove(index);
                }
            }
            let used = athena_core::memory::used_chars(next.iter().map(String::as_str));
            if new.is_some() && used > store.limit {
                return Err(format!(
                    "Replacement would put memory at {used}/{} chars. Shorten the new content.",
                    store.limit
                ));
            }
            store.used = used;
            store.entries = next;
            return Ok(());
        }
        let entries = match at.tier {
            Tier::Project => {
                &mut self
                    .memory
                    .projects
                    .iter_mut()
                    .find(|p| Some(&p.scope) == at.scope.as_ref())
                    .ok_or(STALE)?
                    .entries
            }
            _ => &mut self.memory.archive,
        };
        let index = entries.iter().position(|e| e.text == at.text).ok_or(STALE)?;
        match new {
            Some(new) => entries[index].text = new.trim().to_string(),
            None => {
                entries.remove(index);
            }
        }
        Ok(())
    }

    pub fn apply(&mut self, op: &Op) -> Result<Done, String> {
        match op {
            Op::MemoryRewrite { at, text } => {
                self.rewrite(at, Some(text))?;
                return Ok(Done::say(super::backend::MEMORY_APPLIES));
            }
            Op::MemoryDelete(at) => {
                self.rewrite(at, None)?;
                return Ok(Done::say("Deleted. Threads started from now on do not see it."));
            }
            Op::SkillEnabled { name, enabled } => self.row(name)?.info.enabled = *enabled,
            Op::SkillFolderAdd(path) => {
                if self.skills.folders.iter().any(|f| f.path == *path) {
                    return Err("That folder is already in the list.".into());
                }
                let label = path.display().to_string();
                let at = self.skills.folders.iter().filter(|f| !f.well_known).count();
                self.skills.folders.insert(at, folder(&label, &label, false, true, 0));
                return Ok(Done::say(super::backend::FOLDERS_APPLY));
            }
            Op::SkillFolderRemove(path) => {
                self.skills.folders.retain(|f| f.path != *path);
                return Ok(Done::say(super::backend::FOLDERS_APPLY));
            }
            Op::SkillFolderEnabled { path, on } => {
                let found = self.skills.folders.iter_mut().find(|f| f.path == *path);
                found.ok_or("That is not one of the well-known folders.")?.on = *on;
                return Ok(Done::say(super::backend::FOLDERS_APPLY));
            }
            Op::UseAgentFolders(on) => {
                self.agents.on = *on;
                return Ok(Done::say(super::backend::AGENTS_APPLY));
            }
            Op::AgentFolderAdd(path) => {
                if self.agents.folders.iter().any(|f| f.path == *path) {
                    return Err("That folder is already in the list.".into());
                }
                let at = self.agents.folders.iter().take_while(|f| f.project).count();
                let label = path.display().to_string();
                let mut row = agent_folder(&label, &label, 0);
                row.added = true;
                self.agents.folders.insert(at, row);
                return Ok(Done::say(super::backend::AGENTS_APPLY));
            }
            Op::AgentFolderRemove(path) => {
                self.agents.folders.retain(|f| f.path != *path);
                return Ok(Done::say(super::backend::AGENTS_APPLY));
            }
            Op::AgentFolderEnabled { path, on, .. } => {
                let found = self.agents.folders.iter_mut().find(|f| f.path == *path);
                found.ok_or("That is not one of the agent folders.")?.on = *on;
                return Ok(Done::say(super::backend::AGENTS_APPLY));
            }
            Op::SkillPinned { name, pinned } => self.row(name)?.curation.pinned = *pinned,
            Op::SkillArchive(name) => {
                if self.row(name)?.curation.pinned {
                    return Err(format!("'{name}' is pinned."));
                }
                self.skills.skills.retain(|s| s.info.name != *name);
                self.skills.archived.insert(
                    0,
                    Archived {
                        name: name.clone(),
                        archived_at: None,
                    },
                );
                return Ok(Done {
                    archived_as: Some(name.clone()),
                    ..Done::say(format!(
                        "Archived '{name}'. It can be restored from the archive."
                    ))
                });
            }
            Op::SkillRestore(name) | Op::SkillUnarchive { name, .. } => {
                self.skills.archived.retain(|a| a.name != *name);
                self.skills.skills.push(skill(
                    name,
                    "general",
                    "Restored from the archive.",
                    "agent",
                    Curation::default(),
                ));
                return Ok(Done::say(format!("Restored '{name}'.")));
            }
            Op::SkillCreate {
                name,
                category,
                content,
            } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("Skill name is required.".into());
                }
                if self.row(name).is_ok() {
                    return Err(format!("A skill named '{name}' already exists."));
                }
                if let Some(threat) = first_threat_message(content, Scope::All) {
                    return Err(in_words(&format!("Security scan blocked this skill (SKILL.md): {threat}")));
                }
                self.skills.skills.push(skill(
                    name,
                    category.trim(),
                    "A new skill.",
                    "agent",
                    Curation::default(),
                ));
                self.contents.insert(name.to_string(), content.clone());
                return Ok(Done::say(format!("Created '{name}'. New threads list it.")));
            }
            Op::SkillEdit {
                name,
                seen,
                content,
            } => {
                self.row(name)?;
                if self.contents.get(name) != Some(seen) {
                    return Err("SKILL.md changed since you opened it, so nothing was written. Copy your text, cancel and edit again.".into());
                }
                if let Some(threat) = first_threat_message(content, Scope::All) {
                    return Err(in_words(&format!("Security scan blocked this skill (SKILL.md): {threat}")));
                }
                self.contents.insert(name.clone(), content.clone());
                return Ok(Done::say("Saved."));
            }
            Op::StagedApply {
                queue,
                id,
                seen_diff,
            } => {
                let item = self
                    .staged
                    .iter_mut()
                    .find(|s| s.waiting.queue == *queue && s.waiting.item.id == *id)
                    .ok_or_else(|| format!("No staged item {id}."))?;
                if item.waiting.item.diff != *seen_diff {
                    return Err("What this change would write is no longer what was shown. Read it again, then apply it.".into());
                }
                self.staged
                    .retain(|s| !(s.waiting.queue == *queue && s.waiting.item.id == *id));
                return Ok(Done::say("Applied."));
            }
            Op::StagedDiscard { queue, id } => {
                self.staged
                    .retain(|s| !(s.waiting.queue == *queue && s.waiting.item.id == *id));
                return Ok(Done::say("Discarded. Nothing was changed."));
            }
            Op::StagedApplyAll(read) => {
                let same = |s: &Staged, r: &super::data::Read| {
                    s.waiting.queue == r.queue && s.waiting.item.id == r.id
                };
                for (at, seen) in read.iter().enumerate() {
                    let item = self.staged.iter().find(|s| same(s, seen));
                    let item = &item.ok_or("One of these changes is gone.")?.waiting.item;
                    if let Some(why) = item.error.clone().filter(|_| item.status == "stale") {
                        return Err(match at {
                            0 => format!("Nothing was applied. {why}"),
                            _ => format!("Applied the first {at} of {}. {why}", read.len()),
                        });
                    }
                    self.staged.retain(|s| !same(s, seen));
                }
                return Ok(Done::say(format!("Applied {} changes.", read.len())));
            }
            Op::StagedDiscardAll(items) => {
                self.staged.retain(|s| {
                    !items
                        .iter()
                        .any(|(queue, id)| s.waiting.queue == *queue && s.waiting.item.id == *id)
                });
                return Ok(Done::say(format!(
                    "Discarded {} changes. Nothing was written.",
                    items.len()
                )));
            }
            Op::StagedAdapt { queue, id } => {
                let found = self
                    .staged
                    .iter_mut()
                    .find(|s| s.waiting.queue == *queue && s.waiting.item.id == *id);
                let item = &mut found.ok_or("That change is gone.")?.waiting.item;
                item.id = "5a1b2c3d4e5f".into();
                item.diff = item.diff.replace("-2. Build it.", "-2. Build the installer.");
                (item.status, item.error) = ("pending", None);
                (item.adapted, item.can_adapt) = (true, false);
                return Ok(Done::say("Read the new change, then apply or discard it."));
            }
            _ => return Err("That is not a change of these pages.".into()),
        }
        Ok(Done::say("Saved."))
    }
}
