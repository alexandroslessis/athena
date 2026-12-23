//! Bringing a waiting write up to date with the text as it is now, without a model.
//!
//! A staged write is reviewed against a text, and that text moves on: the user applies another
//! change to the same skill, edits a memory entry, the agent saves something. Refusing every write
//! whose file changed at all made one Apply spoil all the others, so a write is planned again on
//! the current text and goes on when that can't undo anybody's newer work:
//! - skills ([`SkillStore::replan`]): a patch whose old text is still there exactly once, a new
//!   file whose path is still free;
//! - memory ([`repin`]): an entry that was patched since is followed to what it became, and a
//!   patch goes on there when its old text is in it exactly once. An entry the user rewrote by hand
//!   leaves no trail (their edits erase the old text), so there the one entry that holds the old
//!   text must also share the words around it.
//!
//! Everything else is a [`Hold::Conflict`], said in a sentence; `adapt.rs` is what can help then.
//!
//! **Nothing is written by looking.** [`StagingStore::refresh`] computes the diff to show and
//! changes no file, the item's own included. [`StagingStore::apply_seen`] computes it again and
//! writes only when it is the one the user was looking at ([`Seen`]), pinned to the very text it
//! was made from: whatever changes in between, no text goes in that was not shown.

use athena_memory::{Extras, MemoryStore, Operation, Target, Tier, TurnFailures, word_set};
use serde_json::json;

use super::{
    DEMOTE, Failure, Kind, MemoryPayload, SkillPayload, StagedItem, StagingStore, Status, adapt,
    display_text, lock, memory_diff, skill_result, write_memory,
};
pub use super::together::Together;
use crate::skill_manage::{Hold, StagedSkillError};
use crate::skills::SkillStore;

/// How a waiting write stands against the text as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fit {
    /// It would write what it was staged to write.
    AsStaged,
    /// The text changed since; the diff is a new one, made on the current text.
    Updated,
    /// The text changed in a way the write can't follow. `gone`: there is no text left to adapt
    /// it to.
    Conflict { why: String, gone: bool },
    /// In conflict, and a model found that the current text already says it (`adapt.rs`).
    AlreadyThere,
    /// Refused by a check that has nothing to do with a changed text.
    Refused(String),
}

/// A waiting write as of now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fresh {
    /// What applying it would write; the diff it was staged with when it can't be applied.
    pub diff: String,
    pub fit: Fit,
}

/// The diff the user approved.
#[derive(Clone, Copy, Debug)]
pub enum Seen<'a> {
    /// This one, to the letter.
    Exact(&'a str),
    /// One of several approved together ([`Together`]): the ones applied before it moved its line
    /// numbers and the lines around it. It must still change the very lines the user saw it
    /// change, and put the lines they read where they read them.
    Among(&'a str, &'a Together),
}

impl Seen<'_> {
    pub fn covers(self, now: &str) -> bool {
        match self {
            Seen::Exact(seen) => seen == now,
            Seen::Among(seen, together) => together.same(seen, now),
        }
    }
}

/// What [`StagingStore::apply_seen`] wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrote {
    pub message: String,
    /// The diff of it, on the text as it was then.
    pub diff: String,
}

/// Why [`StagingStore::apply_seen`] wrote nothing. The item stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotApplied {
    /// No such item.
    Missing,
    /// What it would write is not what the user saw: show the new diff first.
    NotSeen,
    /// It no longer fits the text (recorded on the item).
    Conflict(String),
    /// A check or the write itself refused it (recorded on the item).
    Refused(String),
}

/// A write ready to be made: its diff was computed from exactly this.
pub(super) enum Ready {
    Memory(MemoryPayload),
    Skill(SkillPayload),
}

// ---- memory --------------------------------------------------------------------------------------

/// Memory operations against the entries as they are now.
#[derive(Debug)]
pub struct Repinned {
    /// The operations, each patch and removal pinned to the entry it changes now.
    pub ops: Vec<Operation>,
    /// The ones (by index) whose entry changed or went in a way they can't follow; their pin is
    /// the old one.
    pub lost: Vec<usize>,
    /// The entries of the store they write.
    pub entries: Vec<String>,
}

/// The store the operations write: a batch has one tier.
pub(super) fn place(extras: &[Extras]) -> (Tier, Option<&str>) {
    let tier = extras
        .iter()
        .find_map(|e| e.tier.as_deref())
        .and_then(Tier::parse)
        .unwrap_or(Tier::Core);
    (tier, extras.iter().find_map(|e| e.scope.as_deref()))
}

pub(super) fn entries_now(memory: &MemoryStore, target: Target, extras: &[Extras]) -> Vec<String> {
    let (tier, scope) = place(extras);
    match tier {
        Tier::Core => memory.entries(target),
        _ => memory.tier_entries(target, tier, scope),
    }
}

/// Pins `ops` to the entries as they are now (the module doc has the rule).
pub fn repin(
    memory: &MemoryStore,
    target: Target,
    ops: &[Operation],
    extras: &[Extras],
) -> Repinned {
    let entries = entries_now(memory, target, extras);
    let (tier, scope) = place(extras);
    let mut working = entries.clone();
    let mut out = Repinned {
        ops: Vec::with_capacity(ops.len()),
        lost: Vec::new(),
        entries,
    };
    for (i, op) in ops.iter().enumerate() {
        let mut op = op.clone();
        let content = op.content.clone().unwrap_or_default();
        if op.action == "add" {
            let content = content.trim().to_string();
            if !working.contains(&content) {
                working.push(content);
            }
            out.ops.push(op);
            continue;
        }
        // Without a pin the store picks the entry itself, and refuses what it can't pick.
        let Some(pinned) = op.matched_entry.clone() else {
            out.ops.push(op);
            continue;
        };
        let at = working.iter().position(|e| *e == pinned).or_else(|| {
            let old = op.old_text.as_deref().filter(|_| op.action == "patch")?;
            // It added to words that stay, and what it writes is in: not a second time.
            if content.contains(old) && working.iter().any(|e| e.contains(&content)) {
                return None;
            }
            let became = memory.entry_successor(target, tier, scope, &pinned);
            moved_to(&working, &pinned, old, became.as_deref())
        });
        let Some(at) = at else {
            out.lost.push(i);
            out.ops.push(op);
            continue;
        };
        op.matched_entry = Some(working[at].clone());
        match op.action.as_str() {
            "remove" | DEMOTE => {
                working.remove(at);
            }
            "replace" => working[at] = content.trim().to_string(),
            _ => {
                let old = op.old_text.as_deref().unwrap_or_default();
                working[at] = working[at].replacen(old, &content, 1);
            }
        }
        out.ops.push(op);
    }
    out
}

/// Where a patch of `old` in the entry `pinned`, which is gone, goes on.
fn moved_to(entries: &[String], pinned: &str, old: &str, became: Option<&str>) -> Option<usize> {
    let times = |entry: &str| {
        entry
            .char_indices()
            .filter(|(i, _)| entry[*i..].starts_with(old))
            .count()
    };
    if old.is_empty() {
        return None;
    }
    if let Some(became) = became {
        return entries
            .iter()
            .position(|e| e == became)
            .filter(|_| times(became) == 1);
    }
    let mut holders = (0..entries.len()).filter(|&i| times(&entries[i]) > 0);
    let only = holders.next().filter(|_| holders.next().is_none())?;
    if times(&entries[only]) != 1 {
        return None;
    }
    // The same entry, reworded: half of the words around the old text are still there. ("Athens"
    // in another entry altogether is not where this change belongs.)
    // A change of the whole entry has none, so nothing says which entry it was.
    let around = word_set(&pinned.replacen(old, " ", 1));
    let shared = around.intersection(&word_set(&entries[only])).count();
    (shared > 0 && shared * 2 >= around.len()).then_some(only)
}

/// [`repin`], or the conflict in a sentence.
pub fn refresh_memory(
    memory: &MemoryStore,
    target: Target,
    ops: &[Operation],
    extras: &[Extras],
) -> Result<Vec<Operation>, Hold> {
    let now = repin(memory, target, ops, extras);
    let Some(first) = now.lost.first() else {
        return Ok(now.ops);
    };
    let entry = now.ops[*first].matched_entry.as_deref().unwrap_or_default();
    let short: String = entry.chars().take(80).collect();
    let more = if entry.chars().count() > 80 { "..." } else { "" };
    Err(Hold::Conflict {
        why: format!("This entry has changed since it was staged, or was removed: '{short}{more}'."),
        gone: now.entries.is_empty(),
    })
}

// ---- every kind ----------------------------------------------------------------------------------

fn damaged(e: serde_json::Error) -> Hold {
    Hold::Refused(format!("This staged item is damaged: {e}."))
}

/// What applying `item` would write now, and the diff of exactly that.
pub(super) fn prepare(
    item: &StagedItem,
    memory: &MemoryStore,
    skills: &SkillStore,
) -> Result<(String, Ready), Hold> {
    match item.kind {
        Kind::Memory => {
            let mut payload: MemoryPayload =
                serde_json::from_value(item.op.clone()).map_err(damaged)?;
            payload.operations =
                refresh_memory(memory, payload.target, &payload.operations, &payload.extras)?;
            let diff = memory_diff(payload.target, &payload.operations, &payload.extras);
            Ok((display_text(&diff), Ready::Memory(payload)))
        }
        Kind::Skill => {
            let mut payload: SkillPayload =
                serde_json::from_value(item.op.clone()).map_err(damaged)?;
            let plan = skills.replan(&payload.operations, &payload.bases)?;
            payload.bases = plan.bases;
            Ok((display_text(&plan.diff), Ready::Skill(payload)))
        }
    }
}

impl StagingStore {
    /// How `item` stands now, and the diff to show for it. Blocking (it reads the files the item
    /// touches); writes nothing.
    pub fn refresh(&self, item: &StagedItem, memory: &MemoryStore, skills: &SkillStore) -> Fresh {
        let staged = display_text(&item.diff);
        match prepare(item, memory, skills) {
            Ok((diff, _)) => Fresh {
                fit: if diff == staged { Fit::AsStaged } else { Fit::Updated },
                diff,
            },
            Err(Hold::Conflict { why, gone }) => Fresh {
                diff: staged,
                fit: if adapt::already_there(item, memory, skills) {
                    Fit::AlreadyThere
                } else {
                    Fit::Conflict { why, gone }
                },
            },
            Err(Hold::Refused(why)) => Fresh {
                diff: staged,
                fit: Fit::Refused(why),
            },
        }
    }

    /// Applies an item the user approved by the diff `seen`: planned again now, and written only
    /// when that is what they saw. The write goes through the memory or skill store like a direct
    /// one, with every check, pinned to the text the diff was made from.
    pub fn apply_seen(
        &self,
        id: &str,
        seen: Seen<'_>,
        memory: &MemoryStore,
        skills: &SkillStore,
    ) -> Result<Wrote, NotApplied> {
        let _guard = lock();
        let item = self.get(id).ok_or(NotApplied::Missing)?;
        let (diff, ready) = match prepare(&item, memory, skills) {
            Ok(ready) => ready,
            Err(Hold::Conflict { why, .. }) => {
                self.record_failure(item, &why, true);
                return Err(NotApplied::Conflict(why));
            }
            Err(Hold::Refused(why)) => {
                self.record_failure(item, &why, false);
                return Err(NotApplied::Refused(why));
            }
        };
        if !seen.covers(&diff) {
            return Err(NotApplied::NotSeen);
        }
        let done: Result<String, Failure> = match ready {
            Ready::Memory(payload) => write_memory(memory, &payload),
            Ready::Skill(payload) => {
                match skills.apply_staged(&payload.operations, payload.origin, &payload.bases) {
                    // Somebody wrote the file after the plan above: look again.
                    Err(StagedSkillError::Stale(_)) => return Err(NotApplied::NotSeen),
                    Ok(result) => skill_result(&result),
                }
            }
        };
        match done {
            Ok(message) => {
                self.applied(id);
                Ok(Wrote { message, diff })
            }
            // The entry changed after the plan above.
            Err((error, true)) => {
                self.record_failure(item, &error, true);
                Err(NotApplied::Conflict(error))
            }
            Err((error, false)) => {
                self.record_failure(item, &error, false);
                Err(NotApplied::Refused(error))
            }
        }
    }

    /// The item was written: it goes.
    pub(super) fn applied(&self, id: &str) {
        if let Err(e) = std::fs::remove_file(self.path(id)) {
            tracing::warn!("applied staged item {id} but could not remove it: {e}");
        }
    }

    /// Keeps on the item why it could not be applied.
    pub(super) fn record_failure(&self, mut item: StagedItem, error: &str, stale: bool) {
        item.error = Some(error.to_string());
        item.status = if stale { Status::Stale } else { Status::Pending };
        if let Err(e) = self.write(&item) {
            tracing::warn!("could not record why staged item {} failed: {e}", item.id);
        }
    }
}

/// Applies operations of the memory store's own approval queue as [`StagingStore::apply_seen`]
/// does a staged item's (that queue keeps its records in the store).
pub fn apply_queued_memory(
    memory: &MemoryStore,
    write: &athena_memory::PendingWrite,
    seen: Seen<'_>,
) -> Result<(serde_json::Value, String), NotApplied> {
    let ops = refresh_memory(memory, write.target, &write.operations, &write.extras).map_err(
        |hold| match hold {
            Hold::Conflict { why, .. } => NotApplied::Conflict(why),
            Hold::Refused(why) => NotApplied::Refused(why),
        },
    )?;
    let diff = display_text(&memory_diff(write.target, &ops, &write.extras));
    if !seen.covers(&diff) {
        return Err(NotApplied::NotSeen);
    }
    let result = memory.apply_ext(write.target, &ops, &write.extras, &mut TurnFailures::default());
    if result["success"] == json!(true) {
        memory.discard(&write.id);
    } else if result["stale"] == json!(true) {
        return Err(NotApplied::NotSeen);
    }
    Ok((result, diff))
}

#[cfg(test)]
#[path = "rebase_tests.rs"]
mod tests;
