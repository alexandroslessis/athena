//! Attachments from the composer: images (pasted, dropped, picked) and other files.
//!
//! An image is saved first (under the data folder's `images`) and its path rides with the prompt
//! (`SubmitTurn::images`), or is held for the session's next prompt ([`Core::hold_image`]); the
//! runtime sends it to the model, or describes it when the model can't see. Another file is
//! uploaded (saved under `uploads`), then copied into the session's folder
//! (`.athena/attachments`, [`Core::attach_file`]), and the prompt carries an `@file:` reference to
//! it, which the agent reads like any `@file:` reference.
//!
//! A file's copy is streamed ([`attach_path`]: a chunk at a time, with a limit, progress and a way
//! to stop), so the native app can take files up to [`MAX_FILE_BYTES`]: only the reference reaches
//! the model (`athena_tools::references` inlines a text file only within the context budget, a
//! binary one never). An image goes to the model whole, in the request, so images keep
//! [`MAX_BYTES`], as the page's uploads do.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;

use crate::Core;

/// The largest image the composer may attach, and the largest file the page may upload (the
/// page's `BROWSER_UPLOAD_MAX_BYTES`).
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The largest file (not an image) copied from disk into a thread's folder (the native app).
pub const MAX_FILE_BYTES: u64 = 1 << 30;
/// How much of a file is in memory while it is copied.
const COPY_CHUNK: usize = 1 << 20;
/// A copy's name while it is being written, and how long one nobody writes to is kept (the app
/// was closed under it).
const PARTIAL: &str = ".partial";
const PARTIAL_STALE: Duration = Duration::from_secs(60 * 60);
/// The largest image read back with a prompt.
const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;

/// Why an upload or a read failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachError {
    /// The request is wrong (no data, not an image type, not base64).
    Invalid(String),
    /// Over [`MAX_BYTES`].
    TooLarge(String),
    /// No such file.
    NotFound(String),
    /// The disk refused (a folder or a file couldn't be written or read).
    Failed(String),
}

impl AttachError {
    /// The sentence for the user.
    pub fn message(&self) -> &str {
        match self {
            AttachError::Invalid(text)
            | AttachError::TooLarge(text)
            | AttachError::NotFound(text)
            | AttachError::Failed(text) => text,
        }
    }

    fn too_large(what: &str) -> Self {
        AttachError::TooLarge(format!(
            "The {what} is larger than {} MiB.",
            MAX_BYTES >> 20
        ))
    }
}

/// An image saved under the data folder's `images`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedImage {
    pub path: PathBuf,
    /// The file's name (`<time>_<id>_<name>.<ext>`).
    pub name: String,
    pub bytes: usize,
    pub mime: &'static str,
}

/// An uploaded file waiting under `uploads` for [`Core::attach_file`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpload {
    pub path: PathBuf,
    pub name: String,
    pub size: usize,
}

/// Where an attached file's bytes come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachSource {
    /// A file on disk (an upload's staged path, or a path the page names).
    Path(String),
    /// The bytes as a data URL (or bare base64).
    DataUrl(String),
}

/// A file copied into the session's folder, and the reference the prompt carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    pub name: Option<String>,
    /// Relative to the session's folder when inside it, with `/`.
    pub ref_path: String,
    /// `@file:<ref_path>` (quoted when needed).
    pub ref_text: String,
    pub bytes: usize,
}

const IMAGE_TYPES: [(&str, &str); 6] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/gif", "gif"),
    ("image/webp", "webp"),
    ("image/bmp", "bmp"),
    ("image/tiff", "tiff"),
];

/// The media type of a file, by its extension.
pub fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "csv" => "text/plain",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// A file name safe to write: the last path segment, without control characters or leading dots.
fn clean_name(name: &str, fallback: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

/// A free name in `folder` for `name` (`name`, `name (2)`, …), taken: an empty file is made there
/// (`create_new`), so two copies finishing at once (two threads of one folder, two files of one
/// name) never get the same name, and the rename that puts a copy there replaces only this
/// placeholder. Each name is tried by creating it, not by looking (a dangling link "is not there"
/// but can't be created).
fn claim_unique(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let candidates = std::iter::once(folder.join(name))
        .chain((2..100_000).map(|n| folder.join(format!("{stem} ({n}){ext}"))));
    for candidate in candidates {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Can't write {}: {e}", candidate.display())),
        }
    }
    Err(format!("No free name for {name} in {}.", folder.display()))
}

/// An image sent as a data URL (`data:image/png;base64,...`), saved under `images`.
pub fn image_from_data_url(
    data_dir: &Path,
    data_url: &str,
    filename: &str,
) -> Result<SavedImage, AttachError> {
    let Some((header, payload)) = data_url.split_once(',') else {
        return Err(AttachError::Invalid("data_url is required".into()));
    };
    let mime = header
        .strip_prefix("data:")
        .and_then(|h| h.strip_suffix(";base64"))
        .unwrap_or_default()
        .to_lowercase();
    let Some((mime, ext)) = IMAGE_TYPES.iter().find(|(m, _)| *m == mime) else {
        return Err(AttachError::Invalid(
            "Attach a PNG, JPEG, GIF, WebP, BMP or TIFF image.".into(),
        ));
    };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(payload.trim()) else {
        return Err(AttachError::Invalid(
            "The image data isn't valid base64.".into(),
        ));
    };
    save_image(data_dir, &bytes, mime, ext, filename)
}

/// The image type of `bytes`, by their first bytes: `(mime, extension)`.
fn sniff_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    let kind = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        [b'B', b'M', ..] => "image/bmp",
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => "image/tiff",
        _ => return None,
    };
    IMAGE_TYPES.iter().find(|(m, _)| *m == kind).copied()
}

/// An image sent as bare base64 (`image.attach_bytes`): its type from its bytes, saved under
/// `images`.
pub fn image_from_base64(
    data_dir: &Path,
    content_base64: &str,
    filename: &str,
) -> Result<SavedImage, AttachError> {
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(content_base64.trim()) else {
        return Err(AttachError::Invalid(
            "The image data isn't valid base64.".into(),
        ));
    };
    let Some((mime, ext)) = sniff_image(&bytes) else {
        return Err(AttachError::Invalid(
            "Attach a PNG, JPEG, GIF, WebP, BMP or TIFF image.".into(),
        ));
    };
    save_image(data_dir, &bytes, mime, ext, filename)
}

/// Whether `path` names an image the model can be sent (`image.attach`).
pub fn is_image(path: &Path) -> bool {
    IMAGE_TYPES.iter().any(|(mime, _)| *mime == mime_for(path))
}

fn save_image(
    data_dir: &Path,
    bytes: &[u8],
    mime: &'static str,
    ext: &str,
    filename: &str,
) -> Result<SavedImage, AttachError> {
    if bytes.len() > MAX_BYTES {
        return Err(AttachError::too_large("image"));
    }
    let folder = data_dir.join("images");
    std::fs::create_dir_all(&folder)
        .map_err(|e| AttachError::Failed(format!("Could not create the image folder: {e}")))?;
    let stem = clean_name(filename, "pasted-image");
    let stem = Path::new(&stem)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "pasted-image".into());
    let name = format!(
        "{}_{}_{stem}.{ext}",
        chrono::Local::now().format("%Y%m%d_%H%M%S"),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let path = folder.join(&name);
    std::fs::write(&path, bytes)
        .map_err(|e| AttachError::Failed(format!("Could not save the image: {e}")))?;
    Ok(SavedImage {
        path,
        name,
        bytes: bytes.len(),
        mime,
    })
}

/// An uploaded file saved under `uploads` (each in a folder of its own), for
/// [`Core::attach_file`].
pub fn store_upload(
    data_dir: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<StagedUpload, AttachError> {
    if bytes.len() > MAX_BYTES {
        return Err(AttachError::too_large("file"));
    }
    let folder = data_dir
        .join("uploads")
        .join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&folder)
        .map_err(|e| AttachError::Failed(format!("Could not create the upload folder: {e}")))?;
    let name = clean_name(name, "attachment");
    let path = folder.join(&name);
    std::fs::write(&path, bytes)
        .map_err(|e| AttachError::Failed(format!("Could not save the file: {e}")))?;
    Ok(StagedUpload {
        path,
        name,
        size: bytes.len(),
    })
}

/// A file as a data URL (image chips, previews), up to the attachment limit.
pub fn read_data_url(path: &str) -> Result<String, AttachError> {
    let path = Path::new(path);
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() as usize <= MAX_BYTES => {}
        Ok(meta) if meta.is_file() => return Err(AttachError::too_large("file")),
        _ => return Err(AttachError::NotFound("No such file.".into())),
    }
    let bytes = std::fs::read(path)
        .map_err(|e| AttachError::Failed(format!("Could not read the file: {e}")))?;
    Ok(format!(
        "data:{};base64,{}",
        mime_for(path),
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// The attached images' bytes, for the prompt.
pub fn image_bytes(paths: &[String]) -> Result<Vec<Vec<u8>>, String> {
    paths
        .iter()
        .map(|path| {
            let size = std::fs::metadata(path)
                .map_err(|e| format!("The attached image {path} can't be read: {e}"))?
                .len();
            if size > MAX_IMAGE_BYTES {
                return Err(format!("The attached image {path} is too large."));
            }
            std::fs::read(path).map_err(|e| format!("The attached image {path} can't be read: {e}"))
        })
        .collect()
}

/// How far a copy is, and whether to stop it. Shared with whoever shows it.
#[derive(Debug, Default)]
pub struct CopyProgress {
    done: AtomicU64,
    cancelled: AtomicBool,
}

impl CopyProgress {
    /// Bytes copied so far.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Counts bytes copied.
    pub fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Asks the copy to stop; what it wrote is removed.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// What a stopped copy answers.
pub const CANCELLED: &str = "The copy was stopped.";

/// A limit as a sentence names it (`1 GiB`, `16 MiB`, `100 bytes`).
pub fn limit_label(bytes: u64) -> String {
    if bytes >= 1 << 30 && bytes.is_multiple_of(1 << 30) {
        format!("{} GiB", bytes >> 30)
    } else if bytes >= 1 << 20 {
        format!("{} MiB", bytes >> 20)
    } else {
        format!("{bytes} bytes")
    }
}

fn file_too_large(limit: u64) -> String {
    format!("The file is larger than {}.", limit_label(limit))
}

/// Removes copies nobody finished.
fn sweep_partials(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let stale = name.starts_with(".attach-")
            && name.ends_with(PARTIAL)
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > PARTIAL_STALE);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// `source` copied into `partial` a chunk at a time, at most `limit` bytes (a file that grows
/// while it is read is refused too).
fn copy_into(
    source: &Path,
    partial: &Path,
    limit: u64,
    progress: &CopyProgress,
) -> Result<u64, String> {
    let shown = source.display();
    let mut from = std::fs::File::open(source).map_err(|e| format!("Can't read {shown}: {e}"))?;
    let mut to = std::fs::File::create(partial)
        .map_err(|e| format!("Can't write {}: {e}", partial.display()))?;
    let mut chunk = vec![0u8; COPY_CHUNK];
    let mut total = 0u64;
    loop {
        if progress.is_cancelled() {
            return Err(CANCELLED.to_string());
        }
        let read = match from.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Can't read {shown}: {e}")),
        };
        total += read as u64;
        if total > limit {
            return Err(file_too_large(limit));
        }
        to.write_all(&chunk[..read])
            .map_err(|e| format!("Can't write {}: {e}", partial.display()))?;
        progress.add(read as u64);
    }
    to.flush()
        .map_err(|e| format!("Can't write {}: {e}", partial.display()))?;
    Ok(total)
}

/// `cwd`'s attachments folder, made if need be, and the name a file gets in it.
fn attachments_folder(
    cwd: &Path,
    name: &str,
    source_name: Option<&str>,
) -> Result<(PathBuf, String), String> {
    let folder = cwd.join(".athena").join("attachments");
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Can't create {}: {e}", folder.display()))?;
    let name = clean_name(
        if name.is_empty() {
            source_name.unwrap_or_default()
        } else {
            name
        },
        "attachment",
    );
    Ok((folder, name))
}

fn attached(cwd: &Path, target: &Path, bytes: u64) -> Attached {
    let reference = target
        .strip_prefix(cwd)
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| target.display().to_string());
    Attached {
        name: target.file_name().map(|n| n.to_string_lossy().to_string()),
        ref_text: format!(
            "@file:{}",
            athena_tools::references::format_value(&reference)
        ),
        ref_path: reference,
        bytes: bytes as usize,
    }
}

/// The file at `path` when it already lies in `cwd`'s attachments folder (it went with an earlier
/// message, which is being sent again): named as it is, with no copy. It is that message's file
/// too, so whoever cleans up after a send that failed must leave it. `None` for any other file.
/// Blocking.
pub fn already_attached(cwd: &Path, path: &Path) -> Option<Attached> {
    let folder = cwd.join(".athena").join("attachments");
    let real = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&real)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    if real.parent()? != std::fs::canonicalize(&folder).ok()? {
        return None;
    }
    Some(attached(cwd, &folder.join(real.file_name()?), meta.len()))
}

/// The file at `path` copied into `cwd`'s `.athena/attachments`, streamed: never more than a
/// chunk of it in memory. It is written under a passing name and renamed when whole, so a stopped,
/// refused or failed copy leaves nothing. Blocking.
pub fn attach_path(
    cwd: &Path,
    name: &str,
    path: &Path,
    limit: u64,
    progress: &CopyProgress,
) -> Result<Attached, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file.", path.display()));
    }
    if meta.len() > limit {
        return Err(file_too_large(limit));
    }
    let source_name = path.file_name().map(|n| n.to_string_lossy().to_string());
    let (folder, name) = attachments_folder(cwd, name, source_name.as_deref())?;
    sweep_partials(&folder);
    let partial = folder.join(format!(
        ".attach-{}{PARTIAL}",
        uuid::Uuid::new_v4().simple()
    ));
    let copied = copy_into(path, &partial, limit, progress).and_then(|bytes| {
        let target = claim_unique(&folder, &name)?;
        if let Err(e) = std::fs::rename(&partial, &target) {
            let _ = std::fs::remove_file(&target);
            return Err(format!("Can't write {}: {e}", target.display()));
        }
        Ok(attached(cwd, &target, bytes))
    });
    if copied.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    copied
}

/// A file copied into `cwd`'s `.athena/attachments` (under `name`, else its own name; a taken
/// name gets ` (2)`, ...), and the `@file:` reference the prompt carries. At most [`MAX_BYTES`]:
/// the page's way in.
pub fn attach_file(
    cwd: &Path,
    name: &str,
    source: Option<AttachSource>,
) -> Result<Attached, String> {
    let bytes = match source {
        Some(AttachSource::Path(path)) => {
            return attach_path(
                cwd,
                name,
                Path::new(&path),
                MAX_BYTES as u64,
                &CopyProgress::default(),
            );
        }
        Some(AttachSource::DataUrl(data_url)) => {
            let payload = data_url
                .split_once(',')
                .map_or(data_url.as_str(), |(_, p)| p);
            base64::engine::general_purpose::STANDARD
                .decode(payload.trim())
                .map_err(|_| "The file data isn't valid base64.".to_string())?
        }
        None => return Err("path or data_url required".into()),
    };
    let (folder, name) = attachments_folder(cwd, name, None)?;
    let target = claim_unique(&folder, &name)?;
    if let Err(e) = std::fs::write(&target, &bytes) {
        let _ = std::fs::remove_file(&target);
        return Err(format!("Can't write {}: {e}", target.display()));
    }
    Ok(attached(cwd, &target, bytes.len() as u64))
}

/// A file that went with a sent prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentFile {
    pub name: String,
    /// The copy's size now; `None` when it is gone.
    pub size: Option<u64>,
}

/// A prompt without the lines that name its attached files (the `@file:.athena/attachments/...`
/// references a front end appends under what was typed), and the paths those lines name. A text
/// that ends in no such line comes back as it is.
pub fn split_attachment_refs(typed: &str) -> (String, Vec<String>) {
    let mut rest = typed.trim_end();
    let mut paths = Vec::new();
    loop {
        let (before, line) = rest.rsplit_once('\n').unwrap_or(("", rest));
        let Some(path) = attachment_ref(line.trim()) else {
            break;
        };
        paths.push(path.to_string());
        rest = before.trim_end();
    }
    if paths.is_empty() {
        return (typed.to_string(), paths);
    }
    paths.reverse();
    (rest.to_string(), paths)
}

/// The path of a line that is one reference to an attached file.
fn attachment_ref(line: &str) -> Option<&str> {
    let value = line.strip_prefix("@file:")?;
    let quoted = ['`', '"', '\'']
        .into_iter()
        .find_map(|q| value.strip_prefix(q)?.strip_suffix(q));
    let path = match quoted {
        Some(path) => path,
        None if value.contains(char::is_whitespace) => return None,
        None => value,
    };
    let name = path.strip_prefix(".athena/attachments/")?;
    (!name.is_empty() && !name.contains(['/', '\\'])).then_some(path)
}

/// [`split_attachment_refs`], each path as the file it is in `cwd` now. Blocking.
pub fn sent_prompt(cwd: Option<&Path>, typed: &str) -> (String, Vec<SentFile>) {
    let (text, paths) = split_attachment_refs(typed);
    let files = paths
        .iter()
        .map(|path| SentFile {
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            size: cwd
                .and_then(|cwd| std::fs::metadata(cwd.join(path)).ok())
                .filter(std::fs::Metadata::is_file)
                .map(|meta| meta.len()),
        })
        .collect();
    (text, files)
}

impl Core {
    /// [`attach_file`] into the session's folder. Blocking.
    pub fn attach_file(
        &self,
        session_id: &str,
        name: &str,
        source: Option<AttachSource>,
    ) -> Result<Attached, String> {
        let record = self
            .runtime
            .store()
            .session(session_id)
            .ok()
            .flatten()
            .ok_or(format!("No session {session_id}."))?;
        attach_file(Path::new(&record.cwd), name, source)
    }

    /// [`already_attached`] in the session's folder. Blocking.
    pub fn already_attached(&self, session_id: &str, path: &Path) -> Option<Attached> {
        let record = self.runtime.store().session(session_id).ok().flatten()?;
        already_attached(Path::new(&record.cwd), path)
    }

    /// [`attach_path`] into the session's folder. Blocking.
    pub fn attach_path(
        &self,
        session_id: &str,
        name: &str,
        path: &Path,
        limit: u64,
        progress: &CopyProgress,
    ) -> Result<Attached, String> {
        let record = self
            .runtime
            .store()
            .session(session_id)
            .ok()
            .flatten()
            .ok_or(format!("No session {session_id}."))?;
        attach_path(Path::new(&record.cwd), name, path, limit, progress)
    }

    /// Holds an image for the session's next prompt (the session's actor keeps it,
    /// `PageState::images`); how many are held now.
    pub fn hold_image(&self, session_id: &str, path: &str) -> Result<usize, String> {
        self.runtime
            .session_handle(session_id)
            .map_err(|e| format!("{e:#}"))
            .and_then(|handle| handle.attach_image(path).map_err(|e| e.to_string()))
    }

    /// Lets go of a held image: whether it was held, and how many are held now.
    pub fn detach_image(&self, session_id: &str, path: &str) -> Result<(bool, usize), String> {
        match self.runtime.existing_session_handle(session_id) {
            Some(handle) => handle.detach_image(path).map_err(|e| e.to_string()),
            None => Ok((false, 0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn a_big_file_is_copied_in_pieces_up_to_the_limit_it_is_given() {
        let dir = athena_testdir::tempdir().unwrap();
        let (cwd, source) = (dir.path().join("work"), dir.path().join("data.bin"));
        // More than two chunks, with a pattern a lost or doubled chunk would break.
        let bytes: Vec<u8> = (0..COPY_CHUNK * 2 + 17).map(|i| (i % 251) as u8).collect();
        std::fs::write(&source, &bytes).unwrap();
        let folder = cwd.join(".athena").join("attachments");
        let limit = bytes.len() as u64;
        let progress = CopyProgress::default();
        let first = attach_path(&cwd, "", &source, limit, &progress).unwrap();
        assert_eq!(first.ref_text, "@file:.athena/attachments/data.bin");
        assert_eq!((first.bytes, progress.done()), (bytes.len(), limit));
        assert_eq!(std::fs::read(folder.join("data.bin")).unwrap(), bytes);
        // A taken name; one byte over; a stopped copy: nothing else appears.
        attach_path(&cwd, "", &source, limit, &CopyProgress::default()).unwrap();
        let over = attach_path(&cwd, "", &source, limit - 1, &CopyProgress::default());
        assert_eq!(
            over.unwrap_err(),
            format!("The file is larger than {} MiB.", (limit - 1) >> 20)
        );
        let stopped = CopyProgress::default();
        stopped.cancel();
        assert_eq!(
            attach_path(&cwd, "", &source, limit, &stopped).unwrap_err(),
            CANCELLED
        );
        assert_eq!(names(&folder), ["data (2).bin", "data.bin"]);
    }

    #[test]
    fn a_file_that_went_with_an_earlier_message_is_named_again_without_a_copy() {
        let dir = athena_testdir::tempdir().unwrap();
        let cwd = dir.path().join("work");
        let source = dir.path().join("my notes.txt");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(&source, "hello").unwrap();
        assert_eq!(already_attached(&cwd, &source), None, "no folder yet");
        let first = attach_path(&cwd, "", &source, 100, &CopyProgress::default()).unwrap();
        let copy = cwd.join(&first.ref_path);
        assert_eq!(already_attached(&cwd, &copy), Some(first));
        assert_eq!(names(copy.parent().unwrap()), ["my notes.txt"]);
        // Its source is another file; one below the folder, or gone, is none.
        assert_eq!(already_attached(&cwd, &source), None);
        let below = copy.parent().unwrap().join("sub");
        std::fs::create_dir_all(&below).unwrap();
        std::fs::write(below.join("x.txt"), "x").unwrap();
        assert_eq!(already_attached(&cwd, &below.join("x.txt")), None);
        assert_eq!(already_attached(&cwd, &below), None);
        std::fs::remove_file(&copy).unwrap();
        assert_eq!(already_attached(&cwd, &copy), None);
    }

    /// Copies of one name finishing at once (two threads of one folder, two dropped files called
    /// alike) each get their own name: none replaces another.
    #[test]
    fn copies_of_one_name_made_at_once_never_replace_each_other() {
        let dir = athena_testdir::tempdir().unwrap();
        let cwd = dir.path().join("work");
        let sources: Vec<PathBuf> = (0..8u8)
            .map(|i| {
                let folder = dir.path().join(format!("from{i}"));
                std::fs::create_dir_all(&folder).unwrap();
                let source = folder.join("same.txt");
                std::fs::write(&source, [i; 64]).unwrap();
                source
            })
            .collect();
        let copies: Vec<Attached> = std::thread::scope(|scope| {
            let running: Vec<_> = sources
                .iter()
                .map(|source| {
                    let cwd = &cwd;
                    scope.spawn(move || {
                        attach_path(cwd, "", source, 100, &CopyProgress::default()).unwrap()
                    })
                })
                .collect();
            running.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let folder = cwd.join(".athena").join("attachments");
        assert_eq!(names(&folder).len(), 8, "{:?}", names(&folder));
        // Each reference names the bytes of its own source.
        let mut seen: Vec<u8> = copies
            .iter()
            .map(|copy| std::fs::read(cwd.join(&copy.ref_path)).unwrap()[0])
            .collect();
        seen.sort();
        assert_eq!(seen, (0..8u8).collect::<Vec<_>>());
    }

    #[test]
    fn a_file_that_outgrows_the_limit_while_it_is_read_leaves_nothing() {
        let dir = athena_testdir::tempdir().unwrap();
        let (source, partial) = (dir.path().join("s"), dir.path().join("p"));
        std::fs::write(&source, vec![1u8; 100]).unwrap();
        // The size check passed on an older size: the copy itself holds the limit.
        let refused = copy_into(&source, &partial, 99, &CopyProgress::default());
        assert_eq!(refused.unwrap_err(), "The file is larger than 99 bytes.");
    }

    #[test]
    fn a_sent_prompt_is_shown_without_the_lines_naming_its_files() {
        let dir = athena_testdir::tempdir().unwrap();
        let folder = dir.path().join(".athena").join("attachments");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("my report.pdf"), [0u8; 7]).unwrap();
        let source = dir.path().join("my report.pdf");
        std::fs::write(&source, [0u8; 7]).unwrap();
        // The reference as the copy writes it (quoted: the name has a space).
        let copy = attach_path(dir.path(), "", &source, 100, &CopyProgress::default()).unwrap();
        let typed = format!(
            "Read @file:src/a.rs and\nthis\n\n{}\n@file:.athena/attachments/gone.txt",
            copy.ref_text
        );
        let (text, files) = sent_prompt(Some(dir.path()), &typed);
        assert_eq!(text, "Read @file:src/a.rs and\nthis");
        assert_eq!(
            files,
            [
                SentFile {
                    name: "my report (2).pdf".into(),
                    size: Some(7)
                },
                SentFile {
                    name: "gone.txt".into(),
                    size: None
                },
            ]
        );
        // Files only: no text. A reference elsewhere, or one inside a sentence, stays text.
        assert_eq!(
            split_attachment_refs("\n\n@file:.athena/attachments/a.bin").0,
            ""
        );
        for kept in [
            "see @file:.athena/attachments/a.bin",
            "@file:notes.md",
            "@file:.athena/attachments/a.bin and more",
            "  keep my spaces  ",
        ] {
            assert_eq!(split_attachment_refs(kept), (kept.to_string(), Vec::new()));
        }
    }

    #[test]
    fn limits_are_named_as_the_user_reads_them() {
        assert_eq!(limit_label(MAX_FILE_BYTES), "1 GiB");
        assert_eq!(limit_label(MAX_BYTES as u64), "16 MiB");
        assert_eq!(limit_label(5), "5 bytes");
    }

    // A 1×1 PNG.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn an_uploaded_image_is_saved_and_read_back_with_the_prompt() {
        let dir = athena_testdir::tempdir().unwrap();
        let saved = image_from_data_url(
            dir.path(),
            &format!("data:image/png;base64,{PNG}"),
            "shot.png",
        )
        .unwrap();
        assert_eq!(saved.mime, "image/png");
        let path = saved.path.display().to_string();
        assert!(path.ends_with("_shot.png"));
        let images = image_bytes(std::slice::from_ref(&path)).unwrap();
        assert_eq!(images.len(), 1);
        assert!(images[0].starts_with(b"\x89PNG"));
        assert!(
            read_data_url(&path)
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        // Bytes alone (`image.attach_bytes`): the type comes from the bytes.
        let sniffed = image_from_base64(dir.path(), PNG, "x").unwrap();
        assert!(sniffed.path.display().to_string().ends_with("_x.png"));
        assert!(is_image(Path::new("a.JPG")) && !is_image(Path::new("a.svg")));
        // Not an image type: refused.
        assert!(matches!(
            image_from_data_url(dir.path(), "data:text/plain;base64,aGk=", ""),
            Err(AttachError::Invalid(_))
        ));
        assert!(image_bytes(&["C:/no/such.png".to_string()]).is_err());
        assert!(matches!(
            read_data_url("C:/no/such.png"),
            Err(AttachError::NotFound(_))
        ));
    }

    #[test]
    fn an_uploaded_file_is_copied_into_the_session_and_referenced() {
        let data = athena_testdir::tempdir().unwrap();
        let session = athena_testdir::tempdir().unwrap();
        let staged = store_upload(data.path(), "my notes.txt", b"hello").unwrap();
        assert_eq!(staged.size, 5);
        let source = || Some(AttachSource::Path(staged.path.display().to_string()));
        let attached = attach_file(session.path(), "my notes.txt", source()).unwrap();
        assert_eq!(attached.ref_path, ".athena/attachments/my notes.txt");
        assert_eq!(
            attached.ref_text,
            "@file:`.athena/attachments/my notes.txt`"
        );
        assert_eq!(
            std::fs::read_to_string(session.path().join(".athena/attachments/my notes.txt"))
                .unwrap(),
            "hello"
        );
        // The same name again gets its own copy.
        let again = attach_file(session.path(), "my notes.txt", source()).unwrap();
        assert_eq!(again.ref_path, ".athena/attachments/my notes (2).txt");
        // Bytes from the page (data_url) work too; nothing at all is refused.
        let inline = attach_file(
            session.path(),
            "a.md",
            Some(AttachSource::DataUrl("data:text/plain;base64,aGk=".into())),
        )
        .unwrap();
        assert_eq!(inline.ref_text, "@file:.athena/attachments/a.md");
        assert!(attach_file(session.path(), "x", None).is_err());
    }
}
