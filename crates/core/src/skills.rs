//! Settings ▸ Skills: the installed skills, their on/off switches, and reading, creating
//! and editing them from the app.
//!
//! The skill hub (`/api/skills/hub/*`, `tools/skills_hub*.py`) isn't ported: the gateway's routes
//! answer with no sources and no official catalog, and installing says so.
//!
//! Typed calls and [`SkillError`].
//!
//! Skill folders (CP10.12): the outside folders whose skills join the catalog. The config record
//! keeps the folders the user added (`skills.folders`) and the well-known ones they switched off
//! (`skills.folders_off`); [`apply_config`] turns the two into the store's list. A change reaches
//! the skills index of threads started after it (an open thread's prompt is never rewritten).
//!
//! The native screen also reads each skill's curator record ([`curation`]), its files
//! ([`detail`], [`file`]) and pins, archives and restores skills ([`set_pinned`], [`archive`],
//! [`restore`]) through the skill store's own rules.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use athena_tools::curator::{SkillRecord, SkillState};
use athena_tools::skill_folders::{self, WELL_KNOWN_FOLDERS};
use athena_tools::skills::SkillEntry;
use athena_tools::{SkillOp, SkillStore, SkillsConfig};
use serde_json::Value;

use crate::config::ConfigRecord;

const DISABLED_KEY: &str = "skills.disabled";
const FOLDERS_KEY: &str = "skills.folders";
const FOLDERS_OFF_KEY: &str = "skills.folders_off";

/// Why a skill call failed. The gateway answers 400 and 404 for these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillError {
    /// The request is wrong (a missing name, a refused write).
    Invalid(String),
    /// No such skill (or it has no SKILL.md).
    NotFound(String),
}

impl SkillError {
    pub fn message(&self) -> &str {
        match self {
            SkillError::Invalid(m) | SkillError::NotFound(m) => m,
        }
    }
}

impl std::fmt::Display for SkillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for SkillError {}

/// The disabled skills as Settings stores them (`skills.disabled`).
fn disabled(config: &ConfigRecord) -> BTreeSet<String> {
    names(config, DISABLED_KEY)
}

/// A list of strings of the config record.
fn names(config: &ConfigRecord, key: &str) -> BTreeSet<String> {
    config
        .value(key)
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Puts the stored switches and skill folders on the runtime's skill store (at startup and after
/// a change).
pub fn apply_config(store: &SkillStore, config: &ConfigRecord) {
    let current = store.config();
    store.set_config(SkillsConfig {
        disabled: disabled(config),
        external_dirs: listed(store, config, current.home.as_deref())
            .into_iter()
            .filter(|f| f.on)
            .map(|f| f.path)
            .collect(),
        ..current
    });
}

/// The folders the user added, in the order they were added.
fn added(config: &ConfigRecord) -> Vec<PathBuf> {
    config
        .value(FOLDERS_KEY)
        .as_array()
        .map(|list| list.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
        .unwrap_or_default()
}

struct Listed {
    path: PathBuf,
    /// The entry of [`WELL_KNOWN_FOLDERS`] it is.
    well_known: Option<&'static str>,
    on: bool,
}

/// The skill folders in the order they win a name: the user's own additions, then the well-known
/// ones that are not already among them. A folder that is, or holds, the data folder is left out.
fn listed(store: &SkillStore, config: &ConfigRecord, home: Option<&Path>) -> Vec<Listed> {
    let data = skill_folders::folder_key(store.root());
    let mut seen = HashSet::from([data]);
    let mut out = Vec::new();
    for path in added(config) {
        if seen.insert(skill_folders::folder_key(&path)) {
            out.push(Listed { path, well_known: None, on: true });
        }
    }
    let off = names(config, FOLDERS_OFF_KEY);
    for relative in WELL_KNOWN_FOLDERS {
        let Some(home) = home else { break };
        let path = skill_folders::well_known_path(home, relative);
        if seen.insert(skill_folders::folder_key(&path)) {
            out.push(Listed { path, well_known: Some(relative), on: !off.contains(relative) });
        }
    }
    out
}

/// A folder's name on screen: `~\.claude\skills` under the home folder, else its full path.
pub fn folder_label(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// One line of Settings ▸ Skills ▸ Skill folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillFolder {
    pub path: PathBuf,
    pub label: String,
    /// One of the well-known folders: it can be switched off, not removed.
    pub well_known: bool,
    pub on: bool,
    /// The folder is there.
    pub found: bool,
    /// The skills in it that may be loaded.
    pub skills: usize,
    /// How many of those a skill of the same name comes before.
    pub hidden: usize,
    /// The skills the security scan and the other checks left out, each as its folder below this
    /// one (`a/b`), so the page can name them.
    pub left_out: Vec<String>,
}

/// The skill folders with what each holds: the user's additions (there or not), then the
/// well-known ones that exist. Reads the folders: call it off the async workers.
pub fn folders(store: &SkillStore, config: &ConfigRecord) -> Vec<SkillFolder> {
    let home = store.config().home;
    // The names already taken, starting with the user's own library.
    let mut taken: HashSet<String> = store
        .catalog_all()
        .into_iter()
        .filter(|s| !s.external)
        .map(|s| s.name)
        .collect();
    listed(store, config, home.as_deref())
        .into_iter()
        .filter_map(|folder| {
            let found = folder.path.is_dir();
            if !found && folder.well_known.is_some() {
                return None;
            }
            let (entries, left_out) = skill_folders::inspect(&folder.path);
            let hidden = entries.iter().filter(|e| taken.contains(&e.name)).count();
            if folder.on {
                taken.extend(entries.iter().map(|e| e.name.clone()));
            }
            Some(SkillFolder {
                label: folder_label(&folder.path, home.as_deref()),
                well_known: folder.well_known.is_some(),
                on: folder.on,
                found,
                skills: entries.len(),
                hidden: if folder.on { hidden } else { 0 },
                left_out,
                path: folder.path,
            })
        })
        .collect()
}

fn store_folders(
    store: &SkillStore,
    config: &ConfigRecord,
    key: &str,
    value: Value,
) -> Result<(), SkillError> {
    config.try_set_value(key, value).map_err(SkillError::Invalid)?;
    apply_config(store, config);
    Ok(())
}

/// Adds a skill folder of the user's choice.
pub fn add_folder(
    store: &SkillStore,
    config: &ConfigRecord,
    path: &Path,
) -> Result<(), SkillError> {
    let home = store.config().home;
    let data_dir = store.root().parent().unwrap_or(store.root());
    if let Some(why) = skill_folders::refuse_folder(path, data_dir, home.as_deref()) {
        return Err(SkillError::Invalid(why));
    }
    let new = skill_folders::folder_key(path);
    if listed(store, config, home.as_deref())
        .iter()
        .any(|f| skill_folders::folder_key(&f.path) == new)
    {
        return Err(SkillError::Invalid("That folder is already in the list.".into()));
    }
    let mut list = added(config);
    list.push(path.to_path_buf());
    store_folders(store, config, FOLDERS_KEY, serde_json::json!(list))
}

/// Takes an added folder off the list (nothing on disk changes).
pub fn remove_folder(
    store: &SkillStore,
    config: &ConfigRecord,
    path: &Path,
) -> Result<(), SkillError> {
    let mut list = added(config);
    let before = list.len();
    list.retain(|p| p != path);
    if list.len() == before {
        return Err(SkillError::NotFound("That folder is not in the list.".into()));
    }
    store_folders(store, config, FOLDERS_KEY, serde_json::json!(list))
}

/// Switches a well-known folder on or off.
pub fn set_folder_enabled(
    store: &SkillStore,
    config: &ConfigRecord,
    path: &Path,
    on: bool,
) -> Result<(), SkillError> {
    let home = store.config().home;
    let relative = listed(store, config, home.as_deref())
        .into_iter()
        .find(|f| f.path == path)
        .and_then(|f| f.well_known)
        .ok_or_else(|| SkillError::NotFound("That is not one of the well-known folders.".into()))?;
    let mut off = names(config, FOLDERS_OFF_KEY);
    if on {
        off.remove(relative);
    } else {
        off.insert(relative.to_string());
    }
    store_folders(store, config, FOLDERS_OFF_KEY, serde_json::json!(off))
}

/// One installed skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub category: String,
    pub enabled: bool,
    /// Views plus uses.
    pub usage: u64,
    /// `"bundled"`, `"external"` or `"agent"` (learned or hand-made: the ones the user may edit
    /// or delete). the order is hub > bundled > external > agent; nothing here is from the
    /// hub.
    pub provenance: &'static str,
    /// The skill folder an `"external"` one comes from, as the screen names it.
    pub folder: Option<String>,
}

/// Every installed skill, disabled ones included.
pub fn list(store: &SkillStore) -> Vec<SkillInfo> {
    let SkillsConfig { disabled, home, .. } = store.config();
    store
        .catalog_all()
        .into_iter()
        .map(|skill| {
            let (views, uses) = store.usage(&skill.name);
            let provenance = if store.is_bundled(&skill.dir) {
                "bundled"
            } else if skill.external {
                "external"
            } else {
                "agent"
            };
            SkillInfo {
                enabled: !disabled.contains(&skill.name),
                usage: views + uses,
                provenance,
                folder: skill
                    .folder
                    .as_deref()
                    .map(|folder| folder_label(folder, home.as_deref())),
                description: skill.description,
                category: skill.category.unwrap_or_default(),
                name: skill.name,
            }
        })
        .collect()
}

/// Switches a skill on or off and puts the change on the store.
pub fn toggle(
    store: &SkillStore,
    config: &ConfigRecord,
    name: &str,
    enabled: bool,
) -> Result<(), SkillError> {
    if name.is_empty() {
        return Err(SkillError::Invalid("name is required".into()));
    }
    let mut names = disabled(config);
    if enabled {
        names.remove(name);
    } else {
        names.insert(name.to_string());
    }
    config.set_value(DISABLED_KEY, serde_json::json!(names));
    apply_config(store, config);
    Ok(())
}

/// [`toggle`] that says when the switch could not be saved (and changes nothing then).
pub fn try_toggle(
    store: &SkillStore,
    config: &ConfigRecord,
    name: &str,
    enabled: bool,
) -> Result<(), SkillError> {
    if name.is_empty() {
        return Err(SkillError::Invalid("name is required".into()));
    }
    let mut names = disabled(config);
    if enabled {
        names.remove(name);
    } else {
        names.insert(name.to_string());
    }
    config
        .try_set_value(DISABLED_KEY, serde_json::json!(names))
        .map_err(SkillError::Invalid)?;
    apply_config(store, config);
    Ok(())
}

/// What the curator knows of a skill.
#[derive(Debug, Clone, PartialEq)]
pub struct Curation {
    /// `"active"`, `"stale"` or `"archived"`.
    pub state: &'static str,
    /// Pinned skills are never touched by the curator.
    pub pinned: bool,
    /// The curator may mark it stale and archive it (the background review made it, or the user
    /// handed it over).
    pub managed: bool,
    pub views: u64,
    pub uses: u64,
    pub patches: u64,
    /// The latest load, attachment, view or patch (RFC 3339).
    pub last_activity: Option<String>,
    /// Share of the recorded uses whose turn went well.
    pub clean_rate: Option<f64>,
}

impl Default for Curation {
    fn default() -> Self {
        curation_of(&SkillRecord::default())
    }
}

fn curation_of(record: &SkillRecord) -> Curation {
    Curation {
        state: match record.state {
            SkillState::Active => "active",
            SkillState::Stale => "stale",
            SkillState::Archived => "archived",
        },
        pinned: record.pinned,
        managed: record.curator_managed(),
        views: record.views,
        uses: record.uses,
        patches: record.patches,
        last_activity: record.last_activity().map(|t| t.to_rfc3339()),
        clean_rate: record.clean_rate,
    }
}

/// Every skill's curator record by name (one read of `.usage.json`); a skill without one has
/// the default (active).
pub fn curation(store: &SkillStore) -> HashMap<String, Curation> {
    store
        .records()
        .iter()
        .map(|(name, record)| (name.clone(), curation_of(record)))
        .collect()
}

/// The most of a skill's file the screen reads.
pub const MAX_FILE_BYTES: u64 = 1 << 20;

/// One skill with everything the screen shows of it.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillDetail {
    pub info: SkillInfo,
    /// SKILL.md, a BOM stripped.
    pub content: String,
    pub path: String,
    /// The supporting files, relative to the skill's folder, sorted.
    pub files: Vec<String>,
    pub curation: Curation,
}

/// One skill's text, files and curator record (disabled skills included).
pub fn detail(store: &SkillStore, name: &str) -> Result<SkillDetail, SkillError> {
    let text = content(store, name)?;
    let info = list(store)
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| SkillError::NotFound(format!("Skill '{name}' not found.")))?;
    let mut files: Vec<String> = store
        .find_any(name)
        .map(|skill| skill.linked_files().into_values().flatten().collect())
        .unwrap_or_default();
    files.sort();
    Ok(SkillDetail {
        content: text.content,
        path: text.path,
        files,
        curation: curation_of(&store.record(name)),
        info,
    })
}

/// A skill's SKILL.md for reading (the right panel's preview of a skill chip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDocument {
    pub name: String,
    /// Markdown.
    pub content: String,
    /// The file; empty for a bundle, which is shown as the list of what it loads.
    pub path: String,
    /// Where it comes from, in the user's words ("Built in", "Outside folder", ...).
    pub origin: &'static str,
    /// Not the user's own to edit in the settings (a bundled skill, one of another tool's folder
    /// or of the project's repository).
    pub read_only: bool,
}

/// The document behind the skill chip `name`. A caller names a skill, never a file: the name must
/// be exactly one of the catalog (switched-off skills included) or a bundle's, and the text goes
/// through the checks of the folder it is in, so this call reads no other file of the disk.
/// `project` is the root of the repository of the thread the name was read in: its skills are
/// attached and read there too (the user's own win a name clash, as they do then).
pub fn document(
    store: &SkillStore,
    project: Option<&Path>,
    name: &str,
) -> Result<SkillDocument, SkillError> {
    // A bundle wins over a skill of its name, as it does when it is loaded.
    if let Some(bundle) = store.bundles().into_iter().find(|b| b.slug == name) {
        let mut content = format!("# {}\n\n{}\n\n", bundle.name, bundle.description);
        content.push_str("A bundle: it loads these skills together.\n\n");
        for member in &bundle.skills {
            content.push_str(&format!("- {member}\n"));
        }
        if !bundle.instruction.is_empty() {
            content.push_str(&format!("\n{}\n", bundle.instruction));
        }
        return Ok(SkillDocument {
            name: bundle.slug,
            content,
            path: String::new(),
            origin: "Bundle",
            read_only: false,
        });
    }
    let skill = store
        .catalog_all_for(project)
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| {
            SkillError::NotFound(format!("There is no skill named '{name}' any more."))
        })?;
    let path = skill.skill_md();
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_FILE_BYTES {
        return Err(SkillError::Invalid(format!(
            "The SKILL.md of '{name}' is larger than 1 MB, so it is not shown."
        )));
    }
    // The user's own folder is read as it is, but a SKILL.md that links out of its skill is some
    // other file.
    let inside = std::fs::canonicalize(&path)
        .ok()
        .zip(std::fs::canonicalize(&skill.dir).ok())
        .is_some_and(|(file, dir)| file.starts_with(dir));
    if !inside {
        return Err(SkillError::Invalid(format!(
            "The SKILL.md of '{name}' is gone or a link out of its folder, so it is not shown."
        )));
    }
    let content = skill.read_checked().map_err(|why| {
        SkillError::Invalid(format!("The SKILL.md of '{name}' could not be read: {why}"))
    })?;
    let bundled = store.is_bundled(&skill.dir);
    Ok(SkillDocument {
        name: skill.name.clone(),
        content: content.trim_start_matches('\u{feff}').to_string(),
        path: path.display().to_string(),
        origin: match (skill.is_project(), skill.external, bundled) {
            (true, ..) => "This project",
            (_, true, _) => "Outside folder",
            (.., true) => "Built in",
            _ => "Your skill",
        },
        read_only: skill.is_project() || skill.external || bundled,
    })
}

/// One supporting file of a skill, as text: only a file the skill lists, a regular file (never
/// a link) inside the skill's folder, of at most [`MAX_FILE_BYTES`].
pub fn file(store: &SkillStore, name: &str, relative: &str) -> Result<String, SkillError> {
    let skill = existing(store, name)?;
    if !skill
        .linked_files()
        .values()
        .flatten()
        .any(|f| f == relative)
    {
        return Err(SkillError::NotFound(format!(
            "'{relative}' is not a file of skill '{name}'."
        )));
    }
    let path = skill.dir.join(relative);
    let refused = |why: &str| SkillError::Invalid(format!("'{relative}' {why}."));
    let meta = std::fs::symlink_metadata(&path).map_err(|_| refused("could not be read"))?;
    let inside = std::fs::canonicalize(&path)
        .ok()
        .zip(std::fs::canonicalize(&skill.dir).ok())
        .is_some_and(|(file, dir)| file.starts_with(dir));
    if !meta.is_file() || !inside {
        return Err(refused(
            "is a link or leaves the skill's folder, so it is not read",
        ));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(refused("is larger than 1 MB"));
    }
    let bytes = std::fs::read(&path).map_err(|_| refused("could not be read"))?;
    String::from_utf8(bytes).map_err(|_| refused("is not a text file"))
}

fn existing(store: &SkillStore, name: &str) -> Result<SkillEntry, SkillError> {
    store
        .find_any(name)
        .ok_or_else(|| SkillError::NotFound(format!("Skill '{name}' not found.")))
}

/// Pins or unpins a skill (the curator never touches a pinned one).
pub fn set_pinned(store: &SkillStore, name: &str, pinned: bool) -> Result<(), SkillError> {
    let skill = existing(store, name)?;
    if skill.external {
        return Err(SkillError::Invalid(format!(
            "'{name}' lives in an external folder, which the curator never touches."
        )));
    }
    store.set_pinned(&skill.name, pinned);
    Ok(())
}

/// Moves one of the user's own or learned skills into the archive (restorable). Bundled and
/// external skills, and pinned ones, are refused. Answers its folder's name in the archive, for
/// [`undo_archive`].
pub fn archive(store: &SkillStore, name: &str) -> Result<String, SkillError> {
    let skill = existing(store, name)?;
    if store.is_bundled(&skill.dir) {
        return Err(SkillError::Invalid(format!(
            "'{name}' came with the app: switch it off instead of archiving it."
        )));
    }
    store
        .archive_by_user(&skill.name)
        .map_err(SkillError::Invalid)
}

/// Brings an archived skill back.
pub fn restore(store: &SkillStore, name: &str) -> Result<(), SkillError> {
    store.restore_archived(name).map_err(SkillError::Invalid)
}

/// Brings back the skill `name` that [`archive`] put in the archive's `folder`: that one, not an
/// older one of the same name.
pub fn undo_archive(store: &SkillStore, name: &str, folder: &str) -> Result<(), SkillError> {
    store
        .restore_archived_as(folder, name)
        .map_err(SkillError::Invalid)
}

/// A skill's SKILL.md.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillContent {
    pub name: String,
    pub content: String,
    pub path: String,
}

/// Reads a skill's SKILL.md (a BOM stripped), disabled skills included.
pub fn content(store: &SkillStore, name: &str) -> Result<SkillContent, SkillError> {
    let Some(skill) = store.find_any(name) else {
        return Err(SkillError::NotFound(format!("Skill '{name}' not found.")));
    };
    let path = skill.skill_md();
    match std::fs::read_to_string(&path) {
        Ok(content) => Ok(SkillContent {
            name: name.to_string(),
            content: content.trim_start_matches('\u{feff}').to_string(),
            path: path.display().to_string(),
        }),
        Err(_) => Err(SkillError::NotFound(format!(
            "Skill '{name}' has no SKILL.md."
        ))),
    }
}

/// A new skill from the app, through `skill_manage`'s checks. Returns the store's result (a
/// `{success, ...}` tool result).
pub fn create(
    store: &SkillStore,
    name: &str,
    content: &str,
    category: Option<&str>,
) -> Result<Value, SkillError> {
    write(
        store,
        SkillOp {
            action: "create".into(),
            name: name.to_string(),
            content: Some(content.to_string()),
            category: category.filter(|c| !c.is_empty()).map(str::to_string),
            ..Default::default()
        },
    )
}

/// An edit of a skill's SKILL.md from the app, through `skill_manage`'s checks.
pub fn edit(store: &SkillStore, name: &str, content: &str) -> Result<Value, SkillError> {
    write(
        store,
        SkillOp {
            action: "edit".into(),
            name: name.to_string(),
            content: Some(content.to_string()),
            ..Default::default()
        },
    )
}

/// [`edit`] from an editor that showed `seen`: refused when SKILL.md is no longer that text, so
/// an edit made meanwhile (by a review, another window) is never overwritten unseen.
pub fn edit_seen(
    store: &SkillStore,
    name: &str,
    seen: &str,
    new: &str,
) -> Result<Value, SkillError> {
    let changed = || {
        SkillError::Invalid(
            "SKILL.md changed since you opened it, so nothing was written. Copy your text, cancel and edit again.".into(),
        )
    };
    let skill = existing(store, name)?;
    let bytes = std::fs::read(skill.skill_md())
        .map_err(|_| SkillError::NotFound(format!("Skill '{name}' has no SKILL.md.")))?;
    if String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}') != seen {
        return Err(changed());
    }
    // Pinned on the bytes just compared and checked again under the store's write lock: a write
    // that lands between this read and the edit is refused, never overwritten.
    let base = athena_tools::FileBase {
        skill: skill.name.clone(),
        file: "SKILL.md".into(),
        fingerprint: Some(athena_tools::skill_manage::fingerprint(&bytes)),
        project: None,
        in_project: None,
    };
    let op = SkillOp {
        action: "edit".into(),
        name: name.to_string(),
        content: Some(new.to_string()),
        own_hand: true,
        ..Default::default()
    };
    let result = store
        .apply_staged(&[op], athena_tools::WriteOrigin::Foreground, &[base])
        .map_err(|_| changed())?;
    if result["success"] == true {
        return Ok(result);
    }
    let error = result["error"]
        .as_str()
        .unwrap_or("The skill couldn't be saved.");
    // The security scan's words are the model's too: the user's editor says them plainly.
    Err(SkillError::Invalid(crate::memory::in_words(error)))
}

fn write(store: &SkillStore, op: SkillOp) -> Result<Value, SkillError> {
    let result = store.user_write(op);
    if result["success"] == true {
        return Ok(result);
    }
    let error = result["error"]
        .as_str()
        .unwrap_or("The skill couldn't be saved.");
    let error = crate::memory::in_words(error);
    if error.to_lowercase().contains("not found") {
        Err(SkillError::NotFound(error))
    } else {
        Err(SkillError::Invalid(error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKILL: &str =
        "---\nname: deploy\ndescription: Ships the app.\n---\n\n# Deploy\n\nSteps.\n";

    fn setup() -> (athena_testdir::TestDir, SkillStore, ConfigRecord) {
        let dir = athena_testdir::tempdir().unwrap();
        let store = SkillStore::new(dir.path().join("skills"), SkillsConfig::default());
        let config = ConfigRecord::load(dir.path());
        (dir, store, config)
    }

    #[test]
    fn create_list_disable_edit_and_read_back() {
        let (dir, store, config) = setup();
        create(&store, "deploy", SKILL, Some("devops")).unwrap();
        let listed = list(&store);
        assert_eq!(listed[0].name, "deploy");
        assert!(listed[0].enabled);
        assert_eq!(listed[0].provenance, "agent");
        assert_eq!(listed[0].category, "devops");

        // Off: gone for the agent, still listed, still editable; kept across a restart.
        toggle(&store, &config, "deploy", false).unwrap();
        assert!(store.find("deploy").is_none());
        assert!(!list(&store)[0].enabled);
        let edited = SKILL.replace("Steps.", "New steps.");
        edit(&store, "deploy", &edited).unwrap();
        assert!(
            content(&store, "deploy")
                .unwrap()
                .content
                .contains("New steps.")
        );
        let reopened = SkillStore::new(dir.path().join("skills"), SkillsConfig::default());
        apply_config(&reopened, &ConfigRecord::load(dir.path()));
        assert!(reopened.find("deploy").is_none());

        // A disabled skill's name stays taken.
        assert!(matches!(
            create(&store, "deploy", SKILL, None),
            Err(SkillError::Invalid(_))
        ));

        toggle(&store, &config, "deploy", true).unwrap();
        assert!(store.find("deploy").is_some());
    }

    #[test]
    fn a_document_is_read_by_a_skills_name_and_never_by_a_path() {
        let (dir, store, config) = setup();
        create(&store, "deploy", SKILL, Some("devops")).unwrap();
        let own = document(&store, None, "deploy").unwrap();
        assert!(own.content.contains("# Deploy") && !own.read_only);
        assert_eq!(own.origin, "Your skill");
        assert!(own.path.ends_with("SKILL.md"));
        // Switched off it cannot be loaded, but a sent message still opens it.
        toggle(&store, &config, "deploy", false).unwrap();
        assert!(document(&store, None, "deploy").is_ok());

        // Paths, the folder form the agent's lookup takes, and unknown names are refused.
        std::fs::write(dir.path().join("SKILL.md"), "secret").unwrap();
        for name in [
            "devops/deploy",
            "..",
            "../..",
            "../SKILL.md",
            "deploy/SKILL.md",
            "Deploy",
            "",
        ] {
            assert!(
                matches!(document(&store, None, name), Err(SkillError::NotFound(_))),
                "{name}"
            );
        }

        // Another tool's folder and a bundle.
        let outside = dir.path().join("theirs").join("lint");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("SKILL.md"), SKILL.replace("deploy", "lint")).unwrap();
        store.set_config(SkillsConfig {
            external_dirs: vec![dir.path().join("theirs")],
            ..store.config()
        });
        let lint = document(&store, None, "lint").unwrap();
        assert!(lint.read_only);
        assert_eq!(lint.origin, "Outside folder");
        // A repository's skill, only for a thread that works in it.
        let repo = dir.path().join("repo");
        let theirs = repo.join(".agents").join("skills").join("walrus");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(theirs.join("SKILL.md"), SKILL.replace("deploy", "walrus")).unwrap();
        let root = athena_tools::project_skills::find_root(&repo).unwrap();
        assert!(document(&store, None, "walrus").is_err());
        let walrus = document(&store, Some(&root), "walrus").unwrap();
        assert!(walrus.read_only);
        assert_eq!(walrus.origin, "This project");
        store
            .save_bundle("Ship It", "All of it.", &["deploy".into()], "Slowly.", None)
            .unwrap();
        let bundle = document(&store, None, "ship-it").unwrap();
        assert!(bundle.content.contains("- deploy") && bundle.content.contains("Slowly."));
        assert!(bundle.path.is_empty());
    }

    #[test]
    fn a_skill_is_pinned_archived_and_restored_by_the_stores_rules() {
        let (dir, store, config) = setup();
        create(&store, "deploy", SKILL, Some("devops")).unwrap();
        let folder = dir.path().join("skills").join("devops").join("deploy");
        std::fs::create_dir_all(folder.join("references")).unwrap();
        std::fs::write(folder.join("references").join("a.md"), "ref").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "secret").unwrap();
        let shown = detail(&store, "deploy").unwrap();
        assert_eq!(shown.files, ["references/a.md"]);
        assert!(!shown.curation.pinned && shown.curation.state == "active");
        assert_eq!(file(&store, "deploy", "references/a.md").unwrap(), "ref");
        for outside in ["../../../secret.txt", "SKILL.md.bak", "references/../../x"] {
            assert!(file(&store, "deploy", outside).is_err(), "{outside}");
        }
        set_pinned(&store, "deploy", true).unwrap();
        assert!(curation(&store)["deploy"].pinned);
        assert!(archive(&store, "deploy").unwrap_err().message().contains("pinned"));
        set_pinned(&store, "deploy", false).unwrap();
        archive(&store, "deploy").unwrap();
        assert!(store.find_any("deploy").is_none());
        assert_eq!(store.archived()[0].name, "deploy");
        restore(&store, "deploy").unwrap();
        assert!(store.find_any("deploy").is_some());
        assert!(set_pinned(&store, "nope", true).is_err());
        assert!(try_toggle(&store, &config, "deploy", false).is_ok());
        assert!(store.find("deploy").is_none());
    }

    /// CP12.13: "Undo" brings back the skill archived just now, not an older one of its name that
    /// was in the archive already, and to the folder it was in.
    #[test]
    fn an_undone_archive_is_the_last_one_of_that_name() {
        let (dir, store, _) = setup();
        create(&store, "deploy", SKILL, None).unwrap();
        archive(&store, "deploy").unwrap();
        let newer = SKILL.replace("Steps.", "Newer steps.");
        create(&store, "deploy", &newer, Some("devops")).unwrap();
        let folder = archive(&store, "deploy").unwrap();
        assert_ne!(folder, "deploy", "the older one has that name");
        undo_archive(&store, "deploy", &folder).unwrap();
        assert!(content(&store, "deploy").unwrap().content.contains("Newer steps."));
        assert!(store.find_any("deploy").unwrap().dir.ends_with("devops/deploy"));
        assert!(!dir.path().join("skills").join(&folder).exists());
        assert_eq!(store.archived().len(), 1, "the older one stays");
        assert!(undo_archive(&store, "deploy", &folder).is_err(), "once");
    }

    #[test]
    fn an_edit_is_written_only_over_the_text_the_editor_showed() {
        let (dir, store, _config) = setup();
        create(&store, "deploy", SKILL, Some("devops")).unwrap();
        let file = dir.path().join("skills").join("devops").join("deploy").join("SKILL.md");
        // A BOM the screen never shows does not make the file look changed.
        let shown = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("\u{feff}{shown}")).unwrap();
        let seen = content(&store, "deploy").unwrap().content;
        let mine = SKILL.replace("Steps.", "My steps.");
        edit_seen(&store, "deploy", &seen, &mine).unwrap();
        assert!(content(&store, "deploy").unwrap().content.contains("My steps."));
        // Someone writes after the editor opened: refused, their text stays.
        std::fs::write(&file, SKILL.replace("Steps.", "Their steps.")).unwrap();
        let why = edit_seen(&store, "deploy", &seen, &mine).unwrap_err();
        assert!(why.message().contains("changed since you opened it"));
        assert!(std::fs::read_to_string(&file).unwrap().contains("Their steps."));
        assert!(edit_seen(&store, "nope", "", &mine).is_err());
    }

    fn outside(dir: &Path, name: &str) {
        let skill = dir.join(name);
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), SKILL.replace("name: deploy", &format!("name: {name}")))
            .unwrap();
    }

    /// A store whose home folder is a test folder (never the real one).
    fn with_home() -> (athena_testdir::TestDir, SkillStore, ConfigRecord, PathBuf) {
        let dir = athena_testdir::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let data = dir.path().join("data");
        let store = SkillStore::new(
            data.join("skills"),
            SkillsConfig {
                home: Some(home.clone()),
                ..Default::default()
            },
        );
        std::fs::create_dir_all(&data).unwrap();
        let config = ConfigRecord::load(&data);
        (dir, store, config, home)
    }

    fn labels(store: &SkillStore, config: &ConfigRecord) -> Vec<(String, bool, usize, usize)> {
        folders(store, config)
            .into_iter()
            .map(|f| (f.label, f.on, f.skills, f.hidden))
            .collect()
    }

    #[test]
    fn well_known_folders_are_on_when_they_exist_and_can_be_switched_off() {
        let (dir, store, config, home) = with_home();
        apply_config(&store, &config);
        assert!(folders(&store, &config).is_empty());
        // A folder that appears later is read without another change.
        let claude = home.join(".claude").join("skills");
        outside(&claude, "lint");
        assert_eq!(list(&store)[0].provenance, "external");
        let label = folder_label(&claude, Some(&home));
        assert!(label.starts_with('~'), "{label}");
        assert_eq!(list(&store)[0].folder.as_deref(), Some(label.as_str()));
        assert_eq!(labels(&store, &config), [(label.clone(), true, 1, 0)]);

        set_folder_enabled(&store, &config, &claude, false).unwrap();
        assert!(list(&store).is_empty());
        assert_eq!(labels(&store, &config), [(label.clone(), false, 1, 0)]);
        // Kept across a restart.
        let again = SkillStore::new(store.root(), store.config());
        apply_config(&again, &ConfigRecord::load(&dir.path().join("data")));
        assert!(again.catalog().is_empty());

        set_folder_enabled(&store, &config, &claude, true).unwrap();
        assert!(store.find("lint").is_some());
        assert!(set_folder_enabled(&store, &config, &home, false).is_err());
        assert!(remove_folder(&store, &config, &claude).is_err());
    }

    #[test]
    fn an_added_folder_is_read_only_loses_a_name_clash_and_may_disappear() {
        let (dir, store, config, home) = with_home();
        outside(&home.join(".agents").join("skills"), "lint");
        let team = dir.path().join("team");
        outside(&team, "lint");
        outside(&team, "deploy");
        create(&store, "deploy", SKILL, None).unwrap();

        add_folder(&store, &config, &team).unwrap();
        assert!(add_folder(&store, &config, &team).is_err());
        assert!(add_folder(&store, &config, &home).is_err());
        assert!(add_folder(&store, &config, &dir.path().join("data")).is_err());
        assert!(add_folder(&store, &config, &dir.path().join("missing")).is_err());

        let skills = list(&store);
        let of = |name: &str| skills.iter().find(|s| s.name == name).unwrap().clone();
        assert_eq!(skills.len(), 2);
        assert_eq!(of("deploy").provenance, "agent");
        // The added folder comes before the well-known one.
        assert_eq!(of("lint").folder, Some(folder_label(&team, Some(&home))));
        assert!(set_pinned(&store, "lint", true).is_err());
        assert!(archive(&store, "lint").is_err());
        assert!(edit(&store, "lint", SKILL).is_err());
        let rows = labels(&store, &config);
        assert_eq!(rows[0], (folder_label(&team, Some(&home)), true, 2, 1));
        assert_eq!((rows[1].2, rows[1].3), (1, 1));

        std::fs::remove_dir_all(&team).unwrap();
        assert!(!folders(&store, &config)[0].found);
        assert_eq!(list(&store).len(), 2);
        assert_ne!(list(&store)[1].folder, Some(folder_label(&team, Some(&home))));
        remove_folder(&store, &config, &team).unwrap();
        assert_eq!(folders(&store, &config).len(), 1);
    }

    #[test]
    fn unknown_skills_and_empty_names_are_refused() {
        let (_dir, store, config) = setup();
        assert!(matches!(
            content(&store, "nope"),
            Err(SkillError::NotFound(_))
        ));
        assert!(matches!(
            edit(&store, "nope", SKILL),
            Err(SkillError::NotFound(_))
        ));
        assert_eq!(
            toggle(&store, &config, "", true),
            Err(SkillError::Invalid("name is required".into()))
        );
    }
}
