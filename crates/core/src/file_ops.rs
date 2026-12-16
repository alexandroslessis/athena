//! What the Files tab writes (CP10.11): a new file or folder, a rename, paste (copy or move),
//! duplicate and delete (to the Recycle Bin), on the thread's folder. Typed calls on [`Core`]
//! ([`Core::file_new`], [`Core::file_rename`], [`Core::file_paste`], [`Core::file_duplicate`],
//! [`Core::file_delete`]) over plain functions that take the folder (the tests and the fixture
//! backend call those). Every call **blocks** (disk, and the shell for the Recycle Bin): a front
//! end calls it from a background task.
//!
//! **Same policy as the file view** ([`crate::project_path`], moved here from the native Files
//! tab so one set of rules serves both): a path is relative to the thread's folder (an absolute
//! one is taken if it is lexically below it) and is refused before the disk is asked when it is
//! outside ([`FileOpError::Outside`]: `../x`, another drive, `\\host\share`); the app's data
//! folder, credentials and git's own folder are refused ([`FileOpError::Sensitive`]); a name
//! Windows reads as something else (`CON`, `a.txt:stream`, a trailing dot or space) or with a
//! character it forbids is refused ([`FileOpError::BadName`]). **Stricter than reading:** a
//! write never goes *through* a link or junction at all (not only never out of the folder): any
//! link on the way, or as the entry itself, is [`FileOpError::Linked`], so a delete or rename can
//! never act on what a link points to, and a folder holding a link is not copied. The rules are
//! checked on the path **as the disk spells it** (`canonicalize` of the part that exists, once
//! no link is on the way): an 8.3 short name (`GIT~1` for `.git`) or another case cannot slip past
//! them. An entry that holds the app's data folder (a project that is the home folder) is not
//! renamed, moved, copied or deleted.
//!
//! **Check, then write:** between the checks and the write another program could swap a folder on
//! the way for a junction; the window is a few system calls, the writes are the user's own clicks,
//! and the agent's file tools have their own policy, so it is accepted. What a race cannot do is
//! write over a file: the moves and copies use `MoveFileExW` and `CopyFileW` told never to
//! replace (std's `rename` and `copy` do replace).
//!
//! **Nothing is overwritten.** A new file is made with `create_new`; a name already taken is
//! [`FileOpError::Exists`] for a new file or folder, a rename and a move (cut and paste); a
//! copy (copy and paste, duplicate) that finds its name taken takes the next free `name copy`,
//! `name copy 2`... A folder is never copied or moved into itself. A folder copied whole must hold
//! no credentials (`.env`, keys, `.git`...): a copy under another name would no longer be
//! recognised as one, so it is refused ([`FileOpError::Sensitive`]) and what was copied so far is
//! removed.
//!
//! **Delete** goes to the Recycle Bin (`SHFileOperationW` with `FOF_ALLOWUNDO`, silent). When the
//! bin cannot take the item (too large, a drive without one) Windows would remove it for good
//! without asking; `FOF_WANTNUKEWARNING` makes it ask first, so nothing here deletes
//! permanently on its own. The question "delete?" is the front end's, asked before the call.
//!
//! The store's schema is untouched; nothing is remembered.

use std::path::{Path, PathBuf};

use crate::Core;
use crate::files;
use crate::project_path::{below, holds_kept_out, keep_out, lexical, odd_name, plain, private};

/// Why a write was refused or failed. [`Self::message`] is the sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpError {
    /// The thread's folder is gone (or the thread).
    NoFolder,
    /// The path is not inside the thread's folder.
    Outside(String),
    /// A link or junction is the entry or on the way: writes never go through one.
    Linked(String),
    /// Credentials, git's folder or the app's data folder.
    Sensitive(String),
    NotFound(String),
    /// That name is taken.
    Exists(String),
    /// Not a name a file may have (and why).
    BadName(String),
    /// The request does not make sense (a file where a folder is needed, a folder into itself,
    /// the project folder itself).
    Invalid(String),
    /// The disk or the shell refused.
    Failed(String),
}

impl FileOpError {
    pub fn message(&self) -> String {
        match self {
            FileOpError::NoFolder => "This thread's folder no longer exists.".to_string(),
            FileOpError::Outside(path) => {
                format!("{path} is outside this thread's folder, so it is not changed here.")
            }
            FileOpError::Linked(path) => format!(
                "{path} is, or is inside, a link, so it is not changed here (the link is never followed)."
            ),
            FileOpError::Sensitive(path) => {
                format!("{path} holds credentials or is part of the app's own files, so it is not changed here.")
            }
            FileOpError::NotFound(path) => format!("{path} was not found."),
            FileOpError::Exists(name) => format!("{name} already exists there."),
            FileOpError::BadName(why) | FileOpError::Invalid(why) | FileOpError::Failed(why) => {
                why.clone()
            }
        }
    }
}

impl std::fmt::Display for FileOpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for FileOpError {}

type Result<T> = std::result::Result<T, FileOpError>;

/// The longest name Windows allows for one component.
const NAME_MAX: usize = 255;

// --- where a path is --------------------------------------------------------------------------

/// The thread's folder as the disk spells it, and as it was given.
struct Folder {
    given: PathBuf,
    canonical: PathBuf,
}

impl Folder {
    fn of(root: &Path) -> Result<Self> {
        let canonical = std::fs::canonicalize(root).map_err(|_| FileOpError::NoFolder)?;
        Ok(Self {
            given: root.to_path_buf(),
            canonical,
        })
    }

    /// Whether `at` (a plain path inside the folder) is something the browser never touches:
    /// credentials, git's folder, the app's data folder (kept out as a canonical path).
    fn secret(&self, at: &Path) -> bool {
        let canonical = match at.strip_prefix(plain(&self.canonical)) {
            Ok(rest) => self.canonical.join(rest),
            Err(_) => at.to_path_buf(),
        };
        private(&canonical, &self.canonical)
    }

    /// The components of `asked` below the folder, or why it is not one of its paths.
    fn parts(&self, asked: &str) -> Result<Vec<std::ffi::OsString>> {
        let asked = asked.trim();
        if asked.contains('\0') {
            return Err(FileOpError::NotFound(asked.replace('\0', "")));
        }
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let candidate = plain(&files::resolve(asked, Some(&self.given)));
        let parts = below(&candidate, &self.given)
            .or_else(|| below(&candidate, &self.canonical))
            .ok_or_else(|| FileOpError::Outside(asked.to_string()))?;
        for part in &parts {
            let name = part.to_string_lossy();
            if odd_name(&name) {
                return Err(FileOpError::BadName(format!(
                    "{name} is not a name a file can have on Windows."
                )));
            }
        }
        Ok(parts)
    }

    /// Where `parts` are on the disk, the entry itself and every folder on the way being a real
    /// one (no link, no junction): the path, and whether it exists.
    fn walk(&self, parts: &[std::ffi::OsString], asked: &str) -> Result<(PathBuf, bool)> {
        let mut at = self.canonical.clone();
        let mut found = 0;
        for part in parts {
            at.push(part);
            match std::fs::symlink_metadata(&at) {
                Ok(meta) if is_link(&meta) => return Err(FileOpError::Linked(asked.to_string())),
                Ok(_) => found += 1,
                // Not there: nothing below it is either.
                Err(_) => break,
            }
        }
        // The part that exists as the disk spells it: an 8.3 short name (`GIT~1` for `.git`) or
        // another case names the same entry, and the rules below (credentials, git's folder, the
        // data folder, "into itself") compare names. Nothing on the way is a link (just read), so
        // this follows none; one put there since leads elsewhere, which is refused.
        let mut existing = self.canonical.clone();
        existing.extend(&parts[..found]);
        let mut spelled = std::fs::canonicalize(&existing)
            .map_err(|_| FileOpError::NotFound(asked.trim().to_string()))?;
        if !spelled.starts_with(&self.canonical) {
            return Err(FileOpError::Linked(asked.to_string()));
        }
        spelled.extend(&parts[found..]);
        let at = plain(&spelled);
        if self.secret(&at) {
            return Err(FileOpError::Sensitive(asked.to_string()));
        }
        Ok((at, found == parts.len()))
    }

    /// What `asked` names, which must exist: its path on the disk, and its path below the
    /// folder (`a/b`, with `/`).
    fn existing(&self, asked: &str) -> Result<(PathBuf, String)> {
        let parts = self.parts(asked)?;
        let (at, there) = self.walk(&parts, asked)?;
        if !there {
            return Err(FileOpError::NotFound(asked.trim().to_string()));
        }
        Ok((at, rel_of(&parts)))
    }

    /// [`Self::existing`] for a write that takes the entry whole (rename, move, copy, delete):
    /// it must not hold the app's data folder either (a project that is the home folder holds
    /// `AppData`).
    fn entry(&self, asked: &str) -> Result<(PathBuf, String)> {
        let (at, rel) = self.existing(asked)?;
        if !rel.is_empty() && holds_kept_out(&at) {
            return Err(FileOpError::Sensitive(asked.trim().to_string()));
        }
        Ok((at, rel))
    }

    /// A folder that exists (the folder itself for an empty path).
    fn dir(&self, asked: &str) -> Result<(PathBuf, String)> {
        let (at, rel) = self.existing(asked)?;
        if !at.is_dir() {
            return Err(FileOpError::Invalid(format!("{rel} is not a folder.")));
        }
        Ok((at, rel))
    }

    /// Where a new entry called `name` goes in the folder `dir` (a folder that exists), and its
    /// path below the project. The name is checked, and must be free.
    fn child(&self, dir: &str, name: &str) -> Result<(PathBuf, String)> {
        let name = checked_name(name)?;
        let (dir_at, dir_rel) = self.dir(dir)?;
        let at = dir_at.join(&name);
        if self.secret(&at) {
            return Err(FileOpError::Sensitive(name));
        }
        if std::fs::symlink_metadata(&at).is_ok() {
            return Err(FileOpError::Exists(name));
        }
        Ok((at, join(&dir_rel, &name)))
    }
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    // On Windows std reports a symlink and a junction (a reparse point whose tag names another
    // path) as links, and not a cloud placeholder (OneDrive), which is an ordinary file here.
    meta.file_type().is_symlink()
}

fn rel_of(parts: &[std::ffi::OsString]) -> String {
    parts
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// A name a file may have: one component, not empty, no character Windows forbids, not one it
/// reads as something else. Surrounding spaces are dropped.
pub fn checked_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(FileOpError::BadName("A name cannot be empty.".to_string()));
    }
    if name == "." || name == ".." {
        return Err(FileOpError::BadName(format!("{name} is not a name.")));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control())
    {
        let shown = if bad.is_control() {
            "a control character".to_string()
        } else {
            format!("'{bad}'")
        };
        return Err(FileOpError::BadName(format!(
            "A name cannot contain {shown}."
        )));
    }
    if name.chars().count() > NAME_MAX {
        return Err(FileOpError::BadName(format!(
            "A name can have at most {NAME_MAX} characters."
        )));
    }
    if odd_name(name) {
        return Err(FileOpError::BadName(format!(
            "{name} is not a name a file can have on Windows."
        )));
    }
    Ok(name.to_string())
}

// --- the writes --------------------------------------------------------------------------------

/// A new empty file `name` in the folder `dir` of `root`; its path below `root`.
pub fn new_file(root: &Path, dir: &str, name: &str) -> Result<String> {
    let folder = Folder::of(root)?;
    let (at, rel) = folder.child(dir, name)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&at)
        .map_err(|e| failed("create", &rel, &e))?;
    Ok(rel)
}

/// A new folder `name` in the folder `dir` of `root`; its path below `root`.
pub fn new_folder(root: &Path, dir: &str, name: &str) -> Result<String> {
    let folder = Folder::of(root)?;
    let (at, rel) = folder.child(dir, name)?;
    std::fs::create_dir(&at).map_err(|e| failed("create", &rel, &e))?;
    Ok(rel)
}

/// Renames `path` to `name` (in the same folder); its new path below `root`. Only a change of
/// case may keep the name "taken" (`readme` to `README`: the same file on Windows).
pub fn rename(root: &Path, path: &str, name: &str) -> Result<String> {
    let folder = Folder::of(root)?;
    let (from, rel) = folder.entry(path)?;
    if rel.is_empty() {
        return Err(FileOpError::Invalid(
            "The project's own folder is not renamed here.".to_string(),
        ));
    }
    let name = checked_name(name)?;
    let parent = from
        .parent()
        .ok_or_else(|| FileOpError::Invalid("That cannot be renamed.".to_string()))?;
    let to = parent.join(&name);
    if folder.secret(&to) {
        return Err(FileOpError::Sensitive(name));
    }
    let same_entry = from
        .file_name()
        .is_some_and(|old| old.to_string_lossy().to_lowercase() == name.to_lowercase());
    if !same_entry && std::fs::symlink_metadata(&to).is_ok() {
        return Err(FileOpError::Exists(name));
    }
    if from.file_name().is_some_and(|old| old.to_string_lossy() == name) {
        return Ok(rel);
    }
    move_new(&from, &to).map_err(|e| failed("rename", &rel, &e))?;
    Ok(join(parent_rel(&rel), &name))
}

/// The folder part of `a/b/c` (`a/b`; empty for a name at the top).
pub fn parent_rel(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// A copy of `path` beside it, as `name copy.ext`, `name copy 2.ext`...; its path below `root`.
pub fn duplicate(root: &Path, path: &str) -> Result<String> {
    let folder = Folder::of(root)?;
    let (from, rel) = folder.entry(path)?;
    if rel.is_empty() {
        return Err(FileOpError::Invalid(
            "The project's own folder is not duplicated here.".to_string(),
        ));
    }
    let parent = from
        .parent()
        .ok_or_else(|| FileOpError::Invalid("That cannot be duplicated.".to_string()))?
        .to_path_buf();
    copy_into(&folder, &from, &parent, parent_rel(&rel))
}

/// Pastes `items` (paths below `root`) into the folder `dest`: copied (a name already there gets
/// the next `name copy`), or moved when `cut` (a name already there refuses the item). The new
/// paths, in order. An item that cannot go stops the paste; the ones before it have gone.
pub fn paste(root: &Path, items: &[String], dest: &str, cut: bool) -> Result<Vec<String>> {
    let folder = Folder::of(root)?;
    let (dest_at, dest_rel) = folder.dir(dest)?;
    let mut done = Vec::new();
    for item in items {
        let (from, rel) = folder.entry(item)?;
        if rel.is_empty() {
            return Err(FileOpError::Invalid(
                "The project's own folder is not pasted.".to_string(),
            ));
        }
        // Into itself (or below itself): never.
        if dest_at == from || dest_at.starts_with(&from) {
            return Err(FileOpError::Invalid(format!(
                "{rel} cannot be pasted into itself."
            )));
        }
        if cut {
            let name = from
                .file_name()
                .ok_or_else(|| FileOpError::Invalid("That cannot be moved.".to_string()))?
                .to_string_lossy()
                .into_owned();
            let to = dest_at.join(&name);
            if from.parent() == Some(dest_at.as_path()) {
                // Cut and pasted into its own folder: where it is.
                done.push(rel);
                continue;
            }
            if std::fs::symlink_metadata(&to).is_ok() {
                return Err(FileOpError::Exists(name));
            }
            if has_credentials(&from) {
                return Err(FileOpError::Sensitive(rel));
            }
            move_new(&from, &to).map_err(|e| failed("move", &rel, &e))?;
            done.push(join(&dest_rel, &name));
        } else {
            done.push(copy_into(&folder, &from, &dest_at, &dest_rel)?);
        }
    }
    Ok(done)
}

/// Moves `path` to the Recycle Bin; nothing is deleted for good here. Blocks.
pub fn delete(root: &Path, path: &str) -> Result<()> {
    delete_with(root, path, &recycle)
}

/// [`delete`] with the way of removing the item given (the tests').
pub fn delete_with(
    root: &Path,
    path: &str,
    remover: &dyn Fn(&Path) -> std::result::Result<(), String>,
) -> Result<()> {
    let folder = Folder::of(root)?;
    let (at, rel) = folder.entry(path)?;
    if rel.is_empty() {
        return Err(FileOpError::Invalid(
            "The project's own folder is not deleted here.".to_string(),
        ));
    }
    remover(&at).map_err(|why| {
        FileOpError::Failed(format!("{rel} could not be moved to the Recycle Bin: {why}"))
    })
}

// --- copying -----------------------------------------------------------------------------------

/// Copies `from` into the folder `dir_at` (below the project as `dir_rel`) under a free name:
/// its own when free, else `name copy`, `name copy 2`...
fn copy_into(folder: &Folder, from: &Path, dir_at: &Path, dir_rel: &str) -> Result<String> {
    let name = from
        .file_name()
        .ok_or_else(|| FileOpError::Invalid("That cannot be copied.".to_string()))?
        .to_string_lossy()
        .into_owned();
    let shown = join(dir_rel, &name);
    if has_credentials(from) {
        return Err(FileOpError::Sensitive(shown));
    }
    let is_dir = from.is_dir();
    let mut candidate = name.clone();
    let mut n = 1;
    while std::fs::symlink_metadata(dir_at.join(&candidate)).is_ok() {
        candidate = copy_name(&name, is_dir, n);
        n += 1;
        if n > 10_000 {
            return Err(FileOpError::Exists(name));
        }
    }
    let to = dir_at.join(&candidate);
    if folder.secret(&to) {
        return Err(FileOpError::Sensitive(join(dir_rel, &candidate)));
    }
    // The copy is made only under a name still free when it is made (`create_dir`, `CopyFileW`
    // told to fail): a name taken meanwhile is never written over, nor removed below.
    let made = if is_dir {
        std::fs::create_dir(&to).and_then(|()| {
            copy_tree(from, &to).inspect_err(|_| {
                // What was copied so far goes: half a folder is worse than none.
                let _ = std::fs::remove_dir_all(&to);
            })
        })
    } else {
        copy_new(from, &to)
    };
    if let Err(e) = made {
        return Err(match e.kind() {
            std::io::ErrorKind::InvalidInput => FileOpError::Linked(shown),
            _ => failed("copy", &shown, &e),
        });
    }
    Ok(join(dir_rel, &candidate))
}

/// `name copy.ext` (n = 1), `name copy 2.ext`... A folder, or a name with no extension, gets the
/// suffix at its end; a leading dot is not an extension (`.gitignore copy`).
fn copy_name(name: &str, is_dir: bool, n: usize) -> String {
    let suffix = if n <= 1 {
        " copy".to_string()
    } else {
        format!(" copy {n}")
    };
    match name.rfind('.') {
        Some(dot) if !is_dir && dot > 0 && dot + 1 < name.len() => {
            format!("{}{}{}", &name[..dot], suffix, &name[dot..])
        }
        _ => format!("{name}{suffix}"),
    }
}

/// Whether `path` (a file or a folder, searched whole) is or holds credentials, or a link.
fn has_credentials(path: &Path) -> bool {
    if files::is_private(path) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    entries
        .flatten()
        .any(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => has_credentials(&entry.path()),
            _ => files::is_private(&entry.path()),
        })
}

/// Copies what is in the folder `from` into the folder `to` (just made, empty). A link anywhere
/// in it stops the copy with `InvalidInput` (the caller says "link").
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    if is_link(&meta) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        let meta = std::fs::symlink_metadata(&src)?;
        if is_link(&meta) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        if meta.is_dir() {
            std::fs::create_dir(&dst)?;
            copy_tree(&src, &dst)?;
        } else {
            copy_new(&src, &dst)?;
        }
    }
    Ok(())
}

/// A path as the wide, `\\?\` form the Win32 calls below take (no `MAX_PATH` limit; the paths
/// here are absolute and already lexical).
fn wide_verbatim(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt as _;
    let text = path.as_os_str();
    let shown = text.to_string_lossy();
    let mut out: Vec<u16> = if shown.starts_with(r"\\?\") {
        Vec::new()
    } else if let Some(share) = shown.strip_prefix(r"\\") {
        let mut out: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
        out.extend(std::ffi::OsStr::new(share).encode_wide());
        out.push(0);
        return out;
    } else {
        r"\\?\".encode_utf16().collect()
    };
    out.extend(text.encode_wide());
    out.push(0);
    out
}

fn last_error(error: windows::core::Error) -> std::io::Error {
    // A Win32 error comes back as `HRESULT_FROM_WIN32(code)`.
    std::io::Error::from_raw_os_error(error.code().0 & 0xFFFF)
}

/// Renames or moves `from` to `to`, which must not exist: `std::fs::rename` replaces a file
/// already there (`MOVEFILE_REPLACE_EXISTING`); this never does, even when the name was taken
/// after it was checked.
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::PCWSTR;
    let (from, to) = (wide_verbatim(from), wide_verbatim(to));
    // SAFETY: both buffers end in a NUL and live for the call.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map_err(last_error)
}

/// Copies the file `from` to `to`, which must not exist (`std::fs::copy` writes over a file
/// already there).
fn copy_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::CopyFileW;
    use windows::core::PCWSTR;
    let (from, to) = (wide_verbatim(from), wide_verbatim(to));
    // SAFETY: both buffers end in a NUL and live for the call.
    unsafe { CopyFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), true) }.map_err(last_error)
}

fn failed(what: &str, rel: &str, error: &std::io::Error) -> FileOpError {
    match error.kind() {
        std::io::ErrorKind::AlreadyExists => FileOpError::Exists(rel.to_string()),
        std::io::ErrorKind::NotFound => FileOpError::NotFound(rel.to_string()),
        std::io::ErrorKind::PermissionDenied => {
            FileOpError::Failed(format!("Could not {what} {rel}: access denied."))
        }
        _ => FileOpError::Failed(format!("Could not {what} {rel}: {error}.")),
    }
}

// --- the Recycle Bin ---------------------------------------------------------------------------

/// Sends `path` to the Recycle Bin (see the module's note on `FOF_WANTNUKEWARNING`).
pub fn recycle(path: &Path) -> std::result::Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    use windows::core::PCWSTR;
    // The shell expands `*` and `?` in `pFrom`; no entry is named so, but a path that has one
    // never reaches it.
    if path.to_string_lossy().contains(['*', '?']) {
        return Err("the name has a wildcard".to_string());
    }
    // `pFrom` is a list of paths ending in two NULs, absolute, with backslashes and no `\\?\`.
    let mut from: Vec<u16> = plain(&lexical(path)).as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING)
            .0 as u16,
        ..Default::default()
    };
    // SAFETY: `op` and the buffer `pFrom` points to live for the call; the call reads them.
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(format!("the shell answered {code:#x}"));
    }
    if op.fAnyOperationsAborted.as_bool() {
        return Err("it was cancelled".to_string());
    }
    Ok(())
}

// --- on the core -------------------------------------------------------------------------------

impl Core {
    /// The folder of thread `session`, with the app's data folder kept out of it.
    fn file_root(&self, session: &str) -> Result<PathBuf> {
        keep_out(self.data_dir());
        let record = self
            .runtime()
            .store()
            .session(session)
            .map_err(|e| FileOpError::Failed(format!("{e:#}")))?
            .ok_or(FileOpError::NoFolder)?;
        Ok(PathBuf::from(record.cwd))
    }

    /// A new empty file (`folder` false) or folder in the folder `dir` of the thread's folder;
    /// its path below it. Blocks.
    pub fn file_new(&self, session: &str, dir: &str, name: &str, folder: bool) -> Result<String> {
        let root = self.file_root(session)?;
        if folder {
            new_folder(&root, dir, name)
        } else {
            new_file(&root, dir, name)
        }
    }

    /// Renames `path` to `name`; its new path. Blocks.
    pub fn file_rename(&self, session: &str, path: &str, name: &str) -> Result<String> {
        rename(&self.file_root(session)?, path, name)
    }

    /// Pastes `items` into `dest` (copied, or moved when `cut`); the new paths. Blocks.
    pub fn file_paste(
        &self,
        session: &str,
        items: &[String],
        dest: &str,
        cut: bool,
    ) -> Result<Vec<String>> {
        paste(&self.file_root(session)?, items, dest, cut)
    }

    /// A copy of `path` beside it; its path. Blocks.
    pub fn file_duplicate(&self, session: &str, path: &str) -> Result<String> {
        duplicate(&self.file_root(session)?, path)
    }

    /// Moves `path` to the Recycle Bin. Blocks.
    pub fn file_delete(&self, session: &str, path: &str) -> Result<()> {
        delete(&self.file_root(session)?, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct World {
        root: PathBuf,
        _dir: athena_testdir::TestDir,
    }

    fn world() -> World {
        let dir = athena_testdir::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir_all(root.join("src/deep")).unwrap();
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(root.join("README.md"), "# hi").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("src/deep/x.txt"), "x").unwrap();
        World { root, _dir: dir }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A junction (no privilege needed) from `link` to `target`.
    fn junction(link: &Path, target: &Path) {
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?} {} -> {}", link.display(), target.display());
    }

    fn remove_junction(link: &Path) {
        // `remove_dir` removes the link, never what it points at.
        std::fs::remove_dir(link).unwrap();
    }

    #[test]
    fn a_new_file_and_a_new_folder_are_made_in_a_folder_and_never_over_a_name() {
        let w = world();
        assert_eq!(new_file(&w.root, "src", "lib.rs").unwrap(), "src/lib.rs");
        assert!(w.root.join("src/lib.rs").is_file());
        assert_eq!(new_folder(&w.root, "src", "gen").unwrap(), "src/gen");
        assert!(w.root.join("src/gen").is_dir());
        assert_eq!(new_file(&w.root, "", "top.txt").unwrap(), "top.txt");
        // The name is taken: by a file, by a folder, in another case.
        for name in ["main.rs", "deep", "MAIN.RS"] {
            assert!(
                matches!(new_file(&w.root, "src", name), Err(FileOpError::Exists(_))),
                "{name}"
            );
            assert!(
                matches!(new_folder(&w.root, "src", name), Err(FileOpError::Exists(_))),
                "{name}"
            );
        }
        assert_eq!(std::fs::read_to_string(w.root.join("src/main.rs")).unwrap(), "fn main() {}");
        // Not a folder, not there.
        assert!(matches!(
            new_file(&w.root, "README.md", "a"),
            Err(FileOpError::Invalid(_))
        ));
        assert!(matches!(
            new_file(&w.root, "nowhere", "a"),
            Err(FileOpError::NotFound(_))
        ));
    }

    #[test]
    fn names_that_windows_reads_as_something_else_are_refused() {
        let w = world();
        for name in [
            "", "  ", ".", "..", "a/b", "a\\b", "a:b", "a?", "a*", "a|b", "a<b", "CON", "nul.txt",
            "com1", "trailing.", "a\u{1}b", "COM¹", "lpt³.txt",
        ] {
            let before = names(&w.root);
            assert!(
                matches!(new_file(&w.root, "", name), Err(FileOpError::BadName(_))),
                "{name:?}"
            );
            assert_eq!(names(&w.root), before, "{name:?} made something");
        }
        assert!(matches!(
            new_file(&w.root, "", &"a".repeat(300)),
            Err(FileOpError::BadName(_))
        ));
        // Surrounding spaces are dropped, the rest is a name.
        assert_eq!(new_file(&w.root, "", "  notes.txt ").unwrap(), "notes.txt");
        // Credentials and git's own folder are not made.
        for name in [".env", ".git", "id_rsa", "server.pem"] {
            assert!(
                matches!(new_file(&w.root, "", name), Err(FileOpError::Sensitive(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn a_path_outside_the_folder_is_refused_before_anything_is_done() {
        let w = world();
        let outside = w.root.parent().unwrap().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "s").unwrap();
        let abs = outside.to_string_lossy().into_owned();
        for dir in ["..", "../outside", "src/../..", &abs, "C:foo", r"\\host\share"] {
            assert!(
                matches!(new_file(&w.root, dir, "a.txt"), Err(FileOpError::Outside(_))),
                "{dir}"
            );
        }
        for path in ["../outside/secret.txt", &format!("{abs}\\secret.txt")] {
            assert!(
                matches!(rename(&w.root, path, "b.txt"), Err(FileOpError::Outside(_))),
                "{path}"
            );
            assert!(matches!(duplicate(&w.root, path), Err(FileOpError::Outside(_))));
            assert!(matches!(
                delete_with(&w.root, path, &|_| panic!("removed")),
                Err(FileOpError::Outside(_))
            ));
            assert!(matches!(
                paste(&w.root, &[path.to_string()], "", true),
                Err(FileOpError::Outside(_))
            ));
        }
        assert!(matches!(
            paste(&w.root, &["README.md".to_string()], "../outside", false),
            Err(FileOpError::Outside(_))
        ));
        assert_eq!(names(&outside), ["secret.txt"]);
        // `src/../README.md` is inside, whatever the route.
        assert_eq!(rename(&w.root, "src/../README.md", "READ.md").unwrap(), "READ.md");
    }

    #[test]
    fn a_rename_keeps_the_folder_refuses_a_taken_name_and_allows_a_change_of_case() {
        let w = world();
        assert_eq!(rename(&w.root, "src/main.rs", "app.rs").unwrap(), "src/app.rs");
        assert!(w.root.join("src/app.rs").is_file() && !w.root.join("src/main.rs").exists());
        assert_eq!(rename(&w.root, "src/deep", "deeper").unwrap(), "src/deeper");
        assert!(w.root.join("src/deeper/x.txt").is_file());
        // Taken (a sibling), the same name again does nothing, a change of case works.
        std::fs::write(w.root.join("src/other.rs"), "").unwrap();
        assert!(matches!(
            rename(&w.root, "src/app.rs", "other.rs"),
            Err(FileOpError::Exists(_))
        ));
        assert!(matches!(
            rename(&w.root, "src/app.rs", "OTHER.RS"),
            Err(FileOpError::Exists(_))
        ));
        assert_eq!(rename(&w.root, "src/app.rs", "app.rs").unwrap(), "src/app.rs");
        assert_eq!(rename(&w.root, "README.md", "readme.md").unwrap(), "readme.md");
        assert_eq!(names(&w.root), ["docs", "readme.md", "src"]);
        // Not a name, nothing there, the folder itself, credentials.
        assert!(matches!(rename(&w.root, "src/app.rs", "a/b"), Err(FileOpError::BadName(_))));
        assert!(matches!(rename(&w.root, "nope", "x"), Err(FileOpError::NotFound(_))));
        assert!(matches!(rename(&w.root, "", "x"), Err(FileOpError::Invalid(_))));
        assert!(matches!(
            rename(&w.root, "src/app.rs", ".env"),
            Err(FileOpError::Sensitive(_))
        ));
        std::fs::write(w.root.join(".env"), "KEY=1").unwrap();
        assert!(matches!(rename(&w.root, ".env", "plain.txt"), Err(FileOpError::Sensitive(_))));
        assert_eq!(std::fs::read_to_string(w.root.join(".env")).unwrap(), "KEY=1");
    }

    #[test]
    fn a_duplicate_takes_the_next_free_copy_name() {
        let w = world();
        assert_eq!(duplicate(&w.root, "README.md").unwrap(), "README copy.md");
        assert_eq!(duplicate(&w.root, "README.md").unwrap(), "README copy 2.md");
        assert_eq!(duplicate(&w.root, "README copy.md").unwrap(), "README copy copy.md");
        assert_eq!(std::fs::read_to_string(w.root.join("README copy 2.md")).unwrap(), "# hi");
        // A folder is copied whole, a name with no extension takes the suffix at its end.
        assert_eq!(duplicate(&w.root, "src").unwrap(), "src copy");
        assert!(w.root.join("src copy/deep/x.txt").is_file());
        assert!(w.root.join("src/deep/x.txt").is_file(), "the original stays");
        std::fs::write(w.root.join(".gitignore"), "target").unwrap();
        assert_eq!(duplicate(&w.root, ".gitignore").unwrap(), ".gitignore copy");
        // Nested in a folder, the copy is beside the original.
        assert_eq!(duplicate(&w.root, "src/main.rs").unwrap(), "src/main copy.rs");
        assert!(matches!(duplicate(&w.root, ""), Err(FileOpError::Invalid(_))));
        assert!(matches!(duplicate(&w.root, "nope"), Err(FileOpError::NotFound(_))));
    }

    #[test]
    fn paste_copies_with_a_free_name_and_moves_without_overwriting() {
        let w = world();
        // Copy a file and a folder into docs.
        let items = ["README.md".to_string(), "src".to_string()];
        assert_eq!(paste(&w.root, &items, "docs", false).unwrap(), ["docs/README.md", "docs/src"]);
        assert!(w.root.join("README.md").is_file() && w.root.join("src").is_dir());
        assert!(w.root.join("docs/src/deep/x.txt").is_file());
        // The same again: the names are taken, so the copies take the next free ones.
        assert_eq!(
            paste(&w.root, &items, "docs", false).unwrap(),
            ["docs/README copy.md", "docs/src copy"]
        );
        // A copy pasted into its own folder is a duplicate.
        assert_eq!(
            paste(&w.root, &["README.md".to_string()], "", false).unwrap(),
            ["README copy.md"]
        );
        // Cut: moved; a name taken refuses and moves nothing; into its own folder it stays.
        std::fs::write(w.root.join("move.txt"), "m").unwrap();
        assert_eq!(
            paste(&w.root, &["move.txt".to_string()], "src", true).unwrap(),
            ["src/move.txt"]
        );
        assert!(!w.root.join("move.txt").exists());
        std::fs::write(w.root.join("move.txt"), "other").unwrap();
        assert!(matches!(
            paste(&w.root, &["move.txt".to_string()], "src", true),
            Err(FileOpError::Exists(_))
        ));
        assert_eq!(std::fs::read_to_string(w.root.join("src/move.txt")).unwrap(), "m");
        assert_eq!(std::fs::read_to_string(w.root.join("move.txt")).unwrap(), "other");
        assert_eq!(
            paste(&w.root, &["src/move.txt".to_string()], "src", true).unwrap(),
            ["src/move.txt"]
        );
        // A folder moved with what is in it.
        assert_eq!(
            paste(&w.root, &["src/deep".to_string()], "docs", true).unwrap(),
            ["docs/deep"]
        );
        assert!(w.root.join("docs/deep/x.txt").is_file() && !w.root.join("src/deep").exists());
    }

    #[test]
    fn a_folder_is_never_pasted_into_itself_or_into_a_file() {
        let w = world();
        for cut in [false, true] {
            for dest in ["src", "src/deep"] {
                assert!(
                    matches!(
                        paste(&w.root, &["src".to_string()], dest, cut),
                        Err(FileOpError::Invalid(_))
                    ),
                    "{dest} cut={cut}"
                );
            }
            assert!(matches!(
                paste(&w.root, &["src".to_string()], "README.md", cut),
                Err(FileOpError::Invalid(_))
            ));
        }
        assert_eq!(names(&w.root.join("src")), ["deep", "main.rs"]);
        assert!(matches!(
            paste(&w.root, &[String::new()], "docs", false),
            Err(FileOpError::Invalid(_))
        ));
    }

    #[test]
    fn credentials_are_not_copied_under_another_name() {
        let w = world();
        std::fs::create_dir(w.root.join("app")).unwrap();
        std::fs::write(w.root.join("app/.env"), "KEY=1").unwrap();
        std::fs::write(w.root.join("app/ok.txt"), "ok").unwrap();
        assert!(matches!(duplicate(&w.root, "app"), Err(FileOpError::Sensitive(_))));
        assert!(
            matches!(
                paste(&w.root, &["app".to_string()], "docs", false),
                Err(FileOpError::Sensitive(_))
            )
        );
        assert!(!w.root.join("app copy").exists() && !w.root.join("docs/app").exists());
        // Moving it would carry the same folder: refused as well; the source stays whole.
        assert!(matches!(
            paste(&w.root, &["app".to_string()], "docs", true),
            Err(FileOpError::Sensitive(_))
        ));
        assert!(w.root.join("app/.env").is_file());
        // The file itself is not named by the tree, and not reached by name either.
        assert!(matches!(duplicate(&w.root, "app/.env"), Err(FileOpError::Sensitive(_))));
        assert!(matches!(
            delete_with(&w.root, "app/.env", &|_| panic!("removed")),
            Err(FileOpError::Sensitive(_))
        ));
    }

    #[test]
    fn delete_goes_through_the_remover_and_never_touches_the_folder_itself() {
        let w = world();
        let seen = RefCell::new(Vec::new());
        let remover = |path: &Path| {
            seen.borrow_mut().push(path.to_path_buf());
            if path.is_dir() {
                std::fs::remove_dir_all(path).map_err(|e| e.to_string())
            } else {
                std::fs::remove_file(path).map_err(|e| e.to_string())
            }
        };
        delete_with(&w.root, "src/main.rs", &remover).unwrap();
        delete_with(&w.root, "docs", &remover).unwrap();
        assert_eq!(seen.borrow().len(), 2);
        // The remover gets the plain path (no `\\?\`), inside the folder.
        for path in seen.borrow().iter() {
            assert!(!path.to_string_lossy().starts_with(r"\\?\"), "{path:?}");
        }
        assert!(!w.root.join("src/main.rs").exists() && !w.root.join("docs").exists());
        assert!(matches!(
            delete_with(&w.root, "", &remover),
            Err(FileOpError::Invalid(_))
        ));
        assert!(matches!(
            delete_with(&w.root, "gone", &remover),
            Err(FileOpError::NotFound(_))
        ));
        assert!(w.root.is_dir());
        // A refusal of the shell comes back as a failure and leaves the file.
        let refused = |_: &Path| Err("the shell answered 0x7c".to_string());
        assert!(matches!(
            delete_with(&w.root, "README.md", &refused),
            Err(FileOpError::Failed(_))
        ));
        assert!(w.root.join("README.md").is_file());
    }

    #[test]
    fn a_link_is_never_followed_renamed_copied_or_deleted_through() {
        let w = world();
        let outside = w.root.parent().unwrap().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "s").unwrap();
        junction(&w.root.join("out"), &outside);
        // A junction leading out, and one leading inside, both count as links.
        junction(&w.root.join("in"), &w.root.join("docs"));
        for link in ["out", "in"] {
            assert!(matches!(rename(&w.root, link, "x"), Err(FileOpError::Linked(_))), "{link}");
            assert!(matches!(duplicate(&w.root, link), Err(FileOpError::Linked(_))));
            assert!(matches!(
                delete_with(&w.root, link, &|_| panic!("removed")),
                Err(FileOpError::Linked(_))
            ));
            assert!(matches!(
                paste(&w.root, &[link.to_string()], "src", false),
                Err(FileOpError::Linked(_))
            ));
            assert!(matches!(
                paste(&w.root, &[link.to_string()], "src", true),
                Err(FileOpError::Linked(_))
            ));
            // Into it, or below it.
            assert!(matches!(new_file(&w.root, link, "a.txt"), Err(FileOpError::Linked(_))));
            assert!(matches!(new_folder(&w.root, link, "a"), Err(FileOpError::Linked(_))));
            assert!(matches!(
                paste(&w.root, &["README.md".to_string()], link, false),
                Err(FileOpError::Linked(_))
            ));
        }
        for path in ["out/secret.txt", "in"] {
            assert!(matches!(rename(&w.root, path, "x"), Err(FileOpError::Linked(_))), "{path}");
        }
        assert!(matches!(
            delete_with(&w.root, "out/secret.txt", &|_| panic!("removed")),
            Err(FileOpError::Linked(_))
        ));
        assert_eq!(names(&outside), ["secret.txt"], "nothing outside changed");
        // A folder that holds a link is not copied (and no half-copy is left).
        std::fs::create_dir(w.root.join("holder")).unwrap();
        junction(&w.root.join("holder").join("link"), &outside);
        assert!(matches!(duplicate(&w.root, "holder"), Err(FileOpError::Linked(_))));
        assert!(!w.root.join("holder copy").exists());
        remove_junction(&w.root.join("holder").join("link"));
        remove_junction(&w.root.join("out"));
        remove_junction(&w.root.join("in"));
        assert_eq!(names(&outside), ["secret.txt"]);
    }

    /// The 8.3 short name of `path`, when the volume made one.
    fn short_name(path: &Path) -> Option<String> {
        use std::os::windows::ffi::OsStrExt as _;
        use windows::Win32::Storage::FileSystem::GetShortPathNameW;
        let long: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut buf = vec![0u16; 1024];
        // SAFETY: `long` ends in a NUL; `buf` is as long as said.
        let n = unsafe {
            GetShortPathNameW(windows::core::PCWSTR(long.as_ptr()), Some(&mut buf))
        } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let short = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
        let name = short.file_name()?.to_string_lossy().into_owned();
        (name != path.file_name()?.to_string_lossy()).then_some(name)
    }

    #[test]
    fn another_spelling_of_a_name_is_held_to_the_same_rules() {
        let w = world();
        std::fs::create_dir(w.root.join(".git")).unwrap();
        std::fs::write(w.root.join(".git/config"), "[core]").unwrap();
        // Another case.
        assert!(matches!(new_file(&w.root, ".GIT", "x"), Err(FileOpError::Sensitive(_))));
        // A folder is never pasted into itself, whatever case its path is asked in.
        for cut in [false, true] {
            assert!(
                matches!(
                    paste(&w.root, &["SRC".to_string()], "src/deep", cut),
                    Err(FileOpError::Invalid(_))
                ),
                "cut={cut}"
            );
        }
        assert_eq!(names(&w.root.join("src/deep")), ["x.txt"]);
        // An 8.3 short name (`GIT~1`), where the volume makes them.
        let Some(short) = short_name(&w.root.join(".git")) else {
            eprintln!("no 8.3 names on this volume: the short-name half is skipped");
            return;
        };
        assert!(matches!(new_file(&w.root, &short, "x"), Err(FileOpError::Sensitive(_))));
        let config = format!("{short}/config");
        assert!(matches!(
            delete_with(&w.root, &config, &|_| panic!("removed")),
            Err(FileOpError::Sensitive(_))
        ));
        assert!(matches!(rename(&w.root, &config, "c"), Err(FileOpError::Sensitive(_))));
        assert!(matches!(duplicate(&w.root, &config), Err(FileOpError::Sensitive(_))));
        assert!(matches!(
            paste(&w.root, &["README.md".to_string()], &short, false),
            Err(FileOpError::Sensitive(_))
        ));
        assert_eq!(names(&w.root.join(".git")), ["config"]);
    }

    #[test]
    fn an_entry_holding_the_app_data_folder_is_not_taken_whole() {
        let w = world();
        let data = w.root.join("AppData/Roaming/athena");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("sessions.db"), "db").unwrap();
        keep_out(&data);
        for path in ["AppData", "AppData/Roaming", "AppData/Roaming/athena"] {
            assert!(
                matches!(rename(&w.root, path, "x"), Err(FileOpError::Sensitive(_))),
                "{path}"
            );
            assert!(matches!(duplicate(&w.root, path), Err(FileOpError::Sensitive(_))));
            assert!(matches!(
                delete_with(&w.root, path, &|_| panic!("removed")),
                Err(FileOpError::Sensitive(_))
            ));
            assert!(matches!(
                paste(&w.root, &[path.to_string()], "docs", true),
                Err(FileOpError::Sensitive(_))
            ));
        }
        assert!(data.join("sessions.db").is_file());
        // Its neighbours and the project's own writes are untouched by the rule.
        std::fs::create_dir(w.root.join("AppData/Local")).unwrap();
        assert_eq!(rename(&w.root, "AppData/Local", "Other").unwrap(), "AppData/Other");
        assert_eq!(new_file(&w.root, "", "a.txt").unwrap(), "a.txt");
    }

    #[test]
    fn the_folder_gone_is_said() {
        let dir = athena_testdir::tempdir().unwrap();
        let gone = dir.path().join("gone");
        assert_eq!(new_file(&gone, "", "a").unwrap_err(), FileOpError::NoFolder);
        assert_eq!(delete(&gone, "a").unwrap_err(), FileOpError::NoFolder);
        assert!(FileOpError::NoFolder.message().contains("no longer exists"));
    }

    /// The real Recycle Bin, once: the item leaves the disk through the shell. It is the one test
    /// that puts something in the user's bin (a file with a name no one else has), so it only runs
    /// when asked: `cargo test -p athena_core file_ops -- --ignored`.
    #[test]
    #[ignore = "puts one small file in the user's Recycle Bin"]
    fn the_real_recycle_bin_takes_a_file_and_a_folder() {
        let w = world();
        let name = format!("athena-cp1011-recycle-{}.txt", std::process::id());
        std::fs::write(w.root.join(&name), "x").unwrap();
        delete(&w.root, &name).unwrap();
        assert!(!w.root.join(&name).exists());
        delete(&w.root, "docs").unwrap();
        assert!(!w.root.join("docs").exists());
    }
}
