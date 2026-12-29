//! Projects as containers (native UI CP8.3): what a project holds beyond the shared store's rows.
//! The store (`projects`, `project_folders`; frozen, shared with the GPUI app and v0.4.5) keeps a
//! project's name and its ordered folders, the first one primary, and allows none. What it cannot
//! keep lives in the data folder's `projects.json`:
//!
//! - a project's **icon**: a glyph from a short list ([`GLYPHS`]) or a picture the user picked,
//!   copied into `project-icons/` as a small PNG (never read again from where it came from);
//! - **membership**: which sessions belong to a project by choice: a thread started in or moved to
//!   a project (CP10.2: any project, so two projects that hold one folder keep their own threads),
//!   a branch in its parent's. A session with no entry (one made before 0.5.4 included) is a
//!   project's when its folder lies in one of the project's folders (`project_for_path`). The
//!   runtime reads it too, when it builds a session's prompt (`Runtime::set_project_lookup`).
//! - **threads kept out** (CP11.8): the threads of a project that was removed. No folder's
//!   project claims them (not a user's one that holds their folder, not an automatic one of
//!   their repository): they sit under No project. Without this, removing a project whose folder
//!   is a git repository rebuilt an automatic project of the same name as soon as a thread of it
//!   came back. A thread put into a project (a move; [`ProjectData::set_member`]) leaves the list.
//!
//! ```json
//! { "version": 1,
//!   "projects": { "prj_…": { "icon": { "kind": "glyph", "name": "rocket" } },
//!                 "prj_…": { "icon": { "kind": "picture", "file": "project-icons/prj_…-1a2b.png" } } },
//!   "sessions": { "ses_…": "prj_…" },
//!   "kept_out": [ "ses_…" ] }
//! ```
//!
//! The file tolerates being missing (nothing set), stale (an entry for a project or session that is
//! gone is ignored; our own deletes prune it) and hand-edited (unknown keys are kept, an entry that
//! does not read is skipped alone). It is read from disk on every call, so an edit made while the
//! app runs is not overwritten by an old copy. A file that exists but is not a JSON object is
//! never written over: reads see nothing, writes fail with a message saying so. Writes go to a
//! sibling file renamed over the old one, so an interrupted write cannot truncate it. Blocking.
//!
//! t3code: `apps/web/src/components/settings/projectIconOptions.ts` (the icon kinds and the popular
//! glyphs), `apps/server/src/project/ManagedProjectFolders.ts` (a chat with no project folder gets
//! one of its own: `Runtime::create_scratch_session`). the `projects_db` has an `icon` column
//! the page reads as null here; the Tauri page's shapes do not change.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context as _, Result, anyhow, bail};
use serde_json::{Map, Value, json};

/// The side file, in the data folder.
pub const FILE: &str = "projects.json";
/// Where pictures are copied to, in the data folder.
pub const ICON_DIR: &str = "project-icons";
/// The key of the threads kept out of any folder's project.
const KEPT_OUT: &str = "kept_out";
/// The largest picture file accepted.
pub const MAX_PICTURE_BYTES: u64 = 2 * 1024 * 1024;
/// The largest picture accepted, in pixels per side (before it is made small).
pub const MAX_PICTURE_SIDE: u32 = 4096;
/// The stored picture's side, in pixels.
pub const ICON_SIDE: u32 = 64;
/// The picture types accepted (by extension; the content is decoded to be sure). No SVG: it can
/// carry scripts and links, and nothing here needs it.
pub const PICTURE_TYPES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// The glyphs a project's icon can be: Lucide names, t3code's "popular" list.
pub const GLYPHS: &[&str] = &[
    "folder-code",
    "code",
    "terminal",
    "globe",
    "server",
    "database",
    "bot",
    "sparkles",
    "smartphone",
    "monitor",
    "package",
    "book-open",
    "flask-conical",
    "shield-check",
    "rocket",
    "gamepad-2",
    "music",
    "image",
    "git-branch",
    "workflow",
    "wrench",
    "layers",
];

/// What a project's removal drops from `projects.json` and `project-icons/`
/// ([`ProjectData::backup`]).
#[derive(Debug, Clone)]
pub struct ProjectBackup {
    entry: Option<Value>,
    members: Vec<String>,
    picture: Option<(String, Vec<u8>)>,
}

/// A project's icon as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectIcon {
    /// One of [`GLYPHS`], drawn in the project's colour.
    Glyph(String),
    /// A picture in `project-icons/` (the absolute path of the stored PNG).
    Picture(PathBuf),
}

/// What the user chose for a project's icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconChoice {
    /// The monogram (the default): nothing stored.
    Automatic,
    Glyph(String),
    /// A picture file to copy in (checked, made small).
    Picture(PathBuf),
}

/// `projects.json`, read and written whole.
pub struct ProjectData {
    data_dir: PathBuf,
    /// One writer at a time (read, change, write back).
    write: Mutex<()>,
}

/// What reading the file found.
enum Read {
    Doc(Map<String, Value>),
    /// The file exists but could not be read as a JSON object: the reason.
    Broken(String),
}

impl ProjectData {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            write: Mutex::new(()),
        }
    }

    fn path(&self) -> PathBuf {
        self.data_dir.join(FILE)
    }

    fn read(&self) -> Read {
        let bytes = match std::fs::read(self.path()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Doc(Map::new()),
            Err(e) => return Read::Broken(format!("it could not be read ({e})")),
        };
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(doc)) => Read::Doc(doc),
            Ok(_) => Read::Broken("it is not a JSON object".into()),
            Err(e) => Read::Broken(format!("it is not valid JSON ({e})")),
        }
    }

    /// The document for reading: a broken file reads as empty.
    fn doc(&self) -> Map<String, Value> {
        match self.read() {
            Read::Doc(doc) => doc,
            Read::Broken(why) => {
                tracing::warn!("{FILE} is ignored: {why}");
                Map::new()
            }
        }
    }

    /// Whether the file exists and cannot be read (nothing is written to it then).
    pub fn broken(&self) -> Option<String> {
        match self.read() {
            Read::Broken(why) => Some(format!(
                "{} in the data folder can't be read: {why}. Fix or remove it; it is not \
                 overwritten.",
                FILE
            )),
            Read::Doc(_) => None,
        }
    }

    /// Reads, changes and writes the file back (atomically); refuses a broken file.
    fn change(&self, edit: impl FnOnce(&mut Map<String, Value>)) -> Result<()> {
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let mut doc = match self.read() {
            Read::Doc(doc) => doc,
            Read::Broken(_) => bail!(self.broken().unwrap_or_default()),
        };
        edit(&mut doc);
        doc.insert("version".into(), json!(1));
        let text = serde_json::to_string_pretty(&Value::Object(doc))?;
        write_atomic(&self.path(), text.as_bytes())
    }

    /// Each project's icon, by project id (entries that do not read are skipped).
    pub fn icons(&self) -> HashMap<String, ProjectIcon> {
        let doc = self.doc();
        let Some(projects) = doc.get("projects").and_then(Value::as_object) else {
            return HashMap::new();
        };
        projects
            .iter()
            .filter_map(|(id, entry)| Some((id.clone(), self.icon_of(entry.get("icon")?)?)))
            .collect()
    }

    fn icon_of(&self, icon: &Value) -> Option<ProjectIcon> {
        match icon.get("kind")?.as_str()? {
            "glyph" => {
                let name = icon.get("name")?.as_str()?;
                GLYPHS
                    .contains(&name)
                    .then(|| ProjectIcon::Glyph(name.to_string()))
            }
            "picture" => {
                let file = icon.get("file")?.as_str()?;
                let name = picture_file_name(file)?;
                let path = self.data_dir.join(ICON_DIR).join(name);
                path.is_file().then_some(ProjectIcon::Picture(path))
            }
            _ => None,
        }
    }

    /// Session id → project id, for sessions that belong to a project by choice (started in it,
    /// moved to it, or a branch of one of its threads).
    pub fn members(&self) -> HashMap<String, String> {
        let doc = self.doc();
        let Some(sessions) = doc.get("sessions").and_then(Value::as_object) else {
            return HashMap::new();
        };
        sessions
            .iter()
            .filter_map(|(sid, pid)| Some((sid.clone(), pid.as_str()?.to_string())))
            .collect()
    }

    /// The threads no folder's project takes (their project was removed).
    pub fn kept_out(&self) -> HashSet<String> {
        let doc = self.doc();
        let Some(list) = doc.get(KEPT_OUT).and_then(Value::as_array) else {
            return HashSet::new();
        };
        list.iter()
            .filter_map(|sid| sid.as_str().map(str::to_string))
            .collect()
    }

    /// Keeps these threads out of any folder's project, in one write.
    pub fn keep_out(&self, sessions: &[String]) -> Result<()> {
        if sessions.is_empty() {
            return Ok(());
        }
        self.change(|doc| {
            let slot = doc
                .entry(KEPT_OUT.to_string())
                .or_insert_with(|| Value::Array(Vec::new()));
            if !slot.is_array() {
                *slot = Value::Array(Vec::new());
            }
            let list = slot.as_array_mut().expect("made an array above");
            let had: HashSet<String> = list
                .iter()
                .filter_map(|sid| sid.as_str().map(str::to_string))
                .collect();
            list.extend(
                sessions
                    .iter()
                    .filter(|sid| !had.contains(*sid))
                    .map(|sid| json!(sid)),
            );
        })
    }

    /// Lets their folders' projects take these threads again (a removal that did not happen).
    pub fn let_in(&self, sessions: &[String]) -> Result<()> {
        if sessions.is_empty() {
            return Ok(());
        }
        self.change(|doc| {
            if let Some(list) = doc.get_mut(KEPT_OUT).and_then(Value::as_array_mut) {
                list.retain(|sid| {
                    !sid.as_str()
                        .is_some_and(|sid| sessions.iter().any(|s| s == sid))
                });
            }
        })
    }

    /// Sets (or with `None`, clears) a session's project. Either way the thread is somewhere by
    /// choice now (moved, or deleted), so it is no longer kept out of its folder's project.
    pub fn set_member(&self, session: &str, project: Option<&str>) -> Result<()> {
        if project.is_none()
            && !self.members().contains_key(session)
            && !self.kept_out().contains(session)
        {
            return Ok(());
        }
        self.change(|doc| {
            if let Some(list) = doc.get_mut(KEPT_OUT).and_then(Value::as_array_mut) {
                list.retain(|sid| sid.as_str() != Some(session));
            }
            let sessions = object_at(doc, "sessions");
            match project {
                Some(project) => {
                    sessions.insert(session.to_string(), json!(project));
                }
                None => {
                    sessions.remove(session);
                }
            }
        })
    }

    /// Sets a project's icon: a glyph from the list, a picture (checked and copied in), or back
    /// to the monogram. A picture replaced or dropped is deleted from `project-icons/` (only ours:
    /// a file named for this project).
    pub fn set_icon(&self, project: &str, choice: IconChoice) -> Result<()> {
        let stored = match choice {
            IconChoice::Automatic => None,
            IconChoice::Glyph(name) => {
                if !GLYPHS.contains(&name.as_str()) {
                    bail!("\"{name}\" is not one of the project icons");
                }
                Some(json!({"kind": "glyph", "name": name}))
            }
            IconChoice::Picture(source) => {
                let file = import_picture(&self.data_dir, project, &source)?;
                Some(json!({"kind": "picture", "file": format!("{ICON_DIR}/{file}")}))
            }
        };
        let keep = stored
            .as_ref()
            .and_then(|s| s.get("file"))
            .and_then(Value::as_str)
            .and_then(picture_file_name)
            .map(str::to_string);
        let changed = self.change(|doc| {
            let entry = object_at(object_at(doc, "projects"), project);
            match stored {
                Some(icon) => {
                    entry.insert("icon".into(), icon);
                }
                None => {
                    entry.remove("icon");
                }
            }
        });
        if changed.is_err()
            && let Some(file) = &keep
        {
            // The new picture was copied but not recorded: it goes.
            let _ = std::fs::remove_file(self.data_dir.join(ICON_DIR).join(file));
        }
        changed?;
        self.sweep_pictures(project, keep.as_deref());
        Ok(())
    }

    /// Drops what the file says about a project that was removed: its icon (and picture) and its
    /// members (their sessions fall back to their folder's project, or to No project).
    pub fn forget_project(&self, project: &str) -> Result<()> {
        let result = self.change(|doc| {
            if let Some(projects) = doc.get_mut("projects").and_then(Value::as_object_mut) {
                projects.remove(project);
            }
            if let Some(sessions) = doc.get_mut("sessions").and_then(Value::as_object_mut) {
                sessions.retain(|_, pid| pid.as_str() != Some(project));
            }
        });
        self.sweep_pictures(project, None);
        result
    }

    /// What [`Self::forget_project`] is about to drop: the project's entry, its members and its
    /// picture's bytes.
    pub fn backup(&self, project: &str) -> ProjectBackup {
        let doc = self.doc();
        let entry = doc
            .get("projects")
            .and_then(Value::as_object)
            .and_then(|projects| projects.get(project))
            .cloned();
        let picture = entry
            .as_ref()
            .and_then(|e| e.get("icon")?.get("file")?.as_str())
            .and_then(picture_file_name)
            .and_then(|name| {
                let bytes = std::fs::read(self.data_dir.join(ICON_DIR).join(name)).ok()?;
                Some((name.to_string(), bytes))
            });
        let members = self
            .members()
            .into_iter()
            .filter(|(_, pid)| pid == project)
            .map(|(sid, _)| sid)
            .collect();
        ProjectBackup {
            entry,
            members,
            picture,
        }
    }

    /// Puts back what [`Self::backup`] held. A thread that has been given to another project
    /// since stays there.
    pub fn restore(&self, project: &str, backup: &ProjectBackup) -> Result<()> {
        if let Some((name, bytes)) = &backup.picture {
            let folder = self.data_dir.join(ICON_DIR);
            std::fs::create_dir_all(&folder)?;
            write_atomic(&folder.join(name), bytes)?;
        }
        if backup.entry.is_none() && backup.members.is_empty() {
            return Ok(());
        }
        self.change(|doc| {
            if let Some(entry) = &backup.entry {
                object_at(doc, "projects").insert(project.to_string(), entry.clone());
            }
            if !backup.members.is_empty() {
                let sessions = object_at(doc, "sessions");
                for session in &backup.members {
                    sessions
                        .entry(session.clone())
                        .or_insert_with(|| json!(project));
                }
            }
        })
    }

    /// Drops a deleted session's membership.
    pub fn forget_session(&self, session: &str) -> Result<()> {
        self.set_member(session, None)
    }

    /// Deletes this project's pictures except `keep`.
    fn sweep_pictures(&self, project: &str, keep: Option<&str>) {
        let Some(prefix) = picture_prefix(project) else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(self.data_dir.join(ICON_DIR)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.ends_with(".png") && Some(name.as_str()) != keep {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// `doc[key]` as an object, made one if it is missing or not an object.
fn object_at<'a>(doc: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = doc
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !slot.is_object() {
        *slot = Value::Object(Map::new());
    }
    slot.as_object_mut().expect("made an object above")
}

/// Writes `bytes` to a sibling and renames it over `path`.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    let written = std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(anyhow!(e).context(format!("writing {}", path.display())));
    }
    Ok(())
}

/// The stored pictures' name start for a project (`<id>-`), when the id is safe in a file name.
fn picture_prefix(project: &str) -> Option<String> {
    let safe = !project.is_empty()
        && project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    safe.then(|| format!("{project}-"))
}

/// The file name in `project-icons/<name>.png`, refusing anything else (a hand-edited path that
/// climbs out, or points anywhere but our folder, is ignored).
fn picture_file_name(file: &str) -> Option<&str> {
    let name = file
        .strip_prefix(ICON_DIR)?
        .strip_prefix(['/', '\\'])?;
    let plain = !name.is_empty()
        && name.ends_with(".png")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && !name.contains("..");
    plain.then_some(name)
}

/// Why a picture was refused (the text the user reads).
fn refuse(why: impl Into<String>) -> anyhow::Error {
    anyhow!(why.into())
}

/// Whether a path is on this computer: not `\\server\share`, `//server`, `\\?\UNC\…`, nor a
/// network drive letter. Pictures are read once; a network path could hang the app or tell a
/// server the user opened it (Windows sends the user's credentials to it). A project's folders
/// are held to the same rule when the native dialog adds them (`Core::set_project`). Lexical
/// except for the drive letter's type; links on the way are [`picture_preview`]'s check.
pub fn is_local_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.starts_with(r"\\") || text.starts_with("//") {
        // `\\?\C:\…` is a local path in long form; anything else that starts so is a share.
        let long = text
            .strip_prefix(r"\\?\")
            .is_some_and(|rest| rest.as_bytes().get(1) == Some(&b':'));
        if !long {
            return false;
        }
    }
    if !path.is_absolute() {
        return false;
    }
    !is_network_drive(path)
}

#[cfg(windows)]
fn is_network_drive(path: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::PCWSTR;
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut chars = text.chars();
    let (Some(letter), Some(':')) = (chars.next(), chars.next()) else {
        return false;
    };
    let root: Vec<u16> = format!("{letter}:\\")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // DRIVE_REMOTE = 4.
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == 4 }
}

#[cfg(not(windows))]
fn is_network_drive(_path: &Path) -> bool {
    false
}

/// The first symbolic link or junction on the way to `path`, checked from the drive down without
/// following any (a link's target is never looked at: one can point to `\\server\share`, and
/// asking for anything under it would make Windows contact that server). `None`: none on the way.
pub fn link_on_the_way(path: &Path) -> Option<PathBuf> {
    let parts: Vec<&Path> = path.ancestors().collect();
    for part in parts.into_iter().rev() {
        match std::fs::symlink_metadata(part) {
            // Rust counts a junction (a mount point) as a symlink on Windows too.
            Ok(meta) if meta.file_type().is_symlink() => return Some(part.to_path_buf()),
            Ok(_) => {}
            // Missing from here on: nothing below can be a link.
            Err(_) => return None,
        }
    }
    None
}

/// Checks a picture (on this computer, no link on the way, a picture type, at most 2 MB, at most
/// [`MAX_PICTURE_SIDE`] a side once its header is read) and returns it made [`ICON_SIDE`] square
/// as PNG. The one place a picked picture is read: the dialog's preview shows these bytes, never
/// the file itself (an image view decodes every frame of the original with no limit). Blocking.
pub fn picture_preview(source: &Path) -> Result<Vec<u8>> {
    if !is_local_path(source) {
        bail!(refuse(
            "Pick a picture on this computer: network folders are not read."
        ));
    }
    if link_on_the_way(source).is_some() {
        bail!(refuse(
            "That picture is reached through a link or shortcut folder; pick the file itself."
        ));
    }
    let extension = source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !PICTURE_TYPES.contains(&extension.as_str()) {
        bail!(refuse(format!(
            "Pick a PNG, JPEG, GIF, WebP or BMP picture (not \".{extension}\")."
        )));
    }
    let meta = std::fs::metadata(source).with_context(|| "The picture can't be opened")?;
    if !meta.is_file() {
        bail!(refuse("That is not a file."));
    }
    if meta.len() > MAX_PICTURE_BYTES {
        bail!(refuse(format!(
            "The picture is {:.1} MB; pick one of 2 MB or less.",
            meta.len() as f64 / 1_048_576.0
        )));
    }
    // At most one byte past the limit is read: a file that grew since the check is refused.
    let mut bytes = Vec::new();
    {
        use std::io::Read as _;
        std::fs::File::open(source)
            .and_then(|f| f.take(MAX_PICTURE_BYTES + 1).read_to_end(&mut bytes))
            .with_context(|| "The picture can't be read")?;
    }
    if bytes.len() as u64 > MAX_PICTURE_BYTES {
        bail!(refuse("The picture is larger than 2 MB; pick a smaller one."));
    }
    small_png(&bytes)
}

/// Checks a picture and copies it, made [`ICON_SIDE`] square, into `project-icons/` as
/// `<project>-<hash>.png` (a new name per picture, so nothing shows an old copy). Returns the file
/// name. Blocking.
pub fn import_picture(data_dir: &Path, project: &str, source: &Path) -> Result<String> {
    let prefix = picture_prefix(project).ok_or_else(|| refuse("That project id can't be used"))?;
    let png = picture_preview(source)?;
    let hash = {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(&png);
        digest[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let name = format!("{prefix}{hash}.png");
    let dir = data_dir.join(ICON_DIR);
    std::fs::create_dir_all(&dir)?;
    write_atomic(&dir.join(&name), &png)?;
    Ok(name)
}

/// Decodes a picture (within size limits) and makes it a [`ICON_SIDE`] square PNG, cropped to
/// the middle.
fn small_png(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| refuse("The picture can't be read."))?;
    if reader.format().is_none() {
        bail!(refuse("That file is not a picture."));
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PICTURE_SIDE);
    limits.max_image_height = Some(MAX_PICTURE_SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => refuse(format!(
            "The picture is too large; pick one of {MAX_PICTURE_SIDE}×{MAX_PICTURE_SIDE} pixels or less."
        )),
        _ => refuse("The picture can't be read."),
    })?;
    let small = picture.resize_to_fill(ICON_SIDE, ICON_SIDE, image::imageops::FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    small
        .to_rgba8()
        .write_to(&mut out, image::ImageFormat::Png)
        .context("making the picture small")?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(side: u32) -> Vec<u8> {
        let shade = (side % 251) as u8;
        let picture = image::RgbaImage::from_pixel(side, side, image::Rgba([200, shade, 30, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_missing_file_is_empty_and_the_first_write_makes_it() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = ProjectData::new(dir.path());
        assert!(data.icons().is_empty());
        assert!(data.members().is_empty());
        assert!(data.broken().is_none());
        data.set_member("ses_1", Some("prj_1")).unwrap();
        data.set_icon("prj_1", IconChoice::Glyph("rocket".into()))
            .unwrap();
        // A second reader (a restart) sees both.
        let again = ProjectData::new(dir.path());
        assert_eq!(again.members()["ses_1"], "prj_1");
        assert_eq!(again.icons()["prj_1"], ProjectIcon::Glyph("rocket".into()));
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.contains("\"version\": 1"), "{text}");
    }

    #[test]
    fn kept_out_threads_are_recorded_once_and_a_project_takes_them_back() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            r#"{"version": 1, "kept_out": ["ses_old", 7]}"#,
        )
        .unwrap();
        let data = ProjectData::new(dir.path());
        assert_eq!(data.kept_out(), HashSet::from(["ses_old".to_string()]));
        let ids = ["ses_1".to_string(), "ses_2".to_string(), "ses_old".to_string()];
        data.keep_out(&ids).unwrap();
        data.keep_out(&ids).unwrap();
        // A restart sees them; an entry that does not read is kept, not repeated.
        let again = ProjectData::new(dir.path());
        assert_eq!(again.kept_out().len(), 3);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(text.matches("ses_old").count(), 1, "{text}");
        assert!(text.contains('7'), "{text}");
        // Put into a project, moved to a folder, deleted: each takes its own record away.
        again.set_member("ses_1", Some("prj_1")).unwrap();
        again.set_member("ses_2", None).unwrap();
        again.forget_session("ses_old").unwrap();
        assert!(again.kept_out().is_empty(), "{:?}", again.kept_out());
        assert_eq!(again.members()["ses_1"], "prj_1");
        again.keep_out(&ids).unwrap();
        again.let_in(&ids[..2]).unwrap();
        assert_eq!(again.kept_out(), HashSet::from(["ses_old".to_string()]));
    }

    #[test]
    fn a_broken_file_reads_empty_and_is_never_overwritten() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{ not json").unwrap();
        let data = ProjectData::new(dir.path());
        assert!(data.members().is_empty());
        assert!(data.broken().is_some());
        let refused = data.set_member("ses_1", Some("prj_1")).unwrap_err();
        assert!(refused.to_string().contains("not overwritten"), "{refused}");
        assert!(data
            .set_icon("prj_1", IconChoice::Glyph("code".into()))
            .is_err());
        assert!(data.kept_out().is_empty());
        assert!(data.keep_out(&["ses_1".to_string()]).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join(FILE)).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn hand_edits_survive_and_bad_entries_are_skipped_alone() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            r#"{
              "version": 1, "mine": [1, 2],
              "projects": {
                "prj_a": {"icon": {"kind": "glyph", "name": "rocket"}, "note": "kept"},
                "prj_b": {"icon": {"kind": "glyph", "name": "no-such-glyph"}},
                "prj_c": {"icon": {"kind": "picture", "file": "../../evil.png"}},
                "prj_d": 7
              },
              "sessions": {"ses_1": "prj_a", "ses_2": 5}
            }"#,
        )
        .unwrap();
        let data = ProjectData::new(dir.path());
        let icons = data.icons();
        assert_eq!(icons.len(), 1, "{icons:?}");
        assert_eq!(icons["prj_a"], ProjectIcon::Glyph("rocket".into()));
        assert_eq!(data.members().len(), 1);
        data.set_member("ses_3", Some("prj_a")).unwrap();
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        for kept in ["\"mine\"", "\"note\"", "no-such-glyph", "evil.png", "\"ses_2\""] {
            assert!(text.contains(kept), "{kept} was dropped: {text}");
        }
    }

    #[test]
    fn a_picture_is_copied_small_and_replaced_cleanly() {
        let dir = athena_testdir::tempdir().unwrap();
        let source = dir.path().join("logo.png");
        std::fs::write(&source, png(300)).unwrap();
        let data = ProjectData::new(dir.path());
        data.set_icon("prj_1", IconChoice::Picture(source.clone()))
            .unwrap();
        let ProjectIcon::Picture(first) = data.icons()["prj_1"].clone() else {
            panic!("not a picture");
        };
        assert!(first.starts_with(dir.path().join(ICON_DIR)));
        let stored = image::open(&first).unwrap();
        assert_eq!((stored.width(), stored.height()), (ICON_SIDE, ICON_SIDE));
        // Another picture replaces it; the old copy goes.
        std::fs::write(&source, png(40)).unwrap();
        data.set_icon("prj_1", IconChoice::Picture(source)).unwrap();
        let ProjectIcon::Picture(second) = data.icons()["prj_1"].clone() else {
            panic!("not a picture");
        };
        assert_ne!(first, second);
        assert!(!first.exists() && second.exists());
        // Back to the monogram: nothing stored, the picture deleted.
        data.set_icon("prj_1", IconChoice::Automatic).unwrap();
        assert!(data.icons().is_empty());
        assert!(!second.exists());
    }

    #[test]
    fn pictures_are_checked_before_anything_is_copied() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = ProjectData::new(dir.path());
        let cases: Vec<(PathBuf, Option<Vec<u8>>)> = vec![
            (PathBuf::from(r"\\server\share\logo.png"), None),
            (PathBuf::from("//server/share/logo.png"), None),
            (PathBuf::from(r"\\?\UNC\server\share\logo.png"), None),
            (PathBuf::from("relative.png"), None),
            (dir.path().join("logo.svg"), Some(b"<svg/>".to_vec())),
            (dir.path().join("fake.png"), Some(b"not a picture".to_vec())),
            (
                dir.path().join("huge.png"),
                Some(vec![0u8; MAX_PICTURE_BYTES as usize + 1]),
            ),
            (dir.path().join("missing.png"), None),
        ];
        for (path, content) in cases {
            if let Some(bytes) = content {
                std::fs::write(&path, bytes).unwrap();
            }
            let refused = data.set_icon("prj_1", IconChoice::Picture(path.clone()));
            assert!(refused.is_err(), "{} was accepted", path.display());
        }
        assert!(data.icons().is_empty());
        assert!(!dir.path().join(ICON_DIR).exists() || {
            std::fs::read_dir(dir.path().join(ICON_DIR)).unwrap().next().is_none()
        });
        assert!(data.set_icon("prj_1", IconChoice::Glyph("nope".into())).is_err());
    }

    #[test]
    fn a_picture_too_large_once_decoded_is_refused_from_its_header() {
        let dir = athena_testdir::tempdir().unwrap();
        // A few hundred bytes on disk, 5000 px wide: refused before any pixel is decoded.
        let wide = image::RgbaImage::from_pixel(MAX_PICTURE_SIDE + 904, 1, image::Rgba([0; 4]));
        let path = dir.path().join("wide.png");
        wide.save(&path).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < MAX_PICTURE_BYTES);
        let refused = picture_preview(&path).unwrap_err();
        assert!(refused.to_string().contains("too large"), "{refused}");
        // The preview the dialog shows is the small copy, not the file.
        std::fs::write(&path, png(200)).unwrap();
        let small = image::load_from_memory(&picture_preview(&path).unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (ICON_SIDE, ICON_SIDE));
    }

    /// A junction (no admin rights needed, unlike a symlink) on the way to a picture: refused
    /// without reading through it. Its target here is local; a real one could be a share.
    #[cfg(windows)]
    #[test]
    fn a_picture_behind_a_junction_is_refused() {
        let dir = athena_testdir::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("logo.png"), png(64)).unwrap();
        let link = dir.path().join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(picture_preview(&real.join("logo.png")).is_ok());
        let refused = picture_preview(&link.join("logo.png")).unwrap_err();
        assert!(refused.to_string().contains("link"), "{refused}");
        assert_eq!(link_on_the_way(&link.join("logo.png")), Some(link.clone()));
        let data = ProjectData::new(dir.path());
        assert!(data
            .set_icon("prj_1", IconChoice::Picture(link.join("logo.png")))
            .is_err());
        // The junction itself goes (not its target's files).
        std::fs::remove_dir(&link).unwrap();
        assert!(real.join("logo.png").exists());
    }

    #[test]
    fn local_paths_are_told_from_network_ones() {
        assert!(!is_local_path(Path::new(r"\\server\share\a.png")));
        assert!(!is_local_path(Path::new(r"\\?\UNC\server\share\a.png")));
        assert!(!is_local_path(Path::new("a.png")));
        let here = std::env::current_dir().unwrap().join("a.png");
        assert!(is_local_path(&here));
    }

    #[test]
    fn forgetting_a_project_drops_its_icon_members_and_picture() {
        let dir = athena_testdir::tempdir().unwrap();
        let source = dir.path().join("logo.png");
        std::fs::write(&source, png(64)).unwrap();
        let data = ProjectData::new(dir.path());
        data.set_icon("prj_1", IconChoice::Picture(source)).unwrap();
        data.set_member("ses_1", Some("prj_1")).unwrap();
        data.set_member("ses_2", Some("prj_2")).unwrap();
        data.forget_project("prj_1").unwrap();
        assert!(data.icons().is_empty());
        assert_eq!(data.members().len(), 1);
        assert_eq!(
            std::fs::read_dir(dir.path().join(ICON_DIR)).unwrap().count(),
            0
        );
        data.forget_session("ses_2").unwrap();
        assert!(data.members().is_empty());
    }
}
