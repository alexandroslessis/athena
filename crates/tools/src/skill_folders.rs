//! Skill folders outside the data folder (Settings ▸ Skills ▸ Skill folders, CP10.12): the
//! well-known ones in the user's home folder (`~/.claude/skills` and the like, on by default,
//! decision Q6) and the ones the user added. Their skills are listed after the user's own, are
//! read-only, and are written by other tools, so they are read with more care than the user's own
//! library:
//!
//! - every `SKILL.md` and supporting file passes the same threat scan and size limit as a project
//!   skill, or is left out (the page says how many);
//! - a link (symlink or junction) is followed only when it *is* a skill folder (the common way
//!   installers share one skill between tools): it is never walked into, so it can't pull a tree
//!   in or loop. A `SKILL.md` or supporting file that is itself a link is never read;
//! - the walk is bounded in depth and in the number of folders and skills;
//! - a skill's name can't hold a path or a control character, and its description is one line
//!   (both go into the system prompt).
//!
//! Unlike a project skill, loading one does not mark the session as having read untrusted text:
//! the folders are the user's own, chosen or left on by them.
//!
//! "Link" here means a symlink or junction, not every reparse point, so a folder that OneDrive
//! keeps online is still read.
//!
//! All of it is file-system work: call it off the async workers.

use std::path::{Path, PathBuf};

use crate::project_skills::{canonical, within};
use crate::skills::{EXCLUDED_DIRS, SUPPORT_DIRS, SkillEntry, is_skill_md, skill_entry};

/// The folders under the user's home folder that other agent tools keep skills in. Named in the
/// user guide (`docs/user/skills.md`): keep the two the same.
pub const WELL_KNOWN_FOLDERS: [&str; 3] = [".agents/skills", ".claude/skills", ".codex/skills"];

const MAX_DEPTH: usize = 6;
const MAX_FOLDERS: usize = 2_000;
const MAX_SKILLS: usize = 500;
/// Entries read from one folder.
const MAX_ENTRIES: usize = 2_000;
/// Entries read in one walk of a skill folder, all folders together: a folder chosen by mistake
/// (Documents, a projects folder) costs a bounded read on every catalog look, not a crawl.
const MAX_WALK_ENTRIES: usize = 20_000;

/// The home folder the app looks for well-known skill folders in. `ATHENA_SKILLS_HOME` names
/// another one (empty: none); a run on another data folder (`ATHENA_HOME`, used for testing)
/// looks in none, so a test instance never reads the real ones. Only the app and the editor
/// agent ask; a runtime made any other way has no home.
pub fn user_home() -> Option<PathBuf> {
    home_from(
        std::env::var_os("ATHENA_SKILLS_HOME").map(PathBuf::from),
        std::env::var_os("ATHENA_HOME").is_some(),
        dirs::home_dir(),
    )
}

fn home_from(named: Option<PathBuf>, other_data: bool, home: Option<PathBuf>) -> Option<PathBuf> {
    match named {
        Some(path) => (!path.as_os_str().is_empty()).then_some(path),
        None if other_data => None,
        None => home,
    }
}

/// The path of a well-known folder (one of [`WELL_KNOWN_FOLDERS`]) under `home`.
pub fn well_known_path(home: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(home.to_path_buf(), |path, part| path.join(part))
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// A file that is really a file here (not a link to one elsewhere).
fn plain_file(path: &Path) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|meta| meta.is_file() && !is_link(meta))
}

/// Every `SKILL.md` of an outside folder (the folder itself may be a link: the user chose it).
pub fn skill_files(root: &Path) -> Vec<PathBuf> {
    /// What is left of the walk's bounds.
    struct Budget {
        folders: usize,
        entries: usize,
    }
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, budget: &mut Budget) {
        if depth > MAX_DEPTH || out.len() >= MAX_SKILLS || budget.folders == 0 || budget.entries == 0
        {
            return;
        }
        budget.folders -= 1;
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let cap = MAX_ENTRIES.min(budget.entries);
        let mut entries: Vec<(PathBuf, std::fs::Metadata)> = entries
            .flatten()
            .take(cap)
            .filter_map(|e| Some((e.path(), e.metadata().ok()?)))
            .collect();
        budget.entries = budget.entries.saturating_sub(entries.len().max(1));
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        // The listing says whether there is a `SKILL.md`; only one cut short is asked again.
        let is_skill = entries
            .iter()
            .any(|(path, meta)| is_skill_md(path) && meta.is_file() && !is_link(meta))
            || (entries.len() >= cap && plain_file(&dir.join("SKILL.md")).is_some());
        if is_skill {
            out.push(dir.join("SKILL.md"));
        }
        for (path, meta) in entries {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if EXCLUDED_DIRS.contains(&name) || (is_skill && SUPPORT_DIRS.contains(&name)) {
                continue;
            }
            if is_link(&meta) {
                // A linked skill folder, and nothing below it.
                if out.len() < MAX_SKILLS && plain_file(&path.join("SKILL.md")).is_some() {
                    out.push(path.join("SKILL.md"));
                }
            } else if meta.is_dir() {
                walk(&path, depth + 1, out, budget);
            }
        }
    }
    let mut out = Vec::new();
    let mut budget = Budget {
        folders: MAX_FOLDERS,
        entries: MAX_WALK_ENTRIES,
    };
    walk(root, 0, &mut out, &mut budget);
    out
}

/// The catalog entry of one outside `SKILL.md` whose text is `text`. `Ok(None)`: not for
/// Windows. `Err`: left out, and why.
pub(crate) fn entry_from(
    root: &Path,
    skill_md: &Path,
    text: &str,
) -> Result<Option<SkillEntry>, String> {
    crate::project_skills::accept(text)?;
    let Some(mut entry) = skill_entry(root, true, skill_md, text) else {
        return Ok(None);
    };
    let name = entry.name.trim();
    if name.is_empty()
        || name.contains("..")
        || name.chars().any(|c| c.is_control() || "/\\:<>".contains(c))
    {
        return Err("its name is not a skill name".into());
    }
    // The name may be the folder's (no `name:` field) and the category is the folders above it:
    // neither is in the text scanned above, and both go into the system prompt's index.
    let category = entry.category.as_deref().unwrap_or_default();
    if category.chars().any(char::is_control) {
        return Err("its folder's name is not usable".into());
    }
    if let Some(threat) = athena_memory::threats::first_threat_message(
        &format!("{name}\n{category}"),
        athena_memory::threats::Scope::All,
    ) {
        return Err(format!("its name or folder: {threat}"));
    }
    entry.description = entry
        .description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    entry.folder = Some(root.to_path_buf());
    Ok(Some(entry))
}

/// The text of an outside skill's `SKILL.md` if it may be loaded.
pub fn read_skill_md(path: &Path) -> Result<String, String> {
    let meta = plain_file(path).ok_or("not a plain file")?;
    crate::project_skills::read_scanned(path, &meta)
}

/// The bytes of an outside skill's supporting file (`path` already checked to be inside it).
pub(crate) fn read_support(path: &Path) -> Result<Vec<u8>, String> {
    let meta = plain_file(path).ok_or("not a plain file")?;
    crate::project_skills::read_bounded(path, &meta)
}

/// The supporting files of an outside skill: links are not followed.
pub(crate) fn linked_files(dir: &Path) -> std::collections::BTreeMap<String, Vec<String>> {
    crate::project_skills::linked_files_where(dir, is_link)
}

/// What one folder holds: the skills that may be loaded (one per name), and the ones the checks
/// left out, each as its folder below `root` (`a/b`) so the app can name them.
pub fn inspect(root: &Path) -> (Vec<SkillEntry>, Vec<String>) {
    let mut entries: Vec<SkillEntry> = Vec::new();
    let mut left_out = Vec::new();
    for skill_md in skill_files(root) {
        match read_skill_md(&skill_md).and_then(|text| entry_from(root, &skill_md, &text)) {
            Ok(Some(entry)) => {
                if !entries.iter().any(|e| e.name == entry.name) {
                    entries.push(entry);
                }
            }
            Ok(None) => {}
            Err(why) => {
                tracing::warn!("skill {} not loaded: {why}", skill_md.display());
                let dir = skill_md.parent().unwrap_or(root);
                let shown = dir
                    .strip_prefix(root)
                    .ok()
                    .filter(|rel| !rel.as_os_str().is_empty())
                    .unwrap_or(dir);
                left_out.push(shown.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    (entries, left_out)
}

/// Whether `target` (which may not exist yet) is in an outside skill folder once links, junctions,
/// short names and `..` are resolved: one of `folders`, or a well-known one under `home`, on or
/// off. A folder that is, or holds, the user's own `library` doesn't count (it is theirs).
/// `skill_manage` refuses such a write even for a skill of the user's own library, whose folder
/// or a folder in it may be a link into one.
pub(crate) fn in_outside_folder(
    target: &Path,
    folders: &[PathBuf],
    home: Option<&Path>,
    library: &Path,
) -> bool {
    use crate::project_skills::resolve_partly;
    let Some(real) = resolve_partly(target) else {
        return false;
    };
    let library = resolve_partly(library);
    let well_known = home
        .into_iter()
        .flat_map(|home| WELL_KNOWN_FOLDERS.iter().map(move |rel| well_known_path(home, rel)));
    folders
        .iter()
        .cloned()
        .chain(well_known)
        .filter_map(|folder| resolve_partly(&folder))
        .filter(|folder| !library.as_ref().is_some_and(|lib| within(lib, folder)))
        .any(|folder| within(&real, &folder))
}

/// What two spellings of one folder share.
pub fn folder_key(path: &Path) -> String {
    let real = canonical(path).unwrap_or_else(|| path.to_path_buf());
    real.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// Why `path` can't be added as a skill folder (`data_dir`: the app's data folder; `home`: the
/// user's). `None`: it can.
pub fn refuse_folder(path: &Path, data_dir: &Path, home: Option<&Path>) -> Option<String> {
    if !path.is_absolute() {
        return Some("Give the folder's full path.".into());
    }
    let Some(real) = canonical(path).filter(|p| p.is_dir()) else {
        return Some("That folder does not exist.".into());
    };
    if real.parent().is_none() {
        return Some(
            "A whole drive can't be a skill folder. Choose the folder that holds the skills."
                .into(),
        );
    }
    if home.is_some_and(|home| folder_key(home) == folder_key(&real)) {
        return Some(
            "Your home folder is too broad. Choose the folder that holds the skills.".into(),
        );
    }
    if let Some(data) = canonical(data_dir)
        && (within(&real, &data) || within(&data, &real))
    {
        return Some(
            "That is, or holds, Athena's own data folder, whose skills are already listed.".into(),
        );
    }
    None
}

#[cfg(test)]
mod tests;
