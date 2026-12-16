//! The rules that keep a project browser inside a project's folder, shared by what reads (the
//! native Files tab, `panel/fs.rs`, which had them first) and what writes
//! ([`crate::file_ops`]: new, rename, paste, duplicate, delete): a path is compared with the folder
//! **lexically, before the disk is asked** ([`below`]), names Windows reads as something else are
//! refused ([`odd_name`]: `CON`, `a.txt:stream`, a trailing dot or space), the links on the way
//! are read and never followed out ([`links_stay_inside`]), and the app's own data folder is kept
//! out ([`keep_out`], [`kept_out`]). Moved here from `panel/fs.rs` in CP10.11 so that one policy
//! serves both; its tests stay with `panel/fs.rs`'s (they run these functions through it).

use std::path::{Component, Path, PathBuf};

use crate::files;

/// `path` with `.` and `..` folded away, without touching the disk.
pub fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Folders never shown even when a project holds them (canonical): the app's data folder.
static KEPT_OUT: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// Keeps `folder` and everything in it out of every listing, read, index and editor launch of a
/// project that holds it (a project whose folder is inside it still shows its own files): the
/// app's data folder (`Core::data_dir`: sessions, settings, MCP tokens), as the runtime's path
/// policy keeps the agent's file tools out of it.
pub fn keep_out(folder: &Path) {
    let Ok(canonical) = std::fs::canonicalize(folder) else {
        return;
    };
    let mut kept = KEPT_OUT.write().unwrap_or_else(|e| e.into_inner());
    if !kept.contains(&canonical) {
        kept.push(canonical);
    }
}

/// Whether `path` (canonical) is in a kept-out folder that does not also hold `root` (canonical).
pub fn kept_out(path: &Path, root: &Path) -> bool {
    KEPT_OUT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|k| path.starts_with(k) && !root.starts_with(k))
}

/// Not to be shown: credentials, keys, git's own folder (`athena_core::files::is_private`) or a
/// kept-out folder. `path` canonical.
pub fn private(path: &Path, root: &Path) -> bool {
    files::is_private(path) || kept_out(path, root)
}

/// A path component compared as Windows compares names (without case).
pub fn name_key(part: Component<'_>) -> String {
    let text = part.as_os_str().to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// The components of `path` below `root`, compared lexically (no disk), or `None` when `path` is
/// not below it. Both go through [`plain`] and [`lexical`] first.
pub fn below(path: &Path, root: &Path) -> Option<Vec<std::ffi::OsString>> {
    let path = lexical(&plain(path));
    let root = lexical(&plain(root));
    let mut parts = path.components();
    for want in root.components() {
        let got = parts.next()?;
        if name_key(got) != name_key(want) {
            return None;
        }
    }
    Some(parts.map(|c| c.as_os_str().to_os_string()).collect())
}

/// Whether `name` is one Windows treats as something else than a file of that name: a device
/// (`CON`, `NUL`, `COM1.txt`...), a stream of a file (`a.txt:stream`, `.env::$DATA`), or one whose
/// trailing dots or spaces Windows drops (`.env.` opens `.env`).
pub fn odd_name(name: &str) -> bool {
    const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
    if name.contains(':') || name.ends_with('.') && name != "." && name != ".." || name.ends_with(' ')
    {
        return true;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    // `COM1`..`COM9`, `LPT1`..`LPT9`, and the superscript digits Windows also reads as ports
    // (`COM¹`, `LPT³`).
    let port = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(
                (chars.next(), chars.next()),
                (Some('0'..='9' | '¹' | '²' | '³'), None)
            )
        })
    };
    DEVICES.contains(&stem.as_str()) || port("com") || port("lpt")
}

/// Whether `path` (canonical, as the disk spells it) is, or holds, a kept-out folder (the app's
/// data folder): a write that moves, copies or removes `path` whole would take that folder too.
pub fn holds_kept_out(path: &Path) -> bool {
    let path = plain(path);
    KEPT_OUT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|k| plain(k).starts_with(&path))
}

/// Follows the links on the way from `root` down to `candidate` by reading them, never by opening
/// what they point at, and says whether every one stays (lexically) inside `root`. A link that
/// leads out, or to another machine (`\\host\share`: just opening it would send the user's
/// Windows sign-in to that host), is not followed. Up to 16 links deep; more counts as out.
/// `roots`: the folder as the session names it and as the disk does (a link's target may use
/// either spelling, an 8.3 short name among them); one spelled some third way counts as out.
pub fn links_stay_inside(roots: &[&Path], candidate: &Path, depth: usize) -> bool {
    let Some((root, parts)) = roots
        .iter()
        .find_map(|root| below(candidate, root).map(|parts| (*root, parts)))
    else {
        return false;
    };
    if depth > 16 {
        return false;
    }
    let mut at = plain(root);
    for (n, part) in parts.iter().enumerate() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let Ok(target) = std::fs::read_link(&at) else {
                    return false;
                };
                let target = match at.parent() {
                    Some(parent) if target.is_relative() => parent.join(target),
                    _ => target,
                };
                let mut next = plain(&target);
                for rest in &parts[n + 1..] {
                    next.push(rest);
                }
                return links_stay_inside(roots, &next, depth + 1);
            }
            Ok(_) => {}
            // Not there: nothing further can be a link.
            Err(_) => return true,
        }
    }
    true
}

/// `path` without the verbatim prefix `canonicalize` gives on Windows (a program started on it,
/// an editor, wants the plain `C:\...` form). A UNC share keeps its prefix.
pub fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}
