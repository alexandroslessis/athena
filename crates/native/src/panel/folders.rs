//! Which of a project's folders the right panel shows (CP11.15), with no views in it: the folders
//! of a thread as the list on screen has them, the folder chosen per thread (kept in
//! `native-ui.json`), where a file link or a change belongs, and the words of the folder menus.
//!
//! **This module allows nothing.** What may be read or written is decided by
//! `project_root` ([`super::backend`]) against the core's own list
//! (`athena_core::Core::thread_folders`, by the same rule as [`folders_of`]); what is here only says
//! what to ask for.
//!
//! t3code: none (its threads have one folder each). The split button's shape is the details card's
//! (`apps/web/src/components/chat/threadDetailsPanelStyles.ts`).

use std::path::{Path, PathBuf};

use athena_core::files;
use athena_core::project_path::{below, lexical, plain};
pub use athena_core::projects::ThreadFolders as Folders;
use athena_core::projects::path_key;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sidebar::data::{ProjectKind, Snapshot};

/// What a call of the Files tab is about: a thread, and which folder of it. Every call carries it,
/// so a write lands in the folder that was shown when it was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub session: String,
    /// One of the thread's folders; `None`: the one it starts on (the list has not said yet).
    pub folder: Option<String>,
}

impl Place {
    /// The folder thread `session` starts on (its project's primary one, as a rule).
    pub fn primary(session: &str) -> Self {
        Self {
            session: session.to_string(),
            folder: None,
        }
    }

    pub fn of(session: &str, folder: &str) -> Self {
        Self {
            session: session.to_string(),
            folder: Some(folder.to_string()),
        }
    }
}

/// Whether two spellings name one folder (case and slashes aside).
pub fn same_folder(a: &str, b: &str) -> bool {
    path_key(a) == path_key(b)
}

/// The folders of thread `session` as the list on screen groups it (no disk). The rule is the
/// core's ([`Folders`]); a thread the list does not have has none.
pub fn folders_of(snapshot: &Snapshot, session: &str) -> Folders {
    let Some(thread) = snapshot.thread(session) else {
        return Folders::default();
    };
    let project = snapshot
        .project(&thread.project)
        .filter(|p| p.kind == ProjectKind::User);
    Folders::new(
        project.map(|p| p.folders.as_slice()).unwrap_or_default(),
        &thread.cwd,
    )
}

/// Where a path the conversation names is to be opened: `(folder, path)`. `path` is relative to
/// the folder the agent works in (or absolute, a `file:` URL, `~`); the folder is the one of the
/// thread's that holds it (the deepest, when one is inside another), `None` when as text none
/// does. The path is handed on as it was when that folder is the agent's own, else made absolute,
/// so that a relative one never names a file of the same name in another folder. Lexical: the disk
/// is not asked.
pub fn route(folders: &Folders, path: &str) -> (Option<String>, String) {
    let own = Some(Path::new(folders.own.as_str())).filter(|p| !p.as_os_str().is_empty());
    let named = lexical(&plain(&files::resolve(path, own)));
    let holder = folders
        .list
        .iter()
        .filter(|folder| below(&named, Path::new(folder)).is_some())
        .max_by_key(|folder| path_key(folder).len())
        .cloned();
    let path = if holder.as_deref().is_some_and(|f| same_folder(f, &folders.own)) {
        path.to_string()
    } else {
        named.to_string_lossy().into_owned()
    };
    (holder, path)
}

/// The folder whose changes the Diff tab shows for `path`, a changed file as the conversation spells
/// it: the agent's when the file is below it (git may spell it from the repository's top, which
/// reads as below it too), none is named, or none of the folders holds it; else the one that does.
pub fn diff_folder(folders: &Folders, path: Option<&str>) -> String {
    let own = Path::new(&folders.own);
    path.filter(|path| below(&lexical(&plain(&files::resolve(path, Some(own)))), own).is_none())
        .and_then(|path| route(folders, path).0)
        .unwrap_or_else(|| folders.own.clone())
}

/// How an `@` reference names the entry `rel` of the folder `shown`: relative to the agent's
/// folder when it is inside it, else its full path. `None`: the agent could not be given it (the
/// runtime reads references in the agent's folder and in the project's folders that do not hold
/// it, `Project::other_folders`).
pub fn mention_path(folders: &Folders, shown: Option<&str>, rel: &str) -> Option<String> {
    let Some(shown) = shown.filter(|f| !same_folder(f, &folders.own)) else {
        return Some(rel.to_string());
    };
    let (full, own) = (join(shown, rel), Path::new(&folders.own));
    if let Some(parts) = below(&full, own).filter(|parts| !parts.is_empty()) {
        let parts: Vec<_> = parts.iter().map(|p| p.to_string_lossy()).collect();
        return Some(parts.join("/"));
    }
    below(own, Path::new(shown))
        .is_none()
        .then(|| format!("{}/{rel}", shown.replace('\\', "/").trim_end_matches('/')))
}

/// `folder/rel` as one path, with the system's separators.
pub fn join(folder: &str, rel: &str) -> PathBuf {
    let mut path = plain(Path::new(folder));
    path.extend(rel.split('/').filter(|part| !part.is_empty()));
    lexical(&path)
}

/// A folder's own name (the whole path of a drive's root).
pub fn name(folder: &str) -> String {
    folder
        .split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .filter(|part| !part.ends_with(':'))
        .map_or_else(|| display(folder), str::to_string)
}

/// A folder's path as Windows writes it.
pub fn display(folder: &str) -> String {
    folder.replace('/', "\\")
}

/// The most characters of a path a menu row shows before its middle is left out.
const PATH_CHARS: usize = 48;

/// `path` with whole parts of its middle left out (`C:\…\clients\acme\api`): the drive and as
/// many of the last parts as fit, always the last one.
fn elide(path: &str) -> String {
    if path.chars().count() <= PATH_CHARS {
        return path.to_string();
    }
    let parts: Vec<&str> = path.split('\\').collect();
    let [head, rest @ ..] = parts.as_slice() else {
        return path.to_string();
    };
    let mut tail: Vec<&str> = Vec::new();
    let mut used = head.chars().count() + 3;
    for part in rest.iter().rev() {
        let wide = part.chars().count() + 1;
        if !tail.is_empty() && used + wide > PATH_CHARS {
            break;
        }
        used += wide;
        tail.push(part);
    }
    if tail.len() == rest.len() {
        return path.to_string();
    }
    tail.reverse();
    format!("{head}\\…\\{}", tail.join("\\"))
}

/// The folder menu's rows, in the folders' order: each folder's name, with its path after it when
/// another folder has the same name. Two rows never read the same (the whole paths are shown
/// where leaving a part out would make them).
pub fn labels(folders: &[String]) -> Vec<String> {
    let names: Vec<String> = folders.iter().map(|f| name(f)).collect();
    let repeated = |i: usize| {
        let key = names[i].to_lowercase();
        names.iter().filter(|n| n.to_lowercase() == key).count() > 1
    };
    let with = |shorten: bool| -> Vec<String> {
        folders
            .iter()
            .enumerate()
            .map(|(i, folder)| {
                if !repeated(i) {
                    return names[i].clone();
                }
                let path = display(folder);
                let path = if shorten { elide(&path) } else { path };
                format!("{}  ({path})", names[i])
            })
            .collect()
    };
    let short = with(true);
    let unique: std::collections::HashSet<String> =
        short.iter().map(|label| label.to_lowercase()).collect();
    if unique.len() == short.len() {
        short
    } else {
        with(false)
    }
}

/// [`labels`] of a thread's folders; its own folder says what it is when it is not one of the
/// project's.
pub fn menu_labels(folders: &Folders) -> Vec<String> {
    let mut labels = labels(&folders.list);
    if folders.apart
        && folders.list.len() > 1
        && let Some(last) = labels.last_mut()
        && *last == name(&folders.own)
    {
        last.push_str("  (the agent's folder)");
    }
    labels
}

/// How many threads' choices are remembered (the oldest go first).
pub const CHOICES_MAX: usize = 200;

/// One thread's chosen folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub thread: String,
    pub folder: String,
}

/// The folder each thread's Files (or Diff) tab was left on, the latest choice last. A thread on the folder
/// it starts on has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Choices(Vec<Choice>);

impl Choices {
    pub fn get(&self, thread: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|c| c.thread == thread)
            .map(|c| c.folder.as_str())
    }

    /// Sets (`None`: forgets) thread's choice; whether anything changed.
    pub fn set(&mut self, thread: &str, folder: Option<&str>) -> bool {
        if self.get(thread) == folder {
            return false;
        }
        self.0.retain(|c| c.thread != thread);
        if let Some(folder) = folder {
            self.0.push(Choice {
                thread: thread.to_string(),
                folder: folder.to_string(),
            });
        }
        let extra = self.0.len().saturating_sub(CHOICES_MAX);
        self.0.drain(..extra);
        true
    }

    /// Reads what the file holds; an entry that is not one is left out.
    pub fn from_json(value: &Value) -> Self {
        let mut choices = Self::default();
        for entry in value.as_array().into_iter().flatten() {
            if let Ok(choice) = serde_json::from_value::<Choice>(entry.clone()) {
                choices.set(&choice.thread, Some(&choice.folder));
            }
        }
        choices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(project: &[&str], own: &str) -> Folders {
        let project: Vec<String> = project.iter().map(|f| f.to_string()).collect();
        Folders::new(&project, own)
    }

    #[test]
    fn the_choice_is_shown_while_the_list_has_it_else_the_folder_it_starts_on() {
        let f = folders(&["C:/w/api", "C:/w/web"], "c:\\w\\WEB\\");
        assert!(!f.apart && f.list.len() == 2, "{f:?}");
        assert_eq!(
            f.shown(None),
            Some("C:/w/api"),
            "the primary, not the agent's own"
        );
        assert_eq!(
            f.shown(Some(r"c:\W\Web\")),
            Some("C:/w/web"),
            "any spelling"
        );
        assert_eq!(f.shown(Some("C:/w/gone")), Some("C:/w/api"));
        assert_eq!(Folders::default().shown(Some("C:/w/api")), None);
        // An own folder that is none of the project's (a worktree, a folder below the primary
        // one) is the last, and where the tab starts, as before there was a menu.
        for own in ["C:/trees/api", "C:/w/api/sub"] {
            let f = folders(&["C:/w/api", "C:/w/web"], own);
            assert_eq!(f.list, ["C:/w/api", "C:/w/web", own]);
            assert_eq!(f.shown(None), Some(own));
            assert_eq!(f.shown(Some("C:/w/api")), Some("C:/w/api"));
        }
        // No project folder: the thread's own alone.
        let f = folders(&[], "C:/scratch/t1");
        assert_eq!((f.list.len(), f.start()), (1, Some("C:/scratch/t1")));
        assert_eq!(folders(&[], " ").list.len(), 0);
    }

    #[test]
    fn a_link_opens_in_the_folder_that_holds_it() {
        let f = folders(&["C:/w/api", "C:/w/web", "C:/w/web/vendor"], "C:/w/api");
        let to = |folder: &str, path: &str| (Some(folder.to_string()), path.to_string());
        // The agent's own folder: handed on as it was.
        assert_eq!(route(&f, "src/a.rs"), to("C:/w/api", "src/a.rs"));
        // Another folder, by an absolute path, a `file:` URL or `..`.
        for path in [r"C:\w\web\b.ts", "file:///C:/w/web/b.ts", "../web/b.ts"] {
            assert_eq!(route(&f, path), to("C:/w/web", r"C:\w\web\b.ts"), "{path}");
        }
        // The deepest of nested folders.
        assert_eq!(
            route(&f, r"C:\w\web\vendor\x").0.as_deref(),
            Some("C:/w/web/vendor")
        );
        // Outside every folder: none, and the path is absolute, so a relative one cannot name a
        // file of that name in the folder shown.
        assert_eq!(route(&f, "../other/a.rs"), (None, r"C:\w\other\a.rs".into()));
        // A name that only begins like a folder's, and a network path, belong to none.
        assert_eq!(route(&f, r"C:\w\website\a").0, None);
        assert_eq!(route(&f, r"\\host\share\x").0, None);
        // The thread's own folder, when it is none of the project's, holds its links.
        let f = folders(&["C:/w/api"], "C:/w/api/sub");
        assert_eq!(route(&f, "README.md"), to("C:/w/api/sub", "README.md"));
        assert_eq!(route(&f, "../a.rs"), to("C:/w/api", r"C:\w\api\a.rs"));
    }

    #[test]
    fn a_change_is_shown_in_the_agents_folder_unless_another_holds_it() {
        let f = folders(&["C:/w", "C:/w/web", "C:/lib"], "C:/w");
        for own in [None, Some("web/a.txt"), Some(r"C:\w\web\a.txt"), Some("C:/else/x")] {
            assert_eq!(diff_folder(&f, own), "C:/w", "{own:?}");
        }
        assert_eq!(diff_folder(&f, Some(r"C:\lib\x.rs")), "C:/lib");
        assert_eq!(diff_folder(&f, Some("../lib/x.rs")), "C:/lib");
        assert_eq!(diff_folder(&Folders::default(), Some("x")), "");
    }

    #[test]
    fn a_mention_is_written_as_the_agent_can_read_it() {
        let f = folders(&["C:/w/api", r"C:\w\web"], "C:/w/api");
        let at = |f: &Folders, shown: &str, rel: &str| mention_path(f, Some(shown), rel);
        assert_eq!(at(&f, "C:/w/api", "src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(at(&f, r"C:\w\web", "b.ts").as_deref(), Some("C:/w/web/b.ts"));
        assert_eq!(mention_path(&f, None, "a").as_deref(), Some("a"));
        // The folder shown holds the agent's: what is in the agent's is relative to it, the rest
        // the runtime refuses, so it is not offered.
        let f = folders(&["C:/w"], "C:/w/api");
        assert_eq!(at(&f, "C:/w", "api/src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(at(&f, "C:/w", "web/b.ts"), None);
        assert_eq!(at(&f, "C:/w", "api"), None, "the agent's folder itself");
    }

    #[test]
    fn the_agents_folder_says_so_when_it_is_none_of_the_projects() {
        assert_eq!(
            menu_labels(&folders(&["C:/w/api"], "C:/trees/fix")),
            ["api", "fix  (the agent's folder)"]
        );
        let same = menu_labels(&folders(&["C:/w/api"], "C:/trees/api"));
        assert_eq!(same, [r"api  (C:\w\api)", r"api  (C:\trees\api)"]);
        assert_eq!(menu_labels(&folders(&[], "C:/w/api")), ["api"]);
    }

    #[test]
    fn repeated_names_show_their_paths() {
        let list = |l: &[&str]| l.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        assert_eq!(labels(&list(&["C:/w/api", "C:/w/web"])), ["api", "web"]);
        assert_eq!(
            labels(&list(&["C:/w/one/api", "C:/w/two/API", "C:/w/web"])),
            [r"api  (C:\w\one\api)", r"API  (C:\w\two\API)", "web"]
        );
        let long = list(&[
            "C:/Users/someone/repos/clients/the-first-company-of-all/services/api",
            "C:/Users/someone/repos/clients/the-second-company/services/api",
        ]);
        let shown = labels(&long);
        assert!(
            shown[0].contains(r"C:\…\") && shown[0].ends_with(r"services\api)"),
            "{shown:?}"
        );
        assert_ne!(shown[0], shown[1]);
        // Paths that differ only in what would be left out are shown whole.
        let alike = list(&[
            "C:/work/aaaa/a-very-long-shared-folder-name/another-long-one/api",
            "C:/work/bbbb/a-very-long-shared-folder-name/another-long-one/api",
        ]);
        let shown = labels(&alike);
        assert!(
            shown[0].contains(r"\aaaa\") && shown[1].contains(r"\bbbb\"),
            "{shown:?}"
        );
        assert_eq!(name("D:/"), "D:\\");
    }

    #[test]
    fn choices_are_kept_per_thread_and_bounded() {
        let mut c = Choices::default();
        assert!(c.set("a", Some("C:/x")));
        assert!(!c.set("a", Some("C:/x")));
        assert!(c.set("b", Some("C:/y")));
        assert_eq!(c.get("a"), Some("C:/x"));
        assert!(c.set("a", None));
        assert!(!c.set("a", None));
        assert_eq!(c.get("a"), None);
        for n in 0..CHOICES_MAX + 3 {
            c.set(&format!("t{n}"), Some("C:/z"));
        }
        assert_eq!(c.get("t2"), None, "the oldest went");
        assert_eq!(c.get("t3"), Some("C:/z"));
        // A hand-edited file: what is not an entry is left out.
        let read = Choices::from_json(&serde_json::json!([
            {"thread": "a", "folder": "C:/x"}, 7, {"thread": "b"}, "x"
        ]));
        assert_eq!(read.get("a"), Some("C:/x"));
        assert_eq!(read.get("b"), None);
        assert_eq!(
            Choices::from_json(&serde_json::json!("x")),
            Choices::default()
        );
    }

    #[test]
    fn a_path_is_joined_below_its_folder() {
        assert_eq!(
            join("C:/w/web", "src/a.rs"),
            PathBuf::from(r"C:\w\web\src\a.rs")
        );
        assert_eq!(join(r"C:\w\web", ""), PathBuf::from(r"C:\w\web"));
    }
}
