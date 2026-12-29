//! The CP7.2 operations of [`CoreSettings`] over `athena_core`: `memory` (the user's edits and
//! deletes), `skills` (switches, pins, the archive, create and edit through `skill_manage`'s
//! checks), `staging` (all three queues), `learning` (what was learned) and `agents` (the agent
//! folders, CP11.26).
//!
//! When each change counts is the core's, and the pages say it: a memory or skill change reaches
//! the system prompt of threads started after it (open threads keep the snapshot they started
//! with; nothing here rewrites a prompt), while a skill switched off or archived cannot be loaded
//! from the next call on.

use athena_core::{learning, memory, skills, staging};
use athena_tools::SkillStore;

use super::super::api::{Done, Op};
use super::super::backend::CoreSettings;
use super::data::{Archived, HistoryRow, Learned, LearnedSkill, SkillRow, SkillsData, Staged};

/// Commits of the skills folder the review results page lists.
const HISTORY: usize = 30;

/// What a change to the skill folders says.
pub const FOLDERS_APPLY: &str = "New threads list the change.";

/// What a change to the agent folders says.
pub const AGENTS_APPLY: &str = "New threads see the change.";

/// What a change to memory says.
pub const MEMORY_APPLIES: &str = "Saved. Threads started from now on see it.";

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl CoreSettings {
    fn skill_store(&self) -> std::sync::Arc<SkillStore> {
        self.core().runtime().skills()
    }

    pub(crate) fn skills_data(&self) -> SkillsData {
        let store = self.skill_store();
        let mut curation = skills::curation(&store);
        SkillsData {
            folders: skills::folders(&store, self.core().config()),
            skills: skills::list(&store)
                .into_iter()
                .map(|info| SkillRow {
                    curation: curation.remove(&info.name).unwrap_or_default(),
                    info,
                })
                .collect(),
            archived: store
                .archived()
                .into_iter()
                .map(|a| Archived {
                    name: a.name,
                    archived_at: a.archived_at,
                })
                .collect(),
        }
    }

    pub(crate) fn waiting(&self) -> Vec<Staged> {
        let runtime = self.core().runtime();
        staging::waiting(runtime)
            .into_iter()
            .map(|waiting| {
                let thread = (!waiting.item.session_id.is_empty())
                    .then(|| runtime.store().session(&waiting.item.session_id).ok())
                    .flatten()
                    .flatten()
                    .and_then(|record| record.title)
                    .filter(|t| !t.trim().is_empty());
                Staged { waiting, thread }
            })
            .collect()
    }

    pub(crate) fn learned_data(&self) -> Learned {
        let store = self.skill_store();
        let graph = learning::graph(&store, &self.core().runtime().memory());
        Learned {
            memory_entries: graph.memory.len(),
            skills: graph
                .nodes
                .into_iter()
                .filter(|n| n.kind == "skill")
                .map(|n| LearnedSkill {
                    name: n.id,
                    category: n.category,
                    uses: n.use_count,
                    state: n.state,
                    created_by: n.created_by,
                })
                .collect(),
            history: store
                .history(HISTORY)
                .into_iter()
                .map(|c| HistoryRow {
                    id: c.id,
                    when: c.when,
                    message: c.message,
                })
                .collect(),
        }
    }

    pub(crate) fn apply_reference(&self, op: &Op) -> Result<Done, String> {
        let core = self.core();
        let runtime = core.runtime();
        match op {
            Op::MemoryRewrite { at, text: new } => {
                memory::rewrite(&runtime.memory(), at, new)?;
                Ok(Done::say(MEMORY_APPLIES))
            }
            Op::MemoryDelete(at) => {
                memory::remove(&runtime.memory(), at)?;
                Ok(Done::say("Deleted. Threads started from now on do not see it."))
            }
            Op::SkillEnabled { name, enabled } => {
                skills::try_toggle(&self.skill_store(), core.config(), name, *enabled)
                    .map_err(text)?;
                Ok(Done::say(if *enabled {
                    "On. New threads list it."
                } else {
                    "Off. It cannot be loaded from now on."
                }))
            }
            Op::SkillFolderAdd(path) => {
                skills::add_folder(&self.skill_store(), core.config(), path).map_err(text)?;
                Ok(Done::say(FOLDERS_APPLY))
            }
            Op::SkillFolderRemove(path) => {
                skills::remove_folder(&self.skill_store(), core.config(), path).map_err(text)?;
                Ok(Done::say(FOLDERS_APPLY))
            }
            Op::SkillFolderEnabled { path, on } => {
                skills::set_folder_enabled(&self.skill_store(), core.config(), path, *on)
                    .map_err(text)?;
                Ok(Done::say(FOLDERS_APPLY))
            }
            Op::UseAgentFolders(on) => {
                core.set_use_agent_folders(*on)?;
                Ok(Done::say(AGENTS_APPLY))
            }
            Op::AgentFolderAdd(path) => {
                core.add_agent_folder(path)?;
                Ok(Done::say(AGENTS_APPLY))
            }
            Op::AgentFolderRemove(path) => {
                core.remove_agent_folder(path)?;
                Ok(Done::say(AGENTS_APPLY))
            }
            Op::AgentFolderEnabled { path, project, on } => {
                core.set_agent_folder_enabled(path, *project, *on)?;
                Ok(Done::say(AGENTS_APPLY))
            }
            Op::SkillPinned { name, pinned } => {
                skills::set_pinned(&self.skill_store(), name, *pinned).map_err(text)?;
                Ok(Done::say(if *pinned {
                    "Pinned: the curator leaves it alone."
                } else {
                    "Unpinned."
                }))
            }
            Op::SkillArchive(name) => {
                let folder = skills::archive(&self.skill_store(), name).map_err(text)?;
                Ok(Done {
                    archived_as: Some(folder),
                    ..Done::say(format!(
                        "Archived '{name}'. It can be restored from the archive."
                    ))
                })
            }
            Op::SkillUnarchive { name, folder } => {
                skills::undo_archive(&self.skill_store(), name, folder).map_err(text)?;
                Ok(Done::say(format!("Restored '{name}'.")))
            }
            Op::SkillRestore(name) => {
                skills::restore(&self.skill_store(), name).map_err(text)?;
                Ok(Done::say(format!("Restored '{name}'.")))
            }
            Op::SkillCreate {
                name,
                category,
                content,
            } => {
                skills::create(
                    &self.skill_store(),
                    name.trim(),
                    content,
                    Some(category.trim()),
                )
                .map_err(text)?;
                Ok(Done::say(format!(
                    "Created '{}'. New threads list it.",
                    name.trim()
                )))
            }
            Op::SkillEdit {
                name,
                seen,
                content,
            } => {
                skills::edit_seen(&self.skill_store(), name, seen, content).map_err(text)?;
                Ok(Done::say("Saved."))
            }
            Op::StagedApply {
                queue,
                id,
                seen_diff,
            } => {
                let done = core
                    .handle()
                    .block_on(staging::apply_waiting(runtime, *queue, id, seen_diff))
                    .map_err(|f| f.message().to_string())?;
                Ok(Done::say(if done.message.is_empty() {
                    "Applied.".to_string()
                } else {
                    done.message
                }))
            }
            Op::StagedDiscard { queue, id } => {
                staging::discard_waiting(runtime, *queue, id)
                    .map_err(|f| f.message().to_string())?;
                Ok(Done::say("Discarded. Nothing was changed."))
            }
            Op::StagedApplyAll(read) => staging::apply_all(runtime, read)
                .map(Done::say)
                .map_err(|f| f.message().to_string()),
            Op::StagedDiscardAll(items) => Ok(Done::say(match staging::discard_all(runtime, items) {
                1 => "Discarded 1 change. Nothing was written.".to_string(),
                n => format!("Discarded {n} changes. Nothing was written."),
            })),
            Op::StagedAdapt { queue, id } => core
                .handle()
                .block_on(staging::adapt_waiting(runtime, core.data_dir(), *queue, id))
                .map(Done::say)
                .map_err(|f| f.message().to_string()),
            _ => Err("That is not a change of these pages.".into()),
        }
    }
}
