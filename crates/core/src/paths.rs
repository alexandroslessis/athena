//! The composer's `@` path completions (`complete.path`,
//! for a local folder): a bare `@` offers the reference kinds, `@file:…` / `@folder:…` and plain
//! paths list a directory, and a bare `@name` searches the project's files and folders by name.
//! The texts are the references the runtime expands when the message is sent (`@file:src/a.rs`).
//! Also the file browser's folder listing (`/api/fs/list`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::git;

/// At most this many completions.
const MAX_ITEMS: usize = 30;
/// Files a name search looks at (`_FUZZY_CACHE_MAX_FILES`), and how long a listing is reused.
const MAX_FILES: usize = 20_000;
const LISTING_TTL: Duration = Duration::from_secs(5);
/// Folders a name search never descends into (`_FUZZY_FALLBACK_EXCLUDES`).
const EXCLUDED: [&str; 15] = [
    ".git",
    ".hg",
    ".svn",
    ".next",
    ".cache",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
    "dist",
    "build",
    "target",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
];
/// A bare `@` (`_AT_DIRECTIVE_HINTS`).
const HINTS: [(&str, &str); 6] = [
    ("@diff", "git diff"),
    ("@staged", "staged diff"),
    ("@file:", "attach file"),
    ("@folder:", "attach folder"),
    ("@url:", "fetch url"),
    ("@git:", "git log"),
];

/// One completion: the reference inserted (`text`), what the menu shows, and a hint beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathItem {
    pub text: String,
    pub display: String,
    pub meta: String,
    /// The project folder it is in, shown with it when the thread's project has several (empty
    /// with one). `meta` is then the result's folder inside it.
    pub folder: String,
}

/// An entry of a folder listing; `path` uses `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

/// A folder's entries, or why it couldn't be read (`ENOENT`, `EACCES`, `ENOTDIR`, `read-error`:
/// Node's codes, which the page knows).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirListing {
    pub entries: Vec<DirEntry>,
    pub error: Option<&'static str>,
}

/// A folder's entries, folders first, for the file browser and the folder picker. Paths use `/`,
/// which the picker walks up by: `/` lists the drives, and `~` (or nothing) is the home folder.
pub fn list_dir(path: &str) -> DirListing {
    let path = path.trim();
    if path == "/" {
        let entries = (b'A'..=b'Z')
            .map(|letter| format!("{}:/", letter as char))
            .filter(|root| Path::new(root).is_dir())
            .map(|root| DirEntry {
                name: root.trim_end_matches('/').to_string(),
                path: root,
                is_dir: true,
            })
            .collect();
        return DirListing {
            entries,
            error: None,
        };
    }
    let folder = match path.strip_prefix('~') {
        Some(rest) => dirs::home_dir()
            .unwrap_or_default()
            .join(rest.trim_start_matches(['/', '\\'])),
        None if path.is_empty() => dirs::home_dir().unwrap_or_default(),
        // `C:` alone is the drive's current folder to Windows; the page means its root.
        None if path.len() == 2 && path.ends_with(':') => PathBuf::from(format!("{path}/")),
        None => PathBuf::from(path),
    };
    let read = match std::fs::read_dir(&folder) {
        Ok(read) => read,
        Err(error) => {
            let code = match error.kind() {
                std::io::ErrorKind::NotFound => "ENOENT",
                std::io::ErrorKind::PermissionDenied => "EACCES",
                std::io::ErrorKind::NotADirectory => "ENOTDIR",
                _ => "read-error",
            };
            return DirListing {
                entries: Vec::new(),
                error: Some(code),
            };
        }
    };
    let base = folder.display().to_string().replace('\\', "/");
    let base = base.trim_end_matches('/');
    let mut entries: Vec<(bool, String)> = read
        .flatten()
        .map(|entry| {
            (
                entry.path().is_dir(),
                entry.file_name().to_string_lossy().into_owned(),
            )
        })
        .collect();
    entries.sort_by_key(|(is_dir, name)| (!*is_dir, name.to_lowercase()));
    let entries = entries
        .into_iter()
        .map(|(is_dir, name)| DirEntry {
            path: format!("{base}/{name}"),
            name,
            is_dir,
        })
        .collect();
    DirListing {
        entries,
        error: None,
    }
}

fn item(text: String, meta: &str, display: String) -> PathItem {
    PathItem {
        text,
        display,
        meta: meta.to_string(),
        folder: String::new(),
    }
}

/// One folder the menu searches: the thread's own first, then the project's other folders.
struct Root {
    path: PathBuf,
    /// Its canonical form, which every folder read is checked against (`None`: unreadable).
    real: Option<PathBuf>,
    /// `/` separators, no trailing slash: what a reference to a file here starts with when the
    /// folder is not the thread's own (the runtime reads a full path under any of the project's
    /// folders, and a relative one under the thread's).
    prefix: String,
    /// Shown beside a result when there is more than one folder.
    label: String,
    primary: bool,
}

fn slashed(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// The folders as roots: unreadable ones and repeats left out, labelled by name (with the parent's
/// name when two share one).
fn make_roots(folders: &[PathBuf]) -> Vec<Root> {
    let mut roots: Vec<Root> = Vec::new();
    for (index, folder) in folders.iter().enumerate() {
        let Ok(real) = std::fs::canonicalize(folder) else {
            continue;
        };
        if roots.iter().any(|r| r.real.as_ref() == Some(&real)) {
            continue;
        }
        let prefix = slashed(folder);
        roots.push(Root {
            path: folder.clone(),
            real: Some(real),
            label: prefix.rsplit('/').next().unwrap_or(&prefix).to_string(),
            prefix,
            primary: index == 0,
        });
    }
    let labels: Vec<String> = roots.iter().map(|r| r.label.clone()).collect();
    for root in &mut roots {
        if labels.iter().filter(|l| **l == root.label).count() > 1 {
            let parts: Vec<&str> = root.prefix.rsplit('/').take(2).collect();
            root.label = format!("{}/{}", parts.get(1).unwrap_or(&""), parts[0]);
        }
    }
    // Whatever the first listed folder is, it stays the one whose references are relative.
    if let Some(first) = roots.first_mut() {
        first.primary = true;
    }
    roots
}

/// Whether `dir` is inside the root once links are followed (a folder that is a link out of the
/// project, or a path that climbs out of it, is not).
/// Nor is a folder inside a `.git`, however it was spelt (`.GIT`, `.git.`, an 8.3 short name):
/// the check is on the real path.
fn inside(root: &Root, dir: &Path) -> bool {
    match (&root.real, std::fs::canonicalize(dir)) {
        (Some(real), Ok(found)) => found.strip_prefix(real).is_ok_and(|below| {
            !below
                .components()
                .any(|part| is_git_name(&part.as_os_str().to_string_lossy()))
        }),
        _ => false,
    }
}

/// `.git` as Windows would open it: any case, trailing dots and spaces ignored.
fn is_git_name(name: &str) -> bool {
    name.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".git")
}

/// `complete.path` for `word` in the thread's `folders` (its own folder first, then the other
/// folders of its project). Only these folders are read: a path that climbs out with `..`, that
/// is absolute outside them or that goes through a link out of them lists nothing, and `.git`
/// is never entered.
pub fn complete(word: &str, folders: &[PathBuf]) -> Vec<PathItem> {
    if word.is_empty() {
        return Vec::new();
    }
    let is_context = word.starts_with('@');
    let query = if is_context { &word[1..] } else { word };
    if is_context && query.is_empty() {
        return HINTS
            .iter()
            .map(|(text, meta)| item(text.to_string(), meta, text.to_string()))
            .collect();
    }
    let (tag, path_part) = match query.split_once(':') {
        Some((tag @ ("file" | "folder"), rest)) if is_context => (tag, rest),
        _ if is_context && (query == "file" || query == "folder") => (query, ""),
        _ => ("", query),
    };
    // Only the `@` menu searches the other folders; a plain path is the thread's own.
    let roots = make_roots(if is_context { folders } else { &folders[..folders.len().min(1)] });
    if roots.is_empty() {
        return Vec::new();
    }
    let bare_word = is_context && !path_part.is_empty() && !path_part.contains(['/', '\\']);
    if bare_word && path_part.trim().chars().count() >= 2 && tag != "folder" {
        name_search(&roots, path_part, tag)
    } else {
        listing(&roots, word, path_part, tag, is_context)
    }
}

/// The entries of the directory `path_part` names, those starting with its last part, in the
/// folder(s) it can mean: a relative path in each folder, a full path in the one holding it.
fn listing(
    roots: &[Root],
    word: &str,
    path_part: &str,
    tag: &str,
    is_context: bool,
) -> Vec<PathItem> {
    let typed = path_part.replace('\\', "/");
    // The folder part keeps its trailing `/`: entries are named `{dir}{name}`.
    let (dir, prefix) = match typed.rfind('/') {
        Some(slash) => typed.split_at(slash + 1),
        None => ("", typed.as_str()),
    };
    if dir
        .split('/')
        .any(|part| part.trim_end_matches(' ') == ".." || is_git_name(part))
    {
        return Vec::new();
    }
    // (root, folder to read, the typed part of an entry's text, its folder inside the root)
    let mut targets: Vec<(&Root, PathBuf, String, String)> = Vec::new();
    let absolute = if let Some(rest) = dir.strip_prefix('~') {
        Some(
            dirs::home_dir()
                .unwrap_or_default()
                .join(rest.trim_start_matches('/')),
        )
    } else if Path::new(dir).is_absolute() || dir.starts_with('/') {
        Some(PathBuf::from(dir))
    } else {
        None
    };
    match absolute {
        Some(full) => {
            let full_text = slashed(&full);
            if let Some(root) = roots
                .iter()
                .find(|r| athena_store::is_under(&r.prefix, &full_text))
            {
                // `get`: the match ignored case, so the lengths could differ at a non-ASCII
                // letter; slicing must not panic there.
                let relative = full_text
                    .get(root.prefix.len()..)
                    .unwrap_or("")
                    .trim_matches('/')
                    .to_string();
                targets.push((root, full, dir.to_string(), relative));
            }
        }
        None => {
            for root in roots {
                let text_dir = if root.primary {
                    dir.to_string()
                } else {
                    format!("{}/{dir}", root.prefix)
                };
                targets.push((
                    root,
                    root.path.join(dir),
                    text_dir,
                    dir.trim_end_matches('/').to_string(),
                ));
            }
        }
    }
    let multiple = roots.len() > 1;
    let prefix_lower = prefix.to_lowercase();
    let mut lists: Vec<Vec<PathItem>> = Vec::new();
    for (root, search, text_dir, relative_dir) in targets {
        if !inside(root, &search) {
            continue;
        }
        let Ok(read) = std::fs::read_dir(&search) else {
            continue;
        };
        let mut entries: Vec<(String, bool)> = read
            .flatten()
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    e.path().is_dir(),
                )
            })
            .collect();
        entries.sort();
        let mut items = Vec::new();
        for (name, is_dir) in entries {
            if !prefix.is_empty() && !name.to_lowercase().starts_with(&prefix_lower) {
                continue;
            }
            if is_git_name(&name) {
                continue;
            }
            // The folders that can hold hundreds of thousands of files are offered once their
            // name is being typed (and entered by a typed path); dot-names once a `.` is typed.
            let hidden = name.starts_with('.') && !prefix.starts_with('.');
            if is_context
                && ((EXCLUDED.contains(&name.as_str()) && prefix.is_empty())
                    || (tag.is_empty() && hidden))
            {
                continue;
            }
            // An explicit `@folder:` / `@file:` lists only its own kind.
            if !tag.is_empty() && (tag == "folder") != is_dir {
                continue;
            }
            let slash = if is_dir { "/" } else { "" };
            let relative = format!("{text_dir}{name}{slash}");
            let text = if is_context {
                let kind = if tag.is_empty() {
                    if is_dir { "folder" } else { "file" }
                } else {
                    tag
                };
                format!("@{kind}:{relative}")
            } else if word.starts_with("./") && !relative.starts_with("./") {
                format!("./{relative}")
            } else {
                relative
            };
            let mut entry = item(
                text,
                if is_dir { "dir" } else { "" },
                format!("{name}{slash}"),
            );
            if multiple {
                entry.folder = root.label.clone();
                entry.meta = relative_dir.clone();
            }
            items.push(entry);
        }
        lists.push(items);
    }
    merge(lists)
}

/// At most [`MAX_ITEMS`] entries, one folder's after another's in turn so that the first folder's
/// many matches do not hide the others'.
fn merge(lists: Vec<Vec<PathItem>>) -> Vec<PathItem> {
    let mut iters: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut out = Vec::new();
    while out.len() < MAX_ITEMS {
        let mut any = false;
        for iter in &mut iters {
            if let Some(next) = iter.next() {
                out.push(next);
                any = true;
                if out.len() >= MAX_ITEMS {
                    break;
                }
            }
        }
        if !any {
            break;
        }
    }
    out
}

/// How well `name` matches `query` (`_fuzzy_basename_rank`): exact, prefix, a word boundary,
/// anywhere, then its letters in order; `None` when it doesn't match.
fn rank(name: &str, query: &str) -> Option<u8> {
    let (name, query) = (name.to_lowercase(), query.to_lowercase());
    if name == query {
        return Some(0);
    }
    if name.starts_with(&query) {
        return Some(1);
    }
    if name
        .match_indices(&query)
        .any(|(at, _)| name[..at].ends_with(['-', '_', '.', ' ']))
    {
        return Some(2);
    }
    if name.contains(&query) {
        return Some(3);
    }
    let mut letters = name.chars();
    query
        .chars()
        .all(|wanted| letters.any(|c| c == wanted))
        .then_some(4)
}

/// A folder's files relative to it: git's tracked and untracked ones (ignores applied), and the
/// ignored ones apart (they rank after).
#[derive(Default)]
struct Files {
    kept: Vec<String>,
    ignored: Vec<String>,
}

/// The files of the folder, else a walk that skips the usual build and tool folders. Reused for a
/// few seconds per folder; a cold folder is read on its own thread, so several large folders take
/// as long as the slowest.
fn project_files(roots: &[Root]) -> Vec<Arc<Files>> {
    let mut found: Vec<Option<Arc<Files>>> = roots.iter().map(|r| cached_files(&r.path)).collect();
    std::thread::scope(|scope| {
        let reads: Vec<_> = found
            .iter_mut()
            .zip(roots)
            .filter(|(slot, _)| slot.is_none())
            .map(|(slot, root)| (slot, scope.spawn(|| files_of(&root.path))))
            .collect();
        for (slot, read) in reads {
            if let Ok(files) = read.join() {
                *slot = Some(files);
            }
        }
    });
    found.into_iter().map(Option::unwrap_or_default).collect()
}

type FilesCache = HashMap<PathBuf, (Instant, Arc<Files>)>;
static FILES_CACHE: Mutex<Option<FilesCache>> = Mutex::new(None);

/// The folder's listing if one younger than [`LISTING_TTL`] is kept.
fn cached_files(root: &Path) -> Option<Arc<Files>> {
    let mut cache = FILES_CACHE.lock().ok()?;
    let cache = cache.get_or_insert_with(HashMap::new);
    cache.retain(|_, (at, _)| at.elapsed() < LISTING_TTL);
    cache.get(root).map(|(_, files)| files.clone())
}

/// The folder's listing, read once however many requests ask while it is cold: the menu asks on
/// every key, and a large folder must not be read again by each (review, CP10.10).
fn files_of(root: &Path) -> Arc<Files> {
    static READING: Mutex<Option<HashMap<PathBuf, Arc<Mutex<()>>>>> = Mutex::new(None);
    let gate = READING
        .lock()
        .map(|mut reading| {
            reading
                .get_or_insert_with(HashMap::new)
                .entry(root.to_path_buf())
                .or_default()
                .clone()
        })
        .unwrap_or_default();
    let _reading = gate.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(files) = cached_files(root) {
        return files;
    }
    let files = Arc::new(read_files(root));
    if let Ok(mut cache) = FILES_CACHE.lock() {
        cache
            .get_or_insert_with(HashMap::new)
            .insert(root.to_path_buf(), (Instant::now(), files.clone()));
    }
    files
}

/// Whether the folder's listing (git's files, else the walk) has a file ending in `.<ext>`: the
/// details card's Python row asks (CP11.4). The listing is the `@` menu's, cached the same way.
pub(crate) fn has_listed_extension(root: &Path, ext: &str) -> bool {
    let suffix = format!(".{}", ext.to_lowercase());
    files_of(root)
        .kept
        .iter()
        .any(|file| file.to_lowercase().ends_with(&suffix))
}

fn read_files(root: &Path) -> Files {
    let (ok, out) = git::git(
        root,
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
    );
    let mut files = Files::default();
    if ok {
        files.kept = out
            .split('\0')
            .filter(|f| !f.is_empty())
            .take(MAX_FILES)
            .map(str::to_string)
            .collect();
    }
    if files.kept.is_empty() {
        walk(root, root, &mut files.kept, MAX_FILES);
        return files;
    }
    // What `.gitignore` leaves out. `--directory` names a wholly ignored folder once instead of
    // listing its files, which keeps `node_modules` and `target` from being read; the folders
    // that are not the heavy kind are walked here, up to the cap.
    let (ok, out) = git::git(
        root,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
    );
    if !ok {
        return files;
    }
    for entry in out.split('\0').filter(|f| !f.is_empty()) {
        let room = MAX_FILES.saturating_sub(files.kept.len() + files.ignored.len());
        if room == 0 {
            break;
        }
        match entry.strip_suffix('/') {
            Some(dir) => {
                let name = dir.rsplit('/').next().unwrap_or(dir);
                if !skipped_dir(name) {
                    let mut inner = Vec::new();
                    walk(root, &root.join(dir), &mut inner, room);
                    files.ignored.extend(inner);
                }
            }
            None => files.ignored.push(entry.to_string()),
        }
    }
    files
}

/// A folder a search does not walk into: dot-folders and the heavy kind ([`EXCLUDED`]).
fn skipped_dir(name: &str) -> bool {
    EXCLUDED.contains(&name) || name.starts_with('.')
}

/// The files under `dir`, relative to `root`, at most `limit`. Links are not followed: a link
/// to a folder outside the project must not bring that folder's files in (nor loop).
fn walk(root: &Path, dir: &Path, files: &mut Vec<String>, limit: usize) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        if files.len() >= limit {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if kind.is_dir() {
            if !skipped_dir(&name) {
                walk(root, &path, files, limit);
            }
        } else if let Ok(relative) = path.strip_prefix(root) {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// A bare `@name`: the files and folders of every folder whose name matches, best first
/// (tracked before ignored ones of the same match, folders first), `_fuzzy_basename_items`.
fn name_search(roots: &[Root], query: &str, tag: &str) -> Vec<PathItem> {
    let want_hidden = query.starts_with('.');
    let listings = project_files(roots);
    let multiple = roots.len() > 1;
    // (match tier, ignored, is a file, folder index, relative path, name)
    let mut ranked: Vec<(u8, bool, bool, usize, String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut consider = |root: usize, relative: &str, is_dir: bool, ignored: bool| {
        let name = relative.rsplit('/').next().unwrap_or(relative);
        if (name.starts_with('.') && !want_hidden) || !seen.insert((root, relative.to_string())) {
            return;
        }
        if let Some(tier) = rank(name, query) {
            ranked.push((
                tier,
                ignored,
                !is_dir,
                root,
                relative.to_string(),
                name.to_string(),
            ));
        }
    };
    for (index, files) in listings.iter().enumerate() {
        for (list, ignored) in [(&files.kept, false), (&files.ignored, true)] {
            for file in list {
                consider(index, file, false, ignored);
                // Each folder on the way, so a folder whose files don't match is still found.
                let mut parent = file.as_str();
                while let Some((up, _)) = parent.rsplit_once('/') {
                    consider(index, up, true, ignored);
                    parent = up;
                }
            }
        }
        // The folder's own entries too: a capped file list can miss them, and a heavy folder
        // (`node_modules`) is offered by its name, to be entered by typing on from it. `.git`
        // is not.
        if let Ok(read) = std::fs::read_dir(&roots[index].path) {
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !is_git_name(&name) {
                    let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                    consider(index, &name, is_dir, false);
                }
            }
        }
    }
    ranked.sort_by(|a, b| {
        (a.0, a.1, a.2, a.3, a.4.len(), &a.4).cmp(&(b.0, b.1, b.2, b.3, b.4.len(), &b.4))
    });
    ranked
        .into_iter()
        .take(MAX_ITEMS)
        .map(|(_, _, is_file, index, relative, name)| {
            let root = &roots[index];
            // The thread's own folder is named relative to it; another's by its full path.
            let text_path = if root.primary {
                relative.clone()
            } else {
                format!("{}/{relative}", root.prefix)
            };
            let parent = relative
                .rsplit_once('/')
                .map_or("", |(dir, _)| dir)
                .to_string();
            let mut found = if is_file {
                let kind = if tag.is_empty() { "file" } else { tag };
                item(format!("@{kind}:{text_path}"), &parent, name)
            } else {
                item(format!("@folder:{text_path}/"), "dir", format!("{name}/"))
            };
            if multiple {
                found.folder = root.label.clone();
                found.meta = parent;
            }
            found
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(items: &[PathItem]) -> Vec<String> {
        items.iter().map(|i| i.text.clone()).collect()
    }

    fn project() -> athena_testdir::TestDir {
        let dir = athena_testdir::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/app")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("src/app/main.rs"), "").unwrap();
        std::fs::write(root.join("src/app_chrome.rs"), "").unwrap();
        std::fs::write(root.join("node_modules/x/main.js"), "").unwrap();
        std::fs::write(root.join("README.md"), "").unwrap();
        dir
    }

    #[test]
    fn a_bare_at_offers_the_reference_kinds() {
        assert_eq!(texts(&complete("@", &[PathBuf::from(".")]))[2], "@file:");
    }

    #[test]
    fn listings_and_name_search_name_references() {
        let dir = project();
        let root = vec![dir.path().to_path_buf()];
        assert_eq!(
            texts(&complete("@file:src/", &root)),
            ["@file:src/app_chrome.rs"]
        );
        assert_eq!(
            texts(&complete("@folder:src/", &root)),
            ["@folder:src/app/"]
        );
        // A partly typed name under a folder keeps the folder's slash (Tab descends there).
        assert_eq!(
            texts(&complete("@src/ap", &root)),
            ["@folder:src/app/", "@file:src/app_chrome.rs"]
        );
        assert_eq!(
            texts(&complete("@src/app/ma", &root)),
            ["@file:src/app/main.rs"]
        );
        // A name search finds files deep down and the folders on the way, skipping node_modules.
        let found = texts(&complete("@main", &root));
        assert_eq!(found, ["@file:src/app/main.rs"]);
        let found = texts(&complete("@app", &root));
        assert_eq!(found[0], "@folder:src/app/");
        assert!(found.contains(&"@file:src/app_chrome.rs".to_string()));
        assert_eq!(rank("appChrome.tsx", "chrome"), Some(3));
        assert_eq!(rank("app_chrome.rs", "chrome"), Some(2));
    }

    /// A git repository with a tracked file, an untracked one and ignored ones (a heavy folder,
    /// a plain ignored folder and an ignored file); `git` is on the machine, as in the other
    /// tests that make repositories.
    fn repository() -> athena_testdir::TestDir {
        let dir = athena_testdir::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            let (ok, out) = git::git(root, args);
            assert!(ok, "git {args:?}: {out}");
        };
        git(&["init", "-q"]);
        std::fs::write(root.join(".gitignore"), "node_modules/\nout/\nsecret_plan.txt\n").unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("out/deep")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::write(root.join("src/plan.rs"), "").unwrap();
        std::fs::write(root.join("src/plan_new.rs"), "").unwrap();
        std::fs::write(root.join("out/deep/plan_built.js"), "").unwrap();
        std::fs::write(root.join("secret_plan.txt"), "").unwrap();
        std::fs::write(root.join("node_modules/pkg/plan_dep.js"), "").unwrap();
        git(&["add", ".gitignore", "src/plan.rs"]);
        dir
    }

    #[test]
    fn ignored_files_are_found_after_tracked_ones_and_heavy_folders_are_not_entered() {
        let dir = repository();
        let roots = vec![dir.path().to_path_buf()];
        let found = texts(&complete("@plan", &roots));
        // By match first (a name starting with it before one with it after a `_`), a tracked
        // file before an ignored one of the same match; the file inside the ignored `out/` is
        // found, `node_modules` is not read.
        assert_eq!(
            found,
            [
                "@file:src/plan.rs",
                "@file:src/plan_new.rs",
                "@file:out/deep/plan_built.js",
                "@file:secret_plan.txt",
            ]
        );
        // A typed path into the heavy folder lists it; so does its name once typed.
        assert_eq!(
            texts(&complete("@file:node_modules/pkg/", &roots)),
            ["@file:node_modules/pkg/plan_dep.js"]
        );
        assert_eq!(texts(&complete("@node_m", &roots)), ["@folder:node_modules/"]);
        // ... but the folder is not offered unasked.
        assert!(!texts(&complete("@", &roots)).is_empty());
        let listed = texts(&complete("@file:", &roots));
        assert!(!listed.iter().any(|t| t.contains("node_modules")), "{listed:?}");
    }

    #[test]
    fn git_is_never_listed_or_entered() {
        let dir = repository();
        let roots = vec![dir.path().to_path_buf()];
        for word in ["@.git/", "@file:.git/", "@file:.git/con", "@folder:.git/hooks/"] {
            assert!(complete(word, &roots).is_empty(), "{word}");
        }
        // `.gitignore` is a file like another; the folder is not offered.
        assert_eq!(texts(&complete("@.git", &roots)), ["@file:.gitignore"]);
        assert!(complete("@file:.g", &roots).iter().all(|i| i.text != "@file:.git"));
        assert!(
            !texts(&complete("@config", &roots))
                .iter()
                .any(|t| t.contains(".git/"))
        );
    }

    #[test]
    fn every_folder_of_the_project_is_searched_and_named() {
        let first = project();
        let second = athena_testdir::tempdir().unwrap();
        std::fs::create_dir_all(second.path().join("src")).unwrap();
        // The same name in both folders, and one only here.
        std::fs::write(second.path().join("src/main.rs"), "").unwrap();
        std::fs::write(second.path().join("extra_tool.rs"), "").unwrap();
        let roots = vec![first.path().to_path_buf(), second.path().to_path_buf()];
        let base = slashed(second.path());
        let found = complete("@main", &roots);
        let main_texts = texts(&found);
        // The thread's own folder keeps relative references; the other's is a full path, so the
        // two `main.rs` cannot be mistaken for each other.
        assert!(main_texts.contains(&"@file:src/app/main.rs".to_string()), "{main_texts:?}");
        assert!(main_texts.contains(&format!("@file:{base}/src/main.rs")), "{main_texts:?}");
        let other = found.iter().find(|i| i.text.contains(&base)).unwrap();
        assert_eq!(other.folder, slashed(second.path()).rsplit('/').next().unwrap());
        assert_eq!(other.meta, "src");
        assert_eq!(found.iter().find(|i| i.text == "@file:src/app/main.rs").unwrap().meta, "src/app");
        // A folder's files are found by a bare name; a listing of `src/` shows both folders'.
        assert_eq!(texts(&complete("@extra", &roots)), [format!("@file:{base}/extra_tool.rs")]);
        let listed = texts(&complete("@file:src/", &roots));
        assert!(listed.contains(&"@file:src/app_chrome.rs".to_string()));
        assert!(listed.contains(&format!("@file:{base}/src/main.rs")));
        // The full path walks on: Tab on a folder of the second names its own files only.
        assert_eq!(
            texts(&complete(&format!("@file:{base}/src/"), &roots)),
            [format!("@file:{base}/src/main.rs")]
        );
        // With one folder nothing says which folder.
        assert!(complete("@main", &roots[..1]).iter().all(|i| i.folder.is_empty()));
    }

    #[test]
    fn nothing_outside_the_project_folders_is_listed() {
        let inside = project();
        let outside = athena_testdir::tempdir().unwrap();
        std::fs::write(outside.path().join("private.txt"), "").unwrap();
        std::fs::create_dir_all(inside.path().join("sub")).unwrap();
        let roots = vec![inside.path().join("sub")];
        // Climbing out, in either slash, and a full path of a folder that is not the project's.
        for word in [
            "@file:../".to_string(),
            "@..\\".to_string(),
            "@src/../../".to_string(),
            format!("@file:{}/", slashed(outside.path())),
            format!("@{}/", slashed(outside.path())),
            "@~/".to_string(),
            "@/".to_string(),
        ] {
            assert!(complete(&word, &roots).is_empty(), "{word}");
        }
        // A full path inside the folder is fine.
        let own = slashed(&roots[0]);
        std::fs::write(roots[0].join("ok.txt"), "").unwrap();
        assert_eq!(
            texts(&complete(&format!("@file:{own}/o"), &roots)),
            [format!("@file:{own}/ok.txt")]
        );
        // The parent of the project's folder is a sibling folder, not the project.
        assert!(complete(&format!("@file:{}/", slashed(inside.path())), &roots).is_empty());
    }

    #[test]
    fn a_link_out_of_the_folder_is_not_followed() {
        let inside = project();
        let outside = athena_testdir::tempdir().unwrap();
        std::fs::write(outside.path().join("private_notes.txt"), "").unwrap();
        let link = inside.path().join("escape");
        // A symbolic link needs a privilege on Windows (or developer mode); a junction does not,
        // and is followed the same way, so the test always has a link (review: it used to pass
        // silently without one).
        let symlink = std::os::windows::fs::symlink_dir(outside.path(), &link).is_ok();
        if !symlink {
            let junction = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(outside.path())
                .output()
                .unwrap();
            assert!(junction.status.success(), "{junction:?}");
        }
        let roots = vec![inside.path().to_path_buf()];
        // The link reads as the outside folder: the check is not vacuous.
        assert!(std::fs::read_dir(&link).unwrap().next().is_some());
        assert!(complete("@file:escape/", &roots).is_empty());
        assert!(complete("@escape/pri", &roots).is_empty());
        assert!(complete("@private_notes", &roots).is_empty());
        // Remove the link itself, never what it points to.
        std::fs::remove_dir(&link).unwrap();
        assert!(outside.path().join("private_notes.txt").exists());
    }

    /// `.git` spelt as Windows would still open it is not entered either.
    #[test]
    fn git_is_not_entered_by_another_spelling() {
        let dir = repository();
        let roots = vec![dir.path().to_path_buf()];
        for word in ["@.GIT/", "@file:.Git/", "@file:.git./", "@folder:.git /", "@src/../.GIT/"] {
            assert!(complete(word, &roots).is_empty(), "{word}");
        }
        assert!(is_git_name(".GIT.") && !is_git_name(".gitignore") && !is_git_name(".github"));
    }

    #[test]
    fn the_listing_is_bounded() {
        let dir = athena_testdir::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("many")).unwrap();
        for n in 0..(MAX_ITEMS + 25) {
            std::fs::write(root.join(format!("many/item_{n:03}.txt")), "").unwrap();
        }
        let roots = vec![root.to_path_buf()];
        assert_eq!(complete("@item_", &roots).len(), MAX_ITEMS);
        assert_eq!(complete("@file:many/", &roots).len(), MAX_ITEMS);
        // The walk stops at the file cap.
        let mut files = Vec::new();
        walk(root, root, &mut files, 10);
        assert_eq!(files.len(), 10);
    }

    /// How long a first (cold) and a second (cached) name search takes over real folders:
    /// `ATHENA_MEASURE_FOLDERS=C:/a;C:/b` (and `ATHENA_MEASURE_WORD=@name`) `cargo test -p athena_core --lib measure -- --ignored
    /// --nocapture`. A measurement for the progress note, not a check.
    #[test]
    #[ignore]
    fn measure_the_name_search_over_real_folders() {
        let Ok(folders) = std::env::var("ATHENA_MEASURE_FOLDERS") else {
            return;
        };
        let roots: Vec<PathBuf> = folders.split(';').map(PathBuf::from).collect();
        // A word that matches, the same again (cached) and one that matches nothing.
        let word = std::env::var("ATHENA_MEASURE_WORD").unwrap_or_else(|_| "@main".into());
        for (round, word) in [word.as_str(), word.as_str(), "@zzqx"].into_iter().enumerate() {
            let started = Instant::now();
            let found = complete(word, &roots);
            eprintln!(
                "{word}: {} results in {:?} ({})",
                found.len(),
                started.elapsed(),
                if round == 0 { "cold" } else { "cached" }
            );
        }
        for root in make_roots(&roots) {
            let files = project_files(std::slice::from_ref(&root));
            eprintln!(
                "{}: {} kept, {} ignored",
                root.label,
                files[0].kept.len(),
                files[0].ignored.len()
            );
        }
    }
}
