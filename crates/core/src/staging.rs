//! The writes waiting for the user. While a session is tainted (it has read untrusted content),
//! the agent's memory and skill writes are kept in `staging/` instead of being saved
//! (`athena_tools::staging`); these calls are how the user reviews them: list, apply, reject.
//!
//! - Listing ([`waiting`]) shows each write **as it would go in now**: one whose text changed since
//!   it was staged has a new diff when it still fits ([`Item::updated`]), and says so in a sentence
//!   when it doesn't (`status` `"stale"`). Listing writes nothing.
//! - [`apply_waiting`] writes only what the diff it is given shows, computed once more there.
//!   [`apply_all`] does that for the changes of one skill, in order, and stops at the first that
//!   no longer goes.
//! - [`adapt_waiting`] asks a model to fit a write in conflict to the current text
//!   (`athena_runtime`'s `adapt.rs`); the answer is a new waiting write, never applied.
//! - Apply: the write goes through the memory or skill store like a direct one, with its limits,
//!   threat scan and checks that what it was reviewed against is unchanged. When it can't be
//!   applied the item stays listed with the error.
//! - An unknown id, or one that can't be a staged item's, is [`Failure::Missing`].
//!
//! **The two older approval queues.** With `memory.write_approval` (or `skills.write_approval`)
//! on, and for a background review's unattended removals, the memory and skill stores hold a
//! write in their own `pending/` queue instead of the staging area. [`waiting`] lists all three
//! so a screen can show everything that waits; [`apply_waiting`] and [`discard_waiting`] act on
//! one. Their diff is made when listed (the memory ops are pinned to what the entry they were made
//! against is now; a skill batch is planned against the files as they are now), and an apply is refused
//! when that diff is no longer the one the user saw. A skill batch is then written pinned to the
//! files that diff was made from, checked under the skill store's write lock, so nothing written
//! after the user's diff is overwritten. The page's `staging.*` calls ([`list`],
//! [`apply`], [`reject`]) know the staging area only; [`apply`] is strict: a write whose text
//! changed at all is refused, since that call is not given the diff the user saw.

use std::path::Path;
use std::sync::Arc;

use athena_runtime::{AdaptOutcome, Runtime};
use athena_tools::SkillStore;
use athena_tools::skill_manage::{Hold, SkillOp};
use athena_tools::staging::rebase::{self, Fit, NotApplied, Seen, Together, Wrote};
use athena_tools::staging::{
    Applied, Changes, StagedItem, Status, adapt, display_line, display_text, memory_diff,
};
use athena_memory::Target;

use crate::words;

/// Why a staging request failed.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// No such item.
    Missing(String),
    /// The item can't be applied (it stays listed).
    Conflict(String),
}

impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Failure::Missing(m) | Failure::Conflict(m) => m,
        }
    }
}

/// A waiting write as the user reviews it. The text fields go through `display_text` /
/// `display_line` again here: the file on disk is read back, and what the approval screen shows
/// must not hide characters whatever wrote it. The write's payload stays on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    /// `"memory"` or `"skill"`.
    pub kind: &'static str,
    pub summary: String,
    pub diff: String,
    pub reason: String,
    pub session_id: String,
    pub sources: Vec<String>,
    /// Milliseconds since the epoch.
    pub created: i64,
    /// `"pending"`, or `"stale"`: the text changed in a way this write can't follow.
    pub status: &'static str,
    pub error: Option<String>,
    /// The skill it changes (a merge: the one that is kept); empty for a memory write.
    pub skill: String,
    /// The repository that skill belongs to; empty for one of the user's own, whatever repository
    /// the session that asked was in.
    pub project: String,
    /// The text changed since this was staged, and `diff` is a new one made on the current text.
    pub updated: bool,
    /// A model wrote this change, from one that no longer fitted the text.
    pub adapted: bool,
    /// Stale, and a model found that the current text already says it.
    pub already: bool,
    /// [`adapt_waiting`] can help: stale, with a text to fit it to.
    pub can_adapt: bool,
}

/// The skill `op` changes and the repository it belongs to, as [`Item`] has them.
fn skill_of(skills: &SkillStore, op: Option<&SkillOp>) -> (String, String) {
    let Some(op) = op else { return Default::default() };
    let root = op.project.as_ref().filter(|_| skills.is_project_op(op));
    let root = root.map(|p| p.display().to_string()).unwrap_or_default();
    (display_line(&op.name), root)
}

/// How many skills a title names.
const NAMED: usize = 3;

/// The title of a write to more than one skill. One that makes, deletes or archives a skill says
/// which: "New skill x; delete the skills a and b" (a curator's merge).
fn several_skills(ops: &[(String, String)], names: &[String]) -> String {
    const VERBS: [(&str, &str, &str); 4] = [
        ("create", "new skill", "new skills"),
        ("delete", "delete the skill", "delete the skills"),
        ("archive", "archive the skill", "archive the skills"),
        ("", "change the skill", "change the skills"),
    ];
    let verb_of = |name: &String| {
        VERBS
            .iter()
            .position(|(action, ..)| ops.iter().any(|(a, n)| n == name && a == action))
            .unwrap_or(VERBS.len() - 1)
    };
    if names.iter().all(|name| verb_of(name) == VERBS.len() - 1) {
        return format!("Changes to the skills {}", words::list(names, NAMED));
    }
    let parts: Vec<String> = VERBS
        .iter()
        .enumerate()
        .filter_map(|(at, (_, one, many))| {
            let these: Vec<String> = names.iter().filter(|n| verb_of(n) == at).cloned().collect();
            (!these.is_empty()).then(|| {
                let what = words::word(these.len(), one, many);
                format!("{what} {}", words::list(&these, NAMED))
            })
        })
        .collect();
    let said = parts.join("; ");
    let mut letters = said.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => said,
    }
}

/// What a write does, in the user's words: "Change to the skill release-checklist", "Two changes
/// to memory". `None` when its payload cannot be read.
pub(crate) fn title(changes: &Changes) -> Option<String> {
    let counted = |n: usize, what: String| match n {
        1 => format!("Change to {what}"),
        n => format!("{} changes to {what}", words::spelled(n)),
    };
    let said = match changes {
        Changes::Memory(target, n) => counted(
            *n,
            match target {
                Target::Memory => "memory".into(),
                Target::User => "your profile".into(),
            },
        ),
        Changes::Skill(ops) => {
            let mut names: Vec<String> = Vec::new();
            for (_, name) in ops {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            match names.as_slice() {
                [] => return None,
                [name] => {
                    let does = |action: &str| ops.iter().any(|(a, _)| a == action);
                    if does("create") {
                        format!("New skill {name}")
                    } else if does("delete") {
                        format!("Delete the skill {name}")
                    } else if does("archive") {
                        format!("Archive the skill {name}")
                    } else {
                        counted(ops.len(), format!("the skill {name}"))
                    }
                }
                many => several_skills(ops, many),
            }
        }
        Changes::Unknown => return None,
    };
    Some(display_line(&said))
}

/// An item as it was staged. Blocking (it looks the skill up).
fn view(skills: &SkillStore, item: &StagedItem) -> Item {
    let (skill, project) = skill_of(skills, item.first_skill_op().as_ref());
    Item {
        id: item.id.clone(),
        kind: item.kind.name(),
        summary: title(&item.changes()).unwrap_or_else(|| item.summary()),
        diff: display_text(&item.diff),
        reason: display_line(&item.reason),
        session_id: display_line(&item.session_id),
        sources: item.sources.iter().map(|s| display_line(s)).collect(),
        created: item.created,
        status: item.status.name(),
        error: item.error.as_deref().map(display_text),
        skill,
        project,
        updated: false,
        adapted: item.adapted,
        already: false,
        can_adapt: false,
    }
}

/// An item as it stands against the text now.
fn view_now(runtime: &Runtime, item: &StagedItem) -> Item {
    let now = runtime
        .staging()
        .refresh(item, &runtime.memory(), &runtime.skills());
    let mut shown = view(&runtime.skills(), item);
    shown.can_adapt = adapt::wanted(&now.fit);
    shown.diff = now.diff;
    // What the last Apply said about a changed text may be over; another refusal (a limit) stands.
    if item.status == Status::Stale {
        shown.error = None;
    }
    shown.status = "pending";
    match now.fit {
        Fit::AsStaged => {}
        Fit::Updated => shown.updated = true,
        Fit::Conflict { why, .. } => {
            shown.status = "stale";
            shown.error = Some(display_text(&why));
        }
        Fit::AlreadyThere => {
            shown.status = "stale";
            shown.already = true;
            shown.error = None;
        }
        Fit::Refused(why) => shown.error = Some(display_text(&why)),
    }
    shown
}

/// Which queue a waiting write is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Queue {
    /// The staging area (tainted sessions, the review, the curator).
    Staging,
    /// The memory store's approval queue.
    MemoryApproval,
    /// The skill store's approval queue.
    SkillApproval,
}

/// A waiting write and the queue it is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub queue: Queue,
    pub item: Item,
}

fn queued_memory(runtime: &Runtime, write: &athena_memory::PendingWrite) -> Item {
    let staged = memory_diff(write.target, &write.operations, &write.extras);
    let now = rebase::refresh_memory(
        &runtime.memory(),
        write.target,
        &write.operations,
        &write.extras,
    );
    let (diff, status, error) = match now {
        Ok(ops) => (memory_diff(write.target, &ops, &write.extras), "pending", None),
        Err(Hold::Conflict { why, .. } | Hold::Refused(why)) => {
            (staged.clone(), "stale", Some(display_text(&why)))
        }
    };
    Item {
        id: write.id.clone(),
        kind: "memory",
        summary: title(&Changes::Memory(write.target, write.operations.len()))
            .unwrap_or_default(),
        updated: diff != staged,
        diff: display_text(&diff),
        reason: "held for your approval".into(),
        session_id: String::new(),
        sources: Vec::new(),
        created: write.created_at,
        status,
        error,
        skill: String::new(),
        project: String::new(),
        adapted: false,
        already: false,
        can_adapt: false,
    }
}

fn queued_skill(runtime: &Runtime, write: &athena_tools::PendingSkillWrite) -> Item {
    let summary = title(&Changes::Skill(
        write
            .operations
            .iter()
            .map(|o| (o.action.clone(), o.name.clone()))
            .collect(),
    ))
    .unwrap_or_else(|| display_line(&write.summary));
    let (skill, project) = skill_of(&runtime.skills(), write.operations.first());
    // Planned against the files now: what applying would write, or why it cannot.
    let (diff, status, error) = match runtime.skills().plan(&write.operations) {
        Ok(plan) => (plan.diff, "pending", None),
        Err(why) => (write.summary.clone(), "stale", Some(display_text(&why))),
    };
    Item {
        id: write.id.clone(),
        kind: "skill",
        summary,
        diff: display_text(&diff),
        reason: "held for your approval".into(),
        session_id: String::new(),
        sources: Vec::new(),
        created: write.created_at,
        status,
        error,
        skill,
        project,
        // The queue keeps no fingerprints: nobody can say what the text was then.
        updated: false,
        adapted: false,
        already: false,
        can_adapt: false,
    }
}

/// Everything that waits for the user, in all three queues, oldest first. Blocking (files).
pub fn waiting(runtime: &Runtime) -> Vec<Waiting> {
    let mut all: Vec<Waiting> = runtime
        .staging()
        .list()
        .iter()
        .map(|item| Waiting {
            queue: Queue::Staging,
            item: view_now(runtime, item),
        })
        .collect();
    all.extend(runtime.memory().pending().iter().map(|write| Waiting {
        queue: Queue::MemoryApproval,
        item: queued_memory(runtime, write),
    }));
    all.extend(runtime.skills().pending().iter().map(|write| Waiting {
        queue: Queue::SkillApproval,
        item: queued_skill(runtime, write),
    }));
    all.sort_by(|a, b| {
        a.item
            .created
            .cmp(&b.item.created)
            .then_with(|| a.item.id.cmp(&b.item.id))
    });
    all
}

const CHANGED: &str = "What this change would write is no longer what was shown. Read it again, then apply it.";

fn not_applied(id: &str, why: NotApplied) -> Failure {
    match why {
        NotApplied::Missing => missing(id),
        NotApplied::NotSeen => Failure::Conflict(CHANGED.into()),
        NotApplied::Conflict(why) | NotApplied::Refused(why) => Failure::Conflict(format!(
            "Could not apply this change: {} It stays in the list; discard it if it is no longer wanted.",
            display_text(&why)
        )),
    }
}

/// Applies a waiting write of any queue. `seen_diff` is the diff the user approved: an apply
/// whose diff is another one by now is refused. Blocking work runs off the async workers.
pub async fn apply_waiting(
    runtime: &Arc<Runtime>,
    queue: Queue,
    id: &str,
    seen_diff: &str,
) -> Result<Done, Failure> {
    let (runtime, id, seen) = (runtime.clone(), id.to_string(), seen_diff.to_string());
    tokio::task::spawn_blocking(move || apply_one(&runtime, queue, &id, Seen::Exact(&seen)))
        .await
        .map_err(|e| Failure::Conflict(format!("The write did not finish: {e}.")))?
        .map(|(done, _)| done)
}

/// Applies one, and the diff of what it wrote.
fn apply_one(
    runtime: &Runtime,
    queue: Queue,
    id: &str,
    seen: Seen<'_>,
) -> Result<(Done, String), Failure> {
    let done = |kind, message: String| Done {
        id: id.to_string(),
        kind,
        message,
    };
    let written = |kind, (result, diff): (serde_json::Value, String)| {
        if result["success"] == true {
            let message = result["message"].as_str().unwrap_or_default().to_string();
            return Ok((done(kind, message), diff));
        }
        let error = result["error"].as_str().unwrap_or("the write failed.");
        Err(not_applied(id, NotApplied::Refused(error.to_string())))
    };
    match queue {
        Queue::Staging => {
            let store = runtime.staging();
            let kind = store.get(id).ok_or_else(|| missing(id))?.kind.name();
            store
                .apply_seen(id, seen, &runtime.memory(), &runtime.skills())
                .map(|Wrote { message, diff }| (done(kind, message), diff))
                .map_err(|why| not_applied(id, why))
        }
        Queue::MemoryApproval => {
            let memory = runtime.memory();
            let write = memory
                .pending()
                .into_iter()
                .find(|w| w.id == id)
                .ok_or_else(|| missing(id))?;
            let result = rebase::apply_queued_memory(&memory, &write, seen)
                .map_err(|why| not_applied(id, why))?;
            written("memory", result)
        }
        Queue::SkillApproval => written("skill", approve_skill_write(runtime, id, seen)?),
    }
}

/// A waiting write the user has read: which one, and the diff they saw for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Read {
    pub queue: Queue,
    pub id: String,
    pub diff: String,
}

/// Applies the waiting writes `read`, in that order, and stops at the first that does not go in.
///
/// They were all read before the first was applied, and each one applied moves the text under the
/// next. So first every one must still read as it was seen (or nothing is applied at all); then
/// each is planned again on the text the ones before it left, and goes in only when it changes the
/// very lines the user read, where they read them ([`Seen::Among`]). One that was in conflict when
/// it was read is not applied, also when an earlier one happens to clear the way for it: its diff
/// was never one on the current text.
///
/// `Ok` says how many; an `Err` says what was applied before it, and why it stopped. Blocking.
pub fn apply_all(runtime: &Runtime, read: &[Read]) -> Result<String, Failure> {
    let now = waiting(runtime);
    let find = |r: &Read| now.iter().find(|w| w.queue == r.queue && w.item.id == r.id);
    let mut found_all = Vec::new();
    for one in read {
        let Some(found) = find(one) else {
            return Err(Failure::Conflict(
                "One of these changes no longer waits. Nothing was applied; read the list again.".into(),
            ));
        };
        if found.item.status != "stale" && found.item.diff != one.diff {
            return Err(Failure::Conflict(
                "One of these changes is no longer what was shown. Nothing was applied; read the changes again, then apply them.".into(),
            ));
        }
        found_all.push(&found.item);
    }
    let mut together = Together::new(read.iter().map(|r| r.diff.as_str()));
    for (i, (one, found)) in read.iter().zip(&found_all).enumerate() {
        let applied = if found.status == "stale" {
            let why = found.error.clone().unwrap_or_else(|| "The text already says this.".into());
            Err(not_applied(&one.id, NotApplied::Conflict(why)))
        } else {
            apply_one(runtime, one.queue, &one.id, Seen::Among(&one.diff, &together))
        };
        match applied {
            Ok((done, diff)) if done.kind == "skill" => together.applied(&diff),
            // A memory write moves no line of a skill.
            Ok(_) => {}
            Err(why) => {
                let before = match i {
                    0 => "Nothing was applied.".to_string(),
                    1 => format!("Applied the first of {}.", read.len()),
                    _ => format!("Applied the first {i} of {}.", read.len()),
                };
                let which = if i == 0 { "first" } else { "next" };
                return Err(Failure::Conflict(format!(
                    "{before} Stopped at the {which} one ({}): {}",
                    found.summary,
                    why.message()
                )));
            }
        }
    }
    Ok(format!("Applied {}.", words::plural(read.len(), "change", "changes")))
}

/// Drops the waiting writes given; how many were there. Blocking.
pub fn discard_all(runtime: &Runtime, items: &[(Queue, String)]) -> usize {
    items
        .iter()
        .filter(|(queue, id)| discard_waiting(runtime, *queue, id).is_ok())
        .count()
}

/// Has a model fit a write in conflict to the current text: the background review's model
/// (Settings ▸ Models ▸ Side jobs) if one is chosen, else the main one. The answer waits in the
/// old write's place with a diff of its own; nothing is applied. `Ok` is a sentence for the user.
pub async fn adapt_waiting(
    runtime: &Runtime,
    data_dir: &Path,
    queue: Queue,
    id: &str,
) -> Result<String, Failure> {
    if queue != Queue::Staging {
        return Err(Failure::Conflict(
            "A change held by write approval can't be adapted. Discard it and ask for it again.".into(),
        ));
    }
    let data_dir = data_dir.to_path_buf();
    let model = tokio::task::spawn_blocking(move || crate::maintenance::adapt_model(&data_dir))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Failure::Conflict("No model is set up to adapt it with (Settings ▸ Providers).".into()))?;
    match runtime.adapt_staged(id, &model).await {
        Ok(AdaptOutcome::New(_)) => Ok("Adapted to the current text. Read the new change.".into()),
        Ok(AdaptOutcome::Already) => Ok("Nothing to adapt: the text already says this.".into()),
        Err(why) => Err(Failure::Conflict(display_text(&why))),
    }
}

/// Applies a write of the skill approval queue (`skills.write_approval`). The queue keeps no base
/// fingerprints, so the batch is planned once more here: its diff must still be the one the user
/// saw, and the files that plan read are pinned and checked again under the skill store's write
/// lock (`SkillStore::apply_staged`). A skill file changed by anyone after that diff was made is
/// refused, never overwritten.
fn approve_skill_write(
    runtime: &Runtime,
    id: &str,
    seen: Seen<'_>,
) -> Result<(serde_json::Value, String), Failure> {
    let skills = runtime.skills();
    let record = skills
        .pending()
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| missing(id))?;
    let plan = skills
        .plan(&record.operations)
        .map_err(|why| Failure::Conflict(display_text(&why)))?;
    let diff = display_text(&plan.diff);
    if !seen.covers(&diff) {
        return Err(Failure::Conflict(CHANGED.into()));
    }
    let result = skills
        .apply_staged(&record.operations, record.origin, &plan.bases)
        .map_err(|athena_tools::StagedSkillError::Stale(why)| {
            Failure::Conflict(format!("{CHANGED} ({})", display_text(&why)))
        })?;
    if result["success"] == true {
        skills.discard(id);
    }
    Ok((result, diff))
}

/// Drops a waiting write of any queue without applying it. Blocking.
pub fn discard_waiting(runtime: &Runtime, queue: Queue, id: &str) -> Result<(), Failure> {
    if !athena_tools::staging::valid_id(id) && !(id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(missing(id));
    }
    let gone = match queue {
        Queue::Staging => runtime.staging().reject(id).is_some(),
        Queue::MemoryApproval => runtime.memory().discard(id),
        Queue::SkillApproval => runtime.skills().discard(id),
    };
    gone.then_some(()).ok_or_else(|| missing(id))
}

/// A write that went through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub id: String,
    pub kind: &'static str,
    pub message: String,
}

fn missing(id: &str) -> Failure {
    Failure::Missing(format!(
        "No staged item {id}. It may already have been applied or rejected."
    ))
}

/// Every waiting write, oldest first.
pub async fn list(runtime: &Runtime) -> Vec<Item> {
    let (store, skills) = (runtime.staging(), runtime.skills());
    tokio::task::spawn_blocking(move || store.list().iter().map(|i| view(&skills, i)).collect())
        .await
        .unwrap_or_default()
}

/// Applies a waiting write.
pub async fn apply(runtime: &Runtime, id: &str) -> Result<Done, Failure> {
    let store = runtime.staging();
    let owned = id.to_string();
    let item = tokio::task::spawn_blocking(move || store.get(&owned))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| missing(id))?;
    match runtime.apply_staged(id).await {
        Applied::Done(message) => Ok(Done {
            id: item.id,
            kind: item.kind.name(),
            message,
        }),
        Applied::Failed { error, .. } => Err(Failure::Conflict(format!(
            "Could not apply this change: {error} It stays in the list; reject it if it is no longer wanted."
        ))),
        Applied::Missing => Err(missing(id)),
    }
}

/// Drops a waiting write.
pub async fn reject(runtime: &Runtime, id: &str) -> Result<Done, Failure> {
    let store = runtime.staging();
    let owned = id.to_string();
    let item = tokio::task::spawn_blocking(move || store.reject(&owned))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| missing(id))?;
    Ok(Done {
        id: item.id,
        kind: item.kind.name(),
        message: String::new(),
    })
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn a_waiting_write_is_named_in_the_users_words() {
        let said = |changes: Changes| title(&changes).unwrap();
        let skill = |ops: &[(&str, &str)]| {
            Changes::Skill(ops.iter().map(|(a, n)| (a.to_string(), n.to_string())).collect())
        };
        assert_eq!(said(Changes::Memory(Target::Memory, 1)), "Change to memory");
        assert_eq!(said(Changes::Memory(Target::Memory, 2)), "Two changes to memory");
        assert_eq!(said(Changes::Memory(Target::User, 3)), "Three changes to your profile");
        assert_eq!(
            said(skill(&[("patch", "release-checklist")])),
            "Change to the skill release-checklist"
        );
        assert_eq!(said(skill(&[("edit", "a"), ("patch", "a")])), "Two changes to the skill a");
        assert_eq!(said(skill(&[("create", "a"), ("write_file", "a")])), "New skill a");
        assert_eq!(said(skill(&[("delete", "a")])), "Delete the skill a");
        assert_eq!(
            said(skill(&[("edit", "deploy"), ("patch", "ship")])),
            "Changes to the skills deploy and ship"
        );
        // What a write over several skills takes away is in its title.
        assert_eq!(
            said(skill(&[("edit", "x"), ("delete", "a"), ("delete", "b")])),
            "Delete the skills a and b; change the skill x"
        );
        assert_eq!(
            said(skill(&[("create", "x"), ("write_file", "x"), ("archive", "a")])),
            "New skill x; archive the skill a"
        );
        assert_eq!(title(&Changes::Unknown), None);
    }
}
