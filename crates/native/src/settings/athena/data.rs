//! What the Memory, Skills, Agents, Staging and Review results pages read from the core, as plain values
//! (the [`super::super::api::SettingsApi`] methods return them; the fixture makes them up).

pub use athena_core::memory::{CoreStore, EntryRef, Overview, ProjectStore};
pub use athena_core::skills::{Curation, SkillDetail, SkillFolder, SkillInfo};
pub use athena_core::staging::{Item, Queue, Read, Waiting};
pub use athena_core::{AgentFolderRow, AgentMode, AgentRow, AgentsPage};

/// One installed skill and what the curator knows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillRow {
    pub info: SkillInfo,
    pub curation: Curation,
}

/// A skill in the archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archived {
    pub name: String,
    /// RFC 3339.
    pub archived_at: Option<String>,
}

/// The skills list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillsData {
    pub skills: Vec<SkillRow>,
    pub archived: Vec<Archived>,
    /// Settings ▸ Skills ▸ Skill folders.
    pub folders: Vec<SkillFolder>,
}

/// A write that waits for the user, and the title of the thread that made it.
#[derive(Clone, Debug, PartialEq)]
pub struct Staged {
    pub waiting: Waiting,
    pub thread: Option<String>,
}

/// A skill the agent made or has used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnedSkill {
    pub name: String,
    pub category: String,
    pub uses: u64,
    pub state: String,
    pub created_by: Option<String>,
}

/// One change in the skills folder's git history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: String,
    /// As git says it ("3 days ago").
    pub when: String,
    pub message: String,
}

/// What the core keeps of what was learned (the reviews of this run are the app model's).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Learned {
    pub skills: Vec<LearnedSkill>,
    /// MEMORY.md and USER.md entries.
    pub memory_entries: usize,
    pub history: Vec<HistoryRow>,
}
