//! Capabilities ▸ Skills: the installed skills, their on/off switches, and reading, creating
//! and editing them from the app.
//!
//! Hermes: `hermes_cli/web_routers/skills.py` (`/api/skills*`), `hermes_cli/skills_config.py`
//! (`skills.disabled`, kept in `desktop-config.json` under Hermes's own key). The skill hub
//! (`/api/skills/hub/*`, `tools/skills_hub*.py`) isn't ported: the gateway's routes answer with no
//! sources and no official catalog, and installing says so.
//!
//! Typed calls and [`SkillError`]; the page's routes and JSON are `crates/desktop/src/skills.rs`.
//!
//! The native screen also reads each skill's curator record ([`curation`]), its files
//! ([`detail`], [`file`]) and pins, archives and restores skills ([`set_pinned`], [`archive`],
//! [`restore`]) through the skill store's own rules. Hermes: `tools/skill_usage.py` (pin,
//! archive, restore).

use std::collections::{BTreeSet, HashMap};

use hermes_tools::curator::{SkillRecord, SkillState};
use hermes_tools::skills::SkillEntry;
use hermes_tools::{SkillOp, SkillStore, SkillsConfig};
use serde_json::Value;

use crate::config::ConfigRecord;

const DISABLED_KEY: &str = "skills.disabled";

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
    config
        .value(DISABLED_KEY)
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

/// Puts the stored switches on the runtime's skill store (at startup and after a toggle).
pub fn apply_config(store: &SkillStore, config: &ConfigRecord) {
    store.set_config(SkillsConfig {
        disabled: disabled(config),
        ..store.config()
    });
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
    /// or delete). Hermes's order is hub > bundled > external > agent; nothing here is from the
    /// hub.
    pub provenance: &'static str,
}

/// Every installed skill, disabled ones included.
pub fn list(store: &SkillStore) -> Vec<SkillInfo> {
    let disabled = store.config().disabled;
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
/// external skills, and pinned ones, are refused.
pub fn archive(store: &SkillStore, name: &str) -> Result<(), SkillError> {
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
    let base = hermes_tools::FileBase {
        skill: skill.name.clone(),
        file: "SKILL.md".into(),
        fingerprint: Some(hermes_tools::skill_manage::fingerprint(&bytes)),
        project: None,
    };
    let op = SkillOp {
        action: "edit".into(),
        name: name.to_string(),
        content: Some(new.to_string()),
        own_hand: true,
        ..Default::default()
    };
    let result = store
        .apply_staged(&[op], hermes_tools::WriteOrigin::Foreground, &[base])
        .map_err(|_| changed())?;
    if result["success"] == true {
        return Ok(result);
    }
    let error = result["error"]
        .as_str()
        .unwrap_or("The skill couldn't be saved.");
    Err(SkillError::Invalid(error.to_string()))
}

fn write(store: &SkillStore, op: SkillOp) -> Result<Value, SkillError> {
    let result = store.user_write(op);
    if result["success"] == true {
        return Ok(result);
    }
    let error = result["error"]
        .as_str()
        .unwrap_or("The skill couldn't be saved.");
    if error.to_lowercase().contains("not found") {
        Err(SkillError::NotFound(error.to_string()))
    } else {
        Err(SkillError::Invalid(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKILL: &str =
        "---\nname: deploy\ndescription: Ships the app.\n---\n\n# Deploy\n\nSteps.\n";

    fn setup() -> (hermes_testdir::TestDir, SkillStore, ConfigRecord) {
        let dir = hermes_testdir::tempdir().unwrap();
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
