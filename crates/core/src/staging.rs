//! The writes waiting for the user. While a session is tainted (it has read untrusted content),
//! the agent's memory and skill writes are kept in `staging/` instead of being saved
//! (`hermes_tools::staging`); these calls are how the user reviews them: list, apply, reject.
//!
//! **Ours, not Hermes's contract** (Hermes has no taint tracking): the page ignores a method it
//! doesn't know, and an older page never calls these. The page's shapes (`staging.list`,
//! `staging.apply`, `staging.reject` and the REST mirror) are `crates/desktop/src/staging.rs`.
//!
//! - Apply: the write goes through the memory or skill store like a direct one, with its limits,
//!   threat scan and checks that what it was reviewed against is unchanged. When it can't be
//!   applied the item stays listed with the error.
//! - An unknown id, or one that can't be a staged item's, is [`Failure::Missing`].
//!
//! **The two older approval queues.** With `memory.write_approval` (or `skills.write_approval`)
//! on, and for a background review's unattended removals, the memory and skill stores hold a
//! write in their own `pending/` queue instead of the staging area. [`waiting`] lists all three
//! so a screen can show everything that waits; [`apply_waiting`] and [`discard_waiting`] act on
//! one. Their diff is made when listed (the memory ops are pinned to the entry they were made
//! against; a skill batch is planned against the files as they are now), and an apply is refused
//! when that diff is no longer the one the user saw. A skill batch is then written pinned to the
//! files that diff was made from, checked under the skill store's write lock, so nothing written
//! after the user's diff is overwritten. The page's `staging.*` calls ([`list`],
//! [`apply`], [`reject`]) are unchanged and know the staging area only. Hermes:
//! `tools/write_approval.py` (the old queue).

use hermes_runtime::Runtime;
use hermes_tools::staging::{Applied, StagedItem, display_line, display_text, memory_diff};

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
    /// `"pending"` or `"stale"`.
    pub status: &'static str,
    pub error: Option<String>,
}

fn view(item: &StagedItem) -> Item {
    Item {
        id: item.id.clone(),
        kind: item.kind.name(),
        summary: item.summary(),
        diff: display_text(&item.diff),
        reason: display_line(&item.reason),
        session_id: display_line(&item.session_id),
        sources: item.sources.iter().map(|s| display_line(s)).collect(),
        created: item.created,
        status: item.status.name(),
        error: item.error.as_deref().map(display_text),
    }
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

fn queued_memory(write: &hermes_memory::PendingWrite) -> Item {
    Item {
        id: write.id.clone(),
        kind: "memory",
        summary: display_line(&format!(
            "{} {}",
            write
                .operations
                .iter()
                .map(|o| o.action.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            write.target.label()
        )),
        diff: display_text(&memory_diff(
            write.target,
            &write.operations,
            &write.extras,
        )),
        reason: "held for your approval".into(),
        session_id: String::new(),
        sources: Vec::new(),
        created: write.created_at,
        status: "pending",
        error: None,
    }
}

fn queued_skill(runtime: &Runtime, write: &hermes_tools::PendingSkillWrite) -> Item {
    let summary = display_line(&format!(
        "skill: {}",
        write
            .operations
            .iter()
            .map(|o| format!("{} {}", o.action, o.name))
            .collect::<Vec<_>>()
            .join(", ")
    ));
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
            item: view(item),
        })
        .collect();
    all.extend(runtime.memory().pending().iter().map(|write| Waiting {
        queue: Queue::MemoryApproval,
        item: queued_memory(write),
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

/// Applies a waiting write of any queue. `seen_diff` is the diff the user approved: an apply
/// whose diff is another one by now is refused. Blocking work runs off the async workers.
pub async fn apply_waiting(
    runtime: &std::sync::Arc<Runtime>,
    queue: Queue,
    id: &str,
    seen_diff: &str,
) -> Result<Done, Failure> {
    let (shared, owned) = (runtime.clone(), id.to_string());
    let found = tokio::task::spawn_blocking(move || {
        waiting(&shared)
            .into_iter()
            .find(|w| w.queue == queue && w.item.id == owned)
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| missing(id))?;
    if found.item.diff != seen_diff {
        return Err(Failure::Conflict(CHANGED.into()));
    }
    if queue == Queue::Staging {
        return apply(runtime, id).await;
    }
    let (shared, owned, seen) = (runtime.clone(), id.to_string(), seen_diff.to_string());
    let result = tokio::task::spawn_blocking(move || match queue {
        // The memory queue's ops are pinned to the entries they were made against.
        Queue::MemoryApproval => Ok(shared.memory().approve(&owned)),
        _ => approve_skill_write(&shared, &owned, &seen),
    })
    .await
    .map_err(|e| Failure::Conflict(format!("The write did not finish: {e}.")))??;
    if result["success"] == true {
        Ok(Done {
            id: found.item.id,
            kind: found.item.kind,
            message: result["message"].as_str().unwrap_or_default().to_string(),
        })
    } else {
        Err(Failure::Conflict(format!(
            "Could not apply this change: {} It stays in the list; discard it if it is no longer wanted.",
            result["error"].as_str().unwrap_or("the write failed.")
        )))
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
    seen_diff: &str,
) -> Result<serde_json::Value, Failure> {
    let skills = runtime.skills();
    let record = skills
        .pending()
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| missing(id))?;
    let plan = skills
        .plan(&record.operations)
        .map_err(|why| Failure::Conflict(display_text(&why)))?;
    if display_text(&plan.diff) != seen_diff {
        return Err(Failure::Conflict(CHANGED.into()));
    }
    let result = skills
        .apply_staged(&record.operations, record.origin, &plan.bases)
        .map_err(|hermes_tools::StagedSkillError::Stale(why)| {
            Failure::Conflict(format!("{CHANGED} ({})", display_text(&why)))
        })?;
    if result["success"] == true {
        skills.discard(id);
    }
    Ok(result)
}

/// Drops a waiting write of any queue without applying it. Blocking.
pub fn discard_waiting(runtime: &Runtime, queue: Queue, id: &str) -> Result<(), Failure> {
    if !hermes_tools::staging::valid_id(id) && !(id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())) {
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
    let store = runtime.staging();
    let items = tokio::task::spawn_blocking(move || store.list())
        .await
        .unwrap_or_default();
    items.iter().map(view).collect()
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
