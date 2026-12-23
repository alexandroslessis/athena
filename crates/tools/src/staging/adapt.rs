//! Adapting a waiting write that no longer fits the text: what a model is shown, what it may
//! answer, and the new item its answer becomes. The request itself is the runtime's
//! (`athena_runtime`'s `adapt.rs`); nothing here talks to a model.
//!
//! The model's answer is untrusted, and so is what it read. It can only say what the waiting write
//! already could: change the files that write touched, or the entries it named, one for one. Those
//! operations go through the same checks as any staged write (validation, limits, threat scan) and
//! become **a new item with its own diff** in the place of the old one, which the user reviews
//! like any other. The new item keeps who asked, why it waits and what was read (`session_id`,
//! `reason`, `sources`), so a write that came from untrusted content stays marked as one, and
//! nothing is ever applied from here.
//!
//! What the write removes (a file, a skill that moves to the archive, a memory entry) is not the
//! model's to add or leave out: it stays part of the adapted write, in its diff.

use athena_memory::{MemoryStore, Operation, word_set};
use serde_json::{Value, json};

use super::rebase::{self, entries_now, repin};
use super::together::says_something;
use super::{
    DEMOTE, Kind, MemoryPayload, SkillPayload, StagedItem, StagingStore, Status, display_text,
    lock, memory_diff, new_id,
};
use crate::redact::{Source, redact};
use crate::skill_manage::{ARCHIVE_ACTION, MAX_BATCH_OPS, SkillOp, fingerprint};
use crate::skills::SkillStore;

/// Memory entries a model is shown at most, the likeliest first.
const MAX_ENTRIES: usize = 30;

/// A file as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct FileNow {
    /// `<skill>/<file>`: how the model names it.
    pub path: String,
    /// `None`: it does not exist.
    pub text: Option<String>,
    skill: String,
    file: String,
}

/// The current text a waiting write has to fit.
#[derive(Clone, Debug, PartialEq)]
pub enum Now {
    Skill {
        files: Vec<FileNow>,
        /// What the write removes besides, a line each.
        removals: Vec<String>,
    },
    Memory {
        /// The changes whose entry is gone, a line each, in the order they are answered.
        changes: Vec<String>,
        /// The entries they may go to, the likeliest first.
        entries: Vec<String>,
    },
}

/// What a model is given to adapt a waiting write.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub reason: String,
    /// The write as it was staged.
    pub diff: String,
    pub now: Now,
    /// Which current text this is: an answer is only worth something for the same one.
    at: String,
}

/// One change of a model's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// A skill's file, as [`FileNow::path`].
    pub file: Option<String>,
    /// A memory entry, by its number (from 1).
    pub entry: Option<usize>,
    /// The exact text to replace in the file...
    pub old: Option<String>,
    /// ...and what replaces it.
    pub new: Option<String>,
    /// The whole new text of the file or entry instead.
    pub content: Option<String>,
}

/// A checked answer: what the new item will hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Adapted {
    op: Value,
    pub diff: String,
}

fn damaged(e: serde_json::Error) -> String {
    format!("This staged item is damaged: {e}.")
}

fn removes(op: &SkillOp) -> bool {
    matches!(op.action.as_str(), "remove_file" | "delete" | ARCHIVE_ACTION)
}

/// The file of its skill an op touches.
fn file_of(op: &SkillOp) -> &str {
    match op.action.as_str() {
        "patch" | "write_file" | "remove_file" => op.file_path.as_deref().unwrap_or("SKILL.md"),
        _ => "SKILL.md",
    }
}

/// The files `ops` touch, as they are now, each once.
fn files_now(skills: &SkillStore, ops: &[SkillOp]) -> Result<Vec<FileNow>, String> {
    let mut files: Vec<FileNow> = Vec::new();
    for op in ops {
        let file = file_of(op);
        if files.iter().any(|f| f.skill == op.name && f.file == file) {
            continue;
        }
        let Some(entry) = skills.find_any_for(op.project.as_deref(), &op.name) else {
            return Err(format!("Skill '{}' no longer exists.", op.name));
        };
        if entry.external {
            return Err(format!("Skill '{}' is in a read-only folder.", op.name));
        }
        if file != "SKILL.md"
            && let Some(error) = crate::skill_manage::validate_file_path(file)
        {
            return Err(error);
        }
        // What a link in the skill's folder leads to is not the skill's, and must not be sent.
        let target = entry.dir.join(file);
        if let Err(refused) = skills.inside(&entry, &target) {
            return Err(refused["error"].as_str().unwrap_or("The file can't be read.").to_string());
        }
        let text = match std::fs::read(target) {
            Ok(bytes) => Some(
                String::from_utf8(bytes)
                    .map_err(|_| format!("'{}/{file}' is not a text file.", op.name))?,
            ),
            Err(_) => None,
        };
        files.push(FileNow {
            path: format!("{}/{file}", op.name),
            text,
            skill: op.name.clone(),
            file: file.to_string(),
        });
    }
    Ok(files)
}

fn stamp_files(files: &[FileNow]) -> String {
    let each: Vec<String> = files
        .iter()
        .map(|f| match &f.text {
            Some(text) => format!("{}={}", f.path, fingerprint(text.as_bytes())),
            None => format!("{}=none", f.path),
        })
        .collect();
    fingerprint(each.join("\n").as_bytes())
}

fn stamp_entries(entries: &[String]) -> String {
    fingerprint(entries.join(athena_memory::ENTRY_DELIMITER).as_bytes())
}

/// Which text `item` stands against now; `None` when it can't be read.
fn stamp(item: &StagedItem, memory: &MemoryStore, skills: &SkillStore) -> Option<String> {
    match item.kind {
        Kind::Skill => {
            let payload: SkillPayload = serde_json::from_value(item.op.clone()).ok()?;
            Some(stamp_files(&files_now(skills, &payload.operations).ok()?))
        }
        Kind::Memory => {
            let payload: MemoryPayload = serde_json::from_value(item.op.clone()).ok()?;
            let entries = entries_now(memory, payload.target, &payload.extras);
            Some(stamp_entries(&entries))
        }
    }
}

/// Whether a model found that the text as it is now already says what `item` would write.
pub(super) fn already_there(item: &StagedItem, memory: &MemoryStore, skills: &SkillStore) -> bool {
    item.already.is_some() && stamp(item, memory, skills) == item.already
}

/// A masked value must not come back as text to write, and a secret does not leave for a side job.
fn unmasked<'a>(what: &str, text: &'a str) -> Result<&'a str, String> {
    if redact(text, Source::File { secret_file: false }) == text {
        Ok(text)
    } else {
        Err(format!(
            "{what} holds something that looks like a secret, so it is not sent to the model."
        ))
    }
}

/// What to show a model for `item`. `Err`: why it can't be adapted (a sentence for the user).
/// Blocking.
pub fn material(
    item: &StagedItem,
    memory: &MemoryStore,
    skills: &SkillStore,
) -> Result<Material, String> {
    let (now, at) = match item.kind {
        Kind::Skill => {
            let payload: SkillPayload =
                serde_json::from_value(item.op.clone()).map_err(damaged)?;
            let files = files_now(skills, &payload.operations)?;
            for file in &files {
                unmasked(&format!("'{}'", file.path), file.text.as_deref().unwrap_or_default())?;
            }
            let at = stamp_files(&files);
            let removals = payload
                .operations
                .iter()
                .filter(|op| removes(op))
                .map(|op| match op.action.as_str() {
                    "remove_file" => format!("removes the file {}/{}", op.name, file_of(op)),
                    "delete" => format!("deletes the skill {}", op.name),
                    _ => format!("moves the skill {} to the archive", op.name),
                })
                .collect();
            (Now::Skill { files, removals }, at)
        }
        Kind::Memory => {
            let payload: MemoryPayload =
                serde_json::from_value(item.op.clone()).map_err(damaged)?;
            let now = repin(memory, payload.target, &payload.operations, &payload.extras);
            if now.entries.is_empty() {
                return Err("There is no entry left to change.".into());
            }
            let changes = now.lost.iter().map(|&i| describe(&now.ops[i])).collect();
            let at = stamp_entries(&now.entries);
            let entries = likeliest(&now.entries, &now.ops, &now.lost);
            for entry in &entries {
                unmasked("An entry of this memory", entry)?;
            }
            (Now::Memory { changes, entries }, at)
        }
    };
    Ok(Material {
        reason: redact(&item.reason, Source::File { secret_file: false }),
        diff: unmasked("This change", &item.diff)?.to_string(),
        now,
        at,
    })
}

fn describe(op: &Operation) -> String {
    let entry = op.matched_entry.as_deref().unwrap_or_default();
    let quoted = |text: &str| json!(text).to_string();
    let content = op.content.as_deref().unwrap_or_default();
    match op.action.as_str() {
        "remove" => format!("removes the entry {}", quoted(entry)),
        DEMOTE => format!("moves the entry {} to the archive", quoted(entry)),
        "replace" => format!("changes the entry {} to {}", quoted(entry), quoted(content.trim())),
        _ => {
            let old = op.old_text.as_deref().unwrap_or_default();
            let new = entry.replacen(old, content, 1);
            format!("changes the entry {} to {}", quoted(entry), quoted(&new))
        }
    }
}

/// At most [`MAX_ENTRIES`] of `entries`, those sharing most words with the `lost` operations first.
fn likeliest(entries: &[String], ops: &[Operation], lost: &[usize]) -> Vec<String> {
    let wanted: std::collections::HashSet<String> = lost
        .iter()
        .flat_map(|&i| {
            let op = &ops[i];
            word_set(&format!(
                "{} {}",
                op.matched_entry.as_deref().unwrap_or_default(),
                op.content.as_deref().unwrap_or_default()
            ))
        })
        .collect();
    let mut ranked: Vec<(usize, &String)> = entries
        .iter()
        .map(|entry| (word_set(entry).intersection(&wanted).count(), entry))
        .collect();
    ranked.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
    ranked
        .into_iter()
        .take(MAX_ENTRIES)
        .map(|(_, entry)| entry.clone())
        .collect()
}

const MOVED_ON: &str = "The text changed while the model worked on it. Try again.";

/// Why an answer is not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unusable {
    /// The answer itself (worth telling the model once).
    Answer(String),
    /// The text moved on under it (asking again with the old text is no use).
    MovedOn(String),
}

/// Checks a model's answer to `material` and makes the write of it. Blocking; writes nothing.
pub fn check(
    item: &StagedItem,
    material: &Material,
    changes: &[Change],
    memory: &MemoryStore,
    skills: &SkillStore,
) -> Result<Adapted, Unusable> {
    if stamp(item, memory, skills).as_deref() != Some(material.at.as_str()) {
        return Err(Unusable::MovedOn(MOVED_ON.into()));
    }
    match &material.now {
        Now::Skill { files, .. } => skill_write(item, files, changes, skills),
        Now::Memory { entries, .. } => memory_write(item, entries, changes, memory),
    }
    .map_err(|why| {
        if why == MOVED_ON {
            Unusable::MovedOn(why)
        } else {
            Unusable::Answer(why)
        }
    })
}

fn skill_write(
    item: &StagedItem,
    files: &[FileNow],
    changes: &[Change],
    skills: &SkillStore,
) -> Result<Adapted, String> {
    let mut payload: SkillPayload = serde_json::from_value(item.op.clone()).map_err(damaged)?;
    let removals: Vec<SkillOp> = payload.operations.iter().filter(|o| removes(o)).cloned().collect();
    if changes.is_empty() && removals.is_empty() {
        return Err("'changes' is empty".into());
    }
    let mut ops: Vec<SkillOp> = Vec::new();
    for change in changes {
        let named = change.file.as_deref().unwrap_or_default();
        let Some(file) = files.iter().find(|f| f.path == named) else {
            let shown: String = named.chars().take(80).collect();
            return Err(format!("'{shown}' is not one of the files listed"));
        };
        // Who asked for the write stays what it was: the staged op of that file, else of that skill.
        let from = payload
            .operations
            .iter()
            .filter(|o| o.name == file.skill)
            .max_by_key(|o| file_of(o) == file.file);
        let mut op = SkillOp {
            name: file.skill.clone(),
            source: from
                .and_then(|o| o.source.clone())
                .or_else(|| payload.operations.iter().find_map(|o| o.source.clone())),
            project: from.and_then(|o| o.project.clone()),
            ..Default::default()
        };
        let skill_md = file.file == "SKILL.md";
        let path = (!skill_md).then(|| file.file.clone());
        match (&change.content, &change.old, &change.new) {
            (Some(content), None, None) if skill_md => {
                op.action = "edit".into();
                op.content = Some(content.clone());
            }
            (Some(content), None, None) => {
                op.action = "write_file".into();
                op.file_path = path;
                op.file_content = Some(content.clone());
            }
            (None, Some(old), Some(new)) => {
                op.action = "patch".into();
                op.file_path = path;
                op.old_string = Some(old.clone());
                op.new_string = Some(new.clone());
            }
            _ => {
                return Err(format!(
                    "a change of {named} needs either 'old' and 'new', or 'content'"
                ));
            }
        }
        ops.push(op);
    }
    // The parts the answer leaves out: they stay as they were staged where the file did not change,
    // and are never dropped without a word (the old item goes, and a merge would archive a skill
    // whose text went nowhere).
    let mut kept: Vec<SkillOp> = Vec::new();
    for op in payload.operations.iter().filter(|o| !removes(o)) {
        let touches = |f: &&FileNow| f.skill == op.name && f.file == file_of(op);
        let Some(file) = files.iter().find(touches) else { continue };
        if changes.iter().any(|c| c.file.as_deref() == Some(file.path.as_str())) {
            continue;
        }
        let staged_on = payload
            .bases
            .iter()
            .find(|b| b.skill == file.skill && b.file == file.file)
            .and_then(|b| b.fingerprint.clone());
        if staged_on != file.text.as_ref().map(|t| fingerprint(t.as_bytes())) {
            return Err(format!(
                "the proposed change is also about '{}', which has changed too: give its change as well",
                file.path
            ));
        }
        kept.push(op.clone());
    }
    if kept.len() + ops.len() + removals.len() > MAX_BATCH_OPS {
        return Err(format!("at most {MAX_BATCH_OPS} changes fit in one answer"));
    }
    ops.splice(0..0, kept);
    ops.extend(removals);
    let plan = skills.plan(&ops)?;
    // Read again by the plan: it must have been the text the model was shown.
    for base in &plan.bases {
        let shown = files
            .iter()
            .find(|f| f.skill == base.skill && f.file == base.file)
            .and_then(|f| f.text.as_deref())
            .map(|text| fingerprint(text.as_bytes()));
        if shown != base.fingerprint {
            return Err(MOVED_ON.into());
        }
    }
    let diff = display_text(&plan.diff);
    if !says_something(&diff) {
        return Err("the changes leave the text as it is; if it already says this, answer \"already\"".into());
    }
    payload.operations = ops;
    payload.bases = plan.bases;
    Ok(Adapted {
        op: json!(payload),
        diff,
    })
}

fn memory_write(
    item: &StagedItem,
    entries: &[String],
    changes: &[Change],
    memory: &MemoryStore,
) -> Result<Adapted, String> {
    let mut payload: MemoryPayload = serde_json::from_value(item.op.clone()).map_err(damaged)?;
    let now = repin(memory, payload.target, &payload.operations, &payload.extras);
    if changes.len() != now.lost.len() {
        return Err(format!(
            "'changes' needs exactly {} item(s), one for each change listed",
            now.lost.len()
        ));
    }
    let mut ops = now.ops;
    for (&index, change) in now.lost.iter().zip(changes) {
        let entry = change
            .entry
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| entries.get(n))
            .ok_or("'entry' must be the number of one of the entries listed")?;
        let op = &mut ops[index];
        op.old_text = Some(entry.clone());
        op.matched_entry = Some(entry.clone());
        if matches!(op.action.as_str(), "remove" | DEMOTE) {
            if change.content.is_some() {
                return Err("a change that removes an entry takes no 'content'".into());
            }
            continue;
        }
        let content = change.content.as_deref().map(str::trim).unwrap_or_default();
        if content.is_empty() {
            return Err("'content' must be the whole new entry".into());
        }
        if content == entry {
            return Err("the change leaves the entry as it is; if it already says this, answer \"already\"".into());
        }
        op.action = "patch".into();
        op.content = Some(content.to_string());
    }
    // `demote` is not an operation of the store's batches; its entry was checked above.
    if ops.iter().all(|op| op.action != DEMOTE) {
        let dry = memory.resolve_ext(payload.target, &ops, &payload.extras);
        if dry["success"] != json!(true) {
            return Err(dry["error"].as_str().unwrap_or("the memory refused it").to_string());
        }
    }
    let diff = display_text(&memory_diff(payload.target, &ops, &payload.extras));
    payload.operations = ops;
    Ok(Adapted {
        op: json!(payload),
        diff,
    })
}

impl StagingStore {
    /// Puts the adapted write in the place of `item`: a new item, so nothing shown for the old one
    /// can approve it. Refused when `item` was applied, discarded or replaced meanwhile. Blocking.
    pub fn replace(&self, item: &StagedItem, adapted: Adapted) -> Result<StagedItem, String> {
        let _guard = lock();
        let old = self.still_waiting(item)?;
        let new = StagedItem {
            id: new_id(),
            op: adapted.op,
            diff: adapted.diff,
            status: Status::Pending,
            error: None,
            adapted: true,
            already: None,
            ..old
        };
        self.write(&new)?;
        if let Err(e) = std::fs::remove_file(self.path(&item.id)) {
            // Never both: they say the same thing.
            let _ = std::fs::remove_file(self.path(&new.id));
            return Err(format!("Could not save it: {e}"));
        }
        Ok(new)
    }

    /// Notes on `item` that the text `material` showed already says what it would write. The item
    /// stays, for the user to discard; the note lapses when that text changes. Blocking.
    pub fn mark_already(&self, item: &StagedItem, material: &Material) -> Result<(), String> {
        let _guard = lock();
        let mut waiting = self.still_waiting(item)?;
        waiting.already = Some(material.at.clone());
        self.write(&waiting)
    }

    fn still_waiting(&self, item: &StagedItem) -> Result<StagedItem, String> {
        self.get(&item.id)
            .filter(|now| now.op == item.op)
            .ok_or_else(|| "This change no longer waits.".to_string())
    }
}

/// Whether adapting `item` makes sense now: it is in conflict, there is a text to adapt it to, and
/// no model said yet that the text has it.
pub fn wanted(fit: &rebase::Fit) -> bool {
    matches!(fit, rebase::Fit::Conflict { gone: false, .. })
}

#[cfg(test)]
#[path = "adapt_tests.rs"]
mod tests;
